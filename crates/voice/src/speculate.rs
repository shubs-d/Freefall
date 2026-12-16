//! Requirement R3 ("Acts while you're still talking"): speculative safe intent prefetch
//! on partial transcripts, plus reconciliation on the final transcript.
//!
//! Only safe, reversible actions (`Scroll`, `OpenAppHint`, `FocusWindowHint`) can be
//! prefetched. Any utterance containing sensitive or destructive verbs (`send`, `delete`,
//! `remove`, `buy`, `pay`, `install`, `format`, `rm`, `sudo`, `close`, `quit`) is strictly
//! ineligible for speculation and waits for the final transcript + PolicyEngine review.

use freefall_policy::ProposedAction;

const UNSAFE_SPECULATION_WORDS: &[&str] = &[
    "delete",
    "remove",
    "erase",
    "send",
    "submit",
    "buy",
    "purchase",
    "pay",
    "checkout",
    "install",
    "uninstall",
    "format",
    "rm",
    "sudo",
    "shutdown",
    "reboot",
    "close",
    "quit",
    "kill",
    "don't",
    "dont",
    "not",
    "wait",
    "cancel",
    "stop",
];

#[derive(Debug, Clone, PartialEq)]
pub enum SpeculativeIntent {
    /// Safe scroll prefetch (`scroll down` / `scroll up`).
    Scroll { delta_y: i32 },
    /// Safe app-launch / spotlight prefetch (`open firefox`, `launch calculator`).
    OpenApp { app: String },
    /// Safe window-focus hint (`switch to terminal`, `focus browser`).
    FocusWindow { target: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReconcileDecision {
    /// Final transcript matches the speculated action — keep the head start!
    Keep,
    /// User revised their sentence mid-utterance — run a cheap compensating undo if available.
    Undo(Option<ProposedAction>),
}

/// Inspect a partial transcript and extract at most one safe speculative intent.
pub fn classify_partial_transcript(partial: &str) -> Option<SpeculativeIntent> {
    let lower = partial.trim().to_ascii_lowercase();
    if lower.len() < 7 {
        return None;
    }
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .filter(|s| !s.is_empty())
        .collect();

    if tokens.iter().any(|t| UNSAFE_SPECULATION_WORDS.contains(t)) {
        return None;
    }

    // 1. "scroll down" / "scroll up"
    for win in tokens.windows(2) {
        if win[0] == "scroll" {
            match win[1] {
                "down" => return Some(SpeculativeIntent::Scroll { delta_y: -4 }),
                "up" => return Some(SpeculativeIntent::Scroll { delta_y: 4 }),
                _ => {}
            }
        }
    }

    // 2. "open <app>" / "launch <app>" (require >= 3 chars for app name so partial word fragments aren't launched)
    if matches!(tokens.first().copied(), Some("open" | "launch"))
        && let Some(&app) = tokens.get(1)
        && app.len() >= 3
        && !matches!(app, "the" | "this" | "that" | "file" | "tab")
    {
        return Some(SpeculativeIntent::OpenApp {
            app: app.to_owned(),
        });
    }

    // 3. "switch to <target>" / "focus <target>"
    if tokens.starts_with(&["switch", "to"])
        && let Some(&target) = tokens.get(2)
        && target.len() >= 3
    {
        return Some(SpeculativeIntent::FocusWindow {
            target: target.to_owned(),
        });
    }
    if tokens.first().copied() == Some("focus")
        && let Some(&target) = tokens.get(1)
        && target.len() >= 3
    {
        return Some(SpeculativeIntent::FocusWindow {
            target: target.to_owned(),
        });
    }

    None
}

/// Reconcile an already-executed speculative action against the final transcript.
pub fn reconcile_with_final(
    speculated: &SpeculativeIntent,
    final_transcript: &str,
    cursor_xy: (f64, f64),
) -> ReconcileDecision {
    let final_lc = final_transcript.to_ascii_lowercase();
    let contradicted_by_negation = final_lc.contains("wait no")
        || final_lc.contains("actually ")
        || final_lc.contains("instead")
        || final_lc.contains("don't")
        || final_lc.contains("cancel");

    match speculated {
        SpeculativeIntent::Scroll { delta_y } => {
            let wants_down = final_lc.contains("scroll down");
            let wants_up = final_lc.contains("scroll up");
            let consistent = !contradicted_by_negation
                && ((*delta_y < 0 && wants_down && !wants_up)
                    || (*delta_y > 0 && wants_up && !wants_down));
            if consistent {
                ReconcileDecision::Keep
            } else {
                ReconcileDecision::Undo(Some(ProposedAction::Scroll {
                    x: cursor_xy.0,
                    y: cursor_xy.1,
                    delta_x: 0,
                    delta_y: -*delta_y,
                }))
            }
        }
        SpeculativeIntent::OpenApp { app } => {
            if !contradicted_by_negation && final_lc.contains(app.as_str()) {
                ReconcileDecision::Keep
            } else {
                ReconcileDecision::Undo(None)
            }
        }
        SpeculativeIntent::FocusWindow { target } => {
            if !contradicted_by_negation && final_lc.contains(target.as_str()) {
                ReconcileDecision::Keep
            } else {
                ReconcileDecision::Undo(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speculates_only_on_safe_reversible_partial_transcripts() {
        assert_eq!(
            classify_partial_transcript("scroll down a bit"),
            Some(SpeculativeIntent::Scroll { delta_y: -4 })
        );
        assert_eq!(
            classify_partial_transcript("open firefox and"),
            Some(SpeculativeIntent::OpenApp {
                app: "firefox".into()
            })
        );
        assert_eq!(
            classify_partial_transcript("switch to terminal"),
            Some(SpeculativeIntent::FocusWindow {
                target: "terminal".into()
            })
        );

        // Must refuse sensitive/destructive partials!
        assert_eq!(
            classify_partial_transcript("open firefox and delete all bookmarks"),
            None
        );
        assert_eq!(classify_partial_transcript("send the email now"), None);
    }

    #[test]
    fn reconciles_consistent_and_undoes_contradicted_scroll() {
        let spec = SpeculativeIntent::Scroll { delta_y: -4 };
        assert_eq!(
            reconcile_with_final(&spec, "scroll down to the footer", (500.0, 500.0)),
            ReconcileDecision::Keep
        );
        assert_eq!(
            reconcile_with_final(&spec, "scroll down wait no scroll up", (500.0, 500.0)),
            ReconcileDecision::Undo(Some(ProposedAction::Scroll {
                x: 500.0,
                y: 500.0,
                delta_x: 0,
                delta_y: 4,
            }))
        );
    }
}
