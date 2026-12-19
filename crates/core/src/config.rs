//! Configuration, platform paths, and privacy-by-default invariants.
//!
//! API keys are NEVER stored in config files. Config stores only the keychain
//! account name (`api_key_account`); the secret itself lives in the OS keychain.

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use url::{Origin, Url};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not determine platform config/data directories")]
    NoProjectDirs,
    #[error("failed to read config {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse config {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("failed to write config {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
}

/// Platform-standard config and data directories (`XDG_*` on Linux, `%APPDATA%` on Windows).
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl AppPaths {
    pub fn detect() -> Result<Self, ConfigError> {
        let dirs =
            ProjectDirs::from("dev", "freefall", "freefall").ok_or(ConfigError::NoProjectDirs)?;
        Ok(Self {
            config_dir: dirs.config_dir().to_path_buf(),
            data_dir: dirs.data_local_dir().to_path_buf(),
        })
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn audit_dir(&self) -> PathBuf {
        self.data_dir.join("audit")
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.data_dir.join("notes")
    }

    /// User environment profile override file (`~/.config/freefall/environment.yaml` on Linux,
    /// `%APPDATA%/freefall/environment.yaml` on Windows).
    pub fn environment_override_file(&self) -> PathBuf {
        self.config_dir.join("environment.yaml")
    }
}

/// Performance/verification preset (Requirement R8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Careful,
    #[default]
    Balanced,
    Fast,
}

/// Configured model endpoint. Defaults to local loopback so nothing leaves the
/// machine until the user explicitly configures a remote provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub name: String,
    pub base_url: Url,
    pub model: String,
    /// Keychain account identifier (under service `dev.freefall.app`), if the endpoint needs auth.
    pub api_key_account: Option<String>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            name: "local-ollama".to_owned(),
            base_url: Url::parse("http://127.0.0.1:11434/v1")
                .expect("static loopback URL is valid"),
            model: "llama3.2-vision".to_owned(),
            api_key_account: None,
        }
    }
}

/// Network egress settings. Web tools and update checks are off by default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EgressConfig {
    pub extra_allowed_origins: Vec<Url>,
    pub allow_web_tools: bool,
    pub check_updates: bool,
}

/// Hard session budgets enforced in core.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BudgetConfig {
    pub max_steps: u32,
    pub max_wall_secs: u64,
    pub max_spend_usd: f64,
    pub max_actions_per_sec: f32,
}

impl Default for BudgetConfig {
    fn default() -> Self {
        Self {
            max_steps: 40,
            max_wall_secs: 300,
            max_spend_usd: 1.0,
            max_actions_per_sec: 4.0,
        }
    }
}

/// Audit log settings. Screenshots are NOT stored by default (Section 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuditConfig {
    pub store_screenshots: bool,
    pub retention_days: u32,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            store_screenshots: false,
            retention_days: 30,
        }
    }
}

/// Local STT & TTS settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    pub whisper_model_path: Option<PathBuf>,
    pub language: Option<String>,
    pub tts_enabled: bool,
    pub tts_binary: Option<PathBuf>,
}

/// Redaction rectangle in capture pixels (`x, y, w, h`) scrubbed before encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionRectConfig {
    pub x: i64,
    pub y: i64,
    pub w: u32,
    pub h: u32,
}

/// Safety, allow/deny lists, redaction regions, and first-run privacy disclosure state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetyConfig {
    pub first_run_acknowledged: bool,
    pub allow_apps: Vec<String>,
    pub deny_apps: Vec<String>,
    pub redact_rects: Vec<RedactionRectConfig>,
}

/// Top-level Freefall configuration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub preset: Preset,
    pub provider: ProviderConfig,
    pub egress: EgressConfig,
    pub budget: BudgetConfig,
    pub audit: AuditConfig,
    pub voice: VoiceConfig,
    pub safety: SafetyConfig,
}

impl Config {
    /// Load config from `path`, or return `Config::default()` if the file does not exist.
    pub fn load_or_default(path: &Path) -> Result<Self, ConfigError> {
        match fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw).map_err(|source| ConfigError::Parse {
                path: path.to_path_buf(),
                source,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Persist config to `path`, creating parent directories as needed.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }
        let body = toml::to_string_pretty(self)?;
        fs::write(path, body).map_err(|source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Origins permitted for network egress under this configuration.
    pub fn allowed_egress_origins(&self) -> Vec<Origin> {
        let mut origins = Vec::new();
        let primary = self.provider.base_url.origin();
        if primary.is_tuple() {
            origins.push(primary);
        }
        for url in &self.egress.extra_allowed_origins {
            let o = url.origin();
            if o.is_tuple() && !origins.contains(&o) {
                origins.push(o);
            }
        }
        origins
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn defaults_are_private_and_local_first() {
        let cfg = Config::default();
        assert_eq!(cfg.preset, Preset::Balanced);
        assert!(!cfg.egress.allow_web_tools);
        assert!(!cfg.egress.check_updates);
        assert!(!cfg.audit.store_screenshots);
        assert_eq!(cfg.provider.base_url.host_str(), Some("127.0.0.1"));
        assert!(cfg.provider.api_key_account.is_none());
    }

    #[test]
    fn missing_file_loads_default_and_roundtrips_toml() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("nested").join("config.toml");

        let loaded = Config::load_or_default(&path).expect("load missing");
        assert_eq!(loaded, Config::default());

        let mut edited = loaded;
        edited.preset = Preset::Fast;
        edited.provider = ProviderConfig {
            name: "groq".into(),
            base_url: Url::parse("https://api.groq.com/openai/v1").expect("url"),
            model: "qwen/qwen3.8-27b".into(),
            api_key_account: Some("groq".into()),
        };
        edited.save(&path).expect("save");

        let back = Config::load_or_default(&path).expect("reload");
        assert_eq!(back, edited);
    }

    #[test]
    fn allowed_egress_origins_lists_only_configured_endpoints() {
        let mut cfg = Config::default();
        cfg.provider.base_url = Url::parse("https://api.groq.com/openai/v1").expect("url");
        cfg.egress
            .extra_allowed_origins
            .push(Url::parse("https://api.groq.com/other/path").expect("dup"));
        cfg.egress
            .extra_allowed_origins
            .push(Url::parse("http://127.0.0.1:11434/v1").expect("local"));

        let origins = cfg.allowed_egress_origins();
        assert_eq!(origins.len(), 2);
        assert_eq!(
            origins[0],
            Url::parse("https://api.groq.com").expect("u").origin()
        );
        assert_eq!(
            origins[1],
            Url::parse("http://127.0.0.1:11434").expect("u").origin()
        );
    }
}
