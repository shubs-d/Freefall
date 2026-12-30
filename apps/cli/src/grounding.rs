//! Pluggable hybrid grounding stack (Section 4.3):
//! 1. Accessibility tree match (AT-SPI2 on Linux / UI Automation on Windows)
//! 2. Local OCR word/phrase bounding-box match (Tesseract TSV)
//! 3. Planner coordinates (mapped through `CoordinateConvention` + `ImageMapping`)

use freefall_capture::{OcrWord, RawFrame, extract_ocr_words, find_ocr_target};
use freefall_policy::ProposedAction;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundableElement {
    pub id: String,
    pub role: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub focused: bool,
    pub is_password: bool,
}

impl GroundableElement {
    pub fn center(&self) -> (f64, f64) {
        (
            f64::from(self.x) + f64::from(self.w) * 0.5,
            f64::from(self.y) + f64::from(self.h) * 0.5,
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct HybridSnapshot {
    pub elements: Vec<GroundableElement>,
    pub ocr_words: Vec<OcrWord>,
}

impl HybridSnapshot {
    pub fn focused_is_password(&self) -> bool {
        self.elements.iter().any(|e| e.focused && e.is_password)
    }

    /// Combined plain text visible on screen (for prompt-injection scanning and `read_screen`).
    pub fn combined_text(&self, win_title: Option<&str>) -> String {
        let mut buf = String::new();
        if let Some(t) = win_title {
            buf.push_str(t);
            buf.push('\n');
        }
        for e in &self.elements {
            if !e.name.is_empty() {
                buf.push_str(&e.name);
                buf.push(' ');
            }
        }
        buf.push('\n');
        for w in &self.ocr_words {
            buf.push_str(&w.text);
            buf.push(' ');
        }
        buf
    }

    /// Format a compact summary for `read_screen` / hybrid context injection.
    pub fn format_compact(&self, max_items: usize) -> String {
        let mut lines = Vec::new();
        if !self.elements.is_empty() {
            lines.push("Accessible UI controls:".to_owned());
            for e in self.elements.iter().take(max_items) {
                let (cx, cy) = e.center();
                let focus_tag = if e.focused { " [FOCUSED]" } else { "" };
                let pw_tag = if e.is_password { " [PASSWORD]" } else { "" };
                lines.push(format!(
                    "  id={} role={} label={:?} center=({:.0},{:.0}){focus_tag}{pw_tag}",
                    e.id, e.role, e.name, cx, cy
                ));
            }
        }
        if !self.ocr_words.is_empty() {
            lines.push("OCR text boxes:".to_owned());
            for w in self.ocr_words.iter().take(max_items) {
                let (cx, cy) = w.center();
                lines.push(format!("  {:?} at ({:.0},{:.0})", w.text, cx, cy));
            }
        }
        if lines.is_empty() {
            "No accessibility or OCR elements detected on current screen.".to_owned()
        } else {
            lines.join("\n")
        }
    }
}

/// Capture platform accessibility snapshot + optional OCR on `raw`.
pub fn collect_hybrid_snapshot(
    raw: &RawFrame,
    include_ocr: bool,
    title: Option<&str>,
    isolated: bool,
) -> HybridSnapshot {
    let elements = if isolated {
        Vec::new()
    } else {
        collect_platform_a11y(64, title)
    };
    let ocr_words = if include_ocr {
        extract_ocr_words(raw, 55)
    } else {
        Vec::new()
    };
    HybridSnapshot {
        elements,
        ocr_words,
    }
}

#[cfg(target_os = "linux")]
fn collect_platform_a11y(max_nodes: usize, _title: Option<&str>) -> Vec<GroundableElement> {
    freefall_platform_linux::a11y::snapshot_for_window(max_nodes, _title)
        .into_iter()
        .map(|n| GroundableElement {
            id: n.id,
            role: n.role,
            name: n.name,
            x: n.x,
            y: n.y,
            w: n.w,
            h: n.h,
            focused: n.focused,
            is_password: n.is_password,
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn collect_platform_a11y(max_nodes: usize, _title: Option<&str>) -> Vec<GroundableElement> {
    freefall_platform_windows::a11y::snapshot_active_a11y(max_nodes)
        .into_iter()
        .map(|n| GroundableElement {
            id: n.id,
            role: n.role,
            name: n.name,
            x: n.x,
            y: n.y,
            w: n.w,
            h: n.h,
            focused: n.focused,
            is_password: n.is_password,
        })
        .collect()
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn collect_platform_a11y(_max_nodes: usize, _title: Option<&str>) -> Vec<GroundableElement> {
    Vec::new()
}

/// Refine a coordinate-mapped [`ProposedAction`] through the grounding stack:
/// 1. Exact `element_id` match in accessibility tree
/// 2. Accessibility label match when `(x, y) == (0, 0)` or within 90 px of an accessible button
/// 3. OCR phrase match when `(x, y) == (0, 0)` and `target_label` is provided
/// 4. Planner's own mapped coordinates
pub fn ground_action(
    action: ProposedAction,
    snap: &HybridSnapshot,
) -> (ProposedAction, &'static str) {
    let ProposedAction::Click {
        x,
        y,
        button,
        clicks,
        target_label,
        element_id,
    } = action
    else {
        return (action, "planner");
    };

    // 1. Explicit accessibility element_id.
    if let Some(ref eid) = element_id
        && let Some(node) = snap.elements.iter().find(|e| e.id == *eid)
    {
        let (gx, gy) = node.center();
        return (
            ProposedAction::Click {
                x: gx,
                y: gy,
                button,
                clicks,
                target_label: target_label.or_else(|| Some(node.name.clone())),
                element_id,
            },
            "a11y_id",
        );
    }

    let coords_missing = x <= 1.0 && y <= 1.0;

    // 2. Accessibility label match.
    if let Some(ref lbl) = target_label {
        let q = lbl.trim().to_ascii_lowercase();
        if !q.is_empty() {
            let best_a11y = snap.elements.iter().find(|e| {
                let en = e.name.to_ascii_lowercase();
                if en.is_empty() {
                    return false;
                }
                let label_match = en == q || en.contains(&q);
                if !label_match {
                    return false;
                }
                if coords_missing {
                    true
                } else {
                    let (cx, cy) = e.center();
                    ((cx - x).powi(2) + (cy - y).powi(2)).sqrt() <= 96.0
                }
            });
            if let Some(node) = best_a11y {
                let (gx, gy) = node.center();
                return (
                    ProposedAction::Click {
                        x: gx,
                        y: gy,
                        button,
                        clicks,
                        target_label,
                        element_id,
                    },
                    "a11y_label",
                );
            }

            // 3. OCR fallback when planner gave label without explicit coordinates.
            if coords_missing && let Some((ox, oy)) = find_ocr_target(&snap.ocr_words, lbl) {
                return (
                    ProposedAction::Click {
                        x: ox,
                        y: oy,
                        button,
                        clicks,
                        target_label,
                        element_id,
                    },
                    "ocr",
                );
            }
        }
    }

    (
        ProposedAction::Click {
            x,
            y,
            button,
            clicks,
            target_label,
            element_id,
        },
        "planner",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_policy::MouseButton;

    #[test]
    fn grounder_prefers_a11y_then_ocr_then_planner() {
        let snap = HybridSnapshot {
            elements: vec![GroundableElement {
                id: "a11y_1".into(),
                role: "push button".into(),
                name: "Save Draft".into(),
                x: 100,
                y: 200,
                w: 80,
                h: 30,
                focused: false,
                is_password: false,
            }],
            ocr_words: vec![OcrWord {
                text: "Export".into(),
                x: 400,
                y: 300,
                w: 60,
                h: 20,
                conf: 92,
            }],
        };

        // 1. A11y label snap (snaps slight planner offset (130, 210) onto exact button center (140, 215))
        let (grounded, src) = ground_action(
            ProposedAction::Click {
                x: 130.0,
                y: 210.0,
                button: MouseButton::Left,
                clicks: 1,
                target_label: Some("Save Draft".into()),
                element_id: None,
            },
            &snap,
        );
        assert_eq!(src, "a11y_label");
        assert!(matches!(grounded, ProposedAction::Click { x, y, .. } if x == 140.0 && y == 215.0));

        // 2. OCR label resolution when x=0, y=0
        let (ocr_grounded, src2) = ground_action(
            ProposedAction::Click {
                x: 0.0,
                y: 0.0,
                button: MouseButton::Left,
                clicks: 1,
                target_label: Some("Export".into()),
                element_id: None,
            },
            &snap,
        );
        assert_eq!(src2, "ocr");
        assert!(
            matches!(ocr_grounded, ProposedAction::Click { x, y, .. } if x == 430.0 && y == 310.0)
        );
    }
}
