//! Strongly typed identifiers. All ids are UUIDv7 so they sort by creation time,
//! which keeps audit logs and session listings naturally ordered.

use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident, $prefix:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            /// Creates a new time-ordered id.
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "_{}"), self.0.simple())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(self, f)
            }
        }
    };
}

id_type!(
    /// One user session (from command to done/fail/stop).
    SessionId,
    "ses"
);
id_type!(
    /// One task within a session; mid-task steering keeps the task id.
    TaskId,
    "tsk"
);
id_type!(
    /// One model turn (request + streamed response).
    TurnId,
    "trn"
);
id_type!(
    /// One concrete action (click, type, ...).
    ActionId,
    "act"
);
id_type!(
    /// One captured keyframe.
    FrameId,
    "frm"
);
id_type!(
    /// One spoken utterance; partial and final transcripts share it.
    UtteranceId,
    "utt"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_time_ordered() {
        let a = ActionId::new();
        let b = ActionId::new();
        assert_ne!(a, b);
        assert!(a < b, "UUIDv7 ids must sort by creation time");
    }

    #[test]
    fn display_has_prefix_and_roundtrips_as_plain_uuid() {
        let id = SessionId::new();
        assert!(id.to_string().starts_with("ses_"));
        let json = serde_json::to_string(&id).expect("serialize");
        let back: SessionId = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(id, back);
        assert!(!json.contains("ses_"), "wire format is the bare uuid");
    }
}
