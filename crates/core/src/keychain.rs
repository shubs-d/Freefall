//! OS keychain abstraction for API keys and credentials.
//!
//! Backed by Windows Credential Manager on Windows and Secret Service (D-Bus)
//! on Linux. A [`MemoryKeyStore`] is provided for isolated unit tests.

use crate::secret::Secret;
use std::collections::HashMap;
use std::sync::Mutex;

/// Service identifier under which Freefall stores credentials in the OS keychain.
pub const KEYCHAIN_SERVICE: &str = "dev.freefall.app";

/// Errors returned by a [`KeyStore`]. Never includes secret material.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeychainError {
    #[error("credential not found in keychain for account '{0}'")]
    NotFound(String),
    #[error("OS keychain unavailable: {0}")]
    Unavailable(String),
    #[error("keychain backend error: {0}")]
    Backend(String),
}

/// Abstract secret storage so runtime code and tests share one interface.
pub trait KeyStore: Send + Sync + std::fmt::Debug {
    fn get(&self, account: &str) -> Result<Secret, KeychainError>;
    fn set(&self, account: &str, secret: &Secret) -> Result<(), KeychainError>;
    fn delete(&self, account: &str) -> Result<(), KeychainError>;
    fn status(&self) -> Result<(), KeychainError>;
}

/// Production keychain backed by the `keyring` crate.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeychain;

impl OsKeychain {
    fn map_err(account: &str, err: keyring::Error) -> KeychainError {
        match err {
            keyring::Error::NoEntry => KeychainError::NotFound(account.to_owned()),
            keyring::Error::NoDefaultStore => {
                KeychainError::Unavailable("no default credential store initialized".to_owned())
            }
            keyring::Error::PlatformFailure(e) => KeychainError::Unavailable(e.to_string()),
            other => KeychainError::Backend(other.to_string()),
        }
    }
}

impl KeyStore for OsKeychain {
    fn get(&self, account: &str) -> Result<Secret, KeychainError> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| Self::map_err(account, e))?;
        let raw = entry
            .get_password()
            .map_err(|e| Self::map_err(account, e))?;
        Ok(Secret::new(raw))
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), KeychainError> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| Self::map_err(account, e))?;
        entry
            .set_password(secret.expose())
            .map_err(|e| Self::map_err(account, e))
    }

    fn delete(&self, account: &str) -> Result<(), KeychainError> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| Self::map_err(account, e))?;
        entry
            .delete_credential()
            .map_err(|e| Self::map_err(account, e))
    }

    fn status(&self) -> Result<(), KeychainError> {
        match keyring::Entry::store_status() {
            Ok(()) => Ok(()),
            Err(err) => Err(KeychainError::Unavailable(err.to_string())),
        }
    }
}

/// In-memory [`KeyStore`] for deterministic tests that must not touch the user's keyring.
#[derive(Debug, Default)]
pub struct MemoryKeyStore {
    entries: Mutex<HashMap<String, Secret>>,
}

impl MemoryKeyStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl KeyStore for MemoryKeyStore {
    fn get(&self, account: &str) -> Result<Secret, KeychainError> {
        let guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .get(account)
            .cloned()
            .ok_or_else(|| KeychainError::NotFound(account.to_owned()))
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), KeychainError> {
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(account.to_owned(), secret.clone());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), KeychainError> {
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .remove(account)
            .map(|_| ())
            .ok_or_else(|| KeychainError::NotFound(account.to_owned()))
    }

    fn status(&self) -> Result<(), KeychainError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_keystore_crud_and_debug_safety() {
        let store = MemoryKeyStore::new();
        assert!(store.status().is_ok());
        assert_eq!(
            store.get("groq").expect_err("not found"),
            KeychainError::NotFound("groq".into())
        );

        let secret = Secret::new("secret-test-value");
        store.set("groq", &secret).expect("set");

        let debug_dump = format!("{store:?}");
        assert!(!debug_dump.contains("secret-test-value"));

        let loaded = store.get("groq").expect("get");
        assert_eq!(loaded.expose(), "secret-test-value");

        store.delete("groq").expect("delete");
        assert_eq!(
            store.get("groq").expect_err("not found"),
            KeychainError::NotFound("groq".into())
        );
    }
}
