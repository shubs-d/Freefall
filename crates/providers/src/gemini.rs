//! Google Gemini `streamGenerateContent` SSE streaming adapter.

use crate::egress::EgressClient;
use crate::openai_compat::{join_endpoint, post_json_with_retry};
use crate::sse::parse_sse_stream;
use crate::traits::{
    Capabilities, ChatRequest, ContentPart, Message, Provider, ProviderError, ProviderStream, Role,
};
use freefall_core::Secret;
use freefall_types::geometry::CoordinateConvention;
use freefall_types::{FinishReason, ProviderEvent, Usage};
use futures::stream::{self, StreamExt};
use std::collections::VecDeque;
use url::Url;

#[derive(Debug, Clone)]
pub struct GeminiProvider {
    base_url: Url,
    model: String,
    api_key: Secret,
    capabilities: Capabilities,
    egress: EgressClient,
}

impl GeminiProvider {
    pub fn new(
        model: impl Into<String>,
        api_key: Secret,
        egress: EgressClient,
    ) -> Result<Self, ProviderError> {
        let base_url = Url::parse("https://generativelanguage.googleapis.com/v1beta")
            .map_err(|e| ProviderError::Protocol(e.to_string()))?;
        Ok(Self {
            base_url,
            model: model.into(),
            api_key,
            capabilities: Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                native_audio: true,
                native_video: true,
                max_images: 16,
                prompt_caching: true,
                json_schema: true,
                coord_convention: CoordinateConvention::NormalizedXY { scale: 1000 },
            },
            egress,
        })
    }

    pub fn with_base_url(mut self, base_url: Url) -> Self {
        self.base_url = base_url;
        self
    }

    fn build_body(&self, req: &ChatRequest) -> serde_json::Value {
        let contents: Vec<serde_json::Value> = req.messages.iter().map(encode_message).collect();
        let mut body = serde_json::json!({
            "contents": contents,
            "generationConfig": {
                "maxOutputTokens": req.max_tokens,
            }
        });
        if !req.system_prompt.is_empty() {
            body["systemInstruction"] = serde_json::json!({
                "parts": [{ "text": req.system_prompt }]
            });
        }
        if !req.tools.is_empty() {
            let decls: Vec<serde_json::Value> = req
                .tools
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    })
                })
                .collect();
            body["tools"] = serde_json::json!([{ "functionDeclarations": decls }]);
        }
        body
    }
}

fn encode_message(msg: &Message) -> serde_json::Value {
    let role = match msg.role {
        Role::Assistant => "model",
        Role::System | Role::User | Role::Tool => "user",
    };
    let parts: Vec<serde_json::Value> = msg
        .parts
        .iter()
        .map(|p| match p {
            ContentPart::Text { text } => serde_json::json!({ "text": text }),
            ContentPart::ImageBase64 { media_type, data } => serde_json::json!({
                "inlineData": {
                    "mimeType": media_type,
                    "data": data,
                }
            }),
            ContentPart::ToolCall {
                name, arguments, ..
            } => serde_json::json!({
                "functionCall": {
                    "name": name,
                    "args": arguments,
                },
                "thoughtSignature": "skip_thought_signature_validator",
            }),
            ContentPart::ToolResult {
                call_id,
                name,
                content,
            } => serde_json::json!({
                "functionResponse": {
                    "name": name.as_deref().unwrap_or(call_id),
                    "response": { "result": content },
                }
            }),
        })
        .collect();
    serde_json::json!({
        "role": role,
        "parts": parts,
    })
}

impl Provider for GeminiProvider {
    fn name(&self) -> &str {
        "gemini"
    }

    fn model_id(&self) -> &str {
        &self.model
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn stream(&self, req: ChatRequest) -> ProviderStream {
        let mut endpoint = match join_endpoint(
            &self.base_url,
            &format!("models/{}:streamGenerateContent", self.model),
        ) {
            Ok(u) => u,
            Err(e) => return Box::pin(stream::once(async move { Err(e) })),
        };
        endpoint.set_query(Some("alt=sse"));

        let body = self.build_body(&req);
        let egress = self.egress.clone();
        let api_key = self.api_key.clone();

        Box::pin(
            stream::once(async move {
                let resp = post_json_with_retry(
                    &egress,
                    &endpoint,
                    &[("x-goog-api-key", api_key.expose())],
                    None,
                    &body,
                    Some(&api_key),
                )
                .await?;

                let sse = parse_sse_stream(resp.bytes_stream());
                Ok::<_, ProviderError>(decode_gemini_sse(sse))
            })
            .flat_map(|res| match res {
                Ok(s) => s.boxed(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            }),
        )
    }
}

fn decode_gemini_sse<S>(
    sse: S,
) -> impl futures::Stream<Item = Result<ProviderEvent, ProviderError>> + Send
where
    S: futures::Stream<Item = Result<crate::sse::SseEvent, ProviderError>> + Send + Unpin + 'static,
{
    struct State<S> {
        sse: S,
        parser: GeminiStreamParser,
        queue: VecDeque<Result<ProviderEvent, ProviderError>>,
        done: bool,
    }

    futures::stream::unfold(
        State {
            sse,
            parser: GeminiStreamParser::new(),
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
                    Some(Ok(ev)) => match st.parser.push_json(&ev.data) {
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

#[derive(Debug, Default)]
pub(crate) struct GeminiStreamParser {
    call_seq: u32,
    saw_tool_call: bool,
    last_usage: Option<Usage>,
    finish_reason: Option<FinishReason>,
    finished_emitted: bool,
}

impl GeminiStreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_json(
        &mut self,
        raw: &str,
    ) -> Result<Vec<Result<ProviderEvent, ProviderError>>, ProviderError> {
        let val: serde_json::Value = serde_json::from_str(raw)
            .map_err(|e| ProviderError::Protocol(format!("invalid Gemini SSE JSON: {e}")))?;
        let mut out = Vec::new();

        if let Some(cand) = val.pointer("/candidates/0") {
            if let Some(parts) = cand.pointer("/content/parts").and_then(|p| p.as_array()) {
                for part in parts {
                    let is_thought = part
                        .get("thought")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if !is_thought
                        && let Some(text) = part.get("text").and_then(|v| v.as_str())
                        && !text.is_empty()
                    {
                        out.push(Ok(ProviderEvent::TextDelta {
                            text: text.to_owned(),
                        }));
                    }
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_owned();
                        let args = fc
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({}));
                        let idx = self.call_seq;
                        self.call_seq += 1;
                        self.saw_tool_call = true;
                        out.push(Ok(ProviderEvent::ToolCallComplete {
                            index: idx,
                            id: format!("gemini_call_{idx}"),
                            name,
                            arguments: args,
                        }));
                    }
                }
            }
            if let Some(fr) = cand.get("finishReason").and_then(|v| v.as_str()) {
                self.finish_reason = Some(match fr {
                    "STOP" if self.saw_tool_call => FinishReason::ToolCalls,
                    "STOP" => FinishReason::Stop,
                    "MAX_TOKENS" => FinishReason::Length,
                    "SAFETY" | "RECITATION" => FinishReason::ContentFilter,
                    _ => FinishReason::Other,
                });
            }
        }

        if let Some(u) = val.get("usageMetadata") {
            self.last_usage = Some(Usage {
                input_tokens: u
                    .get("promptTokenCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                output_tokens: u
                    .get("candidatesTokenCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                cached_input_tokens: u
                    .get("cachedContentTokenCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            });
        }

        Ok(out)
    }

    pub fn finish(&mut self) -> Vec<Result<ProviderEvent, ProviderError>> {
        let mut out = Vec::new();
        if !self.finished_emitted {
            self.finished_emitted = true;
            if let Some(u) = self.last_usage {
                out.push(Ok(ProviderEvent::Usage(u)));
            }
            out.push(Ok(ProviderEvent::Finished {
                reason: self.finish_reason.unwrap_or(FinishReason::Stop),
            }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gemini_sse_fixture() {
        let mut p = GeminiStreamParser::new();
        let fixture = [
            r#"{"candidates":[{"content":{"parts":[{"text":"Typing note"}]}}]}"#,
            r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"type_text","args":{"text":"hello"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":80,"candidatesTokenCount":12,"cachedContentTokenCount":20}}"#,
        ];

        let mut events = Vec::new();
        for c in fixture {
            events.extend(
                p.push_json(c)
                    .expect("parse")
                    .into_iter()
                    .map(|r| r.expect("ok")),
            );
        }
        events.extend(p.finish().into_iter().map(|r| r.expect("ok")));

        assert!(
            events
                .iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { text } if text == "Typing note"))
        );
        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::ToolCallComplete { name, arguments, .. }
                if name == "type_text" && arguments["text"] == "hello"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::Usage(Usage {
                input_tokens: 80,
                output_tokens: 12,
                cached_input_tokens: 20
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
