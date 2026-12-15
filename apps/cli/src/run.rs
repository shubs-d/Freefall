//! `freefall run`: wires config, keychain, egress policy, provider, platform backend, and audit log.

use crate::ProviderArg;
use crate::agent::{self, AgentOptions, RuntimeCtx, StepTiming};
use freefall_core::{
    AppPaths, AuditWriter, BusRecvError, Config, EventBus, KeyStore, OsKeychain, Preset,
    verify_chain,
};
use freefall_providers::{
    AnthropicProvider, Capabilities, EgressClient, EgressPolicy, FakeProvider, FallbackProvider,
    Fixture, GeminiProvider, OpenAiCompatProvider, Provider,
};
use freefall_types::{ActuationGate, EventKind, Outcome, SessionId, TaskId};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use url::Url;

const BUILTIN_DEMO_FIXTURE: &str = include_str!("../../../evals/fixtures/phase0_demo.json");

#[derive(Debug)]
pub struct RunArgs {
    pub prompt: String,
    pub provider: Option<ProviderArg>,
    pub model: Option<String>,
    pub fallback_provider: Option<ProviderArg>,
    pub fallback_model: Option<String>,
    pub base_url: Option<String>,
    pub api_key_account: Option<String>,
    pub display: Option<String>,
    pub dry_run: bool,
    pub max_steps: u32,
    pub preset: Option<Preset>,
    pub auto_approve_sensitive: bool,
    pub fixture: Option<PathBuf>,
    pub audit_dir: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("failed to load fixture: {0}")]
    Fixture(String),
    #[error("config error: {0}")]
    Config(#[from] freefall_core::ConfigError),
    #[error("keychain error: {0} (store it with `freefall key set <account>`)")]
    Keychain(#[from] freefall_core::KeychainError),
    #[error("egress error: {0}")]
    Egress(#[from] freefall_providers::EgressError),
    #[error("provider error: {0}")]
    Provider(#[from] freefall_providers::ProviderError),
    #[error("invalid URL '{0}': {1}")]
    Url(String, String),
    #[error("audit error: {0}")]
    Audit(#[from] freefall_core::AuditError),
    #[error("audit verification failed: {0}")]
    Verify(#[from] freefall_core::AuditVerifyError),
    #[error("agent error: {0}")]
    Agent(#[from] agent::AgentError),
    #[error("platform setup error: {0}")]
    Platform(String),
    #[error("audit writer task panicked")]
    Join,
}

fn build_single_provider(
    kind: ProviderArg,
    model_override: Option<&str>,
    base_url_override: Option<&str>,
    account_override: Option<&str>,
    cfg: &Config,
) -> Result<Arc<dyn Provider>, RunError> {
    match kind {
        ProviderArg::Fake => {
            let fix: Fixture = serde_json::from_str(BUILTIN_DEMO_FIXTURE)
                .map_err(|e| RunError::Fixture(e.to_string()))?;
            Ok(Arc::new(FakeProvider::from_fixture(fix)))
        }
        ProviderArg::Groq => {
            let model = model_override.unwrap_or("qwen/qwen3.8-27b").to_owned();
            let base_str = base_url_override.unwrap_or("https://api.groq.com/openai/v1");
            let base_url = Url::parse(base_str)
                .map_err(|e| RunError::Url(base_str.to_owned(), e.to_string()))?;
            let account = account_override.unwrap_or("groq");
            let key = OsKeychain.get(account)?;
            let mut origins = cfg.allowed_egress_origins();
            origins.push(base_url.origin());
            let egress = EgressClient::new(EgressPolicy::new(origins, true))?;
            let prov = if base_url_override.is_none() {
                OpenAiCompatProvider::groq(model, key, egress)?
            } else {
                OpenAiCompatProvider::new(
                    "groq",
                    base_url,
                    model,
                    Some(key),
                    Capabilities {
                        vision: true,
                        tool_calling: true,
                        streaming: true,
                        max_images: 4,
                        json_schema: true,
                        ..Capabilities::default()
                    },
                    egress,
                )
            };
            Ok(Arc::new(prov))
        }
        ProviderArg::OpenaiCompat => {
            let model = model_override
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| cfg.provider.model.clone());
            let base_url = match base_url_override {
                Some(s) => Url::parse(s).map_err(|e| RunError::Url(s.to_owned(), e.to_string()))?,
                None => cfg.provider.base_url.clone(),
            };
            let account = account_override
                .map(ToOwned::to_owned)
                .or_else(|| cfg.provider.api_key_account.clone());
            let key = match account {
                Some(acc) => Some(OsKeychain.get(&acc)?),
                None => None,
            };
            let mut origins = cfg.allowed_egress_origins();
            origins.push(base_url.origin());
            let egress = EgressClient::new(EgressPolicy::new(origins, true))?;
            Ok(Arc::new(OpenAiCompatProvider::new(
                "openai-compat",
                base_url,
                model,
                key,
                Capabilities {
                    vision: true,
                    tool_calling: true,
                    streaming: true,
                    max_images: 4,
                    json_schema: true,
                    ..Capabilities::default()
                },
                egress,
            )))
        }
        ProviderArg::Anthropic => {
            let model = model_override
                .unwrap_or("claude-sonnet-4-20250514")
                .to_owned();
            let base_url = match base_url_override {
                Some(s) => {
                    Some(Url::parse(s).map_err(|e| RunError::Url(s.to_owned(), e.to_string()))?)
                }
                None => None,
            };
            let account = account_override.unwrap_or("anthropic");
            let key = OsKeychain.get(account)?;
            let mut origins = cfg.allowed_egress_origins();
            let origin = base_url.as_ref().map(Url::origin).unwrap_or_else(|| {
                Url::parse("https://api.anthropic.com")
                    .expect("static valid url")
                    .origin()
            });
            origins.push(origin);
            let egress = EgressClient::new(EgressPolicy::new(origins, true))?;
            let mut prov = AnthropicProvider::new(model, key, egress)?;
            if let Some(u) = base_url {
                prov = prov.with_base_url(u);
            }
            Ok(Arc::new(prov))
        }
        ProviderArg::Gemini => {
            let model = model_override.unwrap_or("gemini-3.5-flash-lite").to_owned();
            let base_url = match base_url_override {
                Some(s) => {
                    Some(Url::parse(s).map_err(|e| RunError::Url(s.to_owned(), e.to_string()))?)
                }
                None => None,
            };
            let account = account_override.unwrap_or("gemini");
            let key = OsKeychain.get(account)?;
            let mut origins = cfg.allowed_egress_origins();
            let origin = base_url.as_ref().map(Url::origin).unwrap_or_else(|| {
                Url::parse("https://generativelanguage.googleapis.com")
                    .expect("static valid url")
                    .origin()
            });
            origins.push(origin);
            let egress = EgressClient::new(EgressPolicy::new(origins, true))?;
            let mut prov = GeminiProvider::new(model, key, egress)?;
            if let Some(u) = base_url {
                prov = prov.with_base_url(u);
            }
            Ok(Arc::new(prov))
        }
    }
}

fn build_provider(args: &RunArgs, cfg: &Config) -> Result<(Arc<dyn Provider>, bool), RunError> {
    if let Some(ref p) = args.fixture {
        let fake =
            FakeProvider::from_fixture_file(p).map_err(|e| RunError::Fixture(e.to_string()))?;
        return Ok((Arc::new(fake), true));
    }

    let Some(kind) = args.provider else {
        // Default to deterministic fake dry-run if no live provider was requested.
        let fix: Fixture = serde_json::from_str(BUILTIN_DEMO_FIXTURE)
            .map_err(|e| RunError::Fixture(e.to_string()))?;
        return Ok((Arc::new(FakeProvider::from_fixture(fix)), true));
    };

    let primary = build_single_provider(
        kind,
        args.model.as_deref(),
        args.base_url.as_deref(),
        args.api_key_account.as_deref(),
        cfg,
    )?;

    let provider: Arc<dyn Provider> = match args.fallback_provider {
        Some(fb_kind) => {
            let fb =
                build_single_provider(fb_kind, args.fallback_model.as_deref(), None, None, cfg)?;
            Arc::new(FallbackProvider::new(primary, fb))
        }
        None => primary,
    };

    Ok((provider, args.dry_run))
}

pub async fn exec(args: RunArgs) -> Result<(), RunError> {
    let paths = AppPaths::detect()?;
    let cfg = Config::load_or_default(&paths.config_file())?;
    let audit_dir = args.audit_dir.clone().unwrap_or_else(|| paths.audit_dir());

    let (provider, force_dry) = build_provider(&args, &cfg)?;
    let opts = AgentOptions {
        prompt: args.prompt.clone(),
        preset: args.preset.unwrap_or(cfg.preset),
        max_steps: args.max_steps,
        dry_run: args.dry_run || force_dry,
        auto_approve_sensitive: args.auto_approve_sensitive,
    };

    let session = SessionId::new();
    let task = TaskId::new();
    let bus = Arc::new(EventBus::new());
    let gate = Arc::new(ActuationGate::new());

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
            text: opts.prompt.clone(),
        },
    );

    let rt = RuntimeCtx {
        bus: Arc::clone(&bus),
        gate: Arc::clone(&gate),
        session,
    };
    let (outcome, timings) = if opts.dry_run {
        agent::run_dry(provider.as_ref(), &opts, &rt).await?
    } else {
        run_platform_live(provider.as_ref(), args.display.as_deref(), &opts, &rt).await?
    };

    bus.publish(
        session,
        EventKind::SessionEnded {
            outcome: outcome.clone(),
        },
    );

    drop(rt);
    drop(bus);
    let logged = audit_handle.await.map_err(|_| RunError::Join)??;
    let verified = verify_chain(&audit_path)?;

    print_summary(
        session,
        provider.as_ref(),
        &outcome,
        &timings,
        &audit_path,
        logged,
        verified,
    );

    if matches!(outcome, Outcome::Failed(_)) {
        return Err(RunError::Platform(format!("{outcome:?}")));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
async fn run_platform_live(
    provider: &dyn Provider,
    display: Option<&str>,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
) -> Result<(Outcome, Vec<StepTiming>), RunError> {
    use freefall_input::HumanActuator;
    use freefall_platform_linux::x11::{X11Capture, X11Input, X11Overlay, X11TakeoverMonitor};

    let capture = X11Capture::connect(display)
        .map_err(|e| RunError::Platform(format!("X11 capture: {e}")))?;
    let input =
        X11Input::connect(display).map_err(|e| RunError::Platform(format!("X11 input: {e}")))?;
    let mut overlay = X11Overlay::connect(display)
        .map_err(|e| RunError::Platform(format!("X11 overlay: {e}")))?;
    if !overlay.is_active() {
        let _ = writeln!(
            std::io::stderr().lock(),
            "note: no X11 compositor detected on target display; visual overlay disabled"
        );
    }

    let monitor = X11TakeoverMonitor::start(
        display,
        Arc::clone(&rt.gate),
        Arc::clone(&rt.bus),
        rt.session,
    )
    .map_err(RunError::Platform)?;

    let mut actuator = HumanActuator::new(input, agent::motion_for_preset(opts.preset));

    let res = agent::run_live(provider, &capture, &mut actuator, &mut overlay, opts, rt).await;
    monitor.stop();
    Ok(res?)
}

#[cfg(not(target_os = "linux"))]
async fn run_platform_live(
    _provider: &dyn Provider,
    _display: Option<&str>,
    _opts: &AgentOptions,
    _rt: &RuntimeCtx,
) -> Result<(Outcome, Vec<StepTiming>), RunError> {
    Err(RunError::Platform(
        "live desktop actuation is currently implemented for Linux X11 only; pass `--dry-run` on this OS (Windows lands in Phase 1b)"
            .into(),
    ))
}

fn print_summary(
    session: SessionId,
    provider: &dyn Provider,
    outcome: &Outcome,
    timings: &[StepTiming],
    audit_path: &std::path::Path,
    logged: usize,
    verified: usize,
) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "session:  {session}");
    let _ = writeln!(
        out,
        "provider: {} ({})",
        provider.name(),
        provider.model_id()
    );
    let _ = writeln!(out, "outcome:  {outcome:?}");
    if !timings.is_empty() {
        let _ = writeln!(out, "timings:");
        for t in timings {
            let _ = writeln!(
                out,
                "  step {:<2} cap={}ms enc={}ms ttft={}ms model={}ms act={}ms settle={}ms total={}ms tokens=({}in/{}out)",
                t.step,
                t.capture_ms,
                t.encode_ms,
                t.ttft_ms,
                t.model_ms,
                t.actuate_ms,
                t.settle_ms,
                t.total_ms,
                t.usage.input_tokens,
                t.usage.output_tokens,
            );
        }
    }
    let _ = writeln!(
        out,
        "audit:    {} ({logged} events, chain verified: {verified})",
        audit_path.display()
    );
}
