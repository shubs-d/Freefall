//! Deterministic action risk classification and authorization boundary.

use crate::action::ProposedAction;
use freefall_types::RiskClass;
use freefall_types::geometry::{CapturePx, Rect};
use serde::{Deserialize, Serialize};

/// Context about the currently focused desktop state when evaluating an action.
#[derive(Debug, Clone, Default)]
pub struct ActionContext {
    pub focused_app: Option<String>,
    pub focused_title: Option<String>,
    /// Set by AT-SPI2 / UIA when the focused UI control is a password / credential input.
    pub focused_is_password_field: bool,
    /// Set on Windows when the foreground window belongs to an elevated (UIPI) process.
    pub focused_is_elevated: bool,
    /// Screen regions owned by Freefall itself (confirm cards, Stop button) that
    /// the agent is never allowed to click or drag into.
    pub protected_rects: Vec<Rect<CapturePx>>,
}

/// A shortcut rule ingested from the active EnvironmentProfile (never modifiable by the model).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestrictedShortcutRule {
    pub keys: String,
    pub reason: String,
    /// `true` = deny immediately; `false` = pause and require explicit user confirmation.
    pub deny: bool,
}

/// Normalizes a shortcut combo into a canonical lowercase form with sorted modifiers
/// (`SUPER+CTRL+L`, `Ctrl+Super+l`, `Meta+Control+L` -> `"ctrl+super+l"`).
pub fn normalize_shortcut_combo(combo: &str) -> String {
    let mut mods = std::collections::BTreeSet::new();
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

/// User-configurable policy rules (loaded from `Config.safety`; never modifiable by the model).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PolicyRules {
    /// Requirement R6 Guide Mode: blocks all mutating input (`Click`, `TypeText`, `PressKey`, `Drag`).
    pub guide_mode: bool,
    /// Optional explicit allowlist of app names/substrings (empty = allow all non-denied apps).
    pub allow_apps: Vec<String>,
    /// Additional user-configured deny-listed app/site substrings.
    pub deny_apps: Vec<String>,
    /// Whether `web_fetch` / `web_search` is permitted by user config.
    pub allow_web_tools: bool,
    /// Restricted desktop shortcuts ingested from the active `EnvironmentProfile`.
    pub restricted_shortcuts: Vec<RestrictedShortcutRule>,
}

/// An action cleared by [`PolicyEngine`] (or confirmed by the physical user).
///
/// Fields are intentionally private so no external crate can forge one.
#[derive(Debug, Clone, PartialEq)]
pub struct AuthorizedAction {
    action: ProposedAction,
    risk: RiskClass,
    reason: String,
}

impl AuthorizedAction {
    pub fn action(&self) -> &ProposedAction {
        &self.action
    }

    pub fn risk(&self) -> RiskClass {
        self.risk
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// A sensitive action held for explicit user confirmation.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingConfirmation {
    pub proposal: ProposedAction,
    pub risk: RiskClass,
    pub reason: String,
}

impl PendingConfirmation {
    /// Only an explicit physical user approval (`confirmed_by_user == true`)
    /// converts a pending confirmation into an [`AuthorizedAction`].
    pub fn approve(self, confirmed_by_user: bool) -> Option<AuthorizedAction> {
        if confirmed_by_user {
            Some(AuthorizedAction {
                action: self.proposal,
                risk: self.risk,
                reason: format!("user confirmed: {}", self.reason),
            })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PolicyOutcome {
    Allow(AuthorizedAction),
    NeedsConfirmation(PendingConfirmation),
    HandOff { reason: String },
    Deny { reason: String },
}

const DENY_APP_KEYWORDS: &[&str] = &[
    "keepass",
    "1password",
    "bitwarden",
    "lastpass",
    "proton pass",
    "polkit",
    "pkexec",
    "pinentry",
    "gnome-keyring",
    "kwallet",
    "seahorse",
];

const DENY_TITLE_KEYWORDS: &[&str] = &[
    "password",
    "passphrase",
    "two-factor",
    "2fa",
    "verification code",
    "unlock keyring",
    "authenticate",
    "authentication required",
    "sudo",
    "uac",
    "secure desktop",
    "online banking",
    "captcha",
    "verify you are human",
];

const TERMINAL_KEYWORDS: &[&str] = &[
    "terminal",
    "xterm",
    "foot",
    "alacritty",
    "kitty",
    "ghostty",
    "konsole",
    "gnome-terminal",
    "wezterm",
    "terminator",
    "urxvt",
    "st",
    "bash",
    "zsh",
    "fish",
    "powershell",
    "cmd.exe",
];

const SENSITIVE_BUTTON_VERBS: &[&str] = &[
    "send",
    "delete",
    "remove",
    "erase",
    "purchase",
    "buy",
    "pay",
    "checkout",
    "transfer",
    "install",
    "uninstall",
    "format",
    "shutdown",
    "reboot",
    "publish",
    "post",
    "submit order",
    "confirm payment",
];

/// Deterministic policy engine.
#[derive(Debug, Default, Clone)]
pub struct PolicyEngine {
    rules: PolicyRules,
}

impl PolicyEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_rules(rules: PolicyRules) -> Self {
        Self { rules }
    }

    pub fn rules(&self) -> &PolicyRules {
        &self.rules
    }

    pub fn evaluate(&self, action: ProposedAction, ctx: &ActionContext) -> PolicyOutcome {
        let app_lc = ctx
            .focused_app
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        let title_lc = ctx
            .focused_title
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();

        // 0. Web tools gate (Requirement R7 & Section 6).
        if matches!(action, ProposedAction::WebFetch { .. }) {
            if !self.rules.allow_web_tools {
                return PolicyOutcome::Deny {
                    reason: "web_fetch is disabled (`egress.allow_web_tools = false`)".into(),
                };
            }
            return PolicyOutcome::Allow(AuthorizedAction {
                action,
                risk: RiskClass::ReadOnly,
                reason: "opt-in web lookup permitted".into(),
            });
        }

        // 1. ReadOnly actions are always allowed.
        if matches!(
            action,
            ProposedAction::Wait { .. }
                | ProposedAction::Zoom { .. }
                | ProposedAction::ReadScreen
                | ProposedAction::RememberAppNote { .. }
                | ProposedAction::Annotate { .. }
                | ProposedAction::Say { .. }
                | ProposedAction::AskUser { .. }
                | ProposedAction::Done { .. }
                | ProposedAction::Fail { .. }
        ) {
            return PolicyOutcome::Allow(AuthorizedAction {
                action,
                risk: RiskClass::ReadOnly,
                reason: "read-only / narration / perception action".into(),
            });
        }

        // 2. Guide Mode enforcement (Requirement R6): point and explain, never click or type.
        if self.rules.guide_mode
            && matches!(
                action,
                ProposedAction::Click { .. }
                    | ProposedAction::Drag { .. }
                    | ProposedAction::TypeText { .. }
                    | ProposedAction::PressKey { .. }
                    | ProposedAction::WorkspaceFile { .. }
                    | ProposedAction::OpenApp { .. }
                    | ProposedAction::FocusWindow { .. }
            )
        {
            return PolicyOutcome::Deny {
                reason: "Guide mode is active: draw annotations (`annotate`) and narrate (`say`) instead of clicking or typing".into(),
            };
        }

        // 3. Elevated UIPI / Password field / Credential / CAPTCHA handoff (Section 4.10 & Section 6).
        if ctx.focused_is_elevated {
            return PolicyOutcome::HandOff {
                reason: "foreground window is elevated (Administrator / UIPI boundary)".into(),
            };
        }
        if ctx.focused_is_password_field {
            return PolicyOutcome::HandOff {
                reason: "focused control is a password / secure credential field".into(),
            };
        }
        if let Some(kw) = DENY_APP_KEYWORDS.iter().find(|&&k| app_lc.contains(k)) {
            return PolicyOutcome::HandOff {
                reason: format!("focused app matched protected keyword '{kw}'"),
            };
        }
        if let Some(kw) = DENY_TITLE_KEYWORDS.iter().find(|&&k| title_lc.contains(k)) {
            return PolicyOutcome::HandOff {
                reason: format!("focused window title matched protected context '{kw}'"),
            };
        }
        for user_deny in &self.rules.deny_apps {
            let d = user_deny.trim().to_ascii_lowercase();
            if !d.is_empty() && (app_lc.contains(&d) || title_lc.contains(&d)) {
                return PolicyOutcome::HandOff {
                    reason: format!("focused window matched user deny-list entry '{user_deny}'"),
                };
            }
        }
        if !self.rules.allow_apps.is_empty() && !app_lc.is_empty() {
            let permitted = self.rules.allow_apps.iter().any(|a| {
                let al = a.trim().to_ascii_lowercase();
                !al.is_empty() && (app_lc.contains(&al) || title_lc.contains(&al))
            });
            if !permitted {
                return PolicyOutcome::Deny {
                    reason: format!("focused app '{app_lc}' is not in configured allow_apps list"),
                };
            }
        }

        // 4. Protect Freefall's own UI from synthetic clicks/drags.
        if let Some((px, py)) = pointer_target(&action)
            && ctx.protected_rects.iter().any(|r| point_in_rect(px, py, r))
        {
            return PolicyOutcome::Deny {
                reason: "cannot target Freefall's own protected UI".into(),
            };
        }

        // 5. Sensitive checks.
        let in_terminal = TERMINAL_KEYWORDS
            .iter()
            .any(|&k| contains_word(&app_lc, k) || contains_word(&title_lc, k));

        match &action {
            ProposedAction::OpenApp { app } => {
                let target_lc = app.to_ascii_lowercase();
                if DENY_APP_KEYWORDS.iter().any(|&k| target_lc.contains(k)) {
                    return PolicyOutcome::Deny {
                        reason: format!("cannot launch protected application '{app}'"),
                    };
                }
                if TERMINAL_KEYWORDS
                    .iter()
                    .any(|&k| contains_word(&target_lc, k))
                {
                    let reason = format!("launching terminal/shell '{app}' requires confirmation");
                    return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                        proposal: action,
                        risk: RiskClass::Sensitive,
                        reason,
                    });
                }
            }
            ProposedAction::Click { target_label, .. }
            | ProposedAction::Drag { target_label, .. } => {
                if let Some(lbl) = target_label {
                    let lbl_lc = lbl.to_ascii_lowercase();
                    if let Some(verb) = SENSITIVE_BUTTON_VERBS
                        .iter()
                        .find(|&&v| contains_word(&lbl_lc, v))
                    {
                        let reason = format!("target '{lbl}' matched sensitive verb '{verb}'");
                        return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                            proposal: action,
                            risk: RiskClass::Sensitive,
                            reason,
                        });
                    }
                }
            }
            ProposedAction::TypeText { text } => {
                if in_terminal {
                    return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                        proposal: action,
                        risk: RiskClass::Sensitive,
                        reason: "typing into a terminal/shell requires confirmation".into(),
                    });
                }
                if text.len() > 2000 {
                    return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                        proposal: action,
                        risk: RiskClass::Sensitive,
                        reason: "bulk text entry (>2000 bytes) requires confirmation".into(),
                    });
                }
            }
            ProposedAction::PressKey { combo } => {
                let normalized = normalize_shortcut_combo(combo);
                if let Some(rule) = self
                    .rules
                    .restricted_shortcuts
                    .iter()
                    .find(|r| normalize_shortcut_combo(&r.keys) == normalized)
                {
                    if rule.deny {
                        return PolicyOutcome::Deny {
                            reason: format!(
                                "restricted shortcut '{combo}' blocked by environment policy: {}",
                                rule.reason
                            ),
                        };
                    }
                    let reason = format!(
                        "restricted shortcut '{combo}' requires confirmation: {}",
                        rule.reason
                    );
                    return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                        proposal: action,
                        risk: RiskClass::Sensitive,
                        reason,
                    });
                }
                let c = combo.to_ascii_lowercase();
                if in_terminal && (c == "return" || c == "enter") {
                    return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                        proposal: action,
                        risk: RiskClass::Sensitive,
                        reason: "executing a terminal command requires confirmation".into(),
                    });
                }
                if c.contains("shift+delete")
                    || c.contains("ctrl+alt+delete")
                    || (c.contains("ctrl+return")
                        && (title_lc.contains("mail") || title_lc.contains("compose")))
                {
                    let reason = format!("key combo '{combo}' is classified sensitive");
                    return PolicyOutcome::NeedsConfirmation(PendingConfirmation {
                        proposal: action,
                        risk: RiskClass::Sensitive,
                        reason,
                    });
                }
            }
            _ => {}
        }

        // 6. Default reversible action.
        PolicyOutcome::Allow(AuthorizedAction {
            action,
            risk: RiskClass::Reversible,
            reason: "reversible desktop action".into(),
        })
    }
}

fn pointer_target(action: &ProposedAction) -> Option<(f64, f64)> {
    match action {
        ProposedAction::Click { x, y, .. }
        | ProposedAction::Move { x, y }
        | ProposedAction::Scroll { x, y, .. } => Some((*x, *y)),
        ProposedAction::Drag { to_x, to_y, .. } => Some((*to_x, *to_y)),
        _ => None,
    }
}

fn point_in_rect(x: f64, y: f64, r: &Rect<CapturePx>) -> bool {
    x >= r.x as f64
        && y >= r.y as f64
        && x < (r.x + i64::from(r.w)) as f64
        && y < (r.y + i64::from(r.h)) as f64
}

fn contains_word(haystack: &str, word: &str) -> bool {
    if haystack == word {
        return true;
    }
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == word)
        || (word.contains(' ') && haystack.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{MouseButton, parse_tool_call};

    #[test]
    fn parses_valid_and_rejects_bad_tool_calls() {
        let click = parse_tool_call(
            "click",
            &serde_json::json!({"x": 100, "y": 200, "target_label": "Save Draft"}),
        )
        .expect("click");
        assert!(matches!(
            click,
            ProposedAction::Click {
                button: MouseButton::Left,
                clicks: 1,
                ..
            }
        ));
        // Label-only click for a11y/OCR grounder is valid:
        assert!(parse_tool_call("click", &serde_json::json!({"target_label": "Submit"})).is_ok());
        assert!(parse_tool_call("unknown", &serde_json::json!({})).is_err());
        assert!(parse_tool_call("click", &serde_json::json!({"x": -5, "y": 10})).is_err());
        assert!(parse_tool_call("click", &serde_json::json!({})).is_err());
    }

    #[test]
    fn enforces_protected_rects_and_credential_handoff() {
        let engine = PolicyEngine::new();
        let ctx = ActionContext {
            focused_app: Some("KeePassXC".into()),
            focused_title: Some("Unlock Database".into()),
            ..ActionContext::default()
        };
        let click = ProposedAction::Click {
            x: 50.0,
            y: 50.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: None,
            element_id: None,
        };
        assert!(matches!(
            engine.evaluate(click.clone(), &ctx),
            PolicyOutcome::HandOff { .. }
        ));

        let pw_ctx = ActionContext {
            focused_app: Some("firefox".into()),
            focused_title: Some("Sign In".into()),
            focused_is_password_field: true,
            ..ActionContext::default()
        };
        assert!(matches!(
            engine.evaluate(click.clone(), &pw_ctx),
            PolicyOutcome::HandOff { .. }
        ));

        let self_ctx = ActionContext {
            focused_app: Some("notes".into()),
            focused_title: Some("Notes".into()),
            protected_rects: vec![Rect::new(0, 0, 120, 80)],
            ..ActionContext::default()
        };
        assert!(matches!(
            engine.evaluate(click, &self_ctx),
            PolicyOutcome::Deny { .. }
        ));
    }

    #[test]
    fn guide_mode_blocks_mutating_actions_and_allows_annotations() {
        let guide = PolicyEngine::with_rules(PolicyRules {
            guide_mode: true,
            ..PolicyRules::default()
        });
        let ctx = ActionContext::default();

        let click = ProposedAction::Click {
            x: 100.0,
            y: 100.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: Some("Crop".into()),
            element_id: None,
        };
        assert!(matches!(
            guide.evaluate(click, &ctx),
            PolicyOutcome::Deny { .. }
        ));

        let arrow = ProposedAction::Annotate {
            kind: "arrow".into(),
            x: 60.0,
            y: 60.0,
            w: None,
            h: None,
            to_x: Some(100.0),
            to_y: Some(100.0),
            radius: None,
            label: Some("Click Crop".into()),
        };
        assert!(matches!(
            guide.evaluate(arrow, &ctx),
            PolicyOutcome::Allow(_)
        ));
    }

    #[test]
    fn requires_confirmation_for_send_and_terminal_input() {
        let engine = PolicyEngine::new();
        let email_ctx = ActionContext {
            focused_app: Some("email".into()),
            focused_title: Some("Compose Email".into()),
            ..ActionContext::default()
        };

        let save_draft = ProposedAction::Click {
            x: 100.0,
            y: 200.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: Some("Save Draft".into()),
            element_id: None,
        };
        assert!(matches!(
            engine.evaluate(save_draft, &email_ctx),
            PolicyOutcome::Allow(_)
        ));

        let send_btn = ProposedAction::Click {
            x: 220.0,
            y: 200.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: Some("Send Email".into()),
            element_id: None,
        };
        match engine.evaluate(send_btn, &email_ctx) {
            PolicyOutcome::NeedsConfirmation(pending) => {
                assert!(pending.clone().approve(false).is_none());
                let auth = pending.approve(true).expect("approved");
                assert_eq!(auth.risk(), RiskClass::Sensitive);
            }
            other => panic!("expected confirmation, got {other:?}"),
        }

        let term_ctx = ActionContext {
            focused_app: Some("foot".into()),
            focused_title: Some("bash".into()),
            ..ActionContext::default()
        };
        let type_cmd = ProposedAction::TypeText {
            text: "rm -rf /tmp/foo".into(),
        };
        assert!(matches!(
            engine.evaluate(type_cmd, &term_ctx),
            PolicyOutcome::NeedsConfirmation(_)
        ));
    }

    #[test]
    fn blocks_and_confirms_omarchy_restricted_shortcuts_case_insensitively() {
        let rules = PolicyRules {
            restricted_shortcuts: vec![
                RestrictedShortcutRule {
                    keys: "Super+Ctrl+L".into(),
                    reason: "Locks the desktop session".into(),
                    deny: true,
                },
                RestrictedShortcutRule {
                    keys: "Ctrl+Alt+Delete".into(),
                    reason: "Closes all open windows".into(),
                    deny: true,
                },
                RestrictedShortcutRule {
                    keys: "Super+Escape".into(),
                    reason: "Opens Omarchy power menu".into(),
                    deny: false,
                },
                RestrictedShortcutRule {
                    keys: "Super+Shift+/".into(),
                    reason: "Opens password manager".into(),
                    deny: true,
                },
            ],
            ..PolicyRules::default()
        };
        let engine = PolicyEngine::with_rules(rules);
        let ctx = ActionContext::default();

        // Case-insensitive and modifier-order-independent match: SUPER+CTRL+L == Ctrl+Super+l
        assert!(matches!(
            engine.evaluate(
                ProposedAction::PressKey {
                    combo: "SUPER+CTRL+L".into()
                },
                &ctx
            ),
            PolicyOutcome::Deny { .. }
        ));
        assert!(matches!(
            engine.evaluate(
                ProposedAction::PressKey {
                    combo: "ctrl+meta+l".into()
                },
                &ctx
            ),
            PolicyOutcome::Deny { .. }
        ));
        assert!(matches!(
            engine.evaluate(
                ProposedAction::PressKey {
                    combo: "Ctrl+Alt+Del".into()
                },
                &ctx
            ),
            PolicyOutcome::Deny { .. }
        ));
        assert!(matches!(
            engine.evaluate(
                ProposedAction::PressKey {
                    combo: "super+esc".into()
                },
                &ctx
            ),
            PolicyOutcome::NeedsConfirmation(_)
        ));
        assert!(matches!(
            engine.evaluate(
                ProposedAction::PressKey {
                    combo: "Shift+Super+Slash".into()
                },
                &ctx
            ),
            PolicyOutcome::Deny { .. }
        ));
        // Normal shortcut remains allowed
        assert!(matches!(
            engine.evaluate(
                ProposedAction::PressKey {
                    combo: "Super+W".into()
                },
                &ctx
            ),
            PolicyOutcome::Allow(_)
        ));
    }
}
