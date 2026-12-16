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

/// Snapshot of the focused window's accessible controls (best-effort; returns empty
/// when AT-SPI2 is disabled or unreachable).
pub fn snapshot_active_a11y(max_nodes: usize) -> Vec<A11yNode> {
    query_atspi(max_nodes).unwrap_or_default()
}

fn query_atspi(max_nodes: usize) -> Result<Vec<A11yNode>, zbus::Error> {
    let session = Connection::session()?;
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

    let a11y_conn = zbus::blocking::connection::Builder::address(addr.as_str())?.build()?;
    let children_msg = a11y_conn.call_method(
        Some("org.a11y.atspi.Registry"),
        "/org/a11y/atspi/accessible/root",
        Some("org.a11y.atspi.Accessible"),
        "GetChildren",
        &(),
    )?;
    let apps: Vec<(String, OwnedObjectPath)> = children_msg.body().deserialize()?;

    let mut out = Vec::new();
    for (bus_name, path) in apps.into_iter().take(16) {
        if out.len() >= max_nodes {
            break;
        }
        walk_node(&a11y_conn, &bus_name, path.as_str(), 0, max_nodes, &mut out);
    }
    Ok(out)
}

fn walk_node(
    conn: &Connection,
    bus_name: &str,
    path: &str,
    depth: usize,
    max_nodes: usize,
    out: &mut Vec<A11yNode>,
) {
    if depth > 6 || out.len() >= max_nodes {
        return;
    }
    let Ok(dest) = BusName::try_from(bus_name) else {
        return;
    };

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

    // AT-SPI2 StateSet: bit 11 = FOCUSED, bit 21 = SHOWING, bit 24 = VISIBLE.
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
    let focused = (s0 & (1 << 11)) != 0;
    let showing = states.is_empty() || (s0 & (1 << 21)) != 0 || depth <= 1;
    if !showing {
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

    let role_lc = role_name.to_ascii_lowercase();
    let is_password = role_lc.contains("password");

    if let Some((x, y, w, h)) = extents
        && w > 0
        && h > 0
        && (!name.trim().is_empty() || is_password || focused)
    {
        let id = format!("a11y_{}", out.len() + 1);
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

    if depth < 6 && out.len() < max_nodes {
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
            if out.len() >= max_nodes {
                break;
            }
            walk_node(conn, &cb, cp.as_str(), depth + 1, max_nodes, out);
        }
    }
}
