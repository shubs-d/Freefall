//! Core runtime primitives for Freefall.

pub mod audit;
pub mod budget;
pub mod bus;
pub mod config;
pub mod keychain;
pub mod notes;
pub mod profiles;
pub mod secret;

pub use audit::{
    AuditError, AuditRecord, AuditVerifyError, AuditWriter, GENESIS_HASH, read_verified,
    verify_chain,
};
pub use budget::{BudgetViolation, SessionBudgetTracker};
pub use bus::{BusRecvError, CancellationTree, EventBus, Subscription};
pub use config::{
    AppPaths, AuditConfig, BudgetConfig, Config, ConfigError, EgressConfig, Preset, ProviderConfig,
    RedactionRectConfig, SafetyConfig, VoiceConfig,
};
pub use keychain::{KEYCHAIN_SERVICE, KeyStore, KeychainError, MemoryKeyStore, OsKeychain};
pub use notes::{AppNoteEntry, AppNotesStore, NotesError, sanitize_app_slug};
pub use profiles::{
    ModelProfile, ProfileCapabilities, ProfileError, ProfilePricing, load_profiles_from_dir,
};
pub use secret::{Secret, redact_secrets};
