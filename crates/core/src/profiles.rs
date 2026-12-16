//! YAML model profiles (`profiles/*.yaml`, Section 4.8 & ADR 0006).
//!
//! Declarative data files specifying provider adapter, model ID, capability flags,
//! coordinate convention, recommended preset, max image dimension, target FPS,
//! per-token pricing, and known quirks.

use crate::config::Preset;
use freefall_types::geometry::CoordinateConvention;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("failed to read profile {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse YAML profile {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
    #[error("invalid model profile {path}: {reason}")]
    Validation { path: PathBuf, reason: String },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ProfileCoordSpec {
    #[default]
    ImagePixels,
    NormalizedXy {
        scale: u32,
    },
    NormalizedYx {
        scale: u32,
    },
}

impl From<ProfileCoordSpec> for CoordinateConvention {
    fn from(spec: ProfileCoordSpec) -> Self {
        match spec {
            ProfileCoordSpec::ImagePixels => CoordinateConvention::ImagePixels,
            ProfileCoordSpec::NormalizedXy { scale } => {
                CoordinateConvention::NormalizedXY { scale }
            }
            ProfileCoordSpec::NormalizedYx { scale } => {
                CoordinateConvention::NormalizedYX { scale }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileCapabilities {
    pub vision: bool,
    pub tool_calling: bool,
    pub streaming: bool,
    #[serde(default)]
    pub native_audio: bool,
    #[serde(default)]
    pub native_video: bool,
    #[serde(default = "default_max_images")]
    pub max_images: u8,
    #[serde(default)]
    pub prompt_caching: bool,
    #[serde(default)]
    pub json_schema: bool,
    #[serde(default)]
    pub coord_convention: ProfileCoordSpec,
}

fn default_max_images() -> u8 {
    4
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilePricing {
    pub input_per_1m_usd: f64,
    pub output_per_1m_usd: f64,
    pub cached_input_per_1m_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_base_url: Option<Url>,
    pub recommended_preset: Preset,
    pub max_long_edge: u32,
    pub target_fps: u8,
    pub capabilities: ProfileCapabilities,
    #[serde(default)]
    pub pricing: ProfilePricing,
    #[serde(default)]
    pub quirks: Vec<String>,
}

impl ModelProfile {
    pub fn load_from_file(path: &Path) -> Result<Self, ProfileError> {
        let raw = fs::read_to_string(path).map_err(|source| ProfileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse_yaml(&raw, path)
    }

    pub fn parse_yaml(raw: &str, source_path: &Path) -> Result<Self, ProfileError> {
        let profile: Self = serde_yaml_ng::from_str(raw).map_err(|source| ProfileError::Parse {
            path: source_path.to_path_buf(),
            source,
        })?;
        profile.validate(source_path)?;
        Ok(profile)
    }

    pub fn validate(&self, source_path: &Path) -> Result<(), ProfileError> {
        let fail = |reason: &str| {
            Err(ProfileError::Validation {
                path: source_path.to_path_buf(),
                reason: reason.to_owned(),
            })
        };
        if self.id.trim().is_empty() {
            return fail("`id` must not be empty");
        }
        if !matches!(
            self.provider.as_str(),
            "openai_compat" | "groq" | "anthropic" | "gemini"
        ) {
            return fail("`provider` must be one of: openai_compat, groq, anthropic, gemini");
        }
        if self.model.trim().is_empty() {
            return fail("`model` must not be empty");
        }
        if !(256..=4096).contains(&self.max_long_edge) {
            return fail("`max_long_edge` must be between 256 and 4096");
        }
        if !(1..=30).contains(&self.target_fps) {
            return fail("`target_fps` must be between 1 and 30");
        }
        if self.capabilities.max_images == 0 {
            return fail("`capabilities.max_images` must be >= 1");
        }
        if self.pricing.input_per_1m_usd < 0.0 || self.pricing.output_per_1m_usd < 0.0 {
            return fail("`pricing` rates must be non-negative");
        }
        Ok(())
    }

    /// Estimate USD spend for a turn's token usage.
    pub fn estimate_cost_usd(
        &self,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
    ) -> f64 {
        let uncached_in = input_tokens.saturating_sub(cached_tokens);
        (uncached_in as f64 * self.pricing.input_per_1m_usd
            + cached_tokens as f64 * self.pricing.cached_input_per_1m_usd
            + output_tokens as f64 * self.pricing.output_per_1m_usd)
            / 1_000_000.0
    }
}

pub fn load_profiles_from_dir(dir: &Path) -> Result<Vec<ModelProfile>, ProfileError> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(ProfileError::Read {
                path: dir.to_path_buf(),
                source,
            });
        }
    };
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry.map_err(|source| ProfileError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("yaml" | "yml")
        ) {
            out.push(ModelProfile::load_from_file(&path)?);
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_yaml_profile_and_rejects_invalid_provider() {
        let yaml = r#"
id: gemini-3.5-flash-lite
provider: gemini
model: gemini-3.5-flash-lite
recommended_preset: fast
max_long_edge: 1024
target_fps: 10
capabilities:
  vision: true
  tool_calling: true
  streaming: true
  max_images: 4
  coord_convention:
    kind: normalized_xy
    scale: 1000
pricing:
  input_per_1m_usd: 0.10
  output_per_1m_usd: 0.40
quirks:
  - Requires thoughtSignature on echoed functionCall parts
"#;
        let prof = ModelProfile::parse_yaml(yaml, Path::new("gemini.yaml")).expect("valid");
        assert_eq!(prof.recommended_preset, Preset::Fast);
        assert!((prof.estimate_cost_usd(10_000, 1_000, 0) - 0.0014).abs() < 1e-7);

        let bad = yaml.replace("provider: gemini", "provider: malicious_exec");
        assert!(ModelProfile::parse_yaml(&bad, Path::new("bad.yaml")).is_err());
    }

    #[test]
    fn validates_all_shipped_repo_profiles() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles");
        let profiles = load_profiles_from_dir(&dir).expect("load repo profiles");
        assert!(profiles.len() >= 6, "expected >= 6 starter profiles");
    }
}
