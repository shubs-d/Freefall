//! Live Hyprland / Omarchy introspection via `hyprctl` (read-only, 500 ms timeout)
//! with fallback parsing for `~/.config/hypr/bindings.conf` and `bindings.lua`.

use freefall_core::{LiveBinding, PlatformIntrospector, WindowMetadata};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const HYPRCTL_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Default, Clone)]
pub struct HyprlandIntrospector {
    timeout: Duration,
}

impl HyprlandIntrospector {
    pub fn new() -> Self {
        Self {
            timeout: HYPRCTL_TIMEOUT,
        }
    }

    pub fn is_available() -> bool {
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
    }

    fn run_hyprctl(&self, args: &[&str]) -> Option<String> {
        use std::io::Read;
        use std::sync::mpsc;

        let mut child = Command::new("hyprctl")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        // Drain stdout on a reader thread so large outputs (e.g. 250+ binds > 64 KB)
        // never block the child process on a full OS pipe buffer.
        let mut stdout = child.stdout.take()?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let res = stdout.read_to_end(&mut buf).ok().map(|_| buf);
            let _ = tx.send(res);
        });

        let deadline = Instant::now() + self.timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return None;
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    let bytes = rx
                        .recv_timeout(remaining.max(Duration::from_millis(50)))
                        .ok()??;
                    return String::from_utf8(bytes).ok();
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    let _ = child.kill();
                    return None;
                }
            }
        }
    }

    fn fallback_user_bindings() -> Vec<LiveBinding> {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Vec::new();
        };
        let conf_path = home.join(".config/hypr/bindings.conf");
        if let Ok(raw) = fs::read_to_string(&conf_path) {
            let parsed = parse_bindings_conf(&raw);
            if !parsed.is_empty() {
                return parsed;
            }
        }
        let lua_path = home.join(".config/hypr/bindings.lua");
        if let Ok(raw) = fs::read_to_string(&lua_path) {
            return parse_bindings_lua(&raw);
        }
        Vec::new()
    }
}

impl PlatformIntrospector for HyprlandIntrospector {
    fn name(&self) -> &'static str {
        "hyprland"
    }

    fn live_bindings(&self) -> Vec<LiveBinding> {
        if !Self::is_available() {
            return Self::fallback_user_bindings();
        }
        if let Some(json) = self.run_hyprctl(&["binds", "-j"]) {
            let parsed = parse_hyprctl_binds_json(&json);
            if !parsed.is_empty() {
                return parsed;
            }
        }
        Self::fallback_user_bindings()
    }

    fn active_window(&self) -> Option<WindowMetadata> {
        if !Self::is_available() {
            return None;
        }
        let json = self.run_hyprctl(&["activewindow", "-j"])?;
        parse_active_window_json(&json)
    }

    fn list_windows(&self) -> Vec<WindowMetadata> {
        if !Self::is_available() {
            return Vec::new();
        }
        let Some(json) = self.run_hyprctl(&["clients", "-j"]) else {
            return Vec::new();
        };
        parse_clients_json(&json)
    }
}

#[derive(Debug, Deserialize)]
struct HyprBindRaw {
    #[serde(default)]
    mouse: bool,
    #[serde(default)]
    modmask: u32,
    #[serde(default)]
    submap: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    dispatcher: String,
    #[serde(default)]
    arg: String,
}

/// Converts Hyprland's XKB modmask (`1=Shift, 4=Ctrl, 8=Alt, 64=Super`) + key into a shortcut string.
pub fn format_hypr_combo(modmask: u32, key: &str) -> String {
    let key = key.trim();
    if key.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    if modmask & 64 != 0 {
        parts.push("Super");
    }
    if modmask & 4 != 0 {
        parts.push("Ctrl");
    }
    if modmask & 8 != 0 {
        parts.push("Alt");
    }
    if modmask & 1 != 0 {
        parts.push("Shift");
    }
    let norm_key = match key.to_ascii_lowercase().as_str() {
        "space" => "Space".to_owned(),
        "return" => "Return".to_owned(),
        "escape" => "Escape".to_owned(),
        "delete" => "Delete".to_owned(),
        "slash" => "/".to_owned(),
        "tab" => "Tab".to_owned(),
        "left" => "Left".to_owned(),
        "right" => "Right".to_owned(),
        "up" => "Up".to_owned(),
        "down" => "Down".to_owned(),
        other if other.len() == 1 => other.to_ascii_uppercase(),
        _ => key.to_owned(),
    };
    parts.push(&norm_key);
    parts.join("+")
}

/// Parses `hyprctl binds -j` JSON output into `LiveBinding` entries.
pub fn parse_hyprctl_binds_json(json: &str) -> Vec<LiveBinding> {
    let Ok(items) = serde_json::from_str::<Vec<HyprBindRaw>>(json) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter(|b| !b.mouse && b.submap.is_empty() && !b.key.trim().is_empty())
        .filter_map(|b| {
            let keys = format_hypr_combo(b.modmask, &b.key);
            if keys.is_empty() {
                return None;
            }
            Some(LiveBinding {
                keys,
                description: b.description,
                dispatcher: b.dispatcher,
                arg: b.arg,
            })
        })
        .collect()
}

/// Fallback parser for Hyprland `bindings.conf` lines (`bindd = SUPER, W, Close, killactive,`).
pub fn parse_bindings_conf(raw: &str) -> Vec<LiveBinding> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((lhs, rhs)) = trimmed.split_once('=') else {
            continue;
        };
        let lhs = lhs.trim();
        if !lhs.starts_with("bind") {
            continue;
        }
        let cols: Vec<&str> = rhs.split(',').map(str::trim).collect();
        if cols.len() < 4 {
            continue;
        }
        let is_bindd = lhs.starts_with("bindd");
        let mods_raw = cols[0]
            .replace("SHIFT", "Shift")
            .replace("SUPER", "Super")
            .replace("CTRL", "Ctrl")
            .replace("ALT", "Alt");
        let key = cols[1];
        if key.is_empty() {
            continue;
        }
        let mut parts: Vec<String> = mods_raw
            .split_whitespace()
            .filter(|s| !s.is_empty() && !s.starts_with('$'))
            .map(str::to_owned)
            .collect();
        if mods_raw.contains("$mainMod") {
            parts.insert(0, "Super".to_owned());
        }
        parts.push(key.to_owned());
        let keys = parts.join("+");
        let (description, dispatcher, arg) = if is_bindd && cols.len() >= 5 {
            (cols[2].to_owned(), cols[3].to_owned(), cols[4..].join(", "))
        } else {
            (String::new(), cols[2].to_owned(), cols[3..].join(", "))
        };
        out.push(LiveBinding {
            keys,
            description,
            dispatcher,
            arg,
        });
    }
    out
}

/// Best-effort fallback parser for Omarchy `bindings.lua` files.
pub fn parse_bindings_lua(raw: &str) -> Vec<LiveBinding> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("--") || !trimmed.contains("bind") {
            continue;
        }
        let quoted: Vec<&str> = trimmed.split('"').skip(1).step_by(2).collect();
        if quoted.len() >= 2 && quoted[0].contains('+') {
            out.push(LiveBinding {
                keys: quoted[0].to_owned(),
                description: quoted.get(2).copied().unwrap_or_default().to_owned(),
                dispatcher: "exec".to_owned(),
                arg: quoted[1].to_owned(),
            });
        }
    }
    out
}

#[derive(Debug, Deserialize)]
struct HyprWorkspaceRaw {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct HyprClientRaw {
    #[serde(default)]
    title: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    workspace: Option<HyprWorkspaceRaw>,
    #[serde(default)]
    floating: bool,
    #[serde(default)]
    fullscreen: u8,
    #[serde(default)]
    at: Option<[i32; 2]>,
    #[serde(default)]
    size: Option<[i32; 2]>,
}

impl From<HyprClientRaw> for WindowMetadata {
    fn from(c: HyprClientRaw) -> Self {
        let bounds = match (c.at, c.size) {
            (Some([x, y]), Some([w, h])) => Some((x, y, w, h)),
            _ => None,
        };
        Self {
            title: c.title,
            app_class: c.class,
            workspace: c.workspace.map(|w| w.name).filter(|s| !s.is_empty()),
            floating: c.floating,
            fullscreen: c.fullscreen > 0,
            bounds,
        }
    }
}

pub fn parse_active_window_json(json: &str) -> Option<WindowMetadata> {
    let raw: HyprClientRaw = serde_json::from_str(json).ok()?;
    if raw.title.is_empty() && raw.class.is_empty() {
        return None;
    }
    Some(raw.into())
}

pub fn parse_clients_json(json: &str) -> Vec<WindowMetadata> {
    serde_json::from_str::<Vec<HyprClientRaw>>(json)
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Helper to check if a user config file exists at `path`.
pub fn bindings_file_exists(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_core::{EnvironmentDetector, normalize_shortcut_keys};

    const SAMPLE_HYPRCTL_BINDS: &str = r#"[
      {
        "locked": false,
        "mouse": false,
        "modmask": 64,
        "submap": "",
        "key": "space",
        "description": "Launch apps",
        "dispatcher": "exec",
        "arg": "omarchy-launch-walker"
      },
      {
        "locked": false,
        "mouse": false,
        "modmask": 64,
        "submap": "",
        "key": "W",
        "description": "Close window",
        "dispatcher": "killactive",
        "arg": ""
      },
      {
        "locked": false,
        "mouse": false,
        "modmask": 65,
        "submap": "",
        "key": "B",
        "description": "Browser",
        "dispatcher": "exec",
        "arg": "omarchy-launch-browser"
      },
      {
        "locked": false,
        "mouse": false,
        "modmask": 68,
        "submap": "",
        "key": "L",
        "description": "Lock screen",
        "dispatcher": "exec",
        "arg": "hyprlock"
      }
    ]"#;

    #[test]
    fn parses_hyprctl_binds_json_and_merges_with_builtin_profile() {
        let bindings = parse_hyprctl_binds_json(SAMPLE_HYPRCTL_BINDS);
        assert_eq!(bindings.len(), 4);
        assert_eq!(bindings[0].keys, "Super+Space");
        assert_eq!(bindings[2].keys, "Super+Shift+B");
        assert_eq!(normalize_shortcut_keys(&bindings[3].keys), "ctrl+super+l");

        let mut profile = EnvironmentDetector::builtin_by_id("omarchy-hyprland");
        profile.apply_live_bindings(&bindings);
        assert_eq!(profile.navigation.launcher, "Super+Space");
        assert_eq!(profile.navigation.close_window, "Super+W");
    }

    #[test]
    fn parses_active_window_and_clients_json() {
        let active = parse_active_window_json(
            r#"{"title":"Freefall — nvim","class":"com.mitchellh.ghostty","workspace":{"id":2,"name":"2"},"floating":false,"fullscreen":0,"at":[12,48],"size":[940,1010]}"#,
        )
        .expect("active window");
        assert_eq!(active.app_class, "com.mitchellh.ghostty");
        assert_eq!(active.workspace.as_deref(), Some("2"));
        assert_eq!(active.bounds, Some((12, 48, 940, 1010)));
    }

    #[test]
    fn parses_bindings_conf_fallback() {
        let conf = r#"
# Omarchy custom bindings
bindd = SUPER SHIFT, B, Browser, exec, omarchy-launch-browser
bind = $mainMod, Q, killactive,
"#;
        let parsed = parse_bindings_conf(conf);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].keys, "Super+Shift+B");
        assert_eq!(parsed[0].description, "Browser");
        assert_eq!(parsed[1].keys, "Super+Q");
    }
}
