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
    Annotate {
        kind: String,
        x: f64,
        y: f64,
        w: Option<f64>,
        h: Option<f64>,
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
    /// Short human-readable summary safe for logs/captions (never logs typed text verbatim
    /// beyond a compact length, or masks long text).
    pub fn summary(&self) -> String {
        match self {
            ProposedAction::Click {
                x,
                y,
                button,
                clicks,
                target_label,
            } => {
                let lbl = target_label.as_deref().unwrap_or("");
                if lbl.is_empty() {
                    format!("{button:?} x{clicks} at ({:.0}, {:.0})", x, y)
                } else {
                    format!("{button:?} x{clicks} '{lbl}' at ({:.0}, {:.0})", x, y)
                }
            }
            ProposedAction::Move { x, y } => format!("Move to ({:.0}, {:.0})", x, y),
            ProposedAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                ..
            } => format!(
                "Drag ({:.0},{:.0}) -> ({:.0},{:.0})",
                from_x, from_y, to_x, to_y
            ),
            ProposedAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => format!("Scroll ({delta_x},{delta_y}) at ({:.0}, {:.0})", x, y),
            ProposedAction::TypeText { text } => {
                format!("Type {} char(s)", text.chars().count())
            }
            ProposedAction::PressKey { combo } => format!("Key '{combo}'"),
            ProposedAction::Wait { ms } => format!("Wait {ms} ms"),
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
            } => {
                let (nx, ny) = map_pt(x, y);
                ProposedAction::Click {
                    x: nx,
                    y: ny,
                    button,
                    clicks,
                    target_label,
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
            ProposedAction::Annotate {
                kind,
                x,
                y,
                w,
                h,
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
                ProposedAction::Annotate {
                    kind,
                    x: nx,
                    y: ny,
                    w: nw,
                    h: nh,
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
            Ok(ProposedAction::Click {
                x: req_coord(args, "x")?,
                y: req_coord(args, "y")?,
                button,
                clicks,
                target_label: opt_str(args, "target_label"),
            })
        }
        "double_click" => Ok(ProposedAction::Click {
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            button: MouseButton::Left,
            clicks: 2,
            target_label: opt_str(args, "target_label"),
        }),
        "right_click" => Ok(ProposedAction::Click {
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            button: MouseButton::Right,
            clicks: 1,
            target_label: opt_str(args, "target_label"),
        }),
        "move_mouse" => Ok(ProposedAction::Move {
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
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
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
        "type_text" => Ok(ProposedAction::TypeText {
            text: req_str(args, "text")?,
        }),
        "press_key" => Ok(ProposedAction::PressKey {
            combo: req_str(args, "combo")?,
        }),
        "wait" => {
            let ms = args
                .get("ms")
                .and_then(Value::as_u64)
                .unwrap_or(500)
                .min(10_000);
            Ok(ProposedAction::Wait { ms })
        }
        "annotate" => Ok(ProposedAction::Annotate {
            kind: opt_str(args, "kind").unwrap_or_else(|| "box".into()),
            x: req_coord(args, "x")?,
            y: req_coord(args, "y")?,
            w: opt_coord(args, "w")?,
            h: opt_coord(args, "h")?,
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
