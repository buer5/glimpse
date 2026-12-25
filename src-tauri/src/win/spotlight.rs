//! A frame around what is being clicked, drawn by Windows itself: a layered window of our own that lets every click
//! through and is in no picture of the screen. It is there in the same moment, without waiting for a page.

#[cfg(windows)]
mod native {
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::*;

    const STAYS: Duration = Duration::from_millis(360);
    const FADES: Duration = Duration::from_millis(160);
    /// `#2563EB`.
    const INK: [f32; 3] = [37.0, 99.0, 235.0];

    pub fn show(around: [i32; 4]) {
        static TO: OnceLock<Mutex<Sender<[i32; 4]>>> = OnceLock::new();
        let to = TO.get_or_init(|| {
            let (tx, rx) = channel::<[i32; 4]>();
            let _ = std::thread::Builder::new().name("glimpse-spotlight".into()).spawn(move || unsafe {
                let Some(window) = window() else { return };
                let mut lit: Option<Instant> = None;
                loop {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    // Asleep while there is nothing to show; a wake-up now and then answers Windows.
                    match rx.recv_timeout(if lit.is_some() { Duration::from_millis(16) } else { Duration::from_secs(2) }) {
                        Ok(mut around) => {
                            while let Ok(newer) = rx.try_recv() {
                                around = newer;
                            }
                            draw(window, around);
                            lit = Some(Instant::now());
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                    let Some(since) = lit.map(|l| l.elapsed()).filter(|e| *e > STAYS) else { continue };
                    let left = 1.0 - (since - STAYS).as_secs_f32() / FADES.as_secs_f32();
                    if left <= 0.0 {
                        let _ = ShowWindow(window, SW_HIDE);
                        lit = None;
                    } else {
                        fade(window, (left * 255.0) as u8);
                    }
                }
            });
            Mutex::new(tx)
        });
        let _ = to.lock().unwrap().send(around);
    }

    unsafe fn window() -> Option<HWND> {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("GlimpseSpotlight"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(style, w!("GlimpseSpotlight"), w!("Glimpse Spotlight"), WS_POPUP, 0, 0, 0, 0, None, None, instance, None).ok()?;
        Some(window)
    }

    unsafe extern "system" fn proc(
        window: HWND,
        msg: u32,
        w: windows::Win32::Foundation::WPARAM,
        l: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        DefWindowProcW(window, msg, w, l)
    }

    fn mix(alpha: u8) -> BLENDFUNCTION {
        BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 }
    }

    unsafe fn fade(window: HWND, alpha: u8) {
        let _ = UpdateLayeredWindow(window, None, None, None, None, None, COLORREF(0), Some(&mix(alpha)), ULW_ALPHA);
    }

    unsafe fn draw(window: HWND, [x, y, w, h]: [i32; 4]) {
        let place = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let (mut dpi, mut same) = (96u32, 96u32);
        let _ = GetDpiForMonitor(MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        let scale = dpi as f32 / 96.0;
        let gap = (4.0 * scale).round() as i32;
        let (left, top) = (x - gap, y - gap);
        let (width, height) = (w + 2 * gap, h + 2 * gap);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(screen);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, width as usize * height as usize * 4);
            super::ring(pixels, width as usize, height as usize, 8.0 * scale, 2.0 * scale, INK);
            let old = SelectObject(mem, bitmap);
            let (at, size, from) = (POINT { x: left, y: top }, SIZE { cx: width, cy: height }, POINT::default());
            let _ = UpdateLayeredWindow(window, screen, Some(&at), Some(&size), mem, Some(&from), COLORREF(0), Some(&mix(255)), ULW_ALPHA);
            SelectObject(mem, old);
            let _ = DeleteObject(bitmap);
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let _ = SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        // Only a window that is on the screen can be taken out of the pictures of it.
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
    }
}

/// Draws the outline of a rounded rectangle as premultiplied BGRA.
fn ring(pixels: &mut [u8], width: usize, height: usize, radius: f32, thick: f32, ink: [f32; 3]) {
    let (half_w, half_h) = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = radius.min(half_w).min(half_h);
    for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % width) as f32 + 0.5 - half_w, (i / width) as f32 + 0.5 - half_h);
        let (dx, dy) = (x.abs() - half_w + radius, y.abs() - half_h + radius);
        // How far inside the outline this pixel is; negative outside.
        let inside = radius - dx.max(0.0).hypot(dy.max(0.0)) - dx.max(dy).min(0.0);
        let alpha = inside.clamp(0.0, 1.0) * (thick - inside + 1.0).clamp(0.0, 1.0);
        for (to, from) in p.iter_mut().zip([ink[2], ink[1], ink[0], 255.0]) {
            *to = (from * alpha).round() as u8;
        }
    }
}

/// Frames `[left, top, width, height]` of the screen for a moment.
pub fn show(around: [i32; 4]) {
    #[cfg(windows)]
    native::show(around);
    #[cfg(not(windows))]
    let _ = around;
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a desktop"]
    fn the_frame_is_seen_but_neither_touched_nor_recorded() {
        use std::time::Duration;
        use windows::core::w;
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let front = unsafe { GetForegroundWindow() };
        super::show([400, 300, 240, 80]);
        std::thread::sleep(Duration::from_millis(150));
        unsafe {
            let ours = FindWindowW(w!("GlimpseSpotlight"), None).unwrap();
            assert!(IsWindowVisible(ours).as_bool());
            let mut kept_out = 0;
            GetWindowDisplayAffinity(ours, &mut kept_out).unwrap();
            assert_eq!(kept_out, WDA_EXCLUDEFROMCAPTURE.0);
            // On the line itself.
            assert_ne!(WindowFromPoint(POINT { x: 397, y: 340 }), ours);
            assert_eq!(GetForegroundWindow(), front);
            std::thread::sleep(Duration::from_millis(700));
            assert!(!IsWindowVisible(ours).as_bool());
        }
    }

    #[test]
    fn the_frame_is_an_outline_with_round_corners() {
        let (w, h) = (60, 40);
        let mut pixels = vec![9u8; w * h * 4];
        super::ring(&mut pixels, w, h, 8.0, 2.0, [37.0, 99.0, 235.0]);
        let at = |x: usize, y: usize| pixels[(y * w + x) * 4..][..4].to_vec();
        assert_eq!(at(30, 1), [235, 99, 37, 255]);
        assert_eq!(at(1, 20), [235, 99, 37, 255]);
        assert_eq!(at(0, 0), [0; 4]);
        assert_eq!(at(30, 20), [0; 4]);
    }
}
