//! Schema-constrained JSON tool-call fallback for local/open-weight models that lack
//! reliable native function calling (Section 4.8).
//!
//! Wraps any [`Provider`], strips native tool declarations from [`ChatRequest`], appends
//! a compact JSON output contract, repairs fenced / trailing-comma JSON responses, and
//! emits standard [`ProviderEvent::ToolCallComplete`] events downstream.

use crate::traits::{Capabilities, ChatRequest, Provider, ProviderStream, ToolSpec};
use freefall_types::{FinishReason, ProviderEvent};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug)]
pub struct JsonToolFallbackProvider {
    inner: Arc<dyn Provider>,
    caps: Capabilities,
}

impl JsonToolFallbackProvider {
    pub fn new(inner: Arc<dyn Provider>) -> Self {
        let mut caps = inner.capabilities();
        caps.tool_calling = true;
        Self { inner, caps }
    }
}

#[derive(Debug, Deserialize)]
pub struct FallbackEnvelope {
    #[serde(default)]
    pub narration: Option<String>,
    #[serde(default)]
    pub calls: Vec<FallbackCall>,
}

#[derive(Debug, Deserialize)]
pub struct FallbackCall {
    #[serde(alias = "name", alias = "action")]
    pub tool: String,
    #[serde(default, alias = "arguments", alias = "parameters")]
    pub args: Value,
}

impl Provider for JsonToolFallbackProvider {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn model_id(&self) -> &str {
        self.inner.model_id()
    }

    fn capabilities(&self) -> Capabilities {
        self.caps
    }

    fn stream(&self, mut req: ChatRequest) -> ProviderStream {
        let tools_hint = render_json_contract(&req.tools);
        req.system_prompt = format!("{}\n\n{tools_hint}", req.system_prompt);
        req.tools.clear();

        let upstream = self.inner.stream(req);
        Box::pin(futures::stream::unfold(
            (Some(upstream), String::new(), Vec::new()),
            move |(maybe_stream, mut buf, mut queued)| async move {
                if !queued.is_empty() {
                    return Some((Ok(queued.remove(0)), (maybe_stream, buf, queued)));
                }
                let mut stream = maybe_stream?;
                while let Some(item) = stream.next().await {
                    match item {
                        Err(e) => return Some((Err(e), (None, buf, queued))),
                        Ok(ProviderEvent::TextDelta { text }) => {
                            buf.push_str(&text);
                        }
                        Ok(ProviderEvent::ToolCallComplete {
                            index,
                            id,
                            name,
                            arguments,
                        }) => {
                            return Some((
                                Ok(ProviderEvent::ToolCallComplete {
                                    index,
                                    id,
                                    name,
                                    arguments,
                                }),
                                (Some(stream), buf, queued),
                            ));
                        }
                        Ok(ProviderEvent::Usage(u)) => {
                            queued.push(ProviderEvent::Usage(u));
                        }
                        Ok(
                            ProviderEvent::ToolCallDelta { .. } | ProviderEvent::Finished { .. },
                        ) => {}
                    }
                }
                // Stream ended: parse & repair JSON envelope from `buf`.
                if let Some(env) = parse_and_repair_envelope(&buf) {
                    if let Some(n) = env.narration
                        && !n.trim().is_empty()
                    {
                        queued.insert(0, ProviderEvent::TextDelta { text: n });
                    }
                    for (idx, call) in env.calls.into_iter().enumerate() {
                        let args = if call.args.is_null() {
                            Value::Object(serde_json::Map::new())
                        } else {
                            call.args
                        };
                        queued.push(ProviderEvent::ToolCallComplete {
                            index: idx as u32,
                            id: format!("json_call_{idx}"),
                            name: call.tool,
                            arguments: args,
                        });
                    }
                    queued.push(ProviderEvent::Finished {
                        reason: FinishReason::ToolCalls,
                    });
                } else {
                    if !buf.is_empty() {
                        queued.insert(0, ProviderEvent::TextDelta { text: buf.clone() });
                    }
                    queued.push(ProviderEvent::Finished {
                        reason: FinishReason::Stop,
                    });
                }

                if queued.is_empty() {
                    None
                } else {
                    let first = queued.remove(0);
                    Some((Ok(first), (None, String::new(), queued)))
                }
            },
        ))
    }
}

fn render_json_contract(tools: &[ToolSpec]) -> String {
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    format!(
        "Respond ONLY with a valid JSON object matching:\n\
         {{\"narration\": \"<=12 words\", \"calls\": [{{\"tool\": \"<tool_name>\", \"args\": {{...}}}}]}}\n\
         Available tool names: {}.",
        names.join(", ")
    )
}

pub fn parse_and_repair_envelope(raw: &str) -> Option<FallbackEnvelope> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let candidate = &trimmed[start..=end];
    if let Ok(env) = serde_json::from_str::<FallbackEnvelope>(candidate) {
        return Some(env);
    }
    // Repair common local-LLM trailing commas before `}` or `]`.
    let repaired = candidate.replace(",}", "}").replace(",]", "]");
    serde_json::from_str::<FallbackEnvelope>(&repaired).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_fenced_and_trailing_comma_json_tool_calls() {
        let raw = "```json\n{\"narration\":\"Clicking save\",\"calls\":[{\"tool\":\"click\",\"args\":{\"x\":120,\"y\":240,}},]}\n```";
        let parsed = parse_and_repair_envelope(raw).expect("repaired");
        assert_eq!(parsed.narration.as_deref(), Some("Clicking save"));
        assert_eq!(parsed.calls.len(), 1);
        assert_eq!(parsed.calls[0].tool, "click");
        assert_eq!(parsed.calls[0].args["x"], 120);
    }
}
