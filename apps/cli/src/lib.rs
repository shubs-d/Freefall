//! Shared Freefall application library powering both the `freefall` CLI and
//! the Tauri 2 desktop UI (`apps/desktop`).

mod adapters;
pub mod agent;
pub mod audit;
pub mod doctor;
pub mod eval_cmd;
pub mod grounding;
pub mod key;
#[cfg(target_os = "linux")]
mod local;
pub mod mcp_cmd;
pub mod notes_cmd;
#[cfg(target_os = "linux")]
mod recipes;
pub mod run;
mod skills;
pub mod voice_cmd;
#[cfg(target_os = "linux")]
mod workflow_router;
#[cfg(target_os = "linux")]
mod workflows;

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
