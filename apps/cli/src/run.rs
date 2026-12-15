//! `freefall run`: dry-run runtime loop over the event bus, gate, fake provider, and audit log.

use freefall_core::{
    AppPaths, AuditWriter, BusRecvError, CancellationTree, EventBus, verify_chain,
};
use freefall_providers::{ChatRequest, FakeProvider, Fixture, Message, Provider, ToolSpec};
use freefall_types::{
    ActionId, ActionRef, ActuationGate, EventKind, Outcome, ProviderEvent, SessionId, TaskId,
    TurnId,
};
use futures::StreamExt;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const BUILTIN_DEMO_FIXTURE: &str = include_str!("../../../evals/fixtures/phase0_demo.json");

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("failed to load fixture: {0}")]
    Fixture(String),
    #[error("config paths unavailable: {0}")]
    Paths(#[from] freefall_core::ConfigError),
    #[error("audit error: {0}")]
    Audit(#[from] freefall_core::AuditError),
    #[error("audit verification failed: {0}")]
    Verify(#[from] freefall_core::AuditVerifyError),
    #[error("provider stream error: {0}")]
    Provider(#[from] freefall_providers::ProviderError),
    #[error("actuation gate blocked: {0}")]
    Gate(#[from] freefall_types::GateBlocked),
    #[error("audit writer task panicked")]
    Join,
}

pub async fn exec(
    prompt: String,
    fixture_path: Option<PathBuf>,
    audit_dir_override: Option<PathBuf>,
) -> Result<(), RunError> {
    let provider = match fixture_path {
        Some(p) => {
            FakeProvider::from_fixture_file(&p).map_err(|e| RunError::Fixture(e.to_string()))?
        }
        None => {
            let fix: Fixture = serde_json::from_str(BUILTIN_DEMO_FIXTURE)
                .map_err(|e| RunError::Fixture(e.to_string()))?;
            FakeProvider::from_fixture(fix)
        }
    };

    let audit_dir = match audit_dir_override {
        Some(d) => d,
        None => AppPaths::detect()?.audit_dir(),
    };

    let session = SessionId::new();
    let task = TaskId::new();
    let bus = Arc::new(EventBus::new());
    let gate = Arc::new(ActuationGate::new());
    let cancel = CancellationTree::new();

    let mut sub = bus.subscribe();
    let mut writer = AuditWriter::open_in_dir(&audit_dir, session)?;
    let audit_path = writer.path().to_path_buf();

    let audit_handle = tokio::spawn(async move {
        loop {
            match sub.recv().await {
                Ok(env) => {
                    writer.append(&env)?;
                }
                Err(BusRecvError::Lagged(n)) => {
                    tracing::warn!(skipped = n, "audit subscriber lagged");
                }
                Err(BusRecvError::Closed) => break,
            }
        }
        writer.flush()?;
        Ok::<usize, freefall_core::AuditError>(writer.record_count())
    });

    bus.publish(
        session,
        EventKind::SessionStarted {
            task,
            provider: provider.name().to_owned(),
            model: provider.model_id().to_owned(),
        },
    );
    bus.publish(
        session,
        EventKind::TextCommand {
            text: prompt.clone(),
        },
    );

    let turn = TurnId::new();
    let turn_token = CancellationTree::child_turn(&cancel.child_task());
    bus.publish(session, EventKind::TurnStarted { turn });

    let req = ChatRequest {
        system_prompt: "Phase 0 dry-run".to_owned(),
        messages: vec![Message::user_text(prompt.clone())],
        tools: vec![ToolSpec {
            name: "annotate".to_owned(),
            description: "Phase 0 placeholder tool".to_owned(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        max_tokens: 256,
    };

    let mut stream = provider.stream(req);
    let mut narration = String::new();
    let mut simulated_actions = 0usize;

    while let Some(item) = tokio::select! {
        _ = turn_token.cancelled() => None,
        next = stream.next() => next,
    } {
        let ev = item?;
        bus.publish(
            session,
            EventKind::Model {
                turn,
                event: ev.clone(),
            },
        );
        match ev {
            ProviderEvent::TextDelta { text } => narration.push_str(&text),
            ProviderEvent::ToolCallComplete {
                name, arguments, ..
            } => {
                if !narration.trim().is_empty() {
                    bus.publish(
                        session,
                        EventKind::Narration {
                            text: narration.trim().to_owned(),
                        },
                    );
                    narration.clear();
                }
                let epoch = gate.begin_action()?;
                let _permit = gate.permit(epoch)?;
                let action_ref = ActionRef {
                    id: ActionId::new(),
                    tool: name,
                    summary: format!("Phase 0 dry-run: {arguments}"),
                    frame: None,
                };
                bus.publish(
                    session,
                    EventKind::ActionStarted {
                        action: action_ref.clone(),
                    },
                );
                bus.publish(
                    session,
                    EventKind::ActionFinished {
                        action: action_ref,
                        duration_ms: 0,
                    },
                );
                simulated_actions += 1;
            }
            ProviderEvent::Usage(_) | ProviderEvent::ToolCallDelta { .. } => {}
            ProviderEvent::Finished { .. } => {
                if !narration.trim().is_empty() {
                    bus.publish(
                        session,
                        EventKind::Narration {
                            text: narration.trim().to_owned(),
                        },
                    );
                    narration.clear();
                }
            }
        }
    }

    bus.publish(
        session,
        EventKind::SessionEnded {
            outcome: Outcome::Done(format!(
                "Phase 0 dry-run complete ({simulated_actions} simulated action(s)); OS capture/input land in Phase 1."
            )),
        },
    );

    drop(bus);
    let logged = audit_handle.await.map_err(|_| RunError::Join)??;
    let verified = verify_chain(&audit_path)?;

    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "session:  {session}");
    let _ = writeln!(
        out,
        "provider: {} ({})",
        provider.name(),
        provider.model_id()
    );
    let _ = writeln!(out, "actions:  {simulated_actions} (dry-run)");
    let _ = writeln!(
        out,
        "audit:    {} ({logged} events, chain verified: {verified})",
        audit_path.display()
    );
    Ok(())
}
