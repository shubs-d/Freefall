//! Win32 layered, click-through, always-on-top overlay excluded from screen capture
//! via `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` (Section 3 & 4.6).

use crate::capture::virtual_screen_bounds;
use freefall_overlay::{OverlayBackend, OverlayError, OverlayScene, render_bgra};
use std::mem::size_of;
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
    SetWindowDisplayAffinity, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use windows::core::w;

enum OverlayCmd {
    Present(Box<OverlayScene>),
    Hide,
    Shutdown,
}

pub struct WinOverlay {
    tx: SyncSender<OverlayCmd>,
    excluded_from_capture: bool,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for WinOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinOverlay")
            .field("excluded_from_capture", &self.excluded_from_capture)
            .finish()
    }
}

impl WinOverlay {
    pub fn connect() -> Result<Self, OverlayError> {
        let (tx, rx) = mpsc::sync_channel::<OverlayCmd>(8);
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<bool, String>>(1);

        let handle = thread::Builder::new()
            .name("win32-overlay".into())
            .spawn(move || {
                // SAFETY: Dedicated GUI thread owns the `HWND` for its entire lifetime.
                unsafe {
                    let hinstance = GetModuleHandleW(None).unwrap_or_default();
                    let class_name = w!("FreefallLayeredOverlayClass");
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(overlay_wnd_proc),
                        hInstance: hinstance.into(),
                        lpszClassName: class_name,
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&raw const wc);

                    let (vx, vy, vw, vh) = virtual_screen_bounds();
                    let ex_style = WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE;

                    let hwnd = match CreateWindowExW(
                        ex_style,
                        class_name,
                        w!("Freefall Overlay"),
                        WS_POPUP,
                        vx,
                        vy,
                        vw as i32,
                        vh as i32,
                        None,
                        None,
                        Some(hinstance.into()),
                        None,
                    ) {
                        Ok(h) => h,
                        Err(e) => {
                            let _ = init_tx.send(Err(format!("CreateWindowExW: {e}")));
                            return;
                        }
                    };

                    // Windows 10 2004 (build 19041+) excludes `WDA_EXCLUDEFROMCAPTURE` windows from capture.
                    let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok();
                    let _ = init_tx.send(Ok(excluded));

                    while let Ok(cmd) = rx.recv() {
                        match cmd {
                            OverlayCmd::Present(scene) => {
                                paint_layered_scene(hwnd, &scene);
                            }
                            OverlayCmd::Hide => {
                                if !excluded {
                                    let _ = ShowWindow(hwnd, SW_HIDE);
                                }
                            }
                            OverlayCmd::Shutdown => break,
                        }
                    }
                    let _ = DestroyWindow(hwnd);
                }
            })
            .map_err(|e| OverlayError::Backend(format!("spawn win32-overlay: {e}")))?;

        let excluded_from_capture = init_rx
            .recv()
            .map_err(|_| OverlayError::Backend("win32-overlay init channel closed".into()))?
            .map_err(OverlayError::Backend)?;

        Ok(Self {
            tx,
            excluded_from_capture,
            handle: Some(handle),
        })
    }

    pub fn is_excluded_from_capture(&self) -> bool {
        self.excluded_from_capture
    }
}

impl OverlayBackend for WinOverlay {
    fn present(&mut self, scene: &OverlayScene) -> Result<(), OverlayError> {
        let _ = self
            .tx
            .try_send(OverlayCmd::Present(Box::new(scene.clone())));
        Ok(())
    }

    fn hide(&mut self) -> Result<(), OverlayError> {
        if !self.excluded_from_capture {
            let _ = self.tx.send(OverlayCmd::Hide);
        }
        Ok(())
    }
}

impl Drop for WinOverlay {
    fn drop(&mut self) {
        let _ = self.tx.send(OverlayCmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Delegates directly to `DefWindowProcW`.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe fn paint_layered_scene(hwnd: HWND, scene: &OverlayScene) {
    let (vx, vy, vw, vh) = virtual_screen_bounds();
    let (bgra, _) = render_bgra(scene, vw, vh);
    if bgra.len() != (vw as usize) * (vh as usize) * 4 {
        return;
    }

    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return;
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        if hdc_mem.is_invalid() {
            let _ = ReleaseDC(None, hdc_screen);
            return;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw as i32,
                biHeight: -(vh as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut core::ffi::c_void = core::ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(
            Some(hdc_screen),
            &raw const bmi,
            DIB_RGB_COLORS,
            &raw mut bits_ptr,
            None,
            0,
        ) && !hbmp.is_invalid()
            && !bits_ptr.is_null()
        {
            core::ptr::copy_nonoverlapping(bgra.as_ptr(), bits_ptr.cast::<u8>(), bgra.len());
            let old = SelectObject(hdc_mem, hbmp.into());
            let pt_dst = POINT { x: vx, y: vy };
            let sz = SIZE {
                cx: vw as i32,
                cy: vh as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(hdc_screen),
                Some(&raw const pt_dst),
                Some(&raw const sz),
                Some(hdc_mem),
                Some(&raw const pt_src),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            );
            let _ = SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbmp.into());
        }

        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);
    }
}
