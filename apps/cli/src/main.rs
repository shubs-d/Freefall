//! Freefall CLI entrypoint.

mod audit;
mod doctor;
mod key;
mod run;

use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "freefall",
    version,
    about = "Open-source, bring-your-own-model computer-use agent (Phase 0 foundations)."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run a session against a deterministic fixture (live providers & desktop actuation land in Phase 1).
    Run {
        /// Prompt or instruction for the agent.
        prompt: String,
        /// Path to a JSON fixture for FakeProvider (defaults to the built-in Phase 0 demo fixture).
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
            fixture,
            audit_dir,
        } => run::exec(prompt, fixture, audit_dir)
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
