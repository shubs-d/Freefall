//! Freefall CLI entrypoint (`freefall`).

use clap::{Parser, Subcommand};
use freefall_app::run::BackendArg;
use freefall_app::voice_cmd::SttModeArg;
use freefall_app::{
    PresetArg, ProviderArg, audit, doctor, eval_cmd, key, mcp_cmd, notes_cmd, run, voice_cmd,
};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "freefall",
    version,
    about = "Open-source, bring-your-own-model computer-use agent."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run a desktop task against a live provider (`--provider gemini`, `--provider groq`) or deterministic fixture.
    Run {
        /// Prompt or instruction for the agent.
        prompt: String,
        /// Only run supported native commands. Never construct a model provider.
        #[arg(long, conflicts_with_all=["dry_run","guide","fixture","sandbox_xvfb","display","provider","fallback_provider"])]
        local_only: bool,
        /// Model provider adapter (defaults to `fake` when omitted or when `--fixture` is passed).
        #[arg(long, value_enum)]
        provider: Option<ProviderArg>,
        /// Model ID (e.g. `gemini-3.5-flash-lite`, `qwen/qwen3.8-27b`).
        #[arg(long)]
        model: Option<String>,
        /// Optional fallback provider if the primary provider fails or rate-limits before streaming.
        #[arg(long, value_enum)]
        fallback_provider: Option<ProviderArg>,
        /// Optional model ID override for `--fallback-provider`.
        #[arg(long)]
        fallback_model: Option<String>,
        /// Override provider base URL (e.g. `http://127.0.0.1:11434/v1` for Ollama).
        #[arg(long)]
        base_url: Option<String>,
        /// Keychain account name under service `dev.freefall.app` (defaults to provider name).
        #[arg(long)]
        api_key_account: Option<String>,
        /// Linux display backend (`auto` selects native Wayland on Hyprland/Wayland, else X11).
        #[arg(long, value_enum, default_value_t = BackendArg::Auto)]
        backend: BackendArg,
        /// X11 display to control (e.g. `:99` for Xvfb/Xephyr; implies `--backend x11`).
        #[arg(long)]
        display: Option<String>,
        /// Run text/tool turns against the provider without OS screen capture or input.
        #[arg(long)]
        dry_run: bool,
        /// Guide mode (Requirement R6): draw arrows/boxes/callouts and explain instead of clicking or typing.
        #[arg(long)]
        guide: bool,
        /// Run inside an isolated virtual Xvfb display sandbox (Phase 4).
        #[arg(long)]
        sandbox_xvfb: bool,
        /// Enable spoken TTS narration of captions with automatic barge-in cancellation.
        #[arg(long)]
        tts: bool,
        /// Maximum agent steps per session.
        #[arg(long, default_value_t = 15)]
        max_steps: u32,
        /// Preset controlling resolution, cursor speed, and verification frequency.
        #[arg(long, value_enum)]
        preset: Option<PresetArg>,
        /// Auto-approve `Sensitive` policy confirmations (for sandboxed evals only).
        #[arg(long)]
        auto_approve_sensitive: bool,
        /// Path to a JSON fixture for FakeProvider.
        #[arg(long)]
        fixture: Option<PathBuf>,
        /// Directory for the JSONL audit log (defaults to the platform data dir).
        #[arg(long)]
        audit_dir: Option<PathBuf>,
    },
    /// Control your desktop live with your voice (VAD + local Whisper or Groq Whisper + R3 speculation).
    Voice {
        /// Model provider adapter for desktop reasoning/actuation (defaults to `openai-compat` / local Ollama).
        #[arg(long, value_enum, default_value_t = ProviderArg::OpenaiCompat)]
        provider: ProviderArg,
        /// Optional model ID override.
        #[arg(long)]
        model: Option<String>,
        /// Optional fallback provider.
        #[arg(long, value_enum)]
        fallback_provider: Option<ProviderArg>,
        /// Optional fallback model ID.
        #[arg(long)]
        fallback_model: Option<String>,
        /// Linux display backend (`auto`, `wayland`, or `x11`).
        #[arg(long, value_enum, default_value_t = BackendArg::Auto)]
        backend: BackendArg,
        /// Optional X11 display override.
        #[arg(long)]
        display: Option<String>,
        /// Speech-to-text backend (`auto` prefers local offline Whisper, `local`, or `groq`).
        #[arg(long, value_enum, default_value_t = SttModeArg::Auto)]
        stt: SttModeArg,
        /// Push-to-Talk mode (press Enter to talk, press Enter again to execute).
        #[arg(long)]
        ptt: bool,
        /// Exit after completing one spoken utterance instead of staying in hands-free mode.
        #[arg(long)]
        once: bool,
        /// Guide mode: point and explain on the overlay instead of clicking/typing.
        #[arg(long)]
        guide: bool,
        /// Enable spoken TTS narration with barge-in cancellation.
        #[arg(long)]
        tts: bool,
        /// Preset (`careful`, `balanced`, `fast`).
        #[arg(long, value_enum)]
        preset: Option<PresetArg>,
        /// Maximum agent steps per spoken task.
        #[arg(long, default_value_t = 15)]
        max_steps: u32,
        /// Transcribe a WAV file instead of opening the live microphone (for testing/scripting).
        #[arg(long)]
        wav: Option<PathBuf>,
    },
    /// Inspect display server, permissions, keychain, audio/Whisper, and optionally `--calibrate` a model.
    Doctor {
        /// Run a synthetic visual grounding & latency calibration against `--provider`.
        #[arg(long)]
        calibrate: bool,
        #[arg(long, value_enum)]
        provider: Option<ProviderArg>,
        #[arg(long)]
        model: Option<String>,
    },
    /// Manage API keys in the OS keychain (never stored in config files).
    Key {
        #[command(subcommand)]
        action: key::KeyAction,
    },
    /// View, edit, or delete per-app Markdown notes (`<data_dir>/notes/*.md`).
    Notes {
        #[command(subcommand)]
        action: notes_cmd::NotesAction,
    },
    /// Verify, inspect, list, or one-click delete hash-chained session audit logs.
    Audit {
        #[command(subcommand)]
        action: audit::AuditAction,
    },
    /// Run the benchmark & prompt-injection eval harness and print a Markdown scorecard.
    Eval {
        #[arg(long, value_enum, default_value_t = ProviderArg::Fake)]
        provider: ProviderArg,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Start Freefall as a Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio.
    Mcp,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let res = match cli.command {
        Command::Run {
            local_only,
            prompt,
            provider,
            model,
            fallback_provider,
            fallback_model,
            base_url,
            api_key_account,
            backend,
            display,
            dry_run,
            guide,
            sandbox_xvfb,
            tts,
            max_steps,
            preset,
            auto_approve_sensitive,
            fixture,
            audit_dir,
        } => run::exec_with_routing(
            run::RunArgs {
                prompt,
                provider,
                model,
                fallback_provider,
                fallback_model,
                base_url,
                api_key_account,
                backend,
                display,
                dry_run,
                guide,
                sandbox_xvfb,
                tts,
                max_steps,
                preset: preset.map(Into::into),
                auto_approve_sensitive,
                fixture,
                audit_dir,
                external_bus: None,
                external_gate: None,
                out_timings: None,
            },
            local_only,
        )
        .await
        .map_err(Into::into),
        Command::Voice {
            provider,
            model,
            fallback_provider,
            fallback_model,
            backend,
            display,
            stt,
            ptt,
            once,
            guide,
            tts,
            preset,
            max_steps,
            wav,
        } => {
            voice_cmd::exec(voice_cmd::VoiceCmdArgs {
                provider,
                model,
                fallback_provider,
                fallback_model,
                backend,
                display,
                stt,
                ptt,
                once,
                guide,
                tts,
                preset,
                max_steps,
                wav,
            })
            .await
        }
        Command::Doctor {
            calibrate,
            provider,
            model,
        } => doctor::exec(calibrate, provider, model).await,
        Command::Key { action } => key::exec(action),
        Command::Notes { action } => notes_cmd::exec(action),
        Command::Audit { action } => audit::exec(action),
        Command::Eval {
            provider,
            model,
            out,
        } => eval_cmd::exec(provider, model, out).await,
        Command::Mcp => mcp_cmd::exec().await,
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(std::io::stderr().lock(), "error: {err}");
            ExitCode::FAILURE
        }
    }
}
