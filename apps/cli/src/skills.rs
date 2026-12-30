//! Trusted, bounded hints. User/app notes are context only and cannot define actions.
use freefall_capture::ActiveWindowInfo;
use freefall_providers::ToolSpec;

pub(crate) fn is_pinta(window: &ActiveWindowInfo) -> bool {
    let app = window
        .app
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        app.as_str(),
        "pinta" | "pinta.exe" | "com.github.pinta_project.pinta"
    ) || (app == "dotnet"
        && window
            .title
            .as_deref()
            .is_some_and(|t| t.ends_with(" - Pinta")))
}

pub(crate) fn hint(window: &ActiveWindowInfo, goal: &str) -> Option<&'static str> {
    let goal = goal.to_ascii_lowercase();
    let app = window.app.as_deref()?.to_ascii_lowercase();
    let wants = |words: &[&str]| words.iter().any(|s| goal.contains(s));
    if is_pinta(window) && wants(&["black and white", "grayscale", "greyscale"]) {
        return Some(
            "Pinta: Ctrl+Shift+g applies Black and White. Ctrl+s saves in place only when requested. Check history and the document title.",
        );
    }
    match app.as_str() {
        "firefox" | "chromium" | "google-chrome" | "brave-browser"
            if wants(&["address", "navigate", "url", "https://"]) =>
        {
            Some(
                "Browser: Ctrl+l focuses the address bar. Check the destination before navigating.",
            )
        }
        "nautilus" | "org.gnome.nautilus" | "thunar"
            if wants(&["rename", "folder", "directory"]) =>
        {
            Some(
                "File manager: Ctrl+l edits location. F2 renames the selection. Verify the selected file first.",
            )
        }
        "kitty" | "alacritty" | "com.mitchellh.ghostty" | "foot" => Some(
            "Terminal: use the configured terminal paste shortcut. Ctrl+c can interrupt a process. Check the prompt and wait for confirmation before commands.",
        ),
        _ => None,
    }
}

// Expose only a known pair in its matching app. Each key still goes through
// the normal parser, policy, rate limit, gate and audit path.
pub(crate) fn shortcut_pair(window: &ActiveWindowInfo, goal: &str) -> Option<[&'static str; 2]> {
    let goal = goal.to_ascii_lowercase();
    if is_pinta(window)
        && hint(window, &goal).is_some()
        && window.window_id.is_some()
        && (goal.contains("and save in place") || goal.contains("and save it in place"))
        && !goal.contains("save as")
        && !goal.contains("don't save")
        && !goal.contains("not save")
        && !goal.contains("without")
        && !goal.contains("never")
    {
        return Some(["Ctrl+Shift+g", "Ctrl+s"]);
    }
    None
}

pub(crate) fn pair_tool(pair: [&str; 2]) -> ToolSpec {
    ToolSpec {
        name: "shortcut_pair".into(),
        description: format!(
            "Execute {} then {} in order on the same document. Use once only when both operations are explicitly requested. Inspect the next frame.",
            pair[0], pair[1]
        ),
        parameters: serde_json::json!({"type":"object","properties":{}}),
    }
}

pub(crate) fn same_document(old: &ActiveWindowInfo, new: &ActiveWindowInfo) -> bool {
    if old.window_id != new.window_id || old.app != new.app || old.is_elevated != new.is_elevated {
        return false;
    }
    if old.title == new.title {
        return true;
    }
    // Pinta appends a single dirty marker to the filename after an edit.
    is_pinta(old)
        && is_pinta(new)
        && old.title.as_deref().map(clean) == new.title.as_deref().map(clean)
}
fn clean(s: &str) -> &str {
    let filename = s.strip_suffix(" - Pinta").unwrap_or(s);
    filename.strip_suffix('*').unwrap_or(filename)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guarded_pair_is_app_and_document_scoped() {
        let w = ActiveWindowInfo {
            app: Some("dotnet".into()),
            title: Some("sample.png - Pinta".into()),
            window_id: Some("1".into()),
            ..Default::default()
        };
        assert!(shortcut_pair(&w, "grayscale and save in place").is_some());
        assert!(shortcut_pair(&w, "grayscale but don't save in place").is_none());
        assert!(shortcut_pair(&w, "grayscale and save as new file").is_none());
        let mut next = w.clone();
        next.title = Some("sample.png* - Pinta".into());
        assert!(same_document(&w, &next));
        next.title = Some("another.png* - Pinta".into());
        assert!(!same_document(&w, &next));
        next.title = Some("Save As".into());
        assert!(!same_document(&w, &next));
        next.title = w.title.clone();
        next.window_id = Some("2".into());
        assert!(!same_document(&w, &next));
    }
}
