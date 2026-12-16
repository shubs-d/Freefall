//! Text-to-Speech narration with instant barge-in cancellation (Section 4.7 & ADR 0007).
//!
//! Invokes OS/user speech tools (`spd-say` on Linux, PowerShell `System.Speech` on Windows,
//! or a user-configured binary) as isolated subprocesses — never linking GPL `espeak-ng` or
//! GPL `piper` libraries — and terminates any active speech immediately when the user speaks
//! or takes over (`barge_in_stop`).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

#[derive(Debug, Default)]
pub struct TtsNarrator {
    enabled: bool,
    custom_bin: Option<PathBuf>,
    active_child: Mutex<Option<Child>>,
}

impl TtsNarrator {
    pub fn new(enabled: bool, custom_bin: Option<PathBuf>) -> Self {
        Self {
            enabled,
            custom_bin,
            active_child: Mutex::new(None),
        }
    }

    /// Speak a short narration caption asynchronously, killing any prior in-flight utterance.
    pub fn speak(&self, text: &str) {
        if !self.enabled {
            return;
        }
        let cleaned = text.trim();
        if cleaned.is_empty() {
            return;
        }
        self.barge_in_stop();

        let spawned = if let Some(ref bin) = self.custom_bin {
            Command::new(bin)
                .arg(cleaned)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        } else {
            spawn_platform_tts(cleaned)
        };

        if let Some(child) = spawned
            && let Ok(mut slot) = self.active_child.lock()
        {
            *slot = Some(child);
        }
    }

    /// Immediately interrupt active narration (called on VAD `SpeechStart` or user takeover).
    pub fn barge_in_stop(&self) {
        if let Ok(mut slot) = self.active_child.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(target_os = "linux")]
        if self.enabled && self.custom_bin.is_none() {
            let _ = Command::new("spd-say")
                .arg("--cancel")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[cfg(target_os = "linux")]
fn spawn_platform_tts(text: &str) -> Option<Child> {
    Command::new("spd-say")
        .args(["--wait", text])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

#[cfg(target_os = "windows")]
fn spawn_platform_tts(text: &str) -> Option<Child> {
    let escaped = text.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{escaped}')"
    );
    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn spawn_platform_tts(_text: &str) -> Option<Child> {
    None
}

impl Drop for TtsNarrator {
    fn drop(&mut self) {
        self.barge_in_stop();
    }
}
