use base64::{engine::general_purpose::STANDARD as B64, Engine};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, RgbImage};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
            GetDIBits, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ReleaseDC,
            SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
            MONITOR_DEFAULTTOPRIMARY, MONITOR_DEFAULTTONEAREST, SRCCOPY,
        },
    },
    System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, GWL_EXSTYLE, GW_HWNDNEXT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST,
    },
};

#[derive(Debug, Clone)]
pub struct WindowContext {
    pub app_name: String,
    pub window_title: String,
    pub scene_tag: String,
    pub is_split_screen: bool,
    pub rect: (i32, i32, i32, i32),
    pub monitor_rect: (i32, i32, i32, i32),
    /// Raw HWND of the analysed window (0 when only the desktop was found).
    pub hwnd: isize,
}

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    /// Window the screenshot was taken for; its text is read when the model cannot see images.
    pub hwnd: isize,
    pub jpeg_base64: String,
    pub dhash: u64,
    #[allow(dead_code)]
    pub width: u32,
    #[allow(dead_code)]
    pub height: u32,
    pub scope: String,
    pub app_name: String,
    pub window_title: String,
    pub scene_tag: String,
}

/// Computes a 64-bit difference hash (dHash) from a 9x8 grayscale downsample.
pub fn compute_dhash(img: &RgbImage) -> u64 {
    let small = image::imageops::resize(img, 9, 8, FilterType::Triangle);
    let mut hash: u64 = 0;
    let mut bit = 0u32;
    for y in 0..8 {
        for x in 0..8 {
            let p1 = small.get_pixel(x, y).0;
            let p2 = small.get_pixel(x + 1, y).0;
            let l1 = (p1[0] as u32) * 299 + (p1[1] as u32) * 587 + (p1[2] as u32) * 114;
            let l2 = (p2[0] as u32) * 299 + (p2[1] as u32) * 587 + (p2[2] as u32) * 114;
            if l1 > l2 {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Result of a low-latency control-mode frame capture.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ControlFrameResult {
    pub width: u32,
    pub height: u32,
    pub skipped: bool,
    pub diff_ratio: f32,
    pub capture_ms: f64,
    pub encode_ms: f64,
    pub bytes_len: usize,
    pub block_hashes: Vec<u64>,
    pub jpeg_base64: Option<String>,
}

/// Computes an 8×8 grid of lightweight luminance checksums for fast block-level diff detection.
pub fn compute_block_hashes(img: &RgbImage) -> Vec<u64> {
    const GRID: u32 = 8;
    let w = img.width().max(1);
    let h = img.height().max(1);
    let mut out = Vec::with_capacity((GRID * GRID) as usize);
    for gy in 0..GRID {
        for gx in 0..GRID {
            let x0 = gx * w / GRID;
            let x1 = ((gx + 1) * w / GRID).max(x0 + 1);
            let y0 = gy * h / GRID;
            let y1 = ((gy + 1) * h / GRID).max(y0 + 1);
            let step_x = ((x1 - x0) / 4).max(1);
            let step_y = ((y1 - y0) / 4).max(1);
            let mut acc: u64 = 14695981039346656037;
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let p = img.get_pixel(x.min(w - 1), y.min(h - 1)).0;
                    let lum = ((p[0] as u64 * 299 + p[1] as u64 * 587 + p[2] as u64 * 114) / 1000) >> 2;
                    acc ^= lum;
                    acc = acc.wrapping_mul(1099511628211);
                    x += step_x;
                }
                y += step_y;
            }
            out.push(acc);
        }
    }
    out
}

/// Fraction of differing blocks between two equal-sized block-hash grids (`0.0..=1.0`).
pub fn block_diff_ratio(prev: &[u64], cur: &[u64]) -> f32 {
    if prev.len() != cur.len() || cur.is_empty() {
        return 1.0;
    }
    let changed = prev.iter().zip(cur.iter()).filter(|(a, b)| a != b).count();
    changed as f32 / cur.len() as f32
}

pub const MAX_CONTROL_FRAME_BYTES: usize = 190 * 1024;

/// Downscales `img` into a `48x27` luminance buffer for fast grayscale frame-diff gating.
pub fn compute_grayscale_thumb(img: &RgbImage) -> Vec<u8> {
    let small = image::imageops::resize(img, 48, 27, FilterType::Nearest);
    small
        .pixels()
        .map(|p| ((p[0] as u16 * 77 + p[1] as u16 * 150 + p[2] as u16 * 29) >> 8) as u8)
        .collect()
}

/// Returns normalized `[0.0..=1.0]` pixel-change fraction between two `48x27` grayscale thumbs.
pub fn grayscale_diff_ratio(prev: &[u8], cur: &[u8]) -> f32 {
    if prev.len() != cur.len() || cur.is_empty() {
        return 1.0;
    }
    let changed = prev
        .iter()
        .zip(cur.iter())
        .filter(|(&a, &b)| a.abs_diff(b) > 10)
        .count();
    changed as f32 / cur.len() as f32
}

/// Crops a local region around `(cursor_x, cursor_y)` in screen coordinates and zooms it to
/// `zoom_width` for dense small-icon disambiguation (`Crop & Zoom`).
pub fn crop_and_zoom_region(
    img: &RgbImage,
    cursor_x: i32,
    cursor_y: i32,
    crop_w: u32,
    crop_h: u32,
    zoom_width: u32,
    quality: u8,
) -> Option<String> {
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    let cw = crop_w.clamp(64, img.width());
    let ch = crop_h.clamp(48, img.height());
    let x0 = (cursor_x - (cw as i32) / 2).clamp(0, (img.width() - cw) as i32) as u32;
    let y0 = (cursor_y - (ch as i32) / 2).clamp(0, (img.height() - ch) as i32) as u32;
    let cropped = image::imageops::crop_imm(img, x0, y0, cw, ch).to_image();
    let zw = zoom_width.max(cw);
    let zh = ((ch as f64 * zw as f64) / cw as f64).round().max(1.0) as u32;
    let zoomed = image::imageops::resize(&cropped, zw, zh, FilterType::Triangle);
    let mut buf = Vec::with_capacity(32 * 1024);
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality.clamp(45, 90));
    enc.encode_image(&zoomed).ok()?;
    Some(B64.encode(&buf))
}

/// Encodes a control frame with block-level + grayscale change detection, capping JPEG size at
/// `<= 190 KB` (`MAX_CONTROL_FRAME_BYTES`) for low-latency streaming.
pub fn encode_control_frame(
    img: &RgbImage,
    target_width: u32,
    prev_blocks: Option<&[u64]>,
    quality: u8,
    min_diff: f32,
    capture_ms: f64,
) -> ControlFrameResult {
    let cur_blocks = compute_block_hashes(img);
    let diff = prev_blocks.map_or(1.0, |p| block_diff_ratio(p, &cur_blocks));
    if prev_blocks.is_some() && diff < min_diff {
        return ControlFrameResult {
            width: img.width(),
            height: img.height(),
            skipped: true,
            diff_ratio: diff,
            capture_ms,
            encode_ms: 0.0,
            bytes_len: 0,
            block_hashes: cur_blocks,
            jpeg_base64: None,
        };
    }
    let t_enc = std::time::Instant::now();
    let scaled = if target_width > 0 && img.width() > target_width {
        let th = ((img.height() as f64 * target_width as f64) / img.width() as f64).round().max(1.0) as u32;
        image::imageops::resize(img, target_width, th, FilterType::Triangle)
    } else {
        img.clone()
    };
    let mut q = quality.clamp(40, 90);
    let mut buf = Vec::with_capacity(64 * 1024);
    loop {
        buf.clear();
        let mut enc = JpegEncoder::new_with_quality(&mut buf, q);
        let _ = enc.encode_image(&scaled);
        if buf.len() <= MAX_CONTROL_FRAME_BYTES || q <= 42 {
            break;
        }
        q = q.saturating_sub(12).max(42);
    }
    let encode_ms = t_enc.elapsed().as_secs_f64() * 1000.0;
    let bytes_len = buf.len();
    ControlFrameResult {
        width: scaled.width(),
        height: scaled.height(),
        skipped: false,
        diff_ratio: diff,
        capture_ms,
        encode_ms,
        bytes_len,
        block_hashes: cur_blocks,
        jpeg_base64: Some(B64.encode(&buf)),
    }
}

/// Captures the primary monitor via non-blocking DXGI Desktop Duplication (falling back to GDI
/// when DXGI is unavailable) and encodes with diff gating (`<= 190 KB`).
pub fn capture_control_frame(
    target_width: u32,
    prev_blocks: Option<&[u64]>,
    quality: u8,
) -> Result<ControlFrameResult, String> {
    let t0 = std::time::Instant::now();
    let img = capture_desktop_fast_rgb()?;
    let capture_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let res = encode_control_frame(&img, target_width, prev_blocks, quality, 0.02, capture_ms);
    crate::storage::logs::append(
        "control",
        &format!(
            "frame {}x{} cap={:.1}ms enc={:.1}ms diff={:.2} skipped={} bytes={}",
            res.width, res.height, res.capture_ms, res.encode_ms, res.diff_ratio, res.skipped, res.bytes_len
        ),
    );
    Ok(res)
}

#[cfg(windows)]
fn capture_dxgi_frame_rgb() -> Result<RgbImage, String> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
        D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::{
        IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_OUTDUPL_FRAME_INFO,
    };
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )
        .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
        let device = device.ok_or_else(|| "no d3d11 device".to_string())?;
        let ctx = ctx.ok_or_else(|| "no d3d11 context".to_string())?;
        let dxgi_dev: IDXGIDevice = device.cast().map_err(|e| format!("dxgi_dev: {e}"))?;
        let adapter = dxgi_dev.GetAdapter().map_err(|e| format!("GetAdapter: {e}"))?;
        let output = adapter.EnumOutputs(0).map_err(|e| format!("EnumOutputs: {e}"))?;
        let output1: IDXGIOutput1 = output.cast().map_err(|e| format!("IDXGIOutput1: {e}"))?;
        let dupl: IDXGIOutputDuplication = output1
            .DuplicateOutput(&device)
            .map_err(|e| format!("DuplicateOutput: {e}"))?;

        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        dupl.AcquireNextFrame(16, &mut frame_info, &mut res)
            .map_err(|e| format!("AcquireNextFrame: {e}"))?;
        let tex: ID3D11Texture2D = res
            .ok_or_else(|| "missing dxgi resource".to_string())?
            .cast()
            .map_err(|e| format!("tex cast: {e}"))?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut staging: Option<ID3D11Texture2D> = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut staging))
            .map_err(|e| format!("CreateTexture2D: {e}"))?;
        let staging = staging.ok_or_else(|| "no staging tex".to_string())?;
        ctx.CopyResource(&staging, &tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("Map: {e}"))?;

        let w = desc.Width as usize;
        let h = desc.Height as usize;
        let pitch = mapped.RowPitch as usize;
        let ptr = mapped.pData as *const u8;
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let row = std::slice::from_raw_parts(ptr.add(y * pitch), w * 4);
            for px in row.chunks_exact(4) {
                rgb.push(px[2]);
                rgb.push(px[1]);
                rgb.push(px[0]);
            }
        }
        ctx.Unmap(&staging, 0);
        let _ = dupl.ReleaseFrame();
        RgbImage::from_raw(desc.Width, desc.Height, rgb)
            .ok_or_else(|| "failed to build RgbImage from DXGI".to_string())
    }
}

/// Captures primary screen via DXGI Desktop Duplication first, falling back to GDI BitBlt.
pub fn capture_desktop_fast_rgb() -> Result<RgbImage, String> {
    #[cfg(windows)]
    {
        if let Ok(img) = capture_dxgi_frame_rgb() {
            return Ok(img);
        }
        return capture_primary_rgb();
    }
    #[cfg(not(windows))]
    {
        Err("desktop capture unsupported on this platform".to_string())
    }
}

static RING_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RING_BUFFER: std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<ControlFrameResult>>> =
    std::sync::OnceLock::new();

fn ring_store() -> &'static std::sync::Mutex<std::collections::VecDeque<ControlFrameResult>> {
    RING_BUFFER.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::with_capacity(8)))
}

/// Starts the non-blocking 20 FPS local capture ring buffer for low-latency control runs.
pub fn start_control_ring(target_width: u32, quality: u8) {
    use std::sync::atomic::Ordering;
    if RING_ACTIVE.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        let mut prev_blocks: Option<Vec<u64>> = None;
        while RING_ACTIVE.load(Ordering::Acquire) {
            if let Ok(res) = capture_control_frame(target_width, prev_blocks.as_deref(), quality) {
                if !res.skipped {
                    prev_blocks = Some(res.block_hashes.clone());
                    let mut buf = ring_store().lock().unwrap();
                    if buf.len() >= 8 {
                        buf.pop_front();
                    }
                    buf.push_back(res);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
}

pub fn stop_control_ring() {
    RING_ACTIVE.store(false, std::sync::atomic::Ordering::Release);
    ring_store().lock().unwrap().clear();
}

pub fn latest_ring_frame() -> Option<ControlFrameResult> {
    ring_store().lock().unwrap().back().cloned()
}

#[cfg(windows)]
fn capture_primary_rgb() -> Result<RgbImage, String> {
    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.0.is_null() {
            return Err("无法获取屏幕 DC".to_string());
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mon = MonitorFromPoint(windows::Win32::Foundation::POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let (left, top, w, h) = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1))
        } else {
            let _ = ReleaseDC(None, hdc_screen);
            return Err("无法获取主显示器尺寸".to_string());
        };
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, w, h);
        let old = SelectObject(hdc_mem, hbm);
        let _ = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, left, top, SRCCOPY);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let copied = GetDIBits(
            hdc_mem,
            hbm,
            0,
            h as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);
        if copied == 0 {
            return Err("读取屏幕像素失败".to_string());
        }
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in bgra.chunks_exact(4) {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        RgbImage::from_raw(w as u32, h as u32, rgb).ok_or_else(|| "构造帧缓冲失败".to_string())
    }
}

#[cfg(not(windows))]
fn capture_primary_rgb() -> Result<RgbImage, String> {
    Err("仅支持 Windows 屏幕采集".to_string())
}

impl CapturedFrame {
    /// Immediately scrubs the in-memory base64 image buffer after use (burn-after-reading).
    pub fn burn(&mut self) {
        unsafe {
            for b in self.jpeg_base64.as_bytes_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
        self.jpeg_base64.clear();
        self.jpeg_base64.shrink_to_fit();
    }
}

pub enum CaptureOutcome {
    PrivacyBlocked(String),
    Captured(CapturedFrame),
}

pub fn classify_scene(app_name: &str, window_title: &str) -> &'static str {
    let app = app_name.to_lowercase();
    let title = window_title.to_lowercase();

    let dev_apps = [
        "code.exe",
        "cursor.exe",
        "windsurf.exe",
        "idea64.exe",
        "clion64.exe",
        "pycharm64.exe",
        "rustrover64.exe",
        "windowsterminal.exe",
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "wezterm-gui.exe",
        "alacritty.exe",
    ];
    if dev_apps.iter().any(|p| app.contains(p))
        || title.contains("github")
        || title.contains("stackoverflow")
        || title.contains("localhost")
        || title.contains("rust")
        || title.contains("error")
        || title.contains("visual studio")
    {
        return "开发";
    }

    let read_apps = ["obsidian.exe", "notion.exe", "acrobat.exe", "sumatrapdf.exe", "zotero.exe"];
    if read_apps.iter().any(|p| app.contains(p))
        || title.contains("arxiv")
        || title.contains("wikipedia")
        || title.contains("documentation")
        || title.contains("docs")
        || title.contains(".pdf")
    {
        return "阅读";
    }

    let surf_apps = ["potplayermini64.exe", "vlc.exe", "mpv.exe"];
    if surf_apps.iter().any(|p| app.contains(p))
        || title.contains("bilibili")
        || title.contains("youtube")
        || title.contains("淘宝")
        || title.contains("京东")
        || title.contains("reddit")
        || title.contains("x.com")
        || title.contains("twitter")
    {
        return "冲浪";
    }

    "杂活"
}

pub fn check_privacy_blacklist(
    app_name: &str,
    window_title: &str,
    blacklist_procs: &[String],
    blacklist_keywords: &[String],
) -> Option<String> {
    let app_lower = app_name.to_lowercase();
    for proc_pat in blacklist_procs {
        let p = proc_pat.trim().to_lowercase();
        if !p.is_empty() && app_lower.contains(&p) {
            return Some(format!("命中隐私进程黑名单：{proc_pat}"));
        }
    }

    let title_lower = window_title.to_lowercase();
    for kw in blacklist_keywords {
        let k = kw.trim().to_lowercase();
        if !k.is_empty() && title_lower.contains(&k) {
            return Some(format!("命中隐私标题关键词：{kw}"));
        }
    }

    None
}

#[cfg(windows)]
pub(crate) fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 2];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

#[cfg(windows)]
pub(crate) fn get_process_basename(hwnd: HWND) -> String {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return "unknown.exe".to_string();
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return "unknown.exe".to_string();
        };
        let mut buf = vec![0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if ok.is_err() || size == 0 {
            return "unknown.exe".to_string();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(full)
    }
}

#[cfg(windows)]
pub(crate) fn get_window_bounds(hwnd: HWND) -> (i32, i32, i32, i32) {
    unsafe {
        let mut rect = RECT::default();
        let dwm = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );
        if dwm.is_err() {
            let _ = GetWindowRect(hwnd, &mut rect);
        }
        (rect.left, rect.top, rect.right, rect.bottom)
    }
}

#[cfg(windows)]
struct SplitEnumCtx {
    fg_hwnd: HWND,
    fg_rect: (i32, i32, i32, i32),
    mon_rect: (i32, i32, i32, i32),
    found_companion: bool,
}

#[cfg(windows)]
unsafe extern "system" fn enum_split_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut SplitEnumCtx);
    if hwnd == ctx.fg_hwnd || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let title = get_window_title(hwnd);
    if title.is_empty() || title.starts_with("Glimpse") {
        return BOOL(1);
    }
    let (l, t, r, b) = get_window_bounds(hwnd);
    let w = r - l;
    let h = b - t;
    let mon_w = ctx.mon_rect.2 - ctx.mon_rect.0;
    let mon_h = ctx.mon_rect.3 - ctx.mon_rect.1;
    if w < mon_w / 5 || h < mon_h / 3 {
        return BOOL(1);
    }
    // Check overlap with the same monitor and non-trivial horizontal separation from fg window
    let overlaps_mon = l < ctx.mon_rect.2 && r > ctx.mon_rect.0 && t < ctx.mon_rect.3 && b > ctx.mon_rect.1;
    let side_by_side = r <= ctx.fg_rect.0 + 40 || l >= ctx.fg_rect.2 - 40;
    if overlaps_mon && side_by_side {
        ctx.found_companion = true;
        return BOOL(0);
    }
    BOOL(1)
}

/// The lock or sign-in screen: nothing of the user's to look at.
pub fn is_lock_screen(app_name: &str) -> bool {
    let app = app_name.to_lowercase();
    app.ends_with("lockapp.exe") || app.ends_with("logonui.exe")
}

pub fn is_system_shell_window(app_name: &str, title: &str) -> bool {
    let t = title.trim();
    if t.is_empty() {
        return true;
    }
    let tl = t.to_lowercase();
    let al = app_name.to_lowercase();
    matches!(
        tl.as_str(),
        "program manager" | "windows input experience" | "default ime" | "msctfime ui"
    ) || al == "textinputhost.exe"
}

#[cfg(windows)]
fn is_ignorable_overlay_window(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let cloak_res = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloak_res.is_ok() && cloaked != 0 {
            return true;
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        (ex_style & (WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) != 0
    }
}

#[cfg(windows)]
fn resolve_target_foreground_window() -> Option<HWND> {
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut hwnd = GetForegroundWindow();
        if !hwnd.0.is_null() {
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
            if fg_pid != self_pid && !is_ignorable_overlay_window(hwnd) {
                let app = get_process_basename(hwnd);
                let title = get_window_title(hwnd);
                if !is_system_shell_window(&app, &title) {
                    return Some(hwnd);
                }
            }
        }

        // Walk Z-order behind Glimpse or any topmost/tool/HUD overlay to find the real active work window.
        for _ in 0..96 {
            let Ok(next) = GetWindow(hwnd, GW_HWNDNEXT) else {
                break;
            };
            if next.0.is_null() {
                break;
            }
            hwnd = next;
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                continue;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == self_pid {
                continue;
            }
            if is_ignorable_overlay_window(hwnd) {
                continue;
            }
            let app = get_process_basename(hwnd);
            let title = get_window_title(hwnd);
            if is_system_shell_window(&app, &title) {
                continue;
            }
            let (l, t, r, b) = get_window_bounds(hwnd);
            if r - l < 240 || b - t < 160 {
                continue;
            }
            return Some(hwnd);
        }
        None
    }
}

#[cfg(windows)]
pub fn get_foreground_context() -> Result<WindowContext, String> {
    unsafe {
        let Some(fg) = resolve_target_foreground_window() else {
            let monitor = MonitorFromPoint(
                windows::Win32::Foundation::POINT { x: 0, y: 0 },
                MONITOR_DEFAULTTOPRIMARY,
            );
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mon_rect = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
            } else {
                (0, 0, 1920, 1040)
            };
            return Ok(WindowContext {
                app_name: "Desktop".to_string(),
                window_title: "桌面".to_string(),
                scene_tag: "杂活".to_string(),
                is_split_screen: true,
                rect: mon_rect,
                monitor_rect: mon_rect,
                hwnd: 0,
            });
        };
        let app_name = get_process_basename(fg);
        let window_title = get_window_title(fg);
        let scene_tag = classify_scene(&app_name, &window_title).to_string();
        let rect = get_window_bounds(fg);

        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mon_rect = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
            (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
        } else {
            (0, 0, 1920, 1040)
        };

        let fg_w = (rect.2 - rect.0).max(1);
        let mon_w = (mon_rect.2 - mon_rect.0).max(1);
        let mut is_split_screen = false;
        if (fg_w as f64) < (mon_w as f64) * 0.65 {
            let mut ctx = SplitEnumCtx {
                fg_hwnd: fg,
                fg_rect: rect,
                mon_rect,
                found_companion: false,
            };
            let _ = EnumWindows(Some(enum_split_proc), LPARAM(&mut ctx as *mut _ as isize));
            is_split_screen = ctx.found_companion;
        }

        Ok(WindowContext {
            app_name,
            window_title,
            scene_tag,
            is_split_screen,
            rect,
            monitor_rect: mon_rect,
            hwnd: fg.0 as isize,
        })
    }
}

#[cfg(not(windows))]
pub fn get_foreground_context() -> Result<WindowContext, String> {
    Ok(WindowContext {
        app_name: "unknown".to_string(),
        window_title: "Desktop".to_string(),
        scene_tag: "杂活".to_string(),
        is_split_screen: false,
        rect: (0, 0, 1280, 720),
        monitor_rect: (0, 0, 1280, 720),
        hwnd: 0,
    })
}

#[cfg(windows)]
pub(crate) fn capture_rect_jpeg_b64(rect: (i32, i32, i32, i32)) -> Result<(String, u64, u32, u32), String> {
    let width = (rect.2 - rect.0).max(1);
    let height = (rect.3 - rect.1).max(1);

    unsafe {
        let hdc_screen = GetDC(HWND::default());
        if hdc_screen.is_invalid() {
            return Err("GetDC failed".to_string());
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_invalid() {
            ReleaseDC(HWND::default(), hdc_screen);
            return Err("CreateCompatibleDC failed".to_string());
        }
        let hbitmap = CreateCompatibleBitmap(hdc_screen, width, height);
        if hbitmap.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(HWND::default(), hdc_screen);
            return Err("CreateCompatibleBitmap failed".to_string());
        }

        let old_obj = SelectObject(hdc_mem, hbitmap);
        let blt_res = BitBlt(hdc_mem, 0, 0, width, height, hdc_screen, rect.0, rect.1, SRCCOPY);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // Top-down scanlines
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = if blt_res.is_ok() {
            GetDIBits(
                hdc_mem,
                hbitmap,
                0,
                height as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(hdc_mem, old_obj);
        let _ = DeleteObject(hbitmap);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(HWND::default(), hdc_screen);

        if lines == 0 {
            return Err("BitBlt/GetDIBits failed".to_string());
        }
        encode_bgra(&bgra, width as u32, height as u32)
    }
}

/// `jpeg_b64` at most `max_width` px wide; as it was when it is narrower or will not decode.
pub fn shrink_jpeg_b64(jpeg_b64: &str, max_width: u32) -> String {
    let shrunk = || -> Option<String> {
        let bytes = B64.decode(jpeg_b64).ok()?;
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).ok()?.to_rgb8();
        if img.width() <= max_width {
            return None;
        }
        let height = ((img.height() as f64) * (max_width as f64 / img.width() as f64)).round().max(1.0) as u32;
        let small = image::imageops::resize(&img, max_width, height, FilterType::Triangle);
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 78).encode_image(&small).ok()?;
        Some(B64.encode(out))
    };
    shrunk().unwrap_or_else(|| jpeg_b64.to_string())
}

/// Whether a background scan can read this app's window as text instead of looking at it:
/// code editors, terminals and documents, whose text is the point.
pub fn reads_as_text(app_name: &str) -> bool {
    const TEXT_APPS: &[&str] = &[
        "code.exe", "cursor.exe", "windsurf.exe", "idea64.exe", "clion64.exe", "pycharm64.exe", "rustrover64.exe",
        "devenv.exe", "sublime_text.exe", "notepad.exe", "notepad++.exe", "windowsterminal.exe", "powershell.exe",
        "pwsh.exe", "cmd.exe", "wezterm-gui.exe", "alacritty.exe", "winword.exe", "obsidian.exe", "typora.exe",
    ];
    let app = app_name.to_lowercase();
    TEXT_APPS.iter().any(|a| app.ends_with(a))
}

/// Turns a top-down BGRA frame into the JPEG sent to the model (at most 1280 px wide), with
/// the dHash used to spot an unchanged picture and the encoded size.
pub(crate) fn encode_bgra(bgra: &[u8], width: u32, height: u32) -> Result<(String, u64, u32, u32), String> {
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for px in bgra.chunks_exact(4) {
        rgb.push(px[2]);
        rgb.push(px[1]);
        rgb.push(px[0]);
    }

    let img = RgbImage::from_raw(width, height, rgb).ok_or_else(|| "Failed to build RgbImage".to_string())?;

    let final_img = if img.width() > 1280 {
        let new_h = ((img.height() as f64) * (1280.0 / img.width() as f64)).round() as u32;
        image::imageops::resize(&img, 1280, new_h.max(1), FilterType::Triangle)
    } else {
        img
    };

    let out_w = final_img.width();
    let out_h = final_img.height();
    let dhash = compute_dhash(&final_img);
    let mut jpeg_bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, 78);
    encoder
        .encode_image(&final_img)
        .map_err(|e| format!("JPEG encode error: {e}"))?;

    Ok((B64.encode(&jpeg_bytes), dhash, out_w, out_h))
}

pub fn capture_on_demand(
    blacklist_procs: &[String],
    blacklist_keywords: &[String],
) -> Result<CaptureOutcome, String> {
    capture_on_demand_with_mode(blacklist_procs, blacklist_keywords, false)
}

pub fn capture_on_demand_with_mode(
    blacklist_procs: &[String],
    blacklist_keywords: &[String],
    prefer_full_monitor: bool,
) -> Result<CaptureOutcome, String> {
    let ctx = get_foreground_context()?;
    if let Some(reason) =
        check_privacy_blacklist(&ctx.app_name, &ctx.window_title, blacklist_procs, blacklist_keywords)
    {
        return Ok(CaptureOutcome::PrivacyBlocked(reason));
    }

    let win_area = ((ctx.rect.2 - ctx.rect.0).max(1) as i64)
        * ((ctx.rect.3 - ctx.rect.1).max(1) as i64);
    let mon_area = ((ctx.monitor_rect.2 - ctx.monitor_rect.0).max(1) as i64)
        * ((ctx.monitor_rect.3 - ctx.monitor_rect.1).max(1) as i64);

    let (target_rect, scope) = if prefer_full_monitor
        || ctx.is_split_screen
        || (win_area as f64) < (mon_area as f64) * 0.60
    {
        (ctx.monitor_rect, "当前屏幕".to_string())
    } else {
        (ctx.rect, "前台窗口".to_string())
    };

    #[cfg(windows)]
    let (jpeg_base64, dhash, width, height) = capture_rect_jpeg_b64(target_rect)?;

    #[cfg(not(windows))]
    let (jpeg_base64, dhash, width, height) = (String::new(), 0u64, 1280, 720);

    Ok(CaptureOutcome::Captured(CapturedFrame {
        hwnd: ctx.hwnd,
        jpeg_base64,
        dhash,
        width,
        height,
        scope,
        app_name: ctx.app_name,
        window_title: ctx.window_title,
        scene_tag: ctx.scene_tag,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_scans_skip_the_lock_screen_and_read_text_windows() {
        assert!(is_lock_screen("LockApp.exe") && is_lock_screen("C:\\Windows\\System32\\LogonUI.exe"));
        assert!(!is_lock_screen("Code.exe"));
        assert!(reads_as_text("Code.exe") && reads_as_text("WindowsTerminal.exe") && !reads_as_text("chrome.exe"));
    }

    #[test]
    fn scene_classification_covers_core_scenarios() {
        assert_eq!(classify_scene("Code.exe", "main.rs - glimpse"), "开发");
        assert_eq!(classify_scene("msedge.exe", "arXiv:2401.0001 PDF"), "阅读");
        assert_eq!(classify_scene("chrome.exe", "Bilibili - 视频"), "冲浪");
        assert_eq!(classify_scene("explorer.exe", "文档"), "杂活");
    }

    #[test]
    fn privacy_blacklist_catches_process_and_keywords() {
        let procs = vec!["WeChat.exe".to_string(), "1Password.exe".to_string()];
        let kws = vec!["银行".to_string(), "InPrivate".to_string()];

        assert!(check_privacy_blacklist("wechat.exe", "聊天", &procs, &kws).is_some());
        assert!(check_privacy_blacklist("msedge.exe", "网上银行登录", &procs, &kws).is_some());
        assert!(check_privacy_blacklist("Code.exe", "panel.tsx", &procs, &kws).is_none());
    }

    #[test]
    fn dhash_distinguishes_similar_vs_different_images() {
        let mut img_a = RgbImage::new(36, 32);
        let mut img_b = RgbImage::new(36, 32);
        let mut img_c = RgbImage::new(36, 32);
        for y in 0..32 {
            for x in 0..36 {
                let v = (x * 7) as u8;
                img_a.put_pixel(x, y, image::Rgb([v, v, v]));
                img_b.put_pixel(x, y, image::Rgb([v.saturating_add(1), v, v]));
                let inv = 255u8.saturating_sub(v);
                img_c.put_pixel(x, y, image::Rgb([inv, inv, inv]));
            }
        }
        let ha = compute_dhash(&img_a);
        let hb = compute_dhash(&img_b);
        let hc = compute_dhash(&img_c);
        assert_eq!(hamming_distance(ha, ha), 0);
        assert!(hamming_distance(ha, hb) <= 5);
        assert!(hamming_distance(ha, hc) > 20);
    }

    #[test]
    fn filters_system_shell_windows() {
        assert!(is_system_shell_window("explorer.exe", "Program Manager"));
        assert!(is_system_shell_window("TextInputHost.exe", "Windows Input Experience"));
        assert!(is_system_shell_window("Code.exe", "   "));
        assert!(!is_system_shell_window("Code.exe", "main.rs - glimpse"));
    }

    #[test]
    fn control_frame_skips_unchanged_1080p_and_encodes_changes() {
        let img = RgbImage::from_pixel(1920, 1080, image::Rgb([24, 32, 48]));
        let first = encode_control_frame(&img, 1280, None, 70, 0.02, 0.0);
        assert!(!first.skipped && first.width == 1280 && first.jpeg_base64.is_some());
        let second = encode_control_frame(&img, 1280, Some(&first.block_hashes), 70, 0.02, 0.0);
        assert!(second.skipped && second.jpeg_base64.is_none());
        let mut changed = img.clone();
        for y in 100..400 {
            for x in 100..600 {
                changed.put_pixel(x, y, image::Rgb([240, 120, 40]));
            }
        }
        let third = encode_control_frame(&changed, 1280, Some(&first.block_hashes), 70, 0.02, 0.0);
        assert!(!third.skipped && third.diff_ratio >= 0.02 && third.bytes_len > 0);
        assert!(third.bytes_len <= MAX_CONTROL_FRAME_BYTES);
    }

    #[test]
    fn grayscale_diff_and_crop_zoom_work() {
        let a = RgbImage::from_pixel(1280, 720, image::Rgb([30, 30, 30]));
        let mut b = a.clone();
        for y in 100..300 {
            for x in 100..400 {
                b.put_pixel(x, y, image::Rgb([220, 220, 220]));
            }
        }
        let ga = compute_grayscale_thumb(&a);
        let gb = compute_grayscale_thumb(&b);
        assert_eq!(grayscale_diff_ratio(&ga, &ga), 0.0);
        assert!(grayscale_diff_ratio(&ga, &gb) > 0.05);
        let crop = crop_and_zoom_region(&b, 250, 200, 240, 160, 480, 72);
        assert!(crop.is_some());
    }
}
