//! Win32 virtual-desktop screen capture (`BitBlt` + top-down 32-bit DIB) and foreground metadata.

use freefall_capture::{ActiveWindowInfo, CaptureBackend, CaptureError, RawFrame};
use std::mem::size_of;
use std::path::Path;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowTextW, GetWindowThreadProcessId,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};
use windows::core::PWSTR;

#[derive(Debug, Default)]
pub struct WinCapture;

impl WinCapture {
    pub fn connect() -> Result<Self, CaptureError> {
        let (_, _, w, h) = virtual_screen_bounds();
        if w == 0 || h == 0 {
            return Err(CaptureError::Backend(
                "Win32 virtual screen reported zero dimensions".into(),
            ));
        }
        Ok(Self)
    }
}

pub fn virtual_screen_bounds() -> (i32, i32, u32, u32) {
    // SAFETY: `GetSystemMetrics` has no memory preconditions.
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as u32;
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as u32;
        (x, y, w, h)
    }
}

impl CaptureBackend for WinCapture {
    fn capture(&self) -> Result<RawFrame, CaptureError> {
        let (vx, vy, width, height) = virtual_screen_bounds();
        let byte_len = (width as usize) * (height as usize) * 4;

        // SAFETY: All GDI handles (`hdc_screen`, `hdc_mem`, `hbmp`) are checked for null/failure
        // and cleaned up unconditionally before returning.
        unsafe {
            let hdc_screen = GetDC(None);
            if hdc_screen.is_invalid() {
                return Err(CaptureError::Backend("GetDC(None) failed".into()));
            }
            let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
            if hdc_mem.is_invalid() {
                let _ = ReleaseDC(None, hdc_screen);
                return Err(CaptureError::Backend("CreateCompatibleDC failed".into()));
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // negative = top-down row order
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits_ptr: *mut core::ffi::c_void = core::ptr::null_mut();
            let hbmp_res = CreateDIBSection(
                Some(hdc_screen),
                &raw const bmi,
                DIB_RGB_COLORS,
                &raw mut bits_ptr,
                None,
                0,
            );
            let Ok(hbmp) = hbmp_res else {
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(None, hdc_screen);
                return Err(CaptureError::Backend("CreateDIBSection failed".into()));
            };
            if hbmp.is_invalid() || bits_ptr.is_null() {
                if !hbmp.is_invalid() {
                    let _ = DeleteObject(hbmp.into());
                }
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(None, hdc_screen);
                return Err(CaptureError::Backend("null DIB section buffer".into()));
            }

            let old_obj = SelectObject(hdc_mem, hbmp.into());
            let blt_res = BitBlt(
                hdc_mem,
                0,
                0,
                width as i32,
                height as i32,
                Some(hdc_screen),
                vx,
                vy,
                SRCCOPY,
            );

            let mut rgba = Vec::new();
            if blt_res.is_ok() {
                let bgra = core::slice::from_raw_parts(bits_ptr.cast::<u8>(), byte_len);
                rgba.reserve_exact(byte_len);
                let (pixels, _) = bgra.as_chunks::<4>();
                for px in pixels {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
            }

            let _ = SelectObject(hdc_mem, old_obj);
            let _ = DeleteObject(hbmp.into());
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);

            blt_res.map_err(|e| CaptureError::Backend(format!("BitBlt failed: {e}")))?;

            Ok(RawFrame {
                width,
                height,
                rgba,
                monitor: 0,
                layout_version: 1,
            })
        }
    }

    fn active_window_info(&self) -> ActiveWindowInfo {
        // SAFETY: Fixed stack UTF-16 buffers passed with exact element capacities.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return ActiveWindowInfo::default();
            }
            let mut title_buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut title_buf);
            let title = (len > 0).then(|| String::from_utf16_lossy(&title_buf[..len as usize]));

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let mut app = None;
            if pid != 0
                && let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            {
                let mut exe_buf = [0u16; 512];
                let mut sz = exe_buf.len() as u32;
                if QueryFullProcessImageNameW(
                    proc_h,
                    PROCESS_NAME_WIN32,
                    PWSTR(exe_buf.as_mut_ptr()),
                    &raw mut sz,
                )
                .is_ok()
                    && sz > 0
                {
                    let full = String::from_utf16_lossy(&exe_buf[..sz as usize]);
                    app = Path::new(&full)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(ToOwned::to_owned);
                }
                let _ = CloseHandle(proc_h);
            }

            ActiveWindowInfo {
                window_id: Some(format!("{hwnd:?}")),
                app,
                title,
                is_elevated: crate::dpi_uipi::is_foreground_window_elevated(),
            }
        }
    }
}
