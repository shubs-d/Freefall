//! Core runtime primitives for Freefall.

pub mod audit;
pub mod bus;
pub mod config;
pub mod keychain;
pub mod secret;

pub use audit::{
    AuditError, AuditRecord, AuditVerifyError, AuditWriter, GENESIS_HASH, read_verified,
    verify_chain,
};
pub use bus::{BusRecvError, CancellationTree, EventBus, Subscription};
pub use config::{
    AppPaths, AuditConfig, BudgetConfig, Config, ConfigError, EgressConfig, Preset, ProviderConfig,
    VoiceConfig,
};
pub use keychain::{KEYCHAIN_SERVICE, KeyStore, KeychainError, MemoryKeyStore, OsKeychain};
pub use secret::{Secret, redact_secrets};
