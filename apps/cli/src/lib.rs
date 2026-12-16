//! Shared Freefall application library powering both the `freefall` CLI and
//! the Tauri 2 desktop UI (`apps/desktop`).

pub mod agent;
pub mod audit;
pub mod doctor;
pub mod eval_cmd;
pub mod grounding;
pub mod key;
pub mod mcp_cmd;
pub mod notes_cmd;
pub mod run;
pub mod voice_cmd;

use clap::ValueEnum;
use freefall_core::Preset;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderArg {
    Fake,
    Groq,
    OpenaiCompat,
    Anthropic,
    Gemini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetArg {
    Careful,
    Balanced,
    Fast,
}

impl From<PresetArg> for Preset {
    fn from(p: PresetArg) -> Self {
        match p {
            PresetArg::Careful => Preset::Careful,
            PresetArg::Balanced => Preset::Balanced,
            PresetArg::Fast => Preset::Fast,
        }
    }
}
