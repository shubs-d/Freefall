//! Append-only, hash-chained local JSONL audit log.
//!
//! Each record commits to the SHA-256 hash of the previous record plus its own
//! canonical payload so post-hoc tampering (edits, deletions, reordering) is
//! detectable by [`verify_chain`]. Screenshots are never written here.

use freefall_types::{Envelope, EventKind, SessionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

/// Initial `prev_hash` for the first record in a session audit file.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("failed to open audit log {path}: {source}")]
    Open {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to write audit log {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("existing audit log {path} is corrupt: {reason}")]
    CorruptExisting { path: PathBuf, reason: String },
    #[error("audit serialization error: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AuditVerifyError {
    #[error("failed to read audit file: {0}")]
    Io(String),
    #[error("line {line}: invalid JSON: {error}")]
    InvalidJson { line: usize, error: String },
    #[error("line {line}: broken chain link (expected prev_hash {expected}, got {actual})")]
    BrokenLink {
        line: usize,
        expected: String,
        actual: String,
    },
    #[error("line {line}: hash mismatch (expected {expected}, got {actual})")]
    HashMismatch {
        line: usize,
        expected: String,
        actual: String,
    },
}

/// One record in `<audit_dir>/<session>.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub seq: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub session: SessionId,
    pub event: EventKind,
    pub prev_hash: String,
    pub hash: String,
}

#[derive(Serialize)]
struct HashInput<'a> {
    seq: u64,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    session: SessionId,
    event: &'a EventKind,
}

/// Deterministic SHA-256 hex digest chaining `prev_hash` to the record fields.
pub fn compute_hash(
    prev_hash: &str,
    seq: u64,
    at: OffsetDateTime,
    session: SessionId,
    event: &EventKind,
) -> Result<String, serde_json::Error> {
    let payload = serde_json::to_vec(&HashInput {
        seq,
        at,
        session,
        event,
    })?;
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"\n");
    hasher.update(&payload);
    Ok(hex::encode(hasher.finalize()))
}

/// Append-only writer for a single session audit log.
#[derive(Debug)]
pub struct AuditWriter {
    path: PathBuf,
    writer: BufWriter<File>,
    last_hash: String,
    count: usize,
}

impl AuditWriter {
    /// Open or create `<dir>/<session>.jsonl`. If the file already has records,
    /// verifies the tail hash and continues the chain from there.
    pub fn open_in_dir(dir: &Path, session: SessionId) -> Result<Self, AuditError> {
        fs::create_dir_all(dir).map_err(|source| AuditError::Open {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = dir.join(format!("{session}.jsonl"));
        Self::open_path(&path)
    }

    pub fn open_path(path: &Path) -> Result<Self, AuditError> {
        let (last_hash, count) = if path.exists() {
            let file = File::open(path).map_err(|source| AuditError::Open {
                path: path.to_path_buf(),
                source,
            })?;
            let mut prev = GENESIS_HASH.to_owned();
            let mut n = 0usize;
            for (idx, line_res) in BufReader::new(file).lines().enumerate() {
                let line = line_res.map_err(|source| AuditError::Open {
                    path: path.to_path_buf(),
                    source,
                })?;
                if line.trim().is_empty() {
                    continue;
                }
                let rec: AuditRecord =
                    serde_json::from_str(&line).map_err(|e| AuditError::CorruptExisting {
                        path: path.to_path_buf(),
                        reason: format!("line {}: {e}", idx + 1),
                    })?;
                prev = rec.hash;
                n += 1;
            }
            (prev, n)
        } else {
            (GENESIS_HASH.to_owned(), 0)
        };

        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(path).map_err(|source| AuditError::Open {
            path: path.to_path_buf(),
            source,
        })?;

        Ok(Self {
            path: path.to_path_buf(),
            writer: BufWriter::new(file),
            last_hash,
            count,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record_count(&self) -> usize {
        self.count
    }

    /// Append one event envelope, advancing the hash chain.
    pub fn append(&mut self, env: &Envelope) -> Result<AuditRecord, AuditError> {
        let hash = compute_hash(&self.last_hash, env.seq, env.at, env.session, &env.kind)?;
        let record = AuditRecord {
            seq: env.seq,
            at: env.at,
            session: env.session,
            event: env.kind.clone(),
            prev_hash: self.last_hash.clone(),
            hash: hash.clone(),
        };
        let line = serde_json::to_string(&record)?;
        writeln!(self.writer, "{line}").map_err(|source| AuditError::Write {
            path: self.path.clone(),
            source,
        })?;
        self.last_hash = hash;
        self.count += 1;
        Ok(record)
    }

    pub fn flush(&mut self) -> Result<(), AuditError> {
        self.writer.flush().map_err(|source| AuditError::Write {
            path: self.path.clone(),
            source,
        })
    }
}

/// Read an entire JSONL audit file and verify every hash-chain link.
pub fn verify_chain(path: &Path) -> Result<usize, AuditVerifyError> {
    let file = File::open(path).map_err(|e| AuditVerifyError::Io(e.to_string()))?;
    let mut expected_prev = GENESIS_HASH.to_owned();
    let mut count = 0usize;

    for (idx, line_res) in BufReader::new(file).lines().enumerate() {
        let line_no = idx + 1;
        let line = line_res.map_err(|e| AuditVerifyError::Io(e.to_string()))?;
        if line.trim().is_empty() {
            continue;
        }
        let rec: AuditRecord =
            serde_json::from_str(&line).map_err(|e| AuditVerifyError::InvalidJson {
                line: line_no,
                error: e.to_string(),
            })?;
        if rec.prev_hash != expected_prev {
            return Err(AuditVerifyError::BrokenLink {
                line: line_no,
                expected: expected_prev,
                actual: rec.prev_hash,
            });
        }
        let recomputed = compute_hash(&rec.prev_hash, rec.seq, rec.at, rec.session, &rec.event)
            .map_err(|e| AuditVerifyError::InvalidJson {
                line: line_no,
                error: e.to_string(),
            })?;
        if rec.hash != recomputed {
            return Err(AuditVerifyError::HashMismatch {
                line: line_no,
                expected: recomputed,
                actual: rec.hash,
            });
        }
        expected_prev = rec.hash;
        count += 1;
    }

    Ok(count)
}

/// Load all parsed records from an audit file (after verifying the chain).
pub fn read_verified(path: &Path) -> Result<Vec<AuditRecord>, AuditVerifyError> {
    let _ = verify_chain(path)?;
    let file = File::open(path).map_err(|e| AuditVerifyError::Io(e.to_string()))?;
    let mut records = Vec::new();
    for (idx, line_res) in BufReader::new(file).lines().enumerate() {
        let line = line_res.map_err(|e| AuditVerifyError::Io(e.to_string()))?;
        if line.trim().is_empty() {
            continue;
        }
        let rec: AuditRecord =
            serde_json::from_str(&line).map_err(|e| AuditVerifyError::InvalidJson {
                line: idx + 1,
                error: e.to_string(),
            })?;
        records.push(rec);
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_types::{Outcome, TaskId};
    use tempfile::TempDir;

    fn make_env(seq: u64, session: SessionId, kind: EventKind) -> Envelope {
        Envelope {
            seq,
            at: OffsetDateTime::UNIX_EPOCH,
            mono_ns: seq * 1000,
            session,
            kind,
        }
    }

    #[test]
    fn valid_chain_verifies_and_resumes() {
        let dir = TempDir::new().expect("tempdir");
        let ses = SessionId::new();
        let path = {
            let mut w = AuditWriter::open_in_dir(dir.path(), ses).expect("open");
            w.append(&make_env(
                1,
                ses,
                EventKind::SessionStarted {
                    task: TaskId::new(),
                    provider: "fake".into(),
                    model: "fake-v0".into(),
                },
            ))
            .expect("append 1");
            w.append(&make_env(
                2,
                ses,
                EventKind::TextCommand {
                    text: "hello".into(),
                },
            ))
            .expect("append 2");
            w.flush().expect("flush");
            w.path().to_path_buf()
        };

        assert_eq!(verify_chain(&path).expect("verify 2"), 2);

        // Reopen and append a 3rd record.
        let mut w2 = AuditWriter::open_path(&path).expect("reopen");
        w2.append(&make_env(
            3,
            ses,
            EventKind::SessionEnded {
                outcome: Outcome::Done("ok".into()),
            },
        ))
        .expect("append 3");
        w2.flush().expect("flush");

        assert_eq!(verify_chain(&path).expect("verify 3"), 3);
    }

    #[test]
    fn tampering_deletion_and_reordering_fail_verification() {
        let dir = TempDir::new().expect("tempdir");
        let ses = SessionId::new();
        let mut w = AuditWriter::open_in_dir(dir.path(), ses).expect("open");
        for seq in 1..=4 {
            w.append(&make_env(
                seq,
                ses,
                EventKind::Narration {
                    text: format!("step {seq}"),
                },
            ))
            .expect("append");
        }
        w.flush().expect("flush");
        let orig = fs::read_to_string(w.path()).expect("read");
        let lines: Vec<&str> = orig.lines().collect();
        assert_eq!(lines.len(), 4);

        // 1. Modify 1 char in line 2's text.
        let edited_path = dir.path().join("edited.jsonl");
        let mut edited_lines = lines.clone();
        let l2 = edited_lines[1].replace("step 2", "step X");
        edited_lines[1] = &l2;
        fs::write(&edited_path, edited_lines.join("\n")).expect("write");
        assert!(matches!(
            verify_chain(&edited_path),
            Err(AuditVerifyError::HashMismatch { line: 2, .. })
        ));

        // 2. Delete middle line (line 2): line 3 (now at line 2) fails prev_hash check.
        let deleted_path = dir.path().join("deleted.jsonl");
        let deleted = format!("{}\n{}\n{}\n", lines[0], lines[2], lines[3]);
        fs::write(&deleted_path, deleted).expect("write");
        assert!(matches!(
            verify_chain(&deleted_path),
            Err(AuditVerifyError::BrokenLink { line: 2, .. })
        ));

        // 3. Swap lines 2 and 3.
        let swapped_path = dir.path().join("swapped.jsonl");
        let swapped = format!("{}\n{}\n{}\n{}\n", lines[0], lines[2], lines[1], lines[3]);
        fs::write(&swapped_path, swapped).expect("write");
        assert!(matches!(
            verify_chain(&swapped_path),
            Err(AuditVerifyError::BrokenLink { line: 2, .. })
        ));
    }
}
