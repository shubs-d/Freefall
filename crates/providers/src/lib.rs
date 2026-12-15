//! Model provider abstractions, network egress gatekeeper, and test doubles.

pub mod egress;
pub mod fake;
pub mod traits;

pub use egress::{EgressClient, EgressError, EgressPolicy, probe_loopback_tcp};
pub use fake::{FakeProvider, Fixture, RecordingProvider};
pub use traits::{
    Capabilities, ChatRequest, ContentPart, Message, Provider, ProviderError, ProviderStream, Role,
    ToolSpec,
};
