//! Proposed action vocabulary and strict JSON tool-call parser.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action")]
pub enum ProposedAction {
    Click {
        x: f64,
        y: f64,
        button: MouseButton,
        clicks: u8,
        target_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element_id: Option<String>,
    },
    Move {
        x: f64,
        y: f64,
    },
    Drag {
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        target_label: Option<String>,
    },
    Scroll {
        x: f64,
        y: f64,
        delta_x: i32,
        delta_y: i32,
    },
    TypeText {
        text: String,
    },
    PressKey {
        combo: String,
    },
    Wait {
        ms: u64,
    },
    Zoom {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    ReadScreen,
    WorkspaceFile {
        operation: String,
    },
    OpenApp {
        app: String,
    },
    FocusWindow {
        target: String,
    },
    RememberAppNote {
        app: String,
        note: String,
    },
    WebFetch {
        url: String,
    },
    Annotate {
        kind: String,
        x: f64,
        y: f64,
        w: Option<f64>,
        h: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_x: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
        label: Option<String>,
    },
    Say {
        text: String,
    },
    AskUser {
        question: String,
    },
    Done {
        summary: String,
    },
    Fail {
        reason: String,
    },
}

impl ProposedAction {
    /// Short human-readable summary safe for logs/captions (never logs typed text verbatim).
    pub fn summary(&self) -> String {
        match self {
            ProposedAction::Click {
                x,
                y,
                button,
                clicks,
                target_label,
                ..
            } => {
                let lbl = target_label.as_deref().unwrap_or("");
                if lbl.is_empty() {
                    format!("{button:?} x{clicks} at ({x:.0}, {y:.0})")
                } else {
                    format!("{button:?} x{clicks} '{lbl}' at ({x:.0}, {y:.0})")
                }
            }
            ProposedAction::Move { x, y } => format!("Move to ({x:.0}, {y:.0})"),
            ProposedAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                ..
            } => format!("Drag ({from_x:.0},{from_y:.0}) -> ({to_x:.0},{to_y:.0})"),
            ProposedAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => format!("Scroll ({delta_x},{delta_y}) at ({x:.0}, {y:.0})"),
            ProposedAction::TypeText { text } => {
                format!("Type {} char(s)", text.chars().count())
            }
            ProposedAction::PressKey { combo } => format!("Key '{combo}'"),
            ProposedAction::Wait { ms } => format!("Wait {ms} ms"),
            ProposedAction::Zoom { x, y, w, h } => {
                format!("Zoom ({x:.0},{y:.0} {w:.0}x{h:.0})")
            }
            ProposedAction::ReadScreen => "Read screen (a11y + OCR)".into(),
            ProposedAction::WorkspaceFile { operation } => format!("Workflow file: {operation}"),
            ProposedAction::OpenApp { app } => format!("Open app '{app}'"),
            ProposedAction::FocusWindow { target } => format!("Focus window '{target}'"),
            ProposedAction::RememberAppNote { app, .. } => format!("Save app note for '{app}'"),
            ProposedAction::WebFetch { url } => format!("Web fetch '{url}'"),
            ProposedAction::Annotate { kind, label, .. } => {
                format!("Annotate {kind}: {}", label.as_deref().unwrap_or(""))
            }
            ProposedAction::Say { text } => format!("Say: {text}"),
            ProposedAction::AskUser { question } => format!("Ask user: {question}"),
            ProposedAction::Done { summary } => format!("Done: {summary}"),
            ProposedAction::Fail { reason } => format!("Fail: {reason}"),
        }
    }

    /// Map pointer coordinates (e.g. from `ModelPx` to `CapturePx`).
    pub fn map_coords(&self, mut map_pt: impl FnMut(f64, f64) -> (f64, f64)) -> Self {
        match self.clone() {
            ProposedAction::Click {
                x,
                y,
                button,
                clicks,
                target_label,
                element_id,
            } => {
                let (nx, ny) = map_pt(x, y);
                ProposedAction::Click {
                    x: nx,
                    y: ny,
                    button,
                    clicks,
                    target_label,
                    element_id,
                }
            }
            ProposedAction::Move { x, y } => {
                let (nx, ny) = map_pt(x, y);
                ProposedAction::Move { x: nx, y: ny }
            }
            ProposedAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                target_label,
            } => {
                let (fx, fy) = map_pt(from_x, from_y);
                let (tx, ty) = map_pt(to_x, to_y);
                ProposedAction::Drag {
                    from_x: fx,
                    from_y: fy,
                    to_x: tx,
                    to_y: ty,
                    target_label,
                }
            }
            ProposedAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                let (nx, ny) = map_pt(x, y);
                ProposedAction::Scroll {
                    x: nx,
                    y: ny,
                    delta_x,
                    delta_y,
                }
            }
            ProposedAction::Zoom { x, y, w, h } => {
                let (nx, ny) = map_pt(x, y);
                let (x2, y2) = map_pt(x + w, y + h);
                ProposedAction::Zoom {
                    x: nx,
                    y: ny,
                    w: (x2 - nx).abs().max(16.0),
                    h: (y2 - ny).abs().max(16.0),
                }
            }
            ProposedAction::Annotate {
                kind,
                x,
                y,
                w,
                h,
                to_x,
                to_y,
                radius,
                label,
            } => {
                let (nx, ny) = map_pt(x, y);
                let (nw, nh) = match (w, h) {
                    (Some(wv), Some(hv)) => {
                        let (x2, y2) = map_pt(x + wv, y + hv);
                        (Some((x2 - nx).abs()), Some((y2 - ny).abs()))
                    }
                    other => other,
                };
                let (ntx, nty) = match (to_x, to_y) {
                    (Some(tx), Some(ty)) => {
                        let (mx, my) = map_pt(tx, ty);
                        (Some(mx), Some(my))
                    }
                    other => other,
                };
                let nrad = radius.map(|r| {
                    let (rx, _) = map_pt(x + r, y);
                    (rx - nx).abs().max(6.0)
                });
                ProposedAction::Annotate {
                    kind,
                    x: nx,
                    y: ny,
                    w: nw,
                    h: nh,
                    to_x: ntx,
                    to_y: nty,
                    radius: nrad,
                    label,
                }
            }
            other => other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionParseError {
    #[error("unknown tool '{0}'")]
    UnknownTool(String),
    #[error("missing or invalid field '{0}'")]
    InvalidField(&'static str),
    #[error("non-finite or negative coordinate in field '{0}'")]
    BadCoordinate(&'static str),
}

fn req_coord(args: &Value, key: &'static str) -> Result<f64, ActionParseError> {
    let v = args
        .get(key)
        .and_then(Value::as_f64)
        .ok_or(ActionParseError::InvalidField(key))?;
    if !v.is_finite() || v < 0.0 {
        return Err(ActionParseError::BadCoordinate(key));
    }
    Ok(v)
}

fn opt_coord(args: &Value, key: &'static str) -> Result<Option<f64>, ActionParseError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let f = v.as_f64().ok_or(ActionParseError::InvalidField(key))?;
            if !f.is_finite() || f < 0.0 {
                return Err(ActionParseError::BadCoordinate(key));
            }
            Ok(Some(f))
        }
    }
}

fn req_str(args: &Value, key: &'static str) -> Result<String, ActionParseError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or(ActionParseError::InvalidField(key))
}

fn opt_str(args: &Value, key: &'static str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Parse a normalized tool call from a model into a [`ProposedAction`].
pub fn parse_tool_call(name: &str, args: &Value) -> Result<ProposedAction, ActionParseError> {
    match name {
        "click" => {
            let button = match args.get("button").and_then(Value::as_str) {
                None | Some("left") => MouseButton::Left,
                Some("right") => MouseButton::Right,
                Some("middle") => MouseButton::Middle,
                Some(_) => return Err(ActionParseError::InvalidField("button")),
            };
            let clicks = args
                .get("clicks")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 3) as u8;
            let target_label = opt_str(args, "target_label");
            let element_id = opt_str(args, "element_id");
            let (x, y) = match (opt_coord(args, "x")?, opt_coord(args, "y")?) {
                (Some(xv), Some(yv)) => (xv, yv),
                (None, None) if target_label.is_some() || element_id.is_some() => (0.0, 0.0),
                (None, _) => return Err(ActionParseError::InvalidField("x")),
                (_, None) => return Err(ActionParseError::InvalidField("y")),
            };
            Ok(ProposedAction::Click {
                x,
                y,
                button,
                clicks,
                target_label,
                element_id,
            })
        }
        "double_click" => Ok(ProposedAction::Click {
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            button: MouseButton::Left,
            clicks: 2,
            target_label: opt_str(args, "target_label"),
            element_id: opt_str(args, "element_id"),
        }),
        "right_click" => Ok(ProposedAction::Click {
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            button: MouseButton::Right,
            clicks: 1,
            target_label: opt_str(args, "target_label"),
            element_id: opt_str(args, "element_id"),
        }),
        "move_mouse" | "move" => Ok(ProposedAction::Move {
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
        }),
        "drag" => Ok(ProposedAction::Drag {
            from_x: req_coord(args, "from_x")?,
            from_y: req_coord(args, "from_y")?,
            to_x: req_coord(args, "to_x")?,
            to_y: req_coord(args, "to_y")?,
            target_label: opt_str(args, "target_label"),
        }),
        "scroll" => Ok(ProposedAction::Scroll {
            x: opt_coord(args, "x")?.unwrap_or(500.0),
            y: opt_coord(args, "y")?.unwrap_or(500.0),
            delta_x: args
                .get("delta_x")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .clamp(-20, 20) as i32,
            delta_y: args
                .get("delta_y")
                .and_then(Value::as_i64)
                .unwrap_or(-3)
                .clamp(-20, 20) as i32,
        }),
        "type_text" | "type" => Ok(ProposedAction::TypeText {
            text: req_str(args, "text")?,
        }),
        "press_key" | "key" => Ok(ProposedAction::PressKey {
            combo: req_str(args, "combo")?,
        }),
        "wait" | "wait_for_change" => {
            let ms = args
                .get("ms")
                .and_then(Value::as_u64)
                .unwrap_or(500)
                .min(10_000);
            Ok(ProposedAction::Wait { ms })
        }
        "zoom" => Ok(ProposedAction::Zoom {
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            w: opt_coord(args, "w")?.unwrap_or(320.0).max(16.0),
            h: opt_coord(args, "h")?.unwrap_or(200.0).max(16.0),
        }),
        "read_screen" => Ok(ProposedAction::ReadScreen),
        "open_app" => Ok(ProposedAction::OpenApp {
            app: req_str(args, "app")?,
        }),
        "focus_window" => Ok(ProposedAction::FocusWindow {
            target: req_str(args, "target")?,
        }),
        "remember_app_note" => Ok(ProposedAction::RememberAppNote {
            app: req_str(args, "app")?,
            note: req_str(args, "note")?,
        }),
        "web_fetch" | "web_search" => {
            let url = opt_str(args, "url")
                .or_else(|| opt_str(args, "query"))
                .ok_or(ActionParseError::InvalidField("url"))?;
            Ok(ProposedAction::WebFetch { url })
        }
        "annotate" => Ok(ProposedAction::Annotate {
            kind: opt_str(args, "kind").unwrap_or_else(|| "box".into()),
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            w: opt_coord(args, "w")?,
            h: opt_coord(args, "h")?,
            to_x: opt_coord(args, "to_x")?,
            to_y: opt_coord(args, "to_y")?,
            radius: opt_coord(args, "radius")?,
            label: opt_str(args, "label"),
        }),
        "say" => Ok(ProposedAction::Say {
            text: req_str(args, "text")?,
        }),
        "ask_user" => Ok(ProposedAction::AskUser {
            question: req_str(args, "question")?,
        }),
        "done" => Ok(ProposedAction::Done {
            summary: opt_str(args, "summary").unwrap_or_else(|| "Task complete".into()),
        }),
        "fail" => Ok(ProposedAction::Fail {
            reason: opt_str(args, "reason").unwrap_or_else(|| "Task failed".into()),
        }),
        other => Err(ActionParseError::UnknownTool(other.to_owned())),
    }
}
