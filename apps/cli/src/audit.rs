//! `freefall audit`: verify and inspect hash-chained session audit logs.

use clap::Subcommand;
use freefall_core::{read_verified, verify_chain};
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum AuditAction {
    /// Verify the SHA-256 hash chain of a session JSONL file.
    Verify { path: PathBuf },
    /// Verify and print a timeline summary of a session JSONL file.
    Show { path: PathBuf },
}

pub fn exec(action: AuditAction) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut out = std::io::stdout().lock();
    match action {
        AuditAction::Verify { path } => {
            let count = verify_chain(&path)?;
            writeln!(out, "OK: {} ({count} verified records)", path.display())?;
        }
        AuditAction::Show { path } => {
            let records = read_verified(&path)?;
            writeln!(out, "Session audit ({} verified records):", records.len())?;
            for rec in records {
                writeln!(
                    out,
                    "  #{:<3} {}  {}  hash={}..",
                    rec.seq,
                    rec.at,
                    rec.event.name(),
                    &rec.hash[..12.min(rec.hash.len())]
                )?;
            }
        }
    }
    Ok(())
}
