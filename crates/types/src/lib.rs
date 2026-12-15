//! Shared leaf types for Freefall.
//!
//! This crate has no dependency on any other Freefall crate so that platform
//! backends, the policy engine, providers, and the core runtime can all agree
//! on the same vocabulary without dependency cycles.

pub mod control;
pub mod events;
pub mod geometry;
pub mod ids;

pub use control::{ActuationGate, GateBlocked, GateState, Permit};
pub use events::{
    ActionRef, Envelope, EventKind, FinishReason, FrameMeta, Outcome, Priority, ProviderEvent,
    RiskClass, StopReason, TakeoverSource, Usage, Verdict,
};
pub use ids::{ActionId, FrameId, SessionId, TaskId, TurnId, UtteranceId};
