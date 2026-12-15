//! `freefall key`: manage credentials in the OS keychain without echoing secrets.

use clap::Subcommand;
use freefall_core::{KeyStore, KeychainError, OsKeychain, Secret};
use std::io::{self, BufRead, IsTerminal, Write};

#[derive(Debug, Subcommand)]
pub enum KeyAction {
    /// Read a secret from stdin and store it in the OS keychain for `<account>`.
    Set { account: String },
    /// Check whether `<account>` has a stored secret (never prints the secret).
    Status { account: String },
    /// Delete the stored secret for `<account>`.
    Delete { account: String },
}

pub fn exec(action: KeyAction) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let store = OsKeychain;
    match action {
        KeyAction::Set { account } => {
            if io::stdin().is_terminal() {
                let mut err = io::stderr().lock();
                write!(err, "Paste secret for '{account}' and press Enter: ")?;
                err.flush()?;
            }
            let mut buf = String::new();
            io::BufReader::new(io::stdin().lock()).read_line(&mut buf)?;
            let trimmed = buf.trim_end_matches(['\r', '\n']).to_owned();
            if trimmed.is_empty() {
                return Err("refusing to store empty secret".into());
            }
            let secret = Secret::new(trimmed);
            store.set(&account, &secret)?;
            writeln!(
                io::stdout().lock(),
                "stored credential for '{account}' in OS keychain"
            )?;
        }
        KeyAction::Status { account } => {
            let mut out = io::stdout().lock();
            match store.get(&account) {
                Ok(_) => writeln!(out, "{account}: present")?,
                Err(KeychainError::NotFound(_)) => writeln!(out, "{account}: missing")?,
                Err(e) => return Err(e.into()),
            }
        }
        KeyAction::Delete { account } => {
            store.delete(&account)?;
            writeln!(io::stdout().lock(), "deleted credential for '{account}'")?;
        }
    }
    Ok(())
}
