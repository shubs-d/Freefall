//! Incremental Server-Sent Events (SSE) parser over arbitrary byte chunks.

use crate::traits::ProviderError;
use bytes::Bytes;
use futures::{Stream, StreamExt};
use std::collections::VecDeque;

/// One parsed SSE event block (terminated by a blank line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Byte-buffered SSE decoder that handles `\r\n`, `\n`, split UTF-8 sequences,
/// comments (`:...`), and multi-line `data:` fields across arbitrary chunk boundaries.
#[derive(Debug, Default)]
pub struct SseDecoder {
    buf: Vec<u8>,
    cur_event: Option<String>,
    cur_data: Vec<String>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk of bytes and return any complete [`SseEvent`]s produced.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
            // Drop trailing '\n' and optional '\r'.
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
            }
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);
            if let Some(ev) = self.handle_line(&line) {
                out.push(ev);
            }
        }
        out
    }

    /// Flush any remaining trailing line / pending event at EOF.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let mut line_bytes = std::mem::take(&mut self.buf);
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);
            if let Some(ev) = self.handle_line(&line) {
                out.push(ev);
            }
        }
        if let Some(ev) = self.dispatch() {
            out.push(ev);
        }
        out
    }

    fn handle_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.dispatch();
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, val) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.cur_event = Some(val.to_owned()),
            "data" => self.cur_data.push(val.to_owned()),
            _ => {}
        }
        None
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        let event = self.cur_event.take();
        if self.cur_data.is_empty() {
            return None;
        }
        let data = self.cur_data.join("\n");
        self.cur_data.clear();
        Some(SseEvent { event, data })
    }
}

/// Convert a byte stream (such as `reqwest::Response::bytes_stream()`) into a
/// stream of [`SseEvent`]s.
pub fn parse_sse_stream<S, E>(
    byte_stream: S,
) -> std::pin::Pin<Box<dyn Stream<Item = Result<SseEvent, ProviderError>> + Send>>
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: std::fmt::Display + Send + 'static,
{
    struct State<S> {
        upstream: std::pin::Pin<Box<S>>,
        decoder: SseDecoder,
        pending: VecDeque<SseEvent>,
        done: bool,
    }

    let state = State {
        upstream: Box::pin(byte_stream),
        decoder: SseDecoder::new(),
        pending: VecDeque::new(),
        done: false,
    };

    Box::pin(futures::stream::unfold(state, |mut st| async move {
        loop {
            if let Some(ev) = st.pending.pop_front() {
                return Some((Ok(ev), st));
            }
            if st.done {
                return None;
            }
            match st.upstream.next().await {
                Some(Ok(bytes)) => {
                    for ev in st.decoder.push(&bytes) {
                        st.pending.push_back(ev);
                    }
                }
                Some(Err(err)) => {
                    st.done = true;
                    return Some((Err(ProviderError::Network(err.to_string())), st));
                }
                None => {
                    st.done = true;
                    for ev in st.decoder.finish() {
                        st.pending.push_back(ev);
                    }
                }
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_split_chunks_multiline_and_comments() {
        let mut dec = SseDecoder::new();
        let mut events = Vec::new();
        events.extend(dec.push(b": keepalive\r\nevent: content_block_"));
        events.extend(dec.push(b"delta\r\ndata: {\"a\": 1}\r\ndata: {\"b\": 2}\r\n\r\n"));
        events.extend(dec.push(b"data: [DONE]\n"));
        events.extend(dec.finish());

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("content_block_delta"));
        assert_eq!(events[0].data, "{\"a\": 1}\n{\"b\": 2}");
        assert_eq!(events[1].event, None);
        assert_eq!(events[1].data, "[DONE]");
    }

    #[test]
    fn preserves_utf8_split_across_chunks() {
        let mut dec = SseDecoder::new();
        // U+1F680 ROCKET in UTF-8: F0 9F 9A 80
        let part1 = b"data: hi \xF0\x9F";
        let part2 = b"\x9A\x80\n\n";
        assert!(dec.push(part1).is_empty());
        let evs = dec.push(part2);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "hi 🚀");
    }
}
