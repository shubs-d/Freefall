//! Deterministic safety policy engine and untrusted screen prompt-injection scanner.

pub mod action;
pub mod engine;
pub mod injection;

pub use action::{ActionParseError, MouseButton, ProposedAction, parse_tool_call};
pub use engine::{
    ActionContext, AuthorizedAction, PendingConfirmation, PolicyEngine, PolicyOutcome, PolicyRules,
    RestrictedShortcutRule, normalize_shortcut_combo,
};
pub use injection::{InjectionAlert, scan_untrusted_screen_text};
