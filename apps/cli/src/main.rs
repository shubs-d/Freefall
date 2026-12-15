//! Freefall CLI entrypoint.

mod agent;
mod audit;
mod doctor;
mod key;
mod run;

use clap::{Parser, Subcommand, ValueEnum};
use freefall_core::Preset;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ProviderArg {
    Fake,
    Groq,
    OpenaiCompat,
    Anthropic,
    Gemini,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PresetArg {
    Careful,
    Balanced,
    Fast,
}

impl From<PresetArg> for Preset {
    fn from(p: PresetArg) -> Self {
        match p {
            PresetArg::Careful => Preset::Careful,
            PresetArg::Balanced => Preset::Balanced,
            PresetArg::Fast => Preset::Fast,
        }
    }
}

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
    /// Run a session against a live provider (e.g. --provider groq) or deterministic fixture.
    Run {
        /// Prompt or instruction for the agent.
        prompt: String,
        /// Model provider adapter (defaults to `fake` when omitted or when `--fixture` is passed).
        #[arg(long, value_enum)]
        provider: Option<ProviderArg>,
        /// Model ID (e.g. `qwen/qwen3.8-27b` for Groq, `gemini-3.5-flash-lite` for Gemini).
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
        /// X11 display to control (e.g. `:99` for Xvfb/Xephyr; defaults to `$DISPLAY`).
        #[arg(long)]
        display: Option<String>,
        /// Run text/tool turns against the provider without OS screen capture or input.
        #[arg(long)]
        dry_run: bool,
        /// Maximum agent steps per session.
        #[arg(long, default_value_t = 15)]
        max_steps: u32,
        /// Preset controlling resolution, cursor speed, and encoding quality.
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
    /// Inspect display server, keychain, local models, and platform readiness.
    Doctor,
    /// Manage API keys in the OS keychain (never stored in config files).
    Key {
        #[command(subcommand)]
        action: key::KeyAction,
    },
    /// Verify or inspect local hash-chained session audit logs.
    Audit {
        #[command(subcommand)]
        action: audit::AuditAction,
    },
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
            prompt,
            provider,
            model,
            fallback_provider,
            fallback_model,
            base_url,
            api_key_account,
            display,
            dry_run,
            max_steps,
            preset,
            auto_approve_sensitive,
            fixture,
            audit_dir,
        } => run::exec(run::RunArgs {
            prompt,
            provider,
            model,
            fallback_provider,
            fallback_model,
            base_url,
            api_key_account,
            display,
            dry_run,
            max_steps,
            preset: preset.map(Into::into),
            auto_approve_sensitive,
            fixture,
            audit_dir,
        })
        .await
        .map_err(Into::into),
        Command::Doctor => doctor::exec().await,
        Command::Key { action } => key::exec(action),
        Command::Audit { action } => audit::exec(action),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(std::io::stderr().lock(), "error: {err}");
            ExitCode::FAILURE
        }
    }
}
