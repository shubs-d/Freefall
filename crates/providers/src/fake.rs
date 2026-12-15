//! Deterministic record/replay fake provider for tests and offline demos.

use crate::traits::{Capabilities, ChatRequest, Provider, ProviderError, ProviderStream};
use freefall_types::ProviderEvent;
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Serializable multi-turn script used by [`FakeProvider`] and [`RecordingProvider`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fixture {
    pub name: String,
    pub model_id: String,
    pub capabilities: Capabilities,
    pub turns: Vec<Vec<ProviderEvent>>,
}

#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    #[error("failed to read fixture {path}: {source}")]
    Read {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse fixture {path}: {source}")]
    Parse {
        path: std::path::PathBuf,
        source: serde_json::Error,
    },
    #[error("failed to write fixture {path}: {source}")]
    Write {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("failed to serialize fixture: {0}")]
    Serialize(#[from] serde_json::Error),
}

impl Fixture {
    pub fn load(path: &Path) -> Result<Self, FixtureError> {
        let raw = fs::read_to_string(path).map_err(|source| FixtureError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        serde_json::from_str(&raw).map_err(|source| FixtureError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), FixtureError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| FixtureError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }
        let body = serde_json::to_string_pretty(self)?;
        fs::write(path, body).map_err(|source| FixtureError::Write {
            path: path.to_path_buf(),
            source,
        })
    }
}

/// Replays scripted turns deterministically and records incoming [`ChatRequest`]s.
#[derive(Debug)]
pub struct FakeProvider {
    fixture: Fixture,
    cursor: AtomicUsize,
    event_delay: Duration,
    requests: Mutex<Vec<ChatRequest>>,
}

impl FakeProvider {
    pub fn from_fixture(fixture: Fixture) -> Self {
        Self {
            fixture,
            cursor: AtomicUsize::new(0),
            event_delay: Duration::ZERO,
            requests: Mutex::new(Vec::new()),
        }
    }

    pub fn from_fixture_file(path: &Path) -> Result<Self, FixtureError> {
        Ok(Self::from_fixture(Fixture::load(path)?))
    }

    pub fn with_event_delay(mut self, delay: Duration) -> Self {
        self.event_delay = delay;
        self
    }

    pub fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.requests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl Provider for FakeProvider {
    fn name(&self) -> &str {
        &self.fixture.name
    }

    fn model_id(&self) -> &str {
        &self.fixture.model_id
    }

    fn capabilities(&self) -> Capabilities {
        self.fixture.capabilities
    }

    fn stream(&self, req: ChatRequest) -> ProviderStream {
        self.requests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(req);

        let idx = self.cursor.fetch_add(1, Ordering::SeqCst);
        let Some(events) = self.fixture.turns.get(idx).cloned() else {
            return Box::pin(stream::once(async { Err(ProviderError::Exhausted) }));
        };

        let delay = self.event_delay;
        let s = stream::iter(events).then(move |ev| async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            Ok(ev)
        });
        Box::pin(s)
    }
}

/// Wraps any [`Provider`], captures every streamed [`ProviderEvent`] per turn,
/// and can export a replayable [`Fixture`].
#[derive(Debug)]
pub struct RecordingProvider<P: Provider> {
    inner: P,
    turns: Arc<Mutex<Vec<Vec<ProviderEvent>>>>,
}

impl<P: Provider> RecordingProvider<P> {
    pub fn new(inner: P) -> Self {
        Self {
            inner,
            turns: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn inner(&self) -> &P {
        &self.inner
    }

    pub fn snapshot_fixture(&self) -> Fixture {
        let turns = self
            .turns
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter(|t| !t.is_empty())
            .cloned()
            .collect();
        Fixture {
            name: self.inner.name().to_owned(),
            model_id: self.inner.model_id().to_owned(),
            capabilities: self.inner.capabilities(),
            turns,
        }
    }

    pub fn save_fixture(&self, path: &Path) -> Result<(), FixtureError> {
        self.snapshot_fixture().save(path)
    }
}

impl<P: Provider> Provider for RecordingProvider<P> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn model_id(&self) -> &str {
        self.inner.model_id()
    }

    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn stream(&self, req: ChatRequest) -> ProviderStream {
        let turn_slot = {
            let mut turns = self.turns.lock().unwrap_or_else(|p| p.into_inner());
            let idx = turns.len();
            turns.push(Vec::new());
            idx
        };
        let turns_ref = Arc::clone(&self.turns);
        let upstream = self.inner.stream(req);
        let tapped = upstream.inspect(move |item| {
            if let Ok(ev) = item {
                let mut turns = turns_ref.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(buf) = turns.get_mut(turn_slot) {
                    buf.push(ev.clone());
                }
            }
        });
        Box::pin(tapped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::Message;
    use freefall_types::{FinishReason, Usage};
    use tempfile::TempDir;

    fn sample_fixture() -> Fixture {
        Fixture {
            name: "fake-demo".into(),
            model_id: "fake-v0".into(),
            capabilities: Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                max_images: 4,
                ..Capabilities::default()
            },
            turns: vec![
                vec![
                    ProviderEvent::TextDelta {
                        text: "Opening editor".into(),
                    },
                    ProviderEvent::ToolCallComplete {
                        index: 0,
                        id: "call_1".into(),
                        name: "open_app".into(),
                        arguments: serde_json::json!({"app": "kate"}),
                    },
                    ProviderEvent::Usage(Usage {
                        input_tokens: 100,
                        output_tokens: 20,
                        cached_input_tokens: 0,
                    }),
                    ProviderEvent::Finished {
                        reason: FinishReason::ToolCalls,
                    },
                ],
                vec![
                    ProviderEvent::TextDelta {
                        text: "All done".into(),
                    },
                    ProviderEvent::Finished {
                        reason: FinishReason::Stop,
                    },
                ],
            ],
        }
    }

    fn dummy_req(msg: &str) -> ChatRequest {
        ChatRequest {
            system_prompt: "sys".into(),
            messages: vec![Message::user_text(msg)],
            tools: vec![],
            max_tokens: 256,
        }
    }

    #[tokio::test]
    async fn replays_turns_records_requests_and_errors_when_exhausted() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("fix.json");
        let fix = sample_fixture();
        fix.save(&path).expect("save");

        let fake = FakeProvider::from_fixture_file(&path).expect("load");
        let recorder = RecordingProvider::new(fake);

        let t1: Vec<_> = recorder
            .stream(dummy_req("turn 1"))
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("t1 ok");
        assert_eq!(t1.len(), 4);

        let t2: Vec<_> = recorder
            .stream(dummy_req("turn 2"))
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("t2 ok");
        assert_eq!(t2.len(), 2);

        let t3: Vec<_> = recorder.stream(dummy_req("turn 3")).collect().await;
        assert_eq!(t3.len(), 1);
        assert_eq!(
            t3[0].as_ref().expect_err("exhausted"),
            &ProviderError::Exhausted
        );

        let recorded_path = dir.path().join("recorded.json");
        recorder
            .save_fixture(&recorded_path)
            .expect("save recorded");
        let reloaded = Fixture::load(&recorded_path).expect("reload");
        assert_eq!(reloaded.turns, fix.turns);
        assert_eq!(recorder.inner().recorded_requests().len(), 3);
    }

    #[tokio::test]
    async fn stream_stops_when_dropped_mid_turn() {
        let fake =
            FakeProvider::from_fixture(sample_fixture()).with_event_delay(Duration::from_millis(5));
        let mut s = fake.stream(dummy_req("cancel me"));
        let first = s.next().await.expect("one").expect("ok");
        assert!(matches!(first, ProviderEvent::TextDelta { .. }));
        drop(s);
    }
}
