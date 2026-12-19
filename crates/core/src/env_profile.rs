//! Data-driven Environment & Shortcut Profile system.
//!
//! Resolves the active desktop environment (e.g. Omarchy/Hyprland, Windows,
//! GNOME, generic Linux) with strict 3-layer merge precedence:
//! 1. Built-in starter profile auto-selected from OS/DE environment signals.
//! 2. Live read-only platform introspection (e.g. `hyprctl binds -j`).
//! 3. User override YAML (`~/.config/freefall/environment.yaml` or
//!    `%APPDATA%/freefall/environment.yaml`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const BUILTIN_OMARCHY_YAML: &str = include_str!("../../../profiles/env/omarchy-hyprland.yaml");
const BUILTIN_WINDOWS_YAML: &str = include_str!("../../../profiles/env/windows.yaml");
const BUILTIN_GNOME_YAML: &str = include_str!("../../../profiles/env/linux-gnome.yaml");
const BUILTIN_GENERIC_YAML: &str = include_str!("../../../profiles/env/linux-generic.yaml");

#[derive(Debug, thiserror::Error)]
pub enum EnvProfileError {
    #[error("failed to read environment profile {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse environment profile YAML {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
    #[error("failed to write environment profile {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to serialize environment profile YAML: {0}")]
    Serialize(#[from] serde_yaml_ng::Error),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowManagerStyle {
    Tiling,
    #[default]
    Floating,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowManagerConfig {
    pub style: WindowManagerStyle,
    pub has_titlebars: bool,
    pub focus_follows_mouse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    pub copy: String,
    pub paste: String,
    pub cut: String,
    pub terminal_paste: String,
    pub select_all: String,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            copy: "Ctrl+C".into(),
            paste: "Ctrl+V".into(),
            cut: "Ctrl+X".into(),
            terminal_paste: "Ctrl+Shift+V".into(),
            select_all: "Ctrl+A".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusDirections {
    pub left: String,
    pub right: String,
    pub up: String,
    pub down: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavigationConfig {
    pub launcher: String,
    pub close_window: String,
    pub switch_window: String,
    pub focus_directions: FocusDirections,
    pub workspace_switch: String,
    pub toggle_fullscreen: String,
    pub toggle_float: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppShortcut {
    pub name: String,
    pub category: String,
    pub launch_shortcut: String,
    pub launch_command: String,
    pub notes: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestrictedPolicyAction {
    #[default]
    Confirm,
    Deny,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RestrictedShortcut {
    pub keys: String,
    pub reason: String,
    pub policy_action: RestrictedPolicyAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentProfile {
    pub schema_version: u32,
    pub id: String,
    pub display_name: String,
    pub window_manager: WindowManagerConfig,
    pub clipboard: ClipboardConfig,
    pub navigation: NavigationConfig,
    pub apps: Vec<AppShortcut>,
    pub restricted_shortcuts: Vec<RestrictedShortcut>,
    pub custom_instructions: Vec<String>,
}

impl Default for EnvironmentProfile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            id: "linux-generic".into(),
            display_name: "Linux · Generic Desktop".into(),
            window_manager: WindowManagerConfig::default(),
            clipboard: ClipboardConfig::default(),
            navigation: NavigationConfig::default(),
            apps: Vec::new(),
            restricted_shortcuts: Vec::new(),
            custom_instructions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardOverride {
    pub copy: Option<String>,
    pub paste: Option<String>,
    pub cut: Option<String>,
    pub terminal_paste: Option<String>,
    pub select_all: Option<String>,
}

/// Partial override schema stored in `~/.config/freefall/environment.yaml` (or `%APPDATA%/freefall/environment.yaml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentProfileOverride {
    pub id: Option<String>,
    pub display_name: Option<String>,
    pub window_manager: Option<WindowManagerConfig>,
    pub clipboard: Option<ClipboardOverride>,
    pub navigation: Option<NavigationConfig>,
    pub apps: Option<Vec<AppShortcut>>,
    pub restricted_shortcuts: Option<Vec<RestrictedShortcut>>,
    pub custom_instructions: Option<Vec<String>>,
}

/// Live keybinding extracted from a running compositor/WM (e.g. `hyprctl binds -j`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveBinding {
    pub keys: String,
    pub description: String,
    pub dispatcher: String,
    pub arg: String,
}

/// Live window metadata extracted from a running compositor/WM.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowMetadata {
    pub title: String,
    pub app_class: String,
    pub workspace: Option<String>,
    pub floating: bool,
    pub fullscreen: bool,
    pub bounds: Option<(i32, i32, i32, i32)>,
}

/// Read-only platform introspection hook (implemented per OS; never pulls Linux code on Windows).
pub trait PlatformIntrospector: Send + Sync {
    fn name(&self) -> &'static str;
    fn live_bindings(&self) -> Vec<LiveBinding>;
    fn active_window(&self) -> Option<WindowMetadata>;
    fn list_windows(&self) -> Vec<WindowMetadata>;
}

/// No-op introspector used on platforms without live WM binding introspection.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopIntrospector;

impl PlatformIntrospector for NoopIntrospector {
    fn name(&self) -> &'static str {
        "none"
    }

    fn live_bindings(&self) -> Vec<LiveBinding> {
        Vec::new()
    }

    fn active_window(&self) -> Option<WindowMetadata> {
        None
    }

    fn list_windows(&self) -> Vec<WindowMetadata> {
        Vec::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyCollision {
    pub configured_hotkey: String,
    pub conflicting_binding: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedEnvironment {
    pub profile: EnvironmentProfile,
    pub detected_id: String,
    pub live_bindings_count: usize,
    pub live_bindings: Vec<LiveBinding>,
    pub user_override_applied: bool,
    pub collisions: Vec<HotkeyCollision>,
}

/// Normalizes a shortcut combo to a canonical lowercase form with sorted modifiers
/// so `SUPER+CTRL+L`, `Ctrl+Super+l`, and `Meta+Control+L` compare identically.
pub fn normalize_shortcut_keys(combo: &str) -> String {
    let mut mods = BTreeSet::new();
    let mut keys = Vec::new();
    for raw in combo.split('+') {
        let tok = raw.trim().to_ascii_lowercase();
        if tok.is_empty() {
            continue;
        }
        match tok.as_str() {
            "ctrl" | "control" => {
                mods.insert("ctrl");
            }
            "alt" | "mod1" => {
                mods.insert("alt");
            }
            "shift" => {
                mods.insert("shift");
            }
            "super" | "meta" | "win" | "windows" | "mod4" | "cmd" | "command" => {
                mods.insert("super");
            }
            "del" | "delete" => keys.push("delete".to_owned()),
            "esc" | "escape" => keys.push("escape".to_owned()),
            "ret" | "return" | "enter" => keys.push("return".to_owned()),
            "slash" => keys.push("/".to_owned()),
            other => keys.push(other.to_owned()),
        }
    }
    let mut out: Vec<String> = mods.into_iter().map(str::to_owned).collect();
    out.extend(keys);
    out.join("+")
}

/// Checks whether Freefall's configured hotkey collides with any live desktop binding.
pub fn detect_hotkey_collisions(
    configured_hotkey: &str,
    live_bindings: &[LiveBinding],
) -> Vec<HotkeyCollision> {
    let target = normalize_shortcut_keys(configured_hotkey);
    if target.is_empty() {
        return Vec::new();
    }
    live_bindings
        .iter()
        .filter(|b| normalize_shortcut_keys(&b.keys) == target)
        .map(|b| HotkeyCollision {
            configured_hotkey: configured_hotkey.to_owned(),
            conflicting_binding: b.keys.clone(),
            description: if b.description.is_empty() {
                format!("{} {}", b.dispatcher, b.arg).trim().to_owned()
            } else {
                b.description.clone()
            },
        })
        .collect()
}

impl EnvironmentProfile {
    /// Applies live WM bindings to augment/update matching app shortcuts and navigation keys.
    pub fn apply_live_bindings(&mut self, bindings: &[LiveBinding]) {
        for b in bindings {
            if b.keys.trim().is_empty() {
                continue;
            }
            let desc_l = b.description.to_ascii_lowercase();
            let arg_l = b.arg.to_ascii_lowercase();
            let disp_l = b.dispatcher.to_ascii_lowercase();

            if disp_l.contains("killactive") || desc_l.contains("close window") {
                self.navigation.close_window = b.keys.clone();
            } else if disp_l.contains("fullscreen") || desc_l.contains("fullscreen") {
                self.navigation.toggle_fullscreen = b.keys.clone();
            } else if disp_l.contains("togglefloating") || desc_l.contains("toggle float") {
                self.navigation.toggle_float = b.keys.clone();
            } else if desc_l.contains("launch apps") || desc_l.contains("app launcher") {
                self.navigation.launcher = b.keys.clone();
            }

            // Update existing app shortcuts if the live binding matches command or name/category.
            for app in &mut self.apps {
                let name_l = app.name.to_ascii_lowercase();
                let cmd_l = app.launch_command.to_ascii_lowercase();
                let matches_cmd = !cmd_l.is_empty() && arg_l.contains(&cmd_l);
                let matches_desc = !name_l.is_empty() && desc_l == name_l;
                if matches_cmd || matches_desc {
                    app.launch_shortcut = b.keys.clone();
                }
            }
        }
    }

    /// Merges a user override YAML struct on top of this profile (user always wins).
    pub fn apply_override(&mut self, ov: &EnvironmentProfileOverride) {
        if let Some(id) = &ov.id
            && !id.trim().is_empty()
        {
            self.id = id.clone();
        }
        if let Some(name) = &ov.display_name
            && !name.trim().is_empty()
        {
            self.display_name = name.clone();
        }
        if let Some(wm) = &ov.window_manager {
            self.window_manager = wm.clone();
        }
        if let Some(clip) = &ov.clipboard {
            if let Some(v) = &clip.copy
                && !v.is_empty()
            {
                self.clipboard.copy = v.clone();
            }
            if let Some(v) = &clip.paste
                && !v.is_empty()
            {
                self.clipboard.paste = v.clone();
            }
            if let Some(v) = &clip.cut
                && !v.is_empty()
            {
                self.clipboard.cut = v.clone();
            }
            if let Some(v) = &clip.terminal_paste
                && !v.is_empty()
            {
                self.clipboard.terminal_paste = v.clone();
            }
            if let Some(v) = &clip.select_all
                && !v.is_empty()
            {
                self.clipboard.select_all = v.clone();
            }
        }
        if let Some(nav) = &ov.navigation {
            if !nav.launcher.is_empty() {
                self.navigation.launcher = nav.launcher.clone();
            }
            if !nav.close_window.is_empty() {
                self.navigation.close_window = nav.close_window.clone();
            }
            if !nav.switch_window.is_empty() {
                self.navigation.switch_window = nav.switch_window.clone();
            }
            if !nav.workspace_switch.is_empty() {
                self.navigation.workspace_switch = nav.workspace_switch.clone();
            }
            if !nav.toggle_fullscreen.is_empty() {
                self.navigation.toggle_fullscreen = nav.toggle_fullscreen.clone();
            }
            if !nav.toggle_float.is_empty() {
                self.navigation.toggle_float = nav.toggle_float.clone();
            }
            if !nav.focus_directions.left.is_empty() {
                self.navigation.focus_directions.left = nav.focus_directions.left.clone();
            }
            if !nav.focus_directions.right.is_empty() {
                self.navigation.focus_directions.right = nav.focus_directions.right.clone();
            }
            if !nav.focus_directions.up.is_empty() {
                self.navigation.focus_directions.up = nav.focus_directions.up.clone();
            }
            if !nav.focus_directions.down.is_empty() {
                self.navigation.focus_directions.down = nav.focus_directions.down.clone();
            }
        }
        if let Some(apps) = &ov.apps {
            self.apps = apps.clone();
        }
        if let Some(restricted) = &ov.restricted_shortcuts {
            self.restricted_shortcuts = restricted.clone();
        }
        if let Some(instructions) = &ov.custom_instructions {
            self.custom_instructions = instructions.clone();
        }
    }

    /// Compiles this profile into a concise, cache-friendly Markdown block (< 600 tokens)
    /// for inclusion in Freefall's static cached system prompt prefix.
    /// Empty sections are omitted automatically.
    pub fn render_for_prompt(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "## Desktop Environment: {} ({})\n",
            self.display_name, self.id
        ));

        let style = match self.window_manager.style {
            WindowManagerStyle::Tiling => "tiling",
            WindowManagerStyle::Floating => "floating",
        };
        out.push_str(&format!(
            "- Window manager: {style} (titlebars: {}, focus-follows-mouse: {})\n",
            if self.window_manager.has_titlebars {
                "yes"
            } else {
                "no"
            },
            if self.window_manager.focus_follows_mouse {
                "yes"
            } else {
                "no"
            }
        ));

        // Clipboard
        let mut clip_parts = Vec::new();
        if !self.clipboard.copy.is_empty() {
            clip_parts.push(format!("copy={}", self.clipboard.copy));
        }
        if !self.clipboard.paste.is_empty() {
            clip_parts.push(format!("paste={}", self.clipboard.paste));
        }
        if !self.clipboard.cut.is_empty() {
            clip_parts.push(format!("cut={}", self.clipboard.cut));
        }
        if !self.clipboard.terminal_paste.is_empty() {
            clip_parts.push(format!("terminal_paste={}", self.clipboard.terminal_paste));
        }
        if !self.clipboard.select_all.is_empty() {
            clip_parts.push(format!("select_all={}", self.clipboard.select_all));
        }
        if !clip_parts.is_empty() {
            out.push_str(&format!("- Clipboard: {}\n", clip_parts.join(", ")));
        }

        // Navigation
        let mut nav_parts = Vec::new();
        if !self.navigation.launcher.is_empty() {
            nav_parts.push(format!("launcher={}", self.navigation.launcher));
        }
        if !self.navigation.close_window.is_empty() {
            nav_parts.push(format!("close={}", self.navigation.close_window));
        }
        if !self.navigation.switch_window.is_empty() {
            nav_parts.push(format!("switch={}", self.navigation.switch_window));
        }
        if !self.navigation.workspace_switch.is_empty() {
            nav_parts.push(format!("workspaces={}", self.navigation.workspace_switch));
        }
        if !self.navigation.toggle_fullscreen.is_empty() {
            nav_parts.push(format!("fullscreen={}", self.navigation.toggle_fullscreen));
        }
        if !self.navigation.toggle_float.is_empty() {
            nav_parts.push(format!("float={}", self.navigation.toggle_float));
        }
        let dirs = &self.navigation.focus_directions;
        if !dirs.left.is_empty() || !dirs.right.is_empty() {
            nav_parts.push(format!(
                "focus={}/{}/{}/{}",
                dirs.left, dirs.right, dirs.up, dirs.down
            ));
        }
        if !nav_parts.is_empty() {
            out.push_str(&format!("- Navigation: {}\n", nav_parts.join(", ")));
        }

        // Apps
        if !self.apps.is_empty() {
            out.push_str("### App Shortcuts (prefer these over clicking UI chrome)\n");
            for app in self.apps.iter().take(12) {
                let mut line = format!("- {}", app.name);
                if !app.launch_shortcut.is_empty() {
                    line.push_str(&format!(": `{}`", app.launch_shortcut));
                }
                if !app.launch_command.is_empty() {
                    line.push_str(&format!(" (cmd: `{}`)", app.launch_command));
                }
                if !app.notes.is_empty() {
                    line.push_str(&format!(" — {}", app.notes));
                }
                line.push('\n');
                out.push_str(&line);
            }
        }

        // Restricted shortcuts
        if !self.restricted_shortcuts.is_empty() {
            out.push_str("### Restricted Shortcuts (policy-enforced)\n");
            for r in &self.restricted_shortcuts {
                let act = match r.policy_action {
                    RestrictedPolicyAction::Deny => "DENY",
                    RestrictedPolicyAction::Confirm => "CONFIRM",
                };
                out.push_str(&format!("- `{}` [{act}]: {}\n", r.keys, r.reason));
            }
        }

        // Custom behavioral rules
        if !self.custom_instructions.is_empty() {
            out.push_str("### Environment Rules\n");
            for rule in &self.custom_instructions {
                if !rule.trim().is_empty() {
                    out.push_str(&format!("- {}\n", rule.trim()));
                }
            }
        }

        // Hard safety cap (~550 tokens ≈ 2200 chars) to protect prompt cache budget.
        const MAX_CHARS: usize = 2200;
        if out.len() > MAX_CHARS {
            out.truncate(MAX_CHARS - 16);
            out.push_str("\n...(truncated)\n");
        }
        out
    }

    /// Saves this profile as a user override YAML file.
    pub fn save_to_path(&self, path: &Path) -> Result<(), EnvProfileError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| EnvProfileError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }
        let yaml = serde_yaml_ng::to_string(self)?;
        fs::write(path, yaml).map_err(|source| EnvProfileError::Write {
            path: path.to_path_buf(),
            source,
        })
    }
}

/// Auto-detects the host OS/WM environment and resolves the merged `EnvironmentProfile`.
#[derive(Debug, Default, Clone, Copy)]
pub struct EnvironmentDetector;

impl EnvironmentDetector {
    /// Returns all built-in starter profiles embedded in the binary.
    pub fn builtin_profiles() -> Vec<EnvironmentProfile> {
        [
            BUILTIN_OMARCHY_YAML,
            BUILTIN_WINDOWS_YAML,
            BUILTIN_GNOME_YAML,
            BUILTIN_GENERIC_YAML,
        ]
        .iter()
        .filter_map(|raw| serde_yaml_ng::from_str::<EnvironmentProfile>(raw).ok())
        .collect()
    }

    /// Loads a built-in profile by ID (falling back to `linux-generic`).
    pub fn builtin_by_id(id: &str) -> EnvironmentProfile {
        let builtins = Self::builtin_profiles();
        builtins
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))
            .cloned()
            .or_else(|| builtins.into_iter().find(|p| p.id == "linux-generic"))
            .unwrap_or_default()
    }

    /// Auto-detects the built-in profile ID from OS/DE environment variables and paths.
    pub fn detect_builtin_id() -> &'static str {
        if cfg!(target_os = "windows") {
            return "windows";
        }
        let has_hyprland = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some();
        let has_omarchy_env = std::env::var_os("OMARCHY_PATH").is_some();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let has_omarchy_dir = home.as_ref().is_some_and(|h| {
            h.join(".local/share/omarchy").exists() || h.join(".config/omarchy").exists()
        });
        if has_hyprland && (has_omarchy_env || has_omarchy_dir) {
            return "omarchy-hyprland";
        }
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if desktop.contains("hyprland") {
            return "omarchy-hyprland";
        }
        if desktop.contains("gnome") {
            return "linux-gnome";
        }
        "linux-generic"
    }

    /// Loads a user override file if present.
    pub fn load_override(
        path: &Path,
    ) -> Result<Option<EnvironmentProfileOverride>, EnvProfileError> {
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(path).map_err(|source| EnvProfileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let parsed: EnvironmentProfileOverride =
            serde_yaml_ng::from_str(&raw).map_err(|source| EnvProfileError::Parse {
                path: path.to_path_buf(),
                source,
            })?;
        Ok(Some(parsed))
    }

    /// Resolves the final profile with strict 3-layer merge precedence:
    /// 1. Built-in profile (auto-detected or explicitly requested)
    /// 2. Live WM introspection bindings (if introspector provided)
    /// 3. User override YAML file (highest precedence)
    pub fn resolve(
        preferred_id: Option<&str>,
        introspector: Option<&dyn PlatformIntrospector>,
        override_path: Option<&Path>,
        configured_hotkey: Option<&str>,
    ) -> ResolvedEnvironment {
        let detected_id = Self::detect_builtin_id().to_owned();
        let user_override = override_path.and_then(|p| Self::load_override(p).ok().flatten());
        let base_id = preferred_id
            .or_else(|| user_override.as_ref().and_then(|o| o.id.as_deref()))
            .unwrap_or(&detected_id);

        let mut profile = Self::builtin_by_id(base_id);

        let live_bindings = introspector.map(|i| i.live_bindings()).unwrap_or_default();
        if !live_bindings.is_empty() {
            profile.apply_live_bindings(&live_bindings);
        }

        let user_override_applied = if let Some(ov) = &user_override {
            profile.apply_override(ov);
            true
        } else {
            false
        };

        let collisions = configured_hotkey
            .map(|hk| detect_hotkey_collisions(hk, &live_bindings))
            .unwrap_or_default();

        ResolvedEnvironment {
            profile,
            detected_id,
            live_bindings_count: live_bindings.len(),
            live_bindings,
            user_override_applied,
            collisions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeIntrospector {
        bindings: Vec<LiveBinding>,
    }

    impl PlatformIntrospector for FakeIntrospector {
        fn name(&self) -> &'static str {
            "fake-hyprland"
        }
        fn live_bindings(&self) -> Vec<LiveBinding> {
            self.bindings.clone()
        }
        fn active_window(&self) -> Option<WindowMetadata> {
            None
        }
        fn list_windows(&self) -> Vec<WindowMetadata> {
            Vec::new()
        }
    }

    #[test]
    fn builtin_profiles_parse_cleanly() {
        let all = EnvironmentDetector::builtin_profiles();
        assert_eq!(all.len(), 4);
        let omarchy = EnvironmentDetector::builtin_by_id("omarchy-hyprland");
        assert_eq!(omarchy.window_manager.style, WindowManagerStyle::Tiling);
        assert!(!omarchy.window_manager.has_titlebars);
        assert_eq!(omarchy.clipboard.paste, "Super+V");
        assert_eq!(omarchy.clipboard.terminal_paste, "Super+V");
        assert!(omarchy.restricted_shortcuts.len() >= 4);
    }

    #[test]
    fn merge_precedence_builtin_live_and_user_override() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ov_path = tmp.path().join("environment.yaml");
        fs::write(
            &ov_path,
            r#"
clipboard:
  paste: "Ctrl+Shift+V"
custom_instructions:
  - "User override instruction wins."
"#,
        )
        .expect("write override");

        let introspector = FakeIntrospector {
            bindings: vec![
                LiveBinding {
                    keys: "Super+Q".into(),
                    description: "Close window".into(),
                    dispatcher: "killactive".into(),
                    arg: String::new(),
                },
                LiveBinding {
                    keys: "Super+Space".into(),
                    description: "Launch apps".into(),
                    dispatcher: "exec".into(),
                    arg: "walker".into(),
                },
                LiveBinding {
                    keys: "Super+B".into(),
                    description: "Browser".into(),
                    dispatcher: "exec".into(),
                    arg: "omarchy-launch-browser".into(),
                },
            ],
        };

        let resolved = EnvironmentDetector::resolve(
            Some("omarchy-hyprland"),
            Some(&introspector),
            Some(&ov_path),
            Some("Super+Space"),
        );

        assert!(resolved.user_override_applied);
        assert_eq!(resolved.live_bindings_count, 3);
        // Live binding updated close_window & Browser shortcut
        assert_eq!(resolved.profile.navigation.close_window, "Super+Q");
        let browser = resolved
            .profile
            .apps
            .iter()
            .find(|a| a.name == "Browser")
            .expect("browser app");
        assert_eq!(browser.launch_shortcut, "Super+B");
        // User override beat built-in clipboard.paste and custom_instructions
        assert_eq!(resolved.profile.clipboard.paste, "Ctrl+Shift+V");
        assert_eq!(resolved.profile.clipboard.copy, "Super+C");
        assert_eq!(
            resolved.profile.custom_instructions,
            vec!["User override instruction wins."]
        );
        // Hotkey collision detected on Super+Space
        assert_eq!(resolved.collisions.len(), 1);
        assert_eq!(resolved.collisions[0].conflicting_binding, "Super+Space");
    }

    #[test]
    fn prompt_compiler_stays_under_budget_and_omits_empty_sections() {
        let omarchy = EnvironmentDetector::builtin_by_id("omarchy-hyprland");
        let prompt = omarchy.render_for_prompt();
        // < 600 tokens (~2200 chars)
        assert!(prompt.len() <= 2200, "prompt too large: {}", prompt.len());
        assert!(prompt.contains("Super+V"));
        assert!(prompt.contains("### App Shortcuts"));
        assert!(prompt.contains("### Restricted Shortcuts"));
        assert!(prompt.contains("### Environment Rules"));

        let minimal = EnvironmentProfile {
            id: "minimal".into(),
            display_name: "Minimal".into(),
            apps: Vec::new(),
            restricted_shortcuts: Vec::new(),
            custom_instructions: Vec::new(),
            ..EnvironmentProfile::default()
        };
        let min_prompt = minimal.render_for_prompt();
        assert!(!min_prompt.contains("### App Shortcuts"));
        assert!(!min_prompt.contains("### Restricted Shortcuts"));
        assert!(!min_prompt.contains("### Environment Rules"));
    }

    #[test]
    fn normalize_shortcut_keys_handles_case_and_modifier_order() {
        assert_eq!(
            normalize_shortcut_keys("SUPER+CTRL+L"),
            normalize_shortcut_keys("Ctrl+Super+l")
        );
        assert_eq!(
            normalize_shortcut_keys("Meta+Control+L"),
            normalize_shortcut_keys("Super+Ctrl+L")
        );
        assert_eq!(
            normalize_shortcut_keys("CTRL+ALT+DEL"),
            normalize_shortcut_keys("Alt+Ctrl+Delete")
        );
    }
}
