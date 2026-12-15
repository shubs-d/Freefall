//! Anthropic Messages API SSE streaming adapter.

use crate::egress::EgressClient;
use crate::openai_compat::{join_endpoint, post_json_with_retry};
use crate::sse::parse_sse_stream;
use crate::traits::{
    Capabilities, ChatRequest, ContentPart, Message, Provider, ProviderError, ProviderStream, Role,
};
use freefall_core::Secret;
use freefall_types::{FinishReason, ProviderEvent, Usage};
use futures::stream::{self, StreamExt};
use std::collections::{BTreeMap, VecDeque};
use url::Url;

const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Debug, Clone)]
pub struct AnthropicProvider {
    base_url: Url,
    model: String,
    api_key: Secret,
    capabilities: Capabilities,
    egress: EgressClient,
}

impl AnthropicProvider {
    pub fn new(
        model: impl Into<String>,
        api_key: Secret,
        egress: EgressClient,
    ) -> Result<Self, ProviderError> {
        let base_url = Url::parse("https://api.anthropic.com/v1")
            .map_err(|e| ProviderError::Protocol(e.to_string()))?;
        Ok(Self {
            base_url,
            model: model.into(),
            api_key,
            capabilities: Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                native_audio: false,
                native_video: false,
                max_images: 20,
                prompt_caching: true,
                json_schema: false,
                coord_convention: Default::default(),
            },
            egress,
        })
    }

    pub fn with_base_url(mut self, base_url: Url) -> Self {
        self.base_url = base_url;
        self
    }

    fn build_body(&self, req: &ChatRequest) -> serde_json::Value {
        let messages: Vec<serde_json::Value> = req.messages.iter().map(encode_message).collect();
        let mut body = serde_json::json!({
            "model": self.model,
            "max_tokens": req.max_tokens,
            "stream": true,
            "messages": messages,
        });
        if !req.system_prompt.is_empty() {
            body["system"] = serde_json::Value::String(req.system_prompt.clone());
        }
        if !req.tools.is_empty() {
            let tools: Vec<serde_json::Value> = req
                .tools
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.parameters,
                    })
                })
                .collect();
            body["tools"] = serde_json::Value::Array(tools);
        }
        body
    }
}

fn encode_message(msg: &Message) -> serde_json::Value {
    let role = match msg.role {
        Role::Assistant => "assistant",
        Role::System | Role::User | Role::Tool => "user",
    };
    let blocks: Vec<serde_json::Value> = msg
        .parts
        .iter()
        .map(|p| match p {
            ContentPart::Text { text } => serde_json::json!({ "type": "text", "text": text }),
            ContentPart::ImageBase64 { media_type, data } => serde_json::json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": media_type,
                    "data": data,
                }
            }),
            ContentPart::ToolCall {
                id,
                name,
                arguments,
            } => serde_json::json!({
                "type": "tool_use",
                "id": id,
                "name": name,
                "input": arguments,
            }),
            ContentPart::ToolResult {
                call_id, content, ..
            } => serde_json::json!({
                "type": "tool_result",
                "tool_use_id": call_id,
                "content": content,
            }),
        })
        .collect();
    serde_json::json!({
        "role": role,
        "content": blocks,
    })
}

impl Provider for AnthropicProvider {
    fn name(&self) -> &str {
        "anthropic"
    }

    fn model_id(&self) -> &str {
        &self.model
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn stream(&self, req: ChatRequest) -> ProviderStream {
        let endpoint = match join_endpoint(&self.base_url, "messages") {
            Ok(u) => u,
            Err(e) => return Box::pin(stream::once(async move { Err(e) })),
        };
        let body = self.build_body(&req);
        let egress = self.egress.clone();
        let api_key = self.api_key.clone();

        Box::pin(
            stream::once(async move {
                let resp = post_json_with_retry(
                    &egress,
                    &endpoint,
                    &[
                        ("x-api-key", api_key.expose()),
                        ("anthropic-version", ANTHROPIC_VERSION),
                    ],
                    None,
                    &body,
                    Some(&api_key),
                )
                .await?;

                let sse = parse_sse_stream(resp.bytes_stream());
                Ok::<_, ProviderError>(decode_anthropic_sse(sse))
            })
            .flat_map(|res| match res {
                Ok(s) => s.boxed(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            }),
        )
    }
}

fn decode_anthropic_sse<S>(
    sse: S,
) -> impl futures::Stream<Item = Result<ProviderEvent, ProviderError>> + Send
where
    S: futures::Stream<Item = Result<crate::sse::SseEvent, ProviderError>> + Send + Unpin + 'static,
{
    struct State<S> {
        sse: S,
        parser: AnthropicStreamParser,
        queue: VecDeque<Result<ProviderEvent, ProviderError>>,
        done: bool,
    }

    futures::stream::unfold(
        State {
            sse,
            parser: AnthropicStreamParser::new(),
            queue: VecDeque::new(),
            done: false,
        },
        |mut st| async move {
            loop {
                if let Some(item) = st.queue.pop_front() {
                    return Some((item, st));
                }
                if st.done {
                    return None;
                }
                match st.sse.next().await {
                    Some(Ok(ev)) => match st.parser.push_event(ev.event.as_deref(), &ev.data) {
                        Ok(items) => {
                            for item in items {
                                st.queue.push_back(item);
                            }
                        }
                        Err(e) => {
                            st.done = true;
                            return Some((Err(e), st));
                        }
                    },
                    Some(Err(e)) => {
                        st.done = true;
                        return Some((Err(e), st));
                    }
                    None => {
                        st.done = true;
                        for item in st.parser.finish() {
                            st.queue.push_back(item);
                        }
                    }
                }
            }
        },
    )
}

#[derive(Debug)]
struct ActiveTool {
    id: String,
    name: String,
    json: String,
}

#[derive(Debug, Default)]
pub(crate) struct AnthropicStreamParser {
    tools: BTreeMap<u32, ActiveTool>,
    usage: Usage,
    stop_reason: Option<FinishReason>,
    finished_emitted: bool,
}

impl AnthropicStreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_event(
        &mut self,
        event_name: Option<&str>,
        data: &str,
    ) -> Result<Vec<Result<ProviderEvent, ProviderError>>, ProviderError> {
        let mut out = Vec::new();
        let val: serde_json::Value = serde_json::from_str(data)
            .map_err(|e| ProviderError::Protocol(format!("invalid Anthropic SSE JSON: {e}")))?;
        let kind = event_name
            .or_else(|| val.get("type").and_then(|v| v.as_str()))
            .unwrap_or("");

        match kind {
            "message_start" => {
                if let Some(u) = val.pointer("/message/usage") {
                    self.usage.input_tokens =
                        u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                    self.usage.cached_input_tokens = u
                        .get("cache_read_input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                }
            }
            "content_block_start" => {
                let index = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if let Some(block) = val.get("content_block")
                    && block.get("type").and_then(|v| v.as_str()) == Some("tool_use")
                {
                    let id = block
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned();
                    let name = block
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned();
                    out.push(Ok(ProviderEvent::ToolCallDelta {
                        index,
                        id: Some(id.clone()),
                        name: Some(name.clone()),
                        arguments_fragment: String::new(),
                    }));
                    self.tools.insert(
                        index,
                        ActiveTool {
                            id,
                            name,
                            json: String::new(),
                        },
                    );
                }
            }
            "content_block_delta" => {
                let index = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if let Some(delta) = val.get("delta") {
                    match delta.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                        "text_delta" => {
                            if let Some(text) = delta.get("text").and_then(|v| v.as_str())
                                && !text.is_empty()
                            {
                                out.push(Ok(ProviderEvent::TextDelta {
                                    text: text.to_owned(),
                                }));
                            }
                        }
                        "input_json_delta" => {
                            if let Some(frag) = delta.get("partial_json").and_then(|v| v.as_str())
                                && let Some(tool) = self.tools.get_mut(&index)
                            {
                                tool.json.push_str(frag);
                                out.push(Ok(ProviderEvent::ToolCallDelta {
                                    index,
                                    id: Some(tool.id.clone()),
                                    name: None,
                                    arguments_fragment: frag.to_owned(),
                                }));
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                let index = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if let Some(tool) = self.tools.remove(&index) {
                    let arguments = if tool.json.trim().is_empty() {
                        serde_json::json!({})
                    } else {
                        serde_json::from_str(&tool.json).map_err(|e| {
                            ProviderError::Protocol(format!(
                                "invalid JSON input for Anthropic tool '{}': {e}",
                                tool.name
                            ))
                        })?
                    };
                    out.push(Ok(ProviderEvent::ToolCallComplete {
                        index,
                        id: tool.id,
                        name: tool.name,
                        arguments,
                    }));
                }
            }
            "message_delta" => {
                if let Some(u) = val.get("usage")
                    && let Some(out_toks) = u.get("output_tokens").and_then(|v| v.as_u64())
                {
                    self.usage.output_tokens = out_toks;
                }
                if let Some(sr) = val.pointer("/delta/stop_reason").and_then(|v| v.as_str()) {
                    self.stop_reason = Some(match sr {
                        "end_turn" => FinishReason::Stop,
                        "tool_use" => FinishReason::ToolCalls,
                        "max_tokens" => FinishReason::Length,
                        _ => FinishReason::Other,
                    });
                }
            }
            "message_stop" => {
                self.emit_end(&mut out);
            }
            "error" => {
                let msg = val
                    .pointer("/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Anthropic stream error");
                return Err(ProviderError::Protocol(msg.to_owned()));
            }
            _ => {}
        }
        Ok(out)
    }

    pub fn finish(&mut self) -> Vec<Result<ProviderEvent, ProviderError>> {
        let mut out = Vec::new();
        self.emit_end(&mut out);
        out
    }

    fn emit_end(&mut self, out: &mut Vec<Result<ProviderEvent, ProviderError>>) {
        if !self.finished_emitted {
            self.finished_emitted = true;
            out.push(Ok(ProviderEvent::Usage(self.usage)));
            out.push(Ok(ProviderEvent::Finished {
                reason: self.stop_reason.unwrap_or(FinishReason::Stop),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_anthropic_sse_fixture() {
        let mut p = AnthropicStreamParser::new();
        let fixture = [
            (
                "message_start",
                r#"{"type":"message_start","message":{"usage":{"input_tokens":50,"cache_read_input_tokens":10}}}"#,
            ),
            (
                "content_block_start",
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            ),
            (
                "content_block_delta",
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Opening"}}"#,
            ),
            (
                "content_block_stop",
                r#"{"type":"content_block_stop","index":0}"#,
            ),
            (
                "content_block_start",
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"click","input":{}}}"#,
            ),
            (
                "content_block_delta",
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"x\":30,\"y\":40}"}}"#,
            ),
            (
                "content_block_stop",
                r#"{"type":"content_block_stop","index":1}"#,
            ),
            (
                "message_delta",
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":15}}"#,
            ),
            ("message_stop", r#"{"type":"message_stop"}"#),
        ];

        let mut events = Vec::new();
        for (ev, data) in fixture {
            events.extend(
                p.push_event(Some(ev), data)
                    .expect("parse")
                    .into_iter()
                    .map(|r| r.expect("ok")),
            );
        }
        events.extend(p.finish().into_iter().map(|r| r.expect("ok")));

        assert!(
            events
                .iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { text } if text == "Opening"))
        );
        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::ToolCallComplete { id, name, arguments, .. }
                if id == "toolu_1" && name == "click" && arguments["x"] == 30
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::Usage(Usage {
                input_tokens: 50,
                output_tokens: 15,
                cached_input_tokens: 10
            })
        )));
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Finished {
                reason: FinishReason::ToolCalls
            })
        ));
    }
}
