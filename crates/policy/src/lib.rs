//! Deterministic safety policy engine.
//!
//! This crate intentionally has no dependency on `freefall-providers` or any
//! model runtime. The model emits untrusted tool calls parsed into
//! [`ProposedAction`]; only [`PolicyEngine`] (or user-confirmed [`PendingConfirmation`])
//! can mint an [`AuthorizedAction`].

pub mod action;
pub mod engine;

pub use action::{ActionParseError, MouseButton, ProposedAction, parse_tool_call};
pub use engine::{
    ActionContext, AuthorizedAction, PendingConfirmation, PolicyEngine, PolicyOutcome,
};
