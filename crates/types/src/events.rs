//! Typed runtime events.
//!
//! Every component communicates through these events on the core event bus.
//! Events are serializable so the audit log, record/replay tests and the UI all
//! see the same data. Control events (stop, takeover, interrupt) are routed on a
//! separate priority lane; see `freefall_core::bus`.

use crate::ids::{ActionId, FrameId, SessionId, TaskId, TurnId, UtteranceId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Delivery priority. Control events are always delivered before normal ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Control,
    Normal,
}

/// Where a takeover was detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverSource {
    Mouse,
    Keyboard,
    Touch,
}

/// Why a session is stopping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum StopReason {
    StopButton,
    DoubleEsc,
    UserCommand,
    BudgetExceeded(String),
    Fatal(String),
}

/// Final outcome of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum Outcome {
    Done(String),
    Failed(String),
    Stopped(StopReason),
}

/// A compact, loggable description of an action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionRef {
    pub id: ActionId,
    /// Tool name, e.g. `click`, `type`.
    pub tool: String,
    /// Short human-readable intent ("Click Save"). Never contains typed secrets.
    pub summary: String,
    /// The frame the action was grounded on.
    pub frame: Option<FrameId>,
}

/// Policy classification of an action (assigned by the policy engine, never by the model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskClass {
    ReadOnly,
    Reversible,
    Sensitive,
    Forbidden,
}

/// Policy verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Allow,
    Confirm,
    HandOff,
    Deny,
}

/// Metadata for a captured keyframe (pixels travel separately, never on the bus log).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameMeta {
    pub id: FrameId,
    pub monitor: u32,
    /// Display layout version at capture time; actions grounded on a frame whose
    /// layout version is stale are re-grounded, not executed.
    pub layout_version: u64,
    pub capture_w: u32,
    pub capture_h: u32,
    pub model_w: u32,
    pub model_h: u32,
    /// Fraction of tiles that changed vs the previous keyframe (0..=1).
    pub change_ratio: f32,
}

/// Token usage reported by a provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
}

/// A streamed provider event, normalized across adapters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ProviderEvent {
    /// Incremental assistant text.
    TextDelta { text: String },
    /// Incremental tool-call data. `index` identifies the call within the turn.
    ToolCallDelta {
        index: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default)]
        arguments_fragment: String,
    },
    /// A tool call whose arguments are complete and parse as JSON.
    ToolCallComplete {
        index: u32,
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    /// Usage, typically at the end of the stream.
    Usage(Usage),
    /// The model finished its turn.
    Finished { reason: FinishReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    Stop,
    ToolCalls,
    Length,
    ContentFilter,
    Other,
}

/// All runtime events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "event", content = "data")]
pub enum EventKind {
    SessionStarted {
        task: TaskId,
        provider: String,
        model: String,
    },
    SessionEnded {
        outcome: Outcome,
    },

    TranscriptPartial {
        utterance: UtteranceId,
        text: String,
    },
    TranscriptFinal {
        utterance: UtteranceId,
        text: String,
    },
    TextCommand {
        text: String,
    },
    /// Mid-task steering from the user (speech or text).
    UserInterrupt {
        text: String,
    },
    UserTookOver {
        source: TakeoverSource,
    },
    Resumed,
    Stop {
        reason: StopReason,
    },

    Keyframe(FrameMeta),
    ScreenSettled {
        frame: FrameId,
        waited_ms: u64,
        timed_out: bool,
    },

    TurnStarted {
        turn: TurnId,
    },
    Model {
        turn: TurnId,
        event: ProviderEvent,
    },
    TurnFailed {
        turn: TurnId,
        error: String,
    },

    PolicyDecision {
        action: ActionRef,
        risk: RiskClass,
        verdict: Verdict,
        reason: String,
    },
    ActionStarted {
        action: ActionRef,
    },
    ActionFinished {
        action: ActionRef,
        duration_ms: u64,
    },
    ActionFailed {
        action: ActionRef,
        error: String,
    },

    /// Short narration of the current intent (<= 12 words), shown as a caption.
    Narration {
        text: String,
    },
}

impl EventKind {
    /// Control events jump the queue.
    pub fn priority(&self) -> Priority {
        match self {
            EventKind::Stop { .. }
            | EventKind::UserTookOver { .. }
            | EventKind::UserInterrupt { .. } => Priority::Control,
            _ => Priority::Normal,
        }
    }

    /// Stable snake_case name, used for audit records and filtering.
    pub fn name(&self) -> &'static str {
        match self {
            EventKind::SessionStarted { .. } => "session_started",
            EventKind::SessionEnded { .. } => "session_ended",
            EventKind::TranscriptPartial { .. } => "transcript_partial",
            EventKind::TranscriptFinal { .. } => "transcript_final",
            EventKind::TextCommand { .. } => "text_command",
            EventKind::UserInterrupt { .. } => "user_interrupt",
            EventKind::UserTookOver { .. } => "user_took_over",
            EventKind::Resumed => "resumed",
            EventKind::Stop { .. } => "stop",
            EventKind::Keyframe(_) => "keyframe",
            EventKind::ScreenSettled { .. } => "screen_settled",
            EventKind::TurnStarted { .. } => "turn_started",
            EventKind::Model { .. } => "model",
            EventKind::TurnFailed { .. } => "turn_failed",
            EventKind::PolicyDecision { .. } => "policy_decision",
            EventKind::ActionStarted { .. } => "action_started",
            EventKind::ActionFinished { .. } => "action_finished",
            EventKind::ActionFailed { .. } => "action_failed",
            EventKind::Narration { .. } => "narration",
        }
    }
}

/// An event with delivery metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// Monotonically increasing per bus.
    pub seq: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Nanoseconds since the bus was created (monotonic clock), for latency math.
    pub mono_ns: u64,
    pub session: SessionId,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_events_have_control_priority() {
        assert_eq!(
            EventKind::Stop {
                reason: StopReason::DoubleEsc
            }
            .priority(),
            Priority::Control
        );
        assert_eq!(
            EventKind::UserTookOver {
                source: TakeoverSource::Mouse
            }
            .priority(),
            Priority::Control
        );
        assert_eq!(EventKind::Resumed.priority(), Priority::Normal);
    }

    #[test]
    fn envelope_json_shape_is_stable() {
        let env = Envelope {
            seq: 7,
            at: OffsetDateTime::UNIX_EPOCH,
            mono_ns: 42,
            session: SessionId::new(),
            kind: EventKind::TextCommand {
                text: "open notes".into(),
            },
        };
        let v: serde_json::Value = serde_json::to_value(&env).expect("serialize");
        assert_eq!(v["event"], "text_command");
        assert_eq!(v["data"]["text"], "open notes");
        assert_eq!(v["at"], "1970-01-01T00:00:00Z");
        let back: Envelope = serde_json::from_value(v).expect("deserialize");
        assert_eq!(back, env);
    }

    #[test]
    fn name_matches_serde_tag() {
        let kinds = vec![
            EventKind::Resumed,
            EventKind::Narration { text: "x".into() },
            EventKind::Stop {
                reason: StopReason::StopButton,
            },
            EventKind::Model {
                turn: TurnId::new(),
                event: ProviderEvent::TextDelta { text: "hi".into() },
            },
        ];
        for k in kinds {
            let v = serde_json::to_value(&k).expect("serialize");
            assert_eq!(v["event"], k.name());
        }
    }

    #[test]
    fn provider_event_roundtrip() {
        let e = ProviderEvent::ToolCallComplete {
            index: 0,
            id: "call_1".into(),
            name: "click".into(),
            arguments: serde_json::json!({"target": "Save button"}),
        };
        let s = serde_json::to_string(&e).expect("serialize");
        assert!(s.contains("\"type\":\"tool_call_complete\""));
        assert_eq!(
            serde_json::from_str::<ProviderEvent>(&s).expect("deserialize"),
            e
        );
    }
}
