//! `freefall audit`: verify, inspect, list, and one-click delete hash-chained session audit logs.

use clap::Subcommand;
use freefall_core::{AppPaths, read_verified, verify_chain};
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum AuditAction {
    /// List all session audit JSONL files in the platform audit directory.
    List,
    /// Verify the SHA-256 hash chain of a session JSONL file.
    Verify { path: PathBuf },
    /// Verify and print a timeline summary of a session JSONL file.
    Show { path: PathBuf },
    /// Delete a specific session audit file or `--all` stored audit logs (Section 6).
    Delete {
        path: Option<PathBuf>,
        #[arg(long)]
        all: bool,
    },
}

pub fn exec(action: AuditAction) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut out = std::io::stdout().lock();
    match action {
        AuditAction::List => {
            let dir = AppPaths::detect()?.audit_dir();
            let Ok(rd) = std::fs::read_dir(&dir) else {
                writeln!(out, "No audit directory yet ({})", dir.display())?;
                return Ok(());
            };
            let mut files: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
                .collect();
            files.sort();
            if files.is_empty() {
                writeln!(out, "No audit logs in {}", dir.display())?;
            } else {
                for p in files {
                    let status = match verify_chain(&p) {
                        Ok(n) => format!("{n} records verified"),
                        Err(e) => format!("INVALID ({e})"),
                    };
                    writeln!(out, "  {}  [{status}]", p.display())?;
                }
            }
        }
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
        AuditAction::Delete { path, all } => {
            if all {
                let dir = AppPaths::detect()?.audit_dir();
                let mut removed = 0usize;
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if p.extension().and_then(|s| s.to_str()) == Some("jsonl")
                            && std::fs::remove_file(&p).is_ok()
                        {
                            removed += 1;
                        }
                    }
                }
                writeln!(
                    out,
                    "Deleted {removed} session audit file(s) from {}",
                    dir.display()
                )?;
            } else if let Some(p) = path {
                std::fs::remove_file(&p)?;
                writeln!(out, "Deleted {}", p.display())?;
            } else {
                return Err("specify either `<PATH>` or `--all` to `freefall audit delete`".into());
            }
        }
    }
    Ok(())
}
