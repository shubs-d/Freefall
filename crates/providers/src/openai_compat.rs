//! OpenAI-compatible Chat Completions SSE streaming adapter.
//!
//! Covers Groq (`https://api.groq.com/openai/v1`), OpenAI, OpenRouter, Ollama,
//! LM Studio, llama.cpp server, and vLLM.

use crate::egress::EgressClient;
use crate::sse::parse_sse_stream;
use crate::traits::{
    Capabilities, ChatRequest, ContentPart, Message, Provider, ProviderError, ProviderStream, Role,
};
use freefall_core::{Secret, redact_secrets};
use freefall_types::geometry::CoordinateConvention;
use freefall_types::{FinishReason, ProviderEvent, Usage};
use futures::stream::{self, StreamExt};
use serde::Deserialize;
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;
use url::Url;

/// Join a relative endpoint path onto `base` without losing existing path segments (e.g. `/v1`).
pub(crate) fn join_endpoint(base: &Url, suffix: &str) -> Result<Url, ProviderError> {
    let mut url = base.clone();
    let trimmed = suffix.trim_start_matches('/');
    let mut segs: Vec<String> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).map(ToOwned::to_owned).collect())
        .unwrap_or_default();
    for part in trimmed.split('/').filter(|p| !p.is_empty()) {
        segs.push(part.to_owned());
    }
    url.set_path(&format!("/{}", segs.join("/")));
    Ok(url)
}

/// Map an HTTP error response status + body to [`ProviderError`], redacting any secret.
pub(crate) fn map_http_error(status: u16, body: &str, api_key: Option<&Secret>) -> ProviderError {
    match status {
        401 | 403 => ProviderError::Auth,
        429 => ProviderError::RateLimited,
        _ => {
            let safe_body = match api_key {
                Some(k) => redact_secrets(body, &[k]),
                None => body.to_owned(),
            };
            let snippet: String = safe_body.chars().take(512).collect();
            ProviderError::Protocol(format!("HTTP {status}: {snippet}"))
        }
    }
}

/// Execute a POST JSON request with bounded retry on HTTP 429 (`Retry-After`).
pub(crate) async fn post_json_with_retry(
    egress: &EgressClient,
    endpoint: &Url,
    headers: &[(&str, &str)],
    bearer: Option<&Secret>,
    body: &serde_json::Value,
    redact_key: Option<&Secret>,
) -> Result<reqwest::Response, ProviderError> {
    const MAX_RETRIES: u32 = 3;
    for attempt in 0..=MAX_RETRIES {
        let mut builder = egress.post(endpoint)?;
        if let Some(key) = bearer {
            builder = builder.bearer_auth(key.expose());
        }
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        let resp = builder
            .header("accept", "text/event-stream")
            .json(body)
            .send()
            .await
            .map_err(|e| {
                let msg = match redact_key {
                    Some(k) => redact_secrets(&e.to_string(), &[k]),
                    None => e.to_string(),
                };
                ProviderError::Network(msg)
            })?;

        let status = resp.status().as_u16();
        if status == 429 && attempt < MAX_RETRIES {
            let wait_secs = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(12.0)
                .clamp(1.0, 30.0);
            tokio::time::sleep(Duration::from_secs_f64(wait_secs)).await;
            continue;
        }
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(map_http_error(status, &text, redact_key));
        }
        return Ok(resp);
    }
    Err(ProviderError::RateLimited)
}

/// Adapter for OpenAI Chat Completions-compatible endpoints.
#[derive(Debug, Clone)]
pub struct OpenAiCompatProvider {
    name: String,
    base_url: Url,
    model: String,
    api_key: Option<Secret>,
    capabilities: Capabilities,
    egress: EgressClient,
    include_stream_options: bool,
}

impl OpenAiCompatProvider {
    pub fn new(
        name: impl Into<String>,
        base_url: Url,
        model: impl Into<String>,
        api_key: Option<Secret>,
        capabilities: Capabilities,
        egress: EgressClient,
    ) -> Self {
        Self {
            name: name.into(),
            base_url,
            model: model.into(),
            api_key,
            capabilities,
            egress,
            include_stream_options: true,
        }
    }

    /// Preset constructor for Groq (`https://api.groq.com/openai/v1`).
    pub fn groq(
        model: impl Into<String>,
        api_key: Secret,
        egress: EgressClient,
    ) -> Result<Self, ProviderError> {
        let base_url = Url::parse("https://api.groq.com/openai/v1")
            .map_err(|e| ProviderError::Protocol(e.to_string()))?;
        Ok(Self::new(
            "groq",
            base_url,
            model,
            Some(api_key),
            Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                native_audio: false,
                native_video: false,
                max_images: 4,
                prompt_caching: false,
                json_schema: true,
                coord_convention: CoordinateConvention::NormalizedXY { scale: 1000 },
            },
            egress,
        ))
    }

    pub fn with_stream_options(mut self, enabled: bool) -> Self {
        self.include_stream_options = enabled;
        self
    }

    fn build_body(&self, req: &ChatRequest) -> serde_json::Value {
        let mut messages = Vec::new();
        if !req.system_prompt.is_empty() {
            messages.push(serde_json::json!({
                "role": "system",
                "content": req.system_prompt,
            }));
        }
        for msg in &req.messages {
            encode_message(msg, &mut messages);
        }

        let mut body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "max_tokens": req.max_tokens,
            "stream": true,
        });

        if self.include_stream_options {
            body["stream_options"] = serde_json::json!({ "include_usage": true });
        }

        if !req.tools.is_empty() {
            let tools: Vec<serde_json::Value> = req
                .tools
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect();
            body["tools"] = serde_json::Value::Array(tools);
        }

        body
    }
}

fn encode_message(msg: &Message, out: &mut Vec<serde_json::Value>) {
    match msg.role {
        Role::Tool => {
            for part in &msg.parts {
                if let ContentPart::ToolResult {
                    call_id, content, ..
                } = part
                {
                    out.push(serde_json::json!({
                        "role": "tool",
                        "tool_call_id": call_id,
                        "content": content,
                    }));
                }
            }
        }
        Role::Assistant => {
            let mut text_buf = String::new();
            let mut tool_calls = Vec::new();
            for part in &msg.parts {
                match part {
                    ContentPart::Text { text } => text_buf.push_str(text),
                    ContentPart::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        tool_calls.push(serde_json::json!({
                            "id": id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": arguments.to_string(),
                            }
                        }));
                    }
                    ContentPart::ImageBase64 { .. } | ContentPart::ToolResult { .. } => {}
                }
            }
            let mut obj = serde_json::json!({ "role": "assistant" });
            if !text_buf.is_empty() {
                obj["content"] = serde_json::Value::String(text_buf);
            } else if tool_calls.is_empty() {
                obj["content"] = serde_json::Value::String(String::new());
            }
            if !tool_calls.is_empty() {
                obj["tool_calls"] = serde_json::Value::Array(tool_calls);
            }
            out.push(obj);
        }
        Role::System | Role::User => {
            let role = if msg.role == Role::System {
                "system"
            } else {
                "user"
            };
            if msg.parts.len() == 1
                && let ContentPart::Text { text } = &msg.parts[0]
            {
                out.push(serde_json::json!({
                    "role": role,
                    "content": text,
                }));
                return;
            }
            let content_arr: Vec<serde_json::Value> = msg
                .parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(serde_json::json!({
                        "type": "text",
                        "text": text,
                    })),
                    ContentPart::ImageBase64 { media_type, data } => Some(serde_json::json!({
                        "type": "image_url",
                        "image_url": {
                            "url": format!("data:{media_type};base64,{data}"),
                        }
                    })),
                    ContentPart::ToolCall { .. } | ContentPart::ToolResult { .. } => None,
                })
                .collect();
            out.push(serde_json::json!({
                "role": role,
                "content": content_arr,
            }));
        }
    }
}

impl Provider for OpenAiCompatProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn model_id(&self) -> &str {
        &self.model
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn stream(&self, req: ChatRequest) -> ProviderStream {
        let endpoint = match join_endpoint(&self.base_url, "chat/completions") {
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
                    &[],
                    api_key.as_ref(),
                    &body,
                    api_key.as_ref(),
                )
                .await?;

                let sse = parse_sse_stream(resp.bytes_stream());
                Ok::<_, ProviderError>(decode_openai_sse(sse))
            })
            .flat_map(|res| match res {
                Ok(s) => s.boxed(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            }),
        )
    }
}

fn decode_openai_sse<S>(
    sse: S,
) -> impl futures::Stream<Item = Result<ProviderEvent, ProviderError>> + Send
where
    S: futures::Stream<Item = Result<crate::sse::SseEvent, ProviderError>> + Send + Unpin + 'static,
{
    struct State<S> {
        sse: S,
        parser: OpenAiStreamParser,
        queue: VecDeque<Result<ProviderEvent, ProviderError>>,
        done: bool,
    }

    futures::stream::unfold(
        State {
            sse,
            parser: OpenAiStreamParser::new(),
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
                    Some(Ok(ev)) => {
                        if ev.data.trim() == "[DONE]" {
                            st.done = true;
                            for item in st.parser.finish() {
                                st.queue.push_back(item);
                            }
                            continue;
                        }
                        match st.parser.push_json(&ev.data) {
                            Ok(items) => {
                                for item in items {
                                    st.queue.push_back(item);
                                }
                            }
                            Err(e) => {
                                st.done = true;
                                return Some((Err(e), st));
                            }
                        }
                    }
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
struct PendingTool {
    id: String,
    name: String,
    args: String,
}

#[derive(Debug, Default)]
pub(crate) struct OpenAiStreamParser {
    pending_tools: BTreeMap<u32, PendingTool>,
    last_finish: Option<FinishReason>,
    finished_emitted: bool,
}

impl OpenAiStreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_json(
        &mut self,
        raw: &str,
    ) -> Result<Vec<Result<ProviderEvent, ProviderError>>, ProviderError> {
        let chunk: Chunk = serde_json::from_str(raw)
            .map_err(|e| ProviderError::Protocol(format!("invalid OpenAI SSE JSON: {e}")))?;
        let mut out = Vec::new();

        if let Some(choice) = chunk.choices.into_iter().next() {
            if let Some(delta) = choice.delta {
                if let Some(text) = delta.content
                    && !text.is_empty()
                {
                    out.push(Ok(ProviderEvent::TextDelta { text }));
                }
                for tc in delta.tool_calls {
                    // When a higher tool index arrives, any earlier tool call is complete.
                    let completed_indices: Vec<u32> = self
                        .pending_tools
                        .keys()
                        .copied()
                        .filter(|&k| k < tc.index)
                        .collect();
                    for idx in completed_indices {
                        if let Some(done) = self.pending_tools.remove(&idx) {
                            out.push(finalize_tool(idx, done));
                        }
                    }

                    let entry = self.pending_tools.entry(tc.index).or_default();
                    if let Some(id) = tc.id
                        && !id.is_empty()
                    {
                        entry.id = id;
                    }
                    let mut name_delta = None;
                    let mut args_delta = String::new();
                    if let Some(func) = tc.function {
                        if let Some(name) = func.name
                            && !name.is_empty()
                        {
                            entry.name.push_str(&name);
                            name_delta = Some(name);
                        }
                        if let Some(args) = func.arguments
                            && !args.is_empty()
                        {
                            entry.args.push_str(&args);
                            args_delta = args;
                        }
                    }
                    out.push(Ok(ProviderEvent::ToolCallDelta {
                        index: tc.index,
                        id: if entry.id.is_empty() {
                            None
                        } else {
                            Some(entry.id.clone())
                        },
                        name: name_delta,
                        arguments_fragment: args_delta,
                    }));
                }
            }
            if let Some(reason_str) = choice.finish_reason {
                self.last_finish = Some(parse_finish_reason(&reason_str));
                self.flush_tools(&mut out);
            }
        }

        if let Some(usage) = chunk.usage {
            out.push(Ok(ProviderEvent::Usage(Usage {
                input_tokens: usage.prompt_tokens,
                output_tokens: usage.completion_tokens,
                cached_input_tokens: usage
                    .prompt_tokens_details
                    .and_then(|d| d.cached_tokens)
                    .unwrap_or(0),
            })));
        }

        if self.last_finish.is_some() && !self.finished_emitted && self.pending_tools.is_empty() {
            // Emit Finished only once usage (if it came in the same chunk) has been emitted;
            // if usage comes in a follow-up chunk after finish_reason, finish() emits Finished.
        }

        Ok(out)
    }

    pub fn finish(&mut self) -> Vec<Result<ProviderEvent, ProviderError>> {
        let mut out = Vec::new();
        self.flush_tools(&mut out);
        if !self.finished_emitted {
            self.finished_emitted = true;
            out.push(Ok(ProviderEvent::Finished {
                reason: self.last_finish.unwrap_or(FinishReason::Stop),
            }));
        }
        out
    }

    fn flush_tools(&mut self, out: &mut Vec<Result<ProviderEvent, ProviderError>>) {
        let keys: Vec<u32> = self.pending_tools.keys().copied().collect();
        for idx in keys {
            if let Some(done) = self.pending_tools.remove(&idx) {
                out.push(finalize_tool(idx, done));
            }
        }
    }
}

fn finalize_tool(index: u32, tool: PendingTool) -> Result<ProviderEvent, ProviderError> {
    let args = if tool.args.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&tool.args).map_err(|e| {
            ProviderError::Protocol(format!(
                "invalid JSON arguments for tool '{}': {e}",
                tool.name
            ))
        })?
    };
    let id = if tool.id.is_empty() {
        format!("call_{index}")
    } else {
        tool.id
    };
    Ok(ProviderEvent::ToolCallComplete {
        index,
        id,
        name: tool.name,
        arguments: args,
    })
}

fn parse_finish_reason(s: &str) -> FinishReason {
    match s {
        "stop" => FinishReason::Stop,
        "tool_calls" | "function_call" => FinishReason::ToolCalls,
        "length" => FinishReason::Length,
        "content_filter" => FinishReason::ContentFilter,
        _ => FinishReason::Other,
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct Choice {
    delta: Option<Delta>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<DeltaToolCall>,
}

#[derive(Deserialize)]
struct DeltaToolCall {
    index: u32,
    id: Option<String>,
    function: Option<DeltaFunction>,
}

#[derive(Deserialize)]
struct DeltaFunction {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct RawUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    prompt_tokens_details: Option<PromptTokensDetails>,
}

#[derive(Deserialize)]
struct PromptTokensDetails {
    cached_tokens: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::egress::EgressPolicy;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn joins_endpoint_preserving_base_path() {
        let base = Url::parse("https://api.groq.com/openai/v1").expect("url");
        let joined = join_endpoint(&base, "chat/completions").expect("join");
        assert_eq!(
            joined.as_str(),
            "https://api.groq.com/openai/v1/chat/completions"
        );
    }

    #[test]
    fn error_mapping_redacts_api_key() {
        let key = Secret::new("dummy_groq_test_token_12345");
        let err = map_http_error(
            500,
            "bad key dummy_groq_test_token_12345 rejected",
            Some(&key),
        );
        let msg = err.to_string();
        assert!(!msg.contains("dummy_groq_test_token_12345"));
        assert!(msg.contains("[REDACTED]"));
        assert_eq!(map_http_error(401, "nope", Some(&key)), ProviderError::Auth);
    }

    #[test]
    fn parser_streams_text_tool_call_usage_and_finish() {
        let mut p = OpenAiStreamParser::new();
        let mut events = Vec::new();
        let chunks = [
            r#"{"choices":[{"delta":{"content":"Clicking "}}]}"#,
            r#"{"choices":[{"delta":{"content":"Save"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_9","function":{"name":"click","arguments":"{\"x\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"120,\"y\":45}"}}]}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":200,"completion_tokens":18}}"#,
        ];
        for c in chunks {
            events.extend(
                p.push_json(c)
                    .expect("parse")
                    .into_iter()
                    .map(|r| r.expect("ok")),
            );
        }
        events.extend(p.finish().into_iter().map(|r| r.expect("ok")));

        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::ToolCallComplete { name, arguments, .. }
                if name == "click" && arguments["x"] == 120 && arguments["y"] == 45
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::Usage(Usage {
                input_tokens: 200,
                output_tokens: 18,
                ..
            })
        )));
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Finished {
                reason: FinishReason::ToolCalls
            })
        ));
    }

    #[tokio::test]
    async fn streams_live_over_loopback_egress() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await.expect("read");
            let sse_body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"done\",\"arguments\":\"{\\\"summary\\\":\\\"ok\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse_body.len(),
                sse_body
            );
            sock.write_all(resp.as_bytes()).await.expect("write");
        });

        let egress = EgressClient::new(EgressPolicy::new(vec![], true)).expect("egress");
        let base = Url::parse(&format!("http://{addr}/v1")).expect("url");
        let prov = OpenAiCompatProvider::new(
            "test-openai",
            base,
            "test-model",
            Some(Secret::new("k")),
            Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                ..Capabilities::default()
            },
            egress,
        );

        let evs: Vec<_> = prov
            .stream(ChatRequest {
                system_prompt: "sys".into(),
                messages: vec![Message::user_text("hi")],
                tools: vec![],
                max_tokens: 64,
            })
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream ok");

        assert!(
            evs.iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { text } if text == "Hi"))
        );
        assert!(
            evs.iter().any(
                |e| matches!(e, ProviderEvent::ToolCallComplete { name, .. } if name == "done")
            )
        );
        assert!(matches!(evs.last(), Some(ProviderEvent::Finished { .. })));

        server.await.expect("server");
    }
}
