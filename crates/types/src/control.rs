//! The actuation gate: the lock-free control plane between the user and every
//! synthetic input event.
//!
//! Design (docs/adr/0004-control-plane-gate.md):
//! - The takeover monitor and kill switch call [`ActuationGate::pause`] /
//!   [`ActuationGate::stop`] directly from their OS callback thread. These calls are
//!   lock-free (atomics only), so they never wait on the async runtime, a queue,
//!   or an in-flight injection.
//! - The input actuator must obtain a [`Permit`] immediately before *each* OS
//!   injection call (every mouse-path step, every key event). Obtaining a permit
//!   checks that the gate is running *and* that no interruption happened since the
//!   action started (epoch check). Therefore, once `pause()` returns, at most the
//!   single OS event that already holds a permit can still be emitted.
//! - Permits serialize injections (a mutex) so two actuators can never interleave.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Current gate state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GateState {
    /// Synthetic input allowed.
    Running = 0,
    /// The user took over or interrupted; resumable.
    Paused = 1,
    /// Stop / double-Esc; terminal for the current session.
    Stopped = 2,
}

impl GateState {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => GateState::Running,
            1 => GateState::Paused,
            _ => GateState::Stopped,
        }
    }
}

/// Why the gate refused a permit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GateBlocked {
    /// The gate is paused (user took over).
    #[error("actuation paused: user has control")]
    Paused,
    /// The gate is stopped (Stop button / double-Esc).
    #[error("actuation stopped")]
    Stopped,
    /// The gate was interrupted (paused at least once) after this action began;
    /// the action must be re-validated against a fresh frame before continuing.
    #[error("actuation interrupted since action start (epoch {expected} != {current})")]
    Interrupted {
        /// Epoch captured at action start.
        expected: u64,
        /// Epoch now.
        current: u64,
    },
}

/// Proof that the holder may emit exactly one batch of OS input right now.
/// Dropping it releases the injection lock.
#[derive(Debug)]
pub struct Permit<'a> {
    _guard: MutexGuard<'a, ()>,
}

/// See module docs.
#[derive(Debug)]
pub struct ActuationGate {
    state: AtomicU8,
    epoch: AtomicU64,
    created: Instant,
    /// Nanoseconds since `created` of the most recent pause/stop, 0 if none.
    last_block_ns: AtomicU64,
    inject: Mutex<()>,
}

impl Default for ActuationGate {
    fn default() -> Self {
        Self::new()
    }
}

impl ActuationGate {
    /// A new gate in the `Running` state with epoch 0.
    pub fn new() -> Self {
        Self {
            state: AtomicU8::new(GateState::Running as u8),
            epoch: AtomicU64::new(0),
            created: Instant::now(),
            last_block_ns: AtomicU64::new(0),
            inject: Mutex::new(()),
        }
    }

    /// Current state.
    pub fn state(&self) -> GateState {
        GateState::from_u8(self.state.load(Ordering::Acquire))
    }

    /// Current interruption epoch. Incremented by every pause and stop.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    fn mark_block(&self) {
        let ns = u64::try_from(self.created.elapsed().as_nanos())
            .unwrap_or(u64::MAX)
            .max(1);
        self.last_block_ns.store(ns, Ordering::Release);
    }

    /// Pause synthetic input. Lock-free; safe to call from an OS hook callback.
    /// Returns `true` if this call transitioned `Running -> Paused`.
    pub fn pause(&self) -> bool {
        // Bump the epoch first so any permit check racing with us fails.
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let changed = self
            .state
            .compare_exchange(
                GateState::Running as u8,
                GateState::Paused as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if changed {
            self.mark_block();
        }
        changed
    }

    /// Stop synthetic input for the rest of the session. Lock-free.
    /// Returns `true` if the state changed.
    pub fn stop(&self) -> bool {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let prev = self.state.swap(GateState::Stopped as u8, Ordering::AcqRel);
        let changed = prev != GateState::Stopped as u8;
        if changed {
            self.mark_block();
        }
        changed
    }

    /// Resume after a pause. Has no effect when stopped. Returns `true` on
    /// `Paused -> Running`.
    pub fn resume(&self) -> bool {
        self.state
            .compare_exchange(
                GateState::Paused as u8,
                GateState::Running as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// Re-arm a stopped gate for a brand-new session. Only the runtime calls
    /// this when the user starts a new command.
    pub fn rearm_for_new_session(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.state
            .store(GateState::Running as u8, Ordering::Release);
    }

    /// Time since the most recent pause/stop, if any. Used to measure takeover
    /// latency end-to-end.
    pub fn since_last_block(&self) -> Option<Duration> {
        match self.last_block_ns.load(Ordering::Acquire) {
            0 => None,
            ns => self.created.elapsed().checked_sub(Duration::from_nanos(ns)),
        }
    }

    /// Start an action: returns the epoch to pass to [`Self::permit`].
    pub fn begin_action(&self) -> Result<u64, GateBlocked> {
        let epoch = self.epoch();
        self.check(epoch)?;
        Ok(epoch)
    }

    fn check(&self, expected: u64) -> Result<(), GateBlocked> {
        match self.state() {
            GateState::Paused => return Err(GateBlocked::Paused),
            GateState::Stopped => return Err(GateBlocked::Stopped),
            GateState::Running => {}
        }
        let current = self.epoch();
        if current != expected {
            return Err(GateBlocked::Interrupted { expected, current });
        }
        Ok(())
    }

    /// Obtain a permit for one OS injection call. Blocks only on another
    /// injection in progress (never on the takeover path).
    pub fn permit(&self, action_epoch: u64) -> Result<Permit<'_>, GateBlocked> {
        // Fast fail without taking the lock.
        self.check(action_epoch)?;
        let guard = self
            .inject
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Re-check under the lock: a pause may have landed while we waited.
        self.check(action_epoch)?;
        Ok(Permit { _guard: guard })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::thread;

    #[test]
    fn running_gate_grants_permits() {
        let g = ActuationGate::new();
        let e = g.begin_action().expect("running");
        assert!(g.permit(e).is_ok());
        assert!(g.permit(e).is_ok(), "permit released on drop");
    }

    #[test]
    fn pause_blocks_and_resume_requires_new_action() {
        let g = ActuationGate::new();
        let e = g.begin_action().expect("running");
        assert!(g.pause());
        assert_eq!(g.permit(e).expect_err("paused"), GateBlocked::Paused);
        assert!(g.resume());
        // The old action was interrupted; it must re-validate.
        assert!(matches!(g.permit(e), Err(GateBlocked::Interrupted { .. })));
        let e2 = g.begin_action().expect("running again");
        assert!(g.permit(e2).is_ok());
    }

    #[test]
    fn pause_is_idempotent_but_bumps_epoch() {
        let g = ActuationGate::new();
        let e0 = g.epoch();
        assert!(g.pause());
        assert!(!g.pause());
        assert!(g.epoch() >= e0 + 2);
        assert!(g.since_last_block().is_some());
    }

    #[test]
    fn stop_is_terminal_until_rearmed() {
        let g = ActuationGate::new();
        assert!(g.stop());
        assert!(!g.resume(), "resume must not undo a stop");
        assert_eq!(g.begin_action().expect_err("stopped"), GateBlocked::Stopped);
        g.rearm_for_new_session();
        assert!(g.begin_action().is_ok());
    }

    #[test]
    fn pause_while_paused_then_stop() {
        let g = ActuationGate::new();
        g.pause();
        g.stop();
        assert_eq!(g.state(), GateState::Stopped);
        assert!(!g.resume());
    }

    /// Hammer permits from several threads; after `pause()` returns, no
    /// *new* permit may be granted. At most the permits already held (one,
    /// because permits are mutually exclusive) may complete.
    #[test]
    fn no_permit_granted_after_pause_returns() {
        for _ in 0..50 {
            let g = Arc::new(ActuationGate::new());
            let paused = Arc::new(AtomicBool::new(false));
            let violations = Arc::new(AtomicU64::new(0));
            let epoch = g.begin_action().expect("running");
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    let (g, paused, violations) = (g.clone(), paused.clone(), violations.clone());
                    thread::spawn(move || {
                        for _ in 0..2_000 {
                            // Read the flag *before* asking: if pause() had already
                            // returned at this point, a granted permit is a bug.
                            let pause_returned = paused.load(Ordering::Acquire);
                            if let Ok(_p) = g.permit(epoch)
                                && pause_returned
                            {
                                violations.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    })
                })
                .collect();
            thread::yield_now();
            g.pause();
            paused.store(true, Ordering::Release);
            for w in workers {
                w.join().expect("worker");
            }
            assert_eq!(violations.load(Ordering::Relaxed), 0);
        }
    }
}
