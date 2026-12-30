//! Linux AT-SPI2 accessibility tree snapshot over D-Bus (`zbus`).
//!
//! Queries `org.a11y.Bus` on the session bus for the private AT-SPI2 bus address,
//! walks top-level active/focused window nodes up to a bounded depth/budget, and
//! extracts compact `{ id, role, name, x, y, w, h, focused, is_password }` entries
//! for hybrid grounding and secure password-field handoff.

use serde::{Deserialize, Serialize};
use zbus::blocking::Connection;
use zbus::names::BusName;
use zbus::zvariant::OwnedObjectPath;

/// Compact accessible element returned to the grounding stack and policy engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct A11yNode {
    pub id: String,
    pub role: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub focused: bool,
    /// Includes ambiguous, unlabeled GTK text boxes requiring handoff.
    pub is_password: bool,
}

impl A11yNode {
    pub fn center(&self) -> (f64, f64) {
        (
            f64::from(self.x) + f64::from(self.w) * 0.5,
            f64::from(self.y) + f64::from(self.h) * 0.5,
        )
    }
}

// AtspiStateType is a zero-based enumeration. FOCUSABLE is not FOCUSED.
const ACTIVE: u32 = 1 << 1;
const FOCUSED: u32 = 1 << 12;
const SHOWING: u32 = 1 << 25;
const VISIBLE: u32 = 1 << 30;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
const LIMIT: Duration = Duration::from_millis(100);

struct Request {
    max_nodes: usize,
    title: Option<String>,
    deadline: Instant,
    reply: mpsc::Sender<Vec<A11yNode>>,
}

pub fn snapshot_active_a11y(max_nodes: usize) -> Vec<A11yNode> {
    snapshot_for_window(max_nodes, None)
}

/// Bound both waiting time and worker count even if a toolkit stops responding.
pub fn snapshot_for_window(max_nodes: usize, title: Option<&str>) -> Vec<A11yNode> {
    static QUEUE: OnceLock<mpsc::SyncSender<Request>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Request>(1);
        std::thread::spawn(move || {
            for req in rx {
                if Instant::now() < req.deadline {
                    let nodes = query_atspi(&req).unwrap_or_default();
                    let _ = req.reply.send(nodes);
                }
            }
        });
        tx
    });
    let (reply, rx) = mpsc::channel();
    let deadline = Instant::now() + LIMIT;
    if queue
        .try_send(Request {
            max_nodes,
            title: title.map(str::to_owned),
            deadline,
            reply,
        })
        .is_err()
    {
        return Vec::new();
    }
    rx.recv_timeout(LIMIT).unwrap_or_default()
}

fn query_atspi(req: &Request) -> Result<Vec<A11yNode>, zbus::Error> {
    let session = zbus::blocking::connection::Builder::session()?
        .method_timeout(LIMIT)
        .build()?;
    let addr_msg = session.call_method(
        Some("org.a11y.Bus"),
        "/org/a11y/bus",
        Some("org.a11y.Bus"),
        "GetAddress",
        &(),
    )?;
    let addr: String = addr_msg.body().deserialize()?;
    if addr.trim().is_empty() {
        return Ok(Vec::new());
    }

    let a11y_conn = zbus::blocking::connection::Builder::address(addr.as_str())?
        .method_timeout(LIMIT)
        .build()?;
    let children_msg = a11y_conn.call_method(
        Some("org.a11y.atspi.Registry"),
        "/org/a11y/atspi/accessible/root",
        Some("org.a11y.atspi.Accessible"),
        "GetChildren",
        &(),
    )?;
    let apps: Vec<(String, OwnedObjectPath)> = children_msg.body().deserialize()?;

    let mut out = Vec::new();
    let mut remaining = 192;
    for (bus_name, path) in apps.into_iter().take(32) {
        if !out.is_empty() || remaining == 0 || Instant::now() >= req.deadline {
            break;
        }
        walk_node(
            &a11y_conn,
            &bus_name,
            path.as_str(),
            0,
            req,
            &mut remaining,
            &mut out,
        );
    }
    Ok(out)
}

fn relevant(depth: usize, state: u32) -> bool {
    match depth {
        0 => true,
        1 => state & ACTIVE != 0,
        _ => state & (SHOWING | VISIBLE) == SHOWING | VISIBLE || state & FOCUSED != 0,
    }
}

fn walk_node(
    conn: &Connection,
    bus_name: &str,
    path: &str,
    depth: usize,
    req: &Request,
    remaining: &mut usize,
    out: &mut Vec<A11yNode>,
) {
    if depth > 6 || out.len() >= req.max_nodes || *remaining == 0 || Instant::now() >= req.deadline
    {
        return;
    }
    *remaining -= 1;
    let Ok(dest) = BusName::try_from(bus_name) else {
        return;
    };

    if depth > 0 {
        let states: Vec<u32> = conn
            .call_method(
                Some(dest.clone()),
                path,
                Some("org.a11y.atspi.Accessible"),
                "GetState",
                &(),
            )
            .ok()
            .and_then(|m| m.body().deserialize().ok())
            .unwrap_or_default();
        let s0 = states.first().copied().unwrap_or(0);
        if !relevant(depth, s0) {
            return;
        }
        let focused = s0 & FOCUSED != 0;
        let role_name: String = conn
            .call_method(
                Some(dest.clone()),
                path,
                Some("org.a11y.atspi.Accessible"),
                "GetRoleName",
                &(),
            )
            .ok()
            .and_then(|m| m.body().deserialize().ok())
            .unwrap_or_default();

        let name: String = conn
            .call_method(
                Some(dest.clone()),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.a11y.atspi.Accessible", "Name"),
            )
            .ok()
            .and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedValue>().ok())
            .and_then(|v| String::try_from(v).ok())
            .unwrap_or_default();

        if depth == 1
            && req
                .title
                .as_deref()
                .is_some_and(|t| !t.is_empty() && t != name)
        {
            return;
        }
        // Component.GetExtents(0 = ATSPI_COORD_TYPE_SCREEN) -> (x, y, w, h)
        let extents: Option<(i32, i32, i32, i32)> = conn
            .call_method(
                Some(dest.clone()),
                path,
                Some("org.a11y.atspi.Component"),
                "GetExtents",
                &(0u32,),
            )
            .ok()
            .and_then(|m| m.body().deserialize().ok());

        // GTK 4 can expose PasswordEntry as an ordinary, unnamed "text box".
        // Do not read its value to infer the type. Hand off ambiguous inputs.
        let role_lc = role_name.to_ascii_lowercase();
        let is_password = role_lc.contains("password")
            || (focused
                && role_lc == "text box"
                && (name.to_ascii_lowercase().contains("password")
                    || (name.trim().is_empty()
                        && conn
                            .call_method(
                                Some(bus_name),
                                path,
                                Some("org.a11y.atspi.Accessible"),
                                "GetAttributes",
                                &(),
                            )
                            .ok()
                            .and_then(|m| {
                                m.body()
                                    .deserialize::<std::collections::HashMap<String, String>>()
                                    .ok()
                            })
                            .is_none_or(|attrs| {
                                attrs
                                    .get("toolkit")
                                    .is_some_and(|v| v.eq_ignore_ascii_case("gtk"))
                            }))));
        let extents = extents.filter(|&(_, _, w, h)| w > 0 && h > 0);
        if let Some((x, y, w, h)) =
            extents.or_else(|| (focused && is_password).then_some((0, 0, 1, 1)))
            && w > 0
            && h > 0
            && (!name.trim().is_empty() || is_password || focused)
        {
            let id = format!("{bus_name}{path}");
            out.push(A11yNode {
                id,
                role: role_name,
                name: name.trim().to_owned(),
                x,
                y,
                w,
                h,
                focused,
                is_password,
            });
        }
    }
    if depth < 6 && out.len() < req.max_nodes && Instant::now() < req.deadline {
        let children: Vec<(String, OwnedObjectPath)> = conn
            .call_method(
                Some(dest),
                path,
                Some("org.a11y.atspi.Accessible"),
                "GetChildren",
                &(),
            )
            .ok()
            .and_then(|m| m.body().deserialize().ok())
            .unwrap_or_default();
        for (cb, cp) in children.into_iter().take(24) {
            if out.len() >= req.max_nodes || *remaining == 0 || Instant::now() >= req.deadline {
                break;
            }
            walk_node(conn, &cb, cp.as_str(), depth + 1, req, remaining, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_inactive_and_hidden_controls() {
        assert!(!relevant(1, SHOWING | VISIBLE));
        assert!(relevant(1, ACTIVE));
        assert!(!relevant(2, (1 << 11) | (1 << 21)));
        assert!(relevant(2, 1 << 12));
        assert!(relevant(2, (1 << 25) | (1 << 30)));
        assert!(!relevant(2, SHOWING));
    }
}
