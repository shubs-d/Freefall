//! Automatic provider fallback wrapper.
//!
//! If the primary provider fails before emitting any event (e.g. `RateLimited`,
//! `Network`, `Auth`, or `Protocol`), [`FallbackProvider`] transparently falls back
//! to the secondary provider for that turn.

use crate::traits::{Capabilities, ChatRequest, Provider, ProviderError, ProviderStream};
use freefall_types::ProviderEvent;
use futures::stream::{self, StreamExt};
use std::sync::Arc;

#[derive(Debug)]
pub struct FallbackProvider {
    primary: Arc<dyn Provider>,
    fallback: Arc<dyn Provider>,
    name: String,
}

impl FallbackProvider {
    pub fn new(primary: Arc<dyn Provider>, fallback: Arc<dyn Provider>) -> Self {
        let name = format!("{}+{}", primary.name(), fallback.name());
        Self {
            primary,
            fallback,
            name,
        }
    }
}

impl Provider for FallbackProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn model_id(&self) -> &str {
        self.primary.model_id()
    }

    fn capabilities(&self) -> Capabilities {
        let p = self.primary.capabilities();
        let f = self.fallback.capabilities();
        Capabilities {
            vision: p.vision && f.vision,
            tool_calling: p.tool_calling && f.tool_calling,
            streaming: p.streaming || f.streaming,
            native_audio: p.native_audio && f.native_audio,
            native_video: p.native_video && f.native_video,
            max_images: p.max_images.min(f.max_images),
            prompt_caching: p.prompt_caching || f.prompt_caching,
            json_schema: p.json_schema && f.json_schema,
            coord_convention: p.coord_convention,
        }
    }

    fn stream(&self, req: ChatRequest) -> ProviderStream {
        let primary = Arc::clone(&self.primary);
        let fallback = Arc::clone(&self.fallback);
        Box::pin(
            stream::once(async move {
                let mut p_stream = primary.stream(req.clone());
                match p_stream.next().await {
                    Some(Ok(first)) => {
                        let rest = p_stream;
                        let combined =
                            stream::once(async move { Ok::<ProviderEvent, ProviderError>(first) })
                                .chain(rest);
                        combined.boxed()
                    }
                    Some(Err(_err)) => fallback.stream(req),
                    None => fallback.stream(req),
                }
            })
            .flatten(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeProvider, Fixture};
    use crate::traits::Message;
    use freefall_types::FinishReason;

    #[derive(Debug)]
    struct FailingProvider;
    impl Provider for FailingProvider {
        fn name(&self) -> &str {
            "failing"
        }
        fn model_id(&self) -> &str {
            "fail-v0"
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                max_images: 4,
                ..Capabilities::default()
            }
        }
        fn stream(&self, _req: ChatRequest) -> ProviderStream {
            Box::pin(stream::once(async { Err(ProviderError::RateLimited) }))
        }
    }

    fn one_turn_fake(name: &str, text: &str) -> Arc<dyn Provider> {
        Arc::new(FakeProvider::from_fixture(Fixture {
            name: name.into(),
            model_id: "m".into(),
            capabilities: Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                max_images: 4,
                ..Capabilities::default()
            },
            turns: vec![vec![
                ProviderEvent::TextDelta { text: text.into() },
                ProviderEvent::Finished {
                    reason: FinishReason::Stop,
                },
            ]],
        }))
    }

    #[tokio::test]
    async fn uses_primary_when_healthy_and_falls_back_on_error() {
        let primary_ok = one_turn_fake("p1", "from primary");
        let backup = FakeProvider::from_fixture(Fixture {
            name: "p2".into(),
            model_id: "m".into(),
            capabilities: Capabilities {
                vision: true,
                tool_calling: true,
                streaming: true,
                max_images: 4,
                ..Capabilities::default()
            },
            turns: vec![vec![
                ProviderEvent::TextDelta {
                    text: "from backup".into(),
                },
                ProviderEvent::Finished {
                    reason: FinishReason::Stop,
                },
            ]],
        });
        let backup_arc: Arc<dyn Provider> = Arc::new(backup);
        let fb_ok = FallbackProvider::new(primary_ok, Arc::clone(&backup_arc));

        let req = ChatRequest {
            system_prompt: "sys".into(),
            messages: vec![Message::user_text("hi")],
            tools: vec![],
            max_tokens: 64,
        };
        let evs: Vec<_> = fb_ok
            .stream(req.clone())
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("primary ok");
        assert!(
            evs.iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { text } if text == "from primary"))
        );

        // Now primary fails -> fallback executes and succeeds.
        let fb_fail = FallbackProvider::new(Arc::new(FailingProvider), backup_arc);
        let evs2: Vec<_> = fb_fail
            .stream(req)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("fallback ok");
        assert!(
            evs2.iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { text } if text == "from backup"))
        );
    }
}
