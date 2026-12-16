//! Windows UI Automation (`IUIAutomation`) accessibility snapshot & password-field detector.

use serde::{Deserialize, Serialize};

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

#[cfg(target_os = "windows")]
pub fn snapshot_active_a11y(max_nodes: usize) -> Vec<A11yNode> {
    query_uia(max_nodes).unwrap_or_default()
}

#[cfg(not(target_os = "windows"))]
pub fn snapshot_active_a11y(_max_nodes: usize) -> Vec<A11yNode> {
    Vec::new()
}

#[cfg(target_os = "windows")]
fn query_uia(max_nodes: usize) -> windows::core::Result<Vec<A11yNode>> {
    use crate::capture::virtual_screen_bounds;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Children,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let (vx, vy, _, _) = virtual_screen_bounds();
    let mut out = Vec::new();

    // SAFETY: Initializes COM on the calling thread (`S_OK`/`S_FALSE`/`RPC_E_CHANGED_MODE` all safe
    // for in-proc `CUIAutomation` queries) and queries bounded `IUIAutomationElement` properties.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;

        if let Ok(focused) = uia.GetFocusedElement()
            && let Some(node) = extract_element(&focused, "uia_focus".into(), true, vx, vy)
        {
            out.push(node);
        }

        let fg = GetForegroundWindow();
        if !fg.0.is_null()
            && let Ok(win_el) = uia.ElementFromHandle(fg)
            && let Ok(true_cond) = uia.CreateTrueCondition()
            && let Ok(children) = win_el.FindAll(TreeScope_Children, &true_cond)
        {
            let len = children.Length().unwrap_or(0).max(0) as usize;
            for i in 0..len.min(max_nodes.saturating_sub(out.len())) {
                if let Ok(el) = children.GetElement(i as i32)
                    && let Some(node) =
                        extract_element(&el, format!("uia_{}", out.len() + 1), false, vx, vy)
                {
                    out.push(node);
                }
            }
        }

        fn extract_element(
            el: &IUIAutomationElement,
            id: String,
            focused: bool,
            vx: i32,
            vy: i32,
        ) -> Option<A11yNode> {
            unsafe {
                let rect = el.CurrentBoundingRectangle().ok()?;
                let w = rect.right - rect.left;
                let h = rect.bottom - rect.top;
                if w <= 0 || h <= 0 {
                    return None;
                }
                let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                let role = el
                    .CurrentLocalizedControlType()
                    .map(|b| b.to_string())
                    .unwrap_or_else(|_| "control".into());
                let is_password = el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
                if name.trim().is_empty() && !is_password && !focused {
                    return None;
                }
                Some(A11yNode {
                    id,
                    role,
                    name: name.trim().to_owned(),
                    x: rect.left - vx,
                    y: rect.top - vy,
                    w,
                    h,
                    focused,
                    is_password,
                })
            }
        }
    }

    Ok(out)
}
