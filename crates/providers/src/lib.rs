//! Model provider abstractions, live adapters, network egress gatekeeper, and test doubles.

pub mod anthropic;
pub mod egress;
pub mod fake;
pub mod fallback;
pub mod gemini;
pub mod json_fallback;
pub mod openai_compat;
pub mod sse;
pub mod traits;

pub use anthropic::AnthropicProvider;
pub use egress::{EgressClient, EgressError, EgressPolicy, probe_loopback_tcp};
pub use fake::{FakeProvider, Fixture, RecordingProvider};
pub use fallback::FallbackProvider;
pub use gemini::GeminiProvider;
pub use json_fallback::JsonToolFallbackProvider;
pub use openai_compat::OpenAiCompatProvider;
pub use traits::{
    Capabilities, ChatRequest, ContentPart, Message, Provider, ProviderError, ProviderStream, Role,
    ToolSpec,
};
