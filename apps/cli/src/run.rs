//! `freefall run`: wires config, keychain, egress policy, YAML model profiles,
//! provider adapters, Wayland/X11/Windows platform backends, sandbox Xvfb, and audit log.

use crate::ProviderArg;
use crate::agent::{self, AgentOptions, RuntimeCtx, StepTiming};
use clap::ValueEnum;
use freefall_core::{
    AppNotesStore, AppPaths, AuditWriter, BusRecvError, Config, EnvironmentDetector, EventBus,
    KeyStore, ModelProfile, OsKeychain, Preset, ResolvedEnvironment, RestrictedPolicyAction,
    load_profiles_from_dir, verify_chain,
};
use freefall_input::ClipboardShortcuts;
use freefall_policy::{PolicyRules, RestrictedShortcutRule};
use freefall_providers::{
    AnthropicProvider, Capabilities, EgressClient, EgressPolicy, FakeProvider, FallbackProvider,
    Fixture, GeminiProvider, JsonToolFallbackProvider, OpenAiCompatProvider, Provider,
};
use freefall_types::geometry::Rect;
use freefall_types::{ActuationGate, EventKind, Outcome, SessionId, TaskId};
use freefall_voice::TtsNarrator;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use url::Url;

const BUILTIN_DEMO_FIXTURE: &str = include_str!("../../../evals/fixtures/phase0_demo.json");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum BackendArg {
    #[default]
    Auto,
    Wayland,
    X11,
}

#[derive(Debug)]
pub struct RunArgs {
    pub prompt: String,
    pub provider: Option<ProviderArg>,
    pub model: Option<String>,
    pub fallback_provider: Option<ProviderArg>,
    pub fallback_model: Option<String>,
    pub base_url: Option<String>,
    pub api_key_account: Option<String>,
    pub backend: BackendArg,
    pub display: Option<String>,
    pub dry_run: bool,
    pub guide: bool,
    pub sandbox_xvfb: bool,
    pub tts: bool,
    pub max_steps: u32,
    pub preset: Option<Preset>,
    pub auto_approve_sensitive: bool,
    pub fixture: Option<PathBuf>,
    pub audit_dir: Option<PathBuf>,
    pub external_bus: Option<(SessionId, Arc<EventBus>)>,
    pub external_gate: Option<Arc<ActuationGate>>,
    pub out_timings: Option<Arc<std::sync::Mutex<Vec<StepTiming>>>>,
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

pub fn build_single_provider(
    kind: ProviderArg,
    model_override: Option<&str>,
    base_url_override: Option<&str>,
    account_override: Option<&str>,
    profile: Option<&ModelProfile>,
    cfg: &Config,
) -> Result<Arc<dyn Provider>, RunError> {
    let profile_caps = profile.map(|p| Capabilities {
        vision: p.capabilities.vision,
        tool_calling: p.capabilities.tool_calling,
        streaming: p.capabilities.streaming,
        native_audio: p.capabilities.native_audio,
        native_video: p.capabilities.native_video,
        max_images: u32::from(p.capabilities.max_images),
        prompt_caching: p.capabilities.prompt_caching,
        json_schema: p.capabilities.json_schema,
        coord_convention: p.capabilities.coord_convention.into(),
    });

    let raw_prov: Arc<dyn Provider> = match kind {
        ProviderArg::Fake => {
            let fix: Fixture = serde_json::from_str(BUILTIN_DEMO_FIXTURE)
                .map_err(|e| RunError::Fixture(e.to_string()))?;
            Arc::new(FakeProvider::from_fixture(fix))
        }
        ProviderArg::Groq => {
            let model = model_override
                .or_else(|| profile.map(|p| p.model.as_str()))
                .unwrap_or("qwen/qwen3.8-27b")
                .to_owned();
            let base_str = base_url_override.unwrap_or("https://api.groq.com/openai/v1");
            let base_url = Url::parse(base_str)
                .map_err(|e| RunError::Url(base_str.to_owned(), e.to_string()))?;
            let account = account_override.unwrap_or("groq");
            let key = OsKeychain.get(account)?;
            let mut origins = cfg.allowed_egress_origins();
            origins.push(base_url.origin());
            let egress = EgressClient::for_provider(EgressPolicy::new(origins, true))?;
            let prov = if base_url_override.is_none() && profile_caps.is_none() {
                OpenAiCompatProvider::groq(model, key, egress)?
            } else {
                OpenAiCompatProvider::new(
                    "groq",
                    base_url,
                    model,
                    Some(key),
                    profile_caps.unwrap_or(Capabilities {
                        vision: true,
                        tool_calling: true,
                        streaming: true,
                        max_images: 4,
                        json_schema: true,
                        ..Capabilities::default()
                    }),
                    egress,
                )
            };
            Arc::new(prov)
        }
        ProviderArg::OpenaiCompat => {
            let model = model_override
                .map(ToOwned::to_owned)
                .or_else(|| profile.map(|p| p.model.clone()))
                .unwrap_or_else(|| cfg.provider.model.clone());
            let base_url = match base_url_override {
                Some(s) => Url::parse(s).map_err(|e| RunError::Url(s.to_owned(), e.to_string()))?,
                None => profile
                    .and_then(|p| p.default_base_url.clone())
                    .unwrap_or_else(|| cfg.provider.base_url.clone()),
            };
            let loopback = EgressPolicy::is_loopback(&base_url);
            let account = account_override.map(ToOwned::to_owned).or_else(|| {
                if loopback && base_url.port() == Some(11434) {
                    None
                } else {
                    cfg.provider.api_key_account.clone()
                }
            });
            let key = match account {
                Some(acc) => Some(OsKeychain.get(&acc)?),
                None => None,
            };
            let mut origins = cfg.allowed_egress_origins();
            origins.push(base_url.origin());
            let egress = EgressClient::for_provider(EgressPolicy::new(origins, true))?;
            Arc::new(OpenAiCompatProvider::new(
                if loopback && base_url.port() == Some(11434) {
                    "ollama"
                } else {
                    "openai-compat"
                },
                base_url,
                model,
                key,
                profile_caps.unwrap_or(Capabilities {
                    vision: true,
                    tool_calling: true,
                    streaming: true,
                    max_images: 4,
                    json_schema: true,
                    ..Capabilities::default()
                }),
                egress,
            ))
        }
        ProviderArg::Anthropic => {
            let model = model_override
                .or_else(|| profile.map(|p| p.model.as_str()))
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
            let egress = EgressClient::for_provider(EgressPolicy::new(origins, true))?;
            let mut prov = AnthropicProvider::new(model, key, egress)?;
            if let Some(u) = base_url {
                prov = prov.with_base_url(u);
            }
            Arc::new(prov)
        }
        ProviderArg::Gemini => {
            let model = model_override
                .or_else(|| profile.map(|p| p.model.as_str()))
                .unwrap_or("gemini-3.5-flash-lite")
                .to_owned();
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
            let egress = EgressClient::for_provider(EgressPolicy::new(origins, true))?;
            let mut prov = GeminiProvider::new(model, key, egress)?;
            if let Some(u) = base_url {
                prov = prov.with_base_url(u);
            }
            Arc::new(prov)
        }
    };

    // Wrap in JSON-schema tool fallback if the model profile reports `tool_calling: false`.
    if !raw_prov.capabilities().tool_calling {
        Ok(Arc::new(JsonToolFallbackProvider::new(raw_prov)))
    } else {
        Ok(raw_prov)
    }
}

fn find_matching_profile(
    kind: Option<ProviderArg>,
    model_hint: Option<&str>,
) -> Option<ModelProfile> {
    let candidates = [Path::new("profiles"), Path::new("../../profiles")];
    for dir in candidates {
        if let Ok(profiles) = load_profiles_from_dir(dir)
            && !profiles.is_empty()
        {
            if let Some(m) = model_hint
                && let Some(found) = profiles.iter().find(|p| p.model == m || p.id == m)
            {
                return Some(found.clone());
            }
            if let Some(k) = kind {
                let prov_str = match k {
                    ProviderArg::Fake => return None,
                    ProviderArg::Groq => "groq",
                    ProviderArg::OpenaiCompat => "openai_compat",
                    ProviderArg::Anthropic => "anthropic",
                    ProviderArg::Gemini => "gemini",
                };
                if let Some(found) = profiles.into_iter().find(|p| p.provider == prov_str) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn build_provider(
    args: &RunArgs,
    profile: Option<&ModelProfile>,
    cfg: &Config,
) -> Result<(Arc<dyn Provider>, bool), RunError> {
    if let Some(ref p) = args.fixture {
        let fake =
            FakeProvider::from_fixture_file(p).map_err(|e| RunError::Fixture(e.to_string()))?;
        return Ok((Arc::new(fake), true));
    }

    let Some(kind) = args.provider else {
        let fix: Fixture = serde_json::from_str(BUILTIN_DEMO_FIXTURE)
            .map_err(|e| RunError::Fixture(e.to_string()))?;
        return Ok((Arc::new(FakeProvider::from_fixture(fix)), true));
    };

    let primary = build_single_provider(
        kind,
        args.model.as_deref(),
        args.base_url.as_deref(),
        args.api_key_account.as_deref(),
        profile,
        cfg,
    )?;

    let provider: Arc<dyn Provider> = match args.fallback_provider {
        Some(fb_kind) => {
            let fb_prof = find_matching_profile(Some(fb_kind), args.fallback_model.as_deref());
            let fb = build_single_provider(
                fb_kind,
                args.fallback_model.as_deref(),
                None,
                None,
                fb_prof.as_ref(),
                cfg,
            )?;
            Arc::new(FallbackProvider::new(primary, fb))
        }
        None => primary,
    };

    Ok((provider, args.dry_run))
}

/// Resolves the host's active `EnvironmentProfile` (built-in -> live WM introspection -> user YAML).
pub fn resolve_host_environment(
    preferred_id: Option<&str>,
    configured_hotkey: Option<&str>,
) -> ResolvedEnvironment {
    let override_path = AppPaths::detect()
        .ok()
        .map(|p| p.environment_override_file());
    #[cfg(target_os = "linux")]
    {
        let introspector = freefall_platform_linux::HyprlandIntrospector::new();
        EnvironmentDetector::resolve(
            preferred_id,
            Some(&introspector),
            override_path.as_deref(),
            configured_hotkey,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let introspector = freefall_core::NoopIntrospector;
        EnvironmentDetector::resolve(
            preferred_id,
            Some(&introspector),
            override_path.as_deref(),
            configured_hotkey,
        )
    }
}

const CLOSE_REASON: &str = "Window close and application quit shortcuts are reserved for the user";
fn allow_confirmed_close(restricted_shortcuts: &mut [RestrictedShortcutRule], prompt: &str) {
    // Only a direct close request may propose the Omarchy close binding.
    if matches!(
        prompt
            .trim()
            .trim_end_matches(['.', '!'])
            .to_ascii_lowercase()
            .as_str(),
        "close window" | "close the window" | "close this window" | "close active window"
    ) {
        for rule in restricted_shortcuts {
            if rule.reason == CLOSE_REASON
                && freefall_policy::normalize_shortcut_combo(&rule.keys)
                    == freefall_policy::normalize_shortcut_combo("Super+W")
            {
                rule.deny = false;
                rule.reason = "Confirm closing the focused window".into();
            }
        }
    }
}

fn env_restricted_rules(env: &ResolvedEnvironment) -> Vec<RestrictedShortcutRule> {
    // The compositor may have several close bindings. A single navigation
    // shortcut cannot represent all of them, and user overrides can replace rules.
    let mut blocked = vec!["Super+Q", "Super+W", "Alt+F4", "Ctrl+Q"];
    blocked.extend(
        env.live_bindings
            .iter()
            .filter(|b| {
                let dispatcher = b.dispatcher.to_ascii_lowercase();
                dispatcher.contains("killactive")
                    || dispatcher.contains("dispatcher(close)")
                    || b.description.to_ascii_lowercase().contains("close window")
            })
            .map(|b| b.keys.as_str()),
    );
    blocked
        .into_iter()
        .filter(|keys| !keys.is_empty())
        .map(|keys| RestrictedShortcutRule {
            keys: keys.to_string(),
            reason: CLOSE_REASON.into(),
            deny: true,
        })
        .chain(
            env.profile
                .restricted_shortcuts
                .iter()
                .map(|r| RestrictedShortcutRule {
                    keys: r.keys.clone(),
                    reason: r.reason.clone(),
                    deny: r.policy_action == RestrictedPolicyAction::Deny,
                }),
        )
        .collect()
}

fn env_clipboard_shortcuts(opts: &AgentOptions) -> ClipboardShortcuts {
    match &opts.env_profile {
        Some(ep) => ClipboardShortcuts {
            paste: ep.clipboard.paste.clone(),
            terminal_paste: ep.clipboard.terminal_paste.clone(),
        },
        None => ClipboardShortcuts::default(),
    }
}

pub async fn exec(args: RunArgs) -> Result<(), RunError> {
    exec_with_routing(args, false).await
}

pub async fn exec_with_routing(mut args: RunArgs, local_only: bool) -> Result<(), RunError> {
    if matches!(
        args.prompt.trim().to_ascii_lowercase().as_str(),
        "stop" | "cancel" | "pause" | "resume"
    ) && !args.dry_run
        && !args.guide
        && args.fixture.is_none()
    {
        return Err(RunError::Platform(
            "no running task in this session; no model called".into(),
        ));
    }
    let workflow = args
        .prompt
        .trim()
        .strip_prefix("/workflow")
        .filter(|s| s.is_empty() || s.starts_with(char::is_whitespace))
        .map(str::trim);
    let offline = workflow.and_then(|s| {
        s.strip_prefix("--local")
            .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))
    });
    let paths = AppPaths::detect()?;
    #[cfg(target_os = "linux")]
    let selected = std::env::home_dir()
        .map(|home| {
            crate::workflow_router::selected_photo(
                &args.prompt,
                &home,
                &paths.data_dir.join("workflows"),
            )
        })
        .transpose()
        .map_err(RunError::Platform)?
        .flatten();
    #[cfg(target_os = "linux")]
    let cutout = if selected.is_some() {
        Some(args.prompt.clone())
    } else {
        crate::workflow_router::natural_cutout(&args.prompt, &paths.data_dir.join("workflows"))
            .map_err(RunError::Platform)?
    };
    #[cfg(not(target_os = "linux"))]
    let cutout: Option<String> = None;
    let local_only = local_only || offline.is_some() || cutout.is_some();
    let workflow = offline.map(str::trim).or(workflow).or(cutout.as_deref());
    if local_only && workflow.is_some() && !cfg!(target_os = "linux") {
        return Err(RunError::Platform(
            "local workflows currently require Linux; no model called".into(),
        ));
    }
    // Explicit model routing keeps the cloud benchmark comparable after adding local plans.
    let ollama = workflow.and_then(|goal| goal.strip_prefix("--ollama "));
    if ollama.is_some() {
        if local_only
            || args.fallback_provider.is_some()
            || args.base_url.is_some()
            || args.api_key_account.is_some()
            || args.provider == Some(ProviderArg::Fake)
        {
            return Err(RunError::Platform(
                "Ollama workflow mode requires the local server without overrides or fallback"
                    .into(),
            ));
        }
        args.provider = Some(ProviderArg::OpenaiCompat);
        args.model = Some("qwen3-vl:4b".into());
        args.base_url = Some("http://127.0.0.1:11434/v1".into());
    }
    let model_goal = ollama.or_else(|| workflow.and_then(|goal| goal.strip_prefix("--model ")));
    let workflow = model_goal.map(str::trim).or(workflow);
    if let Some(goal) = workflow
        && (goal.is_empty()
            || !cfg!(target_os = "linux")
            || args.dry_run
            || args.guide
            || args.sandbox_xvfb
            || args.display.is_some()
            || args.backend == BackendArg::X11
            || args.fixture.is_some()
            || (!local_only && matches!(args.provider, None | Some(ProviderArg::Fake))))
    {
        return Err(RunError::Platform(
            "Use /workflow followed by a task in live Linux mode with a model provider".into(),
        ));
    }
    let cfg = Config::load_or_default(&paths.config_file())?;
    let audit_dir = args.audit_dir.clone().unwrap_or_else(|| paths.audit_dir());

    let model_hint = args.model.as_deref().or_else(|| {
        matches!(args.provider, Some(ProviderArg::OpenaiCompat))
            .then_some(cfg.provider.model.as_str())
    });
    #[cfg(target_os = "linux")]
    let local = crate::local::route(&args, local_only);
    #[cfg(not(target_os = "linux"))]
    let local: Option<()> = None;
    #[cfg(target_os = "linux")]
    let plan = workflow.filter(|_| model_goal.is_none()).and_then(|goal| {
        selected
            .or_else(|| crate::workflow_router::route(goal))
            .or_else(|| {
                // --local-only accepts explicit grammar only, never a learned interpretation.
                if local_only {
                    None
                } else {
                    crate::recipes::lookup(&paths.data_dir, goal)
                }
            })
    });
    #[cfg(not(target_os = "linux"))]
    let plan: Option<()> = None;
    let native = local.is_some() || plan.is_some();
    if local_only && !native {
        return Err(RunError::Platform(
            "no matching native command on this desktop; no model called".into(),
        ));
    }
    let profile = if native {
        None
    } else {
        find_matching_profile(args.provider, model_hint)
    };
    let (provider, force_dry) = if native {
        (None, false)
    } else {
        let (provider, dry) = build_provider(&args, profile.as_ref(), &cfg)?;
        (Some(provider), dry)
    };
    let provider_info = provider
        .as_ref()
        .map(|p| (p.name(), p.model_id()))
        .unwrap_or(("local", "hyprland"));

    let web_egress = if workflow.is_none() && local.is_none() && cfg.egress.allow_web_tools {
        Some(EgressClient::new(EgressPolicy::new(
            cfg.allowed_egress_origins(),
            true,
        ))?)
    } else {
        None
    };

    let redact_rects = cfg
        .safety
        .redact_rects
        .iter()
        .map(|r| Rect::new(r.x, r.y, r.w, r.h))
        .collect();

    let narrator = (args.tts || cfg.voice.tts_enabled)
        .then(|| Arc::new(TtsNarrator::new(true, cfg.voice.tts_binary.clone())));

    let preset = args
        .preset
        .or_else(|| profile.as_ref().map(|p| p.recommended_preset))
        .unwrap_or(cfg.preset);

    // Semantic workflows never synthesize keyboard input or use environment hints.
    let resolved_env = workflow
        .is_none()
        .then(|| resolve_host_environment(None, Some("Ctrl+Shift+Space")));
    let mut restricted_shortcuts = resolved_env
        .as_ref()
        .map(env_restricted_rules)
        .unwrap_or_default();

    allow_confirmed_close(&mut restricted_shortcuts, &args.prompt);
    let opts = AgentOptions {
        prompt: args.prompt.clone(),
        preset,
        max_steps: args.max_steps,
        dry_run: args.dry_run || force_dry,
        isolated_display: args.sandbox_xvfb || args.display.is_some(),
        guide_mode: args.guide,
        auto_approve_sensitive: args.auto_approve_sensitive,
        policy_rules: PolicyRules {
            guide_mode: args.guide,
            allow_apps: cfg.safety.allow_apps.clone(),
            deny_apps: cfg.safety.deny_apps.clone(),
            allow_web_tools: cfg.egress.allow_web_tools,
            restricted_shortcuts,
        },
        budget: cfg.budget.clone(),
        redact_rects,
        protected_rects: Vec::new(),
        notes_store: Some(AppNotesStore::new(paths.notes_dir())),
        web_egress,
        tts: narrator,
        profile,
        env_profile: if args.display.is_some() || args.sandbox_xvfb {
            None
        } else {
            resolved_env.map(|env| env.profile)
        },
    };

    let (session, bus, shared_bus_held) = match args.external_bus {
        Some((sid, b)) => (sid, b, true),
        None => (SessionId::new(), Arc::new(EventBus::new()), false),
    };
    let task = TaskId::new();
    let gate = args
        .external_gate
        .unwrap_or_else(|| Arc::new(ActuationGate::new()));

    let mut sub = bus.subscribe();
    let mut writer = AuditWriter::open_in_dir(&audit_dir, session)?;
    let audit_path = writer.path().to_path_buf();

    let audit_handle = tokio::spawn(async move {
        loop {
            match sub.recv().await {
                Ok(env) => {
                    if env.session == session {
                        writer.append(&env)?;
                        if matches!(env.kind, EventKind::SessionEnded { .. }) {
                            break;
                        }
                    }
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
            provider: provider_info.0.to_owned(),
            model: provider_info.1.to_owned(),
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

    // Optional isolated Xvfb sandbox display (`--sandbox-xvfb` on Linux).
    let mut xvfb_guard = if args.sandbox_xvfb {
        Some(spawn_xvfb_sandbox()?)
    } else {
        None
    };
    let effective_display = xvfb_guard
        .as_ref()
        .map(|g| g.display.as_str())
        .or(args.display.as_deref());
    let effective_backend = if xvfb_guard.is_some() {
        BackendArg::X11
    } else {
        args.backend
    };

    let (outcome, timings) = match (provider.as_deref(), local) {
        #[cfg(target_os = "linux")]
        (None, Some(intent)) => crate::local::run(intent, &opts, &rt),
        #[cfg(target_os = "linux")]
        (provider, _) if workflow.is_some() && !opts.dry_run => {
            crate::workflows::run(
                provider,
                plan,
                workflow.unwrap_or_default(),
                paths.data_dir.join("workflows"),
                &opts,
                &rt,
            )
            .await
        }
        (Some(provider), _) if opts.dry_run => agent::run_dry(provider, &opts, &rt).await?,
        (Some(provider), _) => {
            run_platform_live(provider, effective_backend, effective_display, &opts, &rt).await?
        }
        _ => unreachable!("local or provider required"),
    };

    if let Some(ref mut g) = xvfb_guard {
        g.stop();
    }

    bus.publish(
        session,
        EventKind::SessionEnded {
            outcome: outcome.clone(),
        },
    );

    drop(rt);
    if !shared_bus_held {
        drop(bus);
    }
    let logged = audit_handle.await.map_err(|_| RunError::Join)??;
    let verified = verify_chain(&audit_path)?;

    if let Some(ref sink) = args.out_timings
        && let Ok(mut guard) = sink.lock()
    {
        *guard = timings.clone();
    }

    print_summary(
        session,
        provider_info,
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

struct XvfbSandboxGuard {
    display: String,
    child: std::process::Child,
}

impl XvfbSandboxGuard {
    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for XvfbSandboxGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

fn spawn_xvfb_sandbox() -> Result<XvfbSandboxGuard, RunError> {
    for num in 85..115u32 {
        let lock = format!("/tmp/.X{num}-lock");
        if Path::new(&lock).exists() {
            continue;
        }
        let disp = format!(":{num}");
        let child = std::process::Command::new("Xvfb")
            .args([&disp, "-screen", "0", "1280x720x24", "-nolisten", "tcp"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| RunError::Platform(format!("failed to launch Xvfb sandbox: {e}")))?;
        std::thread::sleep(std::time::Duration::from_millis(350));
        return Ok(XvfbSandboxGuard {
            display: disp,
            child,
        });
    }
    Err(RunError::Platform(
        "no free X11 display number (:85..:114) for Xvfb sandbox".into(),
    ))
}

#[cfg(target_os = "linux")]
async fn run_platform_live(
    provider: &dyn Provider,
    backend_arg: BackendArg,
    display: Option<&str>,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
) -> Result<(Outcome, Vec<StepTiming>), RunError> {
    use freefall_input::HumanActuator;
    use freefall_platform_linux::{
        LinuxBackendKind, LinuxCapture, LinuxInput, LinuxOverlay, LinuxTakeoverMonitor,
    };

    let kind = match backend_arg {
        BackendArg::Auto => LinuxBackendKind::Auto,
        BackendArg::Wayland => LinuxBackendKind::Wayland,
        BackendArg::X11 => LinuxBackendKind::X11,
    }
    .resolve(display);

    let capture = LinuxCapture::connect(kind, display)
        .map_err(|e| RunError::Platform(format!("{kind:?} capture: {e}")))?;
    let dims = capture.screen_dimensions().ok();
    let input = LinuxInput::connect(kind, display, dims)
        .map_err(|e| RunError::Platform(format!("{kind:?} input: {e}")))?;
    let mut overlay = LinuxOverlay::connect(kind, display, dims)
        .map_err(|e| RunError::Platform(format!("{kind:?} overlay: {e}")))?;
    if !overlay.is_active() {
        let _ = writeln!(
            std::io::stderr().lock(),
            "note: {kind:?} transparent compositor/layer-shell unavailable; visual overlay disabled"
        );
    }

    let monitor = LinuxTakeoverMonitor::start(
        kind,
        display,
        Arc::clone(&rt.gate),
        Arc::clone(&rt.bus),
        rt.session,
    )
    .map_err(RunError::Platform)?;

    let mut actuator = HumanActuator::new(input, agent::motion_for_preset(opts.preset))
        .with_clipboard_shortcuts(env_clipboard_shortcuts(opts));
    let res = agent::run_live(provider, &capture, &mut actuator, &mut overlay, opts, rt).await;
    monitor.stop();
    Ok(res?)
}

#[cfg(target_os = "windows")]
async fn run_platform_live(
    provider: &dyn Provider,
    _backend_arg: BackendArg,
    _display: Option<&str>,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
) -> Result<(Outcome, Vec<StepTiming>), RunError> {
    use freefall_input::HumanActuator;
    use freefall_platform_windows::{
        WinCapture, WinInput, WinOverlay, WinTakeoverMonitor, ensure_per_monitor_v2_dpi,
    };

    ensure_per_monitor_v2_dpi();
    let capture =
        WinCapture::connect().map_err(|e| RunError::Platform(format!("Win32 capture: {e}")))?;
    let input = WinInput::connect().map_err(|e| RunError::Platform(format!("Win32 input: {e}")))?;
    let mut overlay =
        WinOverlay::connect().map_err(|e| RunError::Platform(format!("Win32 overlay: {e}")))?;
    let monitor = WinTakeoverMonitor::start(Arc::clone(&rt.gate), Arc::clone(&rt.bus), rt.session)
        .map_err(RunError::Platform)?;

    let mut actuator = HumanActuator::new(input, agent::motion_for_preset(opts.preset))
        .with_clipboard_shortcuts(env_clipboard_shortcuts(opts));
    let res = agent::run_live(provider, &capture, &mut actuator, &mut overlay, opts, rt).await;
    monitor.stop();
    Ok(res?)
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
async fn run_platform_live(
    _provider: &dyn Provider,
    _backend_arg: BackendArg,
    _display: Option<&str>,
    _opts: &AgentOptions,
    _rt: &RuntimeCtx,
) -> Result<(Outcome, Vec<StepTiming>), RunError> {
    Err(RunError::Platform(
        "live desktop actuation is currently implemented for Linux (Wayland/X11) and Windows; pass `--dry-run` on macOS"
            .into(),
    ))
}

fn print_summary(
    session: SessionId,
    provider: (&str, &str),
    outcome: &Outcome,
    timings: &[StepTiming],
    audit_path: &std::path::Path,
    logged: usize,
    verified: usize,
) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "session:  {session}");
    let _ = writeln!(out, "provider: {} ({})", provider.0, provider.1);
    let _ = writeln!(out, "outcome:  {outcome:?}");
    if !timings.is_empty() {
        let total_cost: f64 = timings.iter().map(|t| t.cost_usd).sum();
        let _ = writeln!(out, "timings (est. cost=${total_cost:.5}):");
        for t in timings {
            let _ = writeln!(
                out,
                "  step {:<2} cap={}ms enc={}ms ground={}ms ttft={}ms 1st_act={}ms model={}ms act={}ms settle={}ms total={}ms tokens=({}in/{}out/{}cached)",
                t.step,
                t.capture_ms,
                t.encode_ms,
                t.grounding_ms,
                t.ttft_ms,
                t.first_action_ms,
                t.model_ms,
                t.actuate_ms,
                t.settle_ms,
                t.total_ms,
                t.usage.input_tokens,
                t.usage.output_tokens,
                t.usage.cached_input_tokens,
            );
        }
    }
    let _ = writeln!(
        out,
        "audit:    {} ({logged} events, chain verified: {verified})",
        audit_path.display()
    );
}

#[test]
fn desktop_policy_denies_window_close_shortcuts() {
    use freefall_policy::{ActionContext, PolicyEngine, PolicyOutcome, ProposedAction};
    let env = resolve_host_environment(None, None);
    let engine = PolicyEngine::with_rules(PolicyRules {
        restricted_shortcuts: env_restricted_rules(&env),
        ..Default::default()
    });
    for combo in ["SUPER+q", "Meta+W", "Alt+F4", "CTRL+Q"] {
        assert!(
            matches!(
                engine.evaluate(
                    ProposedAction::PressKey {
                        combo: combo.into()
                    },
                    &ActionContext::default()
                ),
                PolicyOutcome::Deny { .. }
            ),
            "{combo}"
        );
    }
}

#[test]
fn explicit_close_only_confirms_super_w() {
    use freefall_policy::{ActionContext, PolicyEngine, PolicyOutcome, ProposedAction};
    let mut restricted_shortcuts = env_restricted_rules(&resolve_host_environment(None, None));
    allow_confirmed_close(&mut restricted_shortcuts, "Close this window.");
    let engine = PolicyEngine::with_rules(PolicyRules {
        restricted_shortcuts,
        ..Default::default()
    });
    let evaluate = |keys: &str| {
        engine.evaluate(
            ProposedAction::PressKey { combo: keys.into() },
            &ActionContext::default(),
        )
    };
    assert!(matches!(
        evaluate("Super+W"),
        PolicyOutcome::NeedsConfirmation(_)
    ));
    assert!(matches!(evaluate("Super+Q"), PolicyOutcome::Deny { .. }));
}
