//! Provider trait and normalized request/capability types.

use crate::egress::EgressError;
use freefall_types::ProviderEvent;
use freefall_types::geometry::CoordinateConvention;
use futures::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;

/// Capabilities declared by a model/provider adapter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub vision: bool,
    pub tool_calling: bool,
    pub streaming: bool,
    pub native_audio: bool,
    pub native_video: bool,
    pub max_images: u32,
    pub prompt_caching: bool,
    pub json_schema: bool,
    #[serde(default)]
    pub coord_convention: CoordinateConvention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ContentPart {
    Text {
        text: String,
    },
    ImageBase64 {
        media_type: String,
        data: String,
    },
    ToolCall {
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    ToolResult {
        call_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        content: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<ContentPart>,
}

impl Message {
    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            parts: vec![ContentPart::Text { text: text.into() }],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    pub system_prompt: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub max_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("provider authentication failed")]
    Auth,
    #[error("provider rate limited")]
    RateLimited,
    #[error("network error: {0}")]
    Network(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("egress blocked: {0}")]
    Egress(#[from] EgressError),
    #[error("fake provider fixture has no remaining scripted turns")]
    Exhausted,
}

/// Boxed async stream of provider events.
pub type ProviderStream = Pin<Box<dyn Stream<Item = Result<ProviderEvent, ProviderError>> + Send>>;

/// Common interface implemented by all model provider adapters and test doubles.
pub trait Provider: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &str;
    fn model_id(&self) -> &str;
    fn capabilities(&self) -> Capabilities;
    fn stream(&self, req: ChatRequest) -> ProviderStream;
}
