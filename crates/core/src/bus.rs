//! Typed async event bus with a priority control lane and hierarchical cancellation.

use freefall_types::{Envelope, EventKind, Priority, SessionId};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use time::OffsetDateTime;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

const CONTROL_CAPACITY: usize = 64;
const NORMAL_CAPACITY: usize = 1024;

/// Errors returned when receiving from a [`Subscription`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BusRecvError {
    #[error("subscriber lagged behind by {0} events")]
    Lagged(u64),
    #[error("event bus closed")]
    Closed,
}

/// Shared runtime event bus.
#[derive(Debug)]
pub struct EventBus {
    control_tx: broadcast::Sender<Envelope>,
    normal_tx: broadcast::Sender<Envelope>,
    seq: AtomicU64,
    created: Instant,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        let (control_tx, _) = broadcast::channel(CONTROL_CAPACITY);
        let (normal_tx, _) = broadcast::channel(NORMAL_CAPACITY);
        Self {
            control_tx,
            normal_tx,
            seq: AtomicU64::new(0),
            created: Instant::now(),
        }
    }

    /// Stamp and publish an event onto the priority lane matching `kind.priority()`.
    pub fn publish(&self, session: SessionId, kind: EventKind) -> Envelope {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mono_ns = u64::try_from(self.created.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let priority = kind.priority();
        let env = Envelope {
            seq,
            at: OffsetDateTime::now_utc(),
            mono_ns,
            session,
            kind,
        };
        match priority {
            Priority::Control => {
                let _ = self.control_tx.send(env.clone());
            }
            Priority::Normal => {
                let _ = self.normal_tx.send(env.clone());
            }
        }
        env
    }

    /// Create a new subscriber that drains control events before normal events.
    pub fn subscribe(&self) -> Subscription {
        Subscription {
            control_rx: self.control_tx.subscribe(),
            normal_rx: self.normal_tx.subscribe(),
            control_closed: false,
            normal_closed: false,
        }
    }
}

/// Per-consumer subscription to an [`EventBus`].
#[derive(Debug)]
pub struct Subscription {
    control_rx: broadcast::Receiver<Envelope>,
    normal_rx: broadcast::Receiver<Envelope>,
    control_closed: bool,
    normal_closed: bool,
}

impl Subscription {
    /// Receive the next event. Any queued [`Priority::Control`] event is always
    /// delivered before queued [`Priority::Normal`] events.
    pub async fn recv(&mut self) -> Result<Envelope, BusRecvError> {
        loop {
            if self.control_closed && self.normal_closed {
                return Err(BusRecvError::Closed);
            }
            tokio::select! {
                biased;
                res = self.control_rx.recv(), if !self.control_closed => {
                    match res {
                        Ok(env) => return Ok(env),
                        Err(broadcast::error::RecvError::Lagged(n)) => return Err(BusRecvError::Lagged(n)),
                        Err(broadcast::error::RecvError::Closed) => self.control_closed = true,
                    }
                }
                res = self.normal_rx.recv(), if !self.normal_closed => {
                    match res {
                        Ok(env) => return Ok(env),
                        Err(broadcast::error::RecvError::Lagged(n)) => return Err(BusRecvError::Lagged(n)),
                        Err(broadcast::error::RecvError::Closed) => self.normal_closed = true,
                    }
                }
            }
        }
    }
}

/// Hierarchical cancellation tokens: `Session -> Task -> Turn -> Action`.
///
/// Cancelling a parent cancels all descendants; cancelling a child leaves its
/// parent intact (used for mid-task steering without dropping session state).
#[derive(Debug, Clone)]
pub struct CancellationTree {
    session: CancellationToken,
}

impl Default for CancellationTree {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationTree {
    pub fn new() -> Self {
        Self {
            session: CancellationToken::new(),
        }
    }

    pub fn session_token(&self) -> CancellationToken {
        self.session.clone()
    }

    pub fn child_task(&self) -> CancellationToken {
        self.session.child_token()
    }

    pub fn child_turn(task: &CancellationToken) -> CancellationToken {
        task.child_token()
    }

    pub fn child_action(turn: &CancellationToken) -> CancellationToken {
        turn.child_token()
    }

    pub fn cancel_session(&self) {
        self.session.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.session.is_cancelled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_types::StopReason;

    #[tokio::test]
    async fn control_events_jump_ahead_of_normal_events() {
        let bus = EventBus::new();
        let mut sub = bus.subscribe();
        let ses = SessionId::new();

        for i in 0..10 {
            bus.publish(
                ses,
                EventKind::Narration {
                    text: format!("step {i}"),
                },
            );
        }
        bus.publish(
            ses,
            EventKind::Stop {
                reason: StopReason::DoubleEsc,
            },
        );

        let first = sub.recv().await.expect("control event first");
        assert!(matches!(first.kind, EventKind::Stop { .. }));

        let second = sub.recv().await.expect("then normal");
        assert!(matches!(second.kind, EventKind::Narration { .. }));
    }

    #[tokio::test]
    async fn seq_is_strictly_monotonic_across_lanes() {
        let bus = EventBus::new();
        let _sub = bus.subscribe();
        let ses = SessionId::new();

        let e1 = bus.publish(ses, EventKind::Resumed);
        let e2 = bus.publish(
            ses,
            EventKind::UserInterrupt {
                text: "wait".into(),
            },
        );
        let e3 = bus.publish(ses, EventKind::Narration { text: "ok".into() });
        assert!(e1.seq < e2.seq && e2.seq < e3.seq);
    }

    #[test]
    fn cancellation_tree_propagates_downward_only() {
        let tree = CancellationTree::new();
        let task = tree.child_task();
        let turn = CancellationTree::child_turn(&task);
        let action = CancellationTree::child_action(&turn);

        // Cancelling a turn cancels its action, not the task or session.
        turn.cancel();
        assert!(action.is_cancelled());
        assert!(!task.is_cancelled());
        assert!(!tree.is_cancelled());

        // Cancelling the session cancels everything remaining.
        let turn2 = CancellationTree::child_turn(&task);
        tree.cancel_session();
        assert!(task.is_cancelled());
        assert!(turn2.is_cancelled());
    }

    #[tokio::test]
    async fn dropping_bus_closes_subscription_after_draining() {
        let bus = EventBus::new();
        let mut sub = bus.subscribe();
        let ses = SessionId::new();
        bus.publish(ses, EventKind::Resumed);
        drop(bus);

        assert!(matches!(
            sub.recv().await.expect("buffered").kind,
            EventKind::Resumed
        ));
        assert_eq!(sub.recv().await.expect_err("closed"), BusRecvError::Closed);
    }
}
