use base64::{engine::general_purpose::STANDARD as B64, Engine};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, RgbImage};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
            GetDIBits, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SetStretchBltMode, StretchBlt,
            SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
            MONITOR_DEFAULTTOPRIMARY, MONITOR_DEFAULTTONEAREST, HALFTONE, SRCCOPY,
        },
    },
    System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GetAncestor, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, ShowWindow, WindowFromPoint, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GW_HWNDNEXT, SW_HIDE, SW_SHOWNA, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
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

/// A picture of the screen as BGRA rows from the top.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    bgra: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> Self {
        Self { width, height, bgra }
    }

    pub fn bgra(&self) -> &[u8] {
        &self.bgra
    }

    /// The same picture, no wider than `max_width`.
    pub fn shrunk(self, max_width: u32) -> Self {
        if self.width <= max_width {
            return self;
        }
        let height = (self.height as u64 * max_width as u64 / self.width as u64).max(1) as u32;
        let whole = image::RgbaImage::from_raw(self.width, self.height, self.bgra).expect("four bytes for every pixel");
        Self::new(max_width, height, image::imageops::thumbnail(&whole, max_width, height).into_raw())
    }

    /// As a JPEG of at most `limit` bytes: first at a lower quality, then smaller.
    pub fn jpeg(&self, limit: usize) -> Result<Vec<u8>, String> {
        const QUALITIES: [u8; 4] = [76, 62, 48, 36];
        let whole = RgbImage::from_raw(self.width, self.height, self.bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect())
            .expect("three bytes for every pixel");
        let mut out = Vec::with_capacity(limit);
        let mut at = whole;
        loop {
            for quality in QUALITIES {
                out.clear();
                JpegEncoder::new_with_quality(&mut out, quality).encode_image(&at).map_err(|e| format!("压缩截图失败：{e}"))?;
                if out.len() <= limit {
                    return Ok(out);
                }
            }
            if at.width() < 320 {
                return Err("截图压不到要求的大小".into());
            }
            at = image::imageops::thumbnail(&at, at.width() * 3 / 4, at.height() * 3 / 4);
        }
    }
}

/// Copies the part `(left, top, right, bottom)` of the screen through GDI, at most `max_width` wide: for a single
/// picture, and where `screen_feed` has no duplication.
#[cfg(windows)]
pub fn grab_screen(rect: (i32, i32, i32, i32), max_width: i32) -> Result<Frame, String> {
    let (w, h) = ((rect.2 - rect.0).max(1), (rect.3 - rect.1).max(1));
    let out_w = w.min(max_width);
    let out_h = ((h as i64 * out_w as i64) / w as i64).max(1) as i32;
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("读不到屏幕".into());
        }
        let mem = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, out_w, out_h);
        let old = SelectObject(mem, bitmap);
        SetStretchBltMode(mem, HALFTONE);
        let drawn = StretchBlt(mem, 0, 0, out_w, out_h, screen, rect.0, rect.1, w, h, SRCCOPY).as_bool();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: out_w,
                biHeight: -out_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; out_w as usize * out_h as usize * 4];
        let rows = GetDIBits(mem, bitmap, 0, out_h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !drawn || rows == 0 {
            return Err("读不到屏幕".into());
        }
        Ok(Frame { width: out_w as u32, height: out_h as u32, bgra })
    }
}

#[cfg(not(windows))]
pub fn grab_screen(_rect: (i32, i32, i32, i32), _max_width: i32) -> Result<Frame, String> {
    Err("只支持 Windows".into())
}

/// The window the user works in, ours left out: `(handle, process, title, its monitor)`. Unlike
/// `get_foreground_context` it also names the Start menu and other shell surfaces while they are in front.
#[cfg(windows)]
pub fn window_in_front() -> (isize, String, String, (i32, i32, i32, i32)) {
    unsafe {
        let front = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(front, Some(&mut pid));
        let hwnd = if pid != 0 && pid != GetCurrentProcessId() { Some(front) } else { resolve_target_foreground_window() };
        let monitor = match hwnd {
            Some(h) => MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromPoint(windows::Win32::Foundation::POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
        };
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut mi);
        let area = (mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom);
        match hwnd {
            Some(h) => (h.0 as isize, get_process_basename(h), get_window_title(h), area),
            None => (0, "explorer.exe".into(), "桌面".into(), area),
        }
    }
}

#[cfg(not(windows))]
pub fn window_in_front() -> (isize, String, String, (i32, i32, i32, i32)) {
    (0, String::new(), String::new(), (0, 0, 1920, 1080))
}

/// The window that has the keyboard, ours included.
pub fn front_handle() -> isize {
    #[cfg(windows)]
    unsafe {
        GetForegroundWindow().0 as isize
    }
    #[cfg(not(windows))]
    0
}

/// Whether the screen shows something that is no window of the user's: the lock screen, or Windows asking for
/// administrator rights.
pub fn desk_is_taken() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS};
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) {
            Ok(desk) => {
                let _ = CloseDesktop(desk);
                false
            }
            Err(_) => true,
        }
    }
    #[cfg(not(windows))]
    false
}

pub fn taskbar_window() -> isize {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        FindWindowW(w!("Shell_TrayWnd"), None).map_or(0, |h| h.0 as isize)
    }
    #[cfg(not(windows))]
    0
}

/// Whether Windows keeps our clicks and keys away from this window, or from the one at `spot`, because it runs with
/// higher rights than we do. It drops them without an error.
#[cfg(windows)]
pub fn out_of_reach(window: isize, spot: Option<(i32, i32)>) -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;

    unsafe fn rights(pid: u32) -> Option<u32> {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        opened.ok()?;
        // Room for the label and the SID behind it, aligned for the pointer inside.
        let mut room = [0u64; 16];
        let mut used = 0u32;
        let read = GetTokenInformation(token, TokenIntegrityLevel, Some(room.as_mut_ptr().cast()), std::mem::size_of_val(&room) as u32, &mut used);
        let _ = CloseHandle(token);
        read.ok()?;
        let sid = (*room.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        Some(*GetSidSubAuthority(sid, (*GetSidSubAuthorityCount(sid)).checked_sub(1)? as u32))
    }
    unsafe {
        let owner = |hwnd: HWND| {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            pid
        };
        let ours = GetCurrentProcessId();
        let under = spot.map(|(x, y)| owner(WindowFromPoint(windows::Win32::Foundation::POINT { x, y }))).filter(|p| *p != 0 && *p != ours);
        let pid = under.unwrap_or_else(|| owner(HWND(window as *mut _)));
        pid != 0 && rights(pid).zip(rights(ours)).is_some_and(|(theirs, mine)| theirs > mine)
    }
}

#[cfg(not(windows))]
pub fn out_of_reach(_window: isize, _spot: Option<(i32, i32)>) -> bool {
    false
}

/// Keeps a window of ours that lay under the mouse hidden until it is dropped.
pub struct Aside(Option<isize>);

/// Takes our own window away from a place that is about to be clicked, so that the click reaches what is below.
pub fn step_aside(x: i32, y: i32) -> Aside {
    #[cfg(windows)]
    unsafe {
        let hwnd = GetAncestor(WindowFromPoint(windows::Win32::Foundation::POINT { x, y }), GA_ROOT);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            let _ = ShowWindow(hwnd, SW_HIDE);
            return Aside(Some(hwnd.0 as isize));
        }
    }
    let _ = (x, y);
    Aside(None)
}

impl Drop for Aside {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(hwnd) = self.0 {
            let _ = unsafe { ShowWindow(HWND(hwnd as *mut _), SW_SHOWNA) };
        }
    }
}

/// A window as a recording names it.
pub struct Place {
    pub app: String,
    pub path: String,
    pub title: String,
    pub rect: (i32, i32, i32, i32),
    pub ours: bool,
    /// The taskbar.
    pub shell: bool,
}

pub fn place_at(x: i32, y: i32) -> Option<Place> {
    #[cfg(windows)]
    unsafe {
        place_of(WindowFromPoint(windows::Win32::Foundation::POINT { x, y }))
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        None
    }
}

/// The window that has the keyboard, ours included.
pub fn place_in_front() -> Option<Place> {
    #[cfg(windows)]
    unsafe {
        place_of(GetForegroundWindow())
    }
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
unsafe fn place_of(hwnd: HWND) -> Option<Place> {
    let root = GetAncestor(hwnd, GA_ROOT);
    if root.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(root, Some(&mut pid));
    // A menu has no title of its own.
    let title = [root, GetAncestor(root, GA_ROOTOWNER)].into_iter().map(|w| get_window_title(w)).find(|t| !t.is_empty()).unwrap_or_default();
    let mut class = [0u16; 32];
    let len = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(root, &mut class) as usize;
    Some(Place {
        app: get_process_basename(root),
        path: get_process_path(root),
        title,
        rect: get_window_bounds(root),
        ours: pid == GetCurrentProcessId(),
        shell: String::from_utf16_lossy(&class[..len]).ends_with("TrayWnd"),
    })
}

pub fn bounds(window: isize) -> (i32, i32, i32, i32) {
    #[cfg(windows)]
    {
        get_window_bounds(HWND(window as *mut _))
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        (0, 0, 0, 0)
    }
}

/// Every window of a program that is there to be seen, its menus and other small ones included, the front one first.
pub fn windows_of(app: &str) -> Vec<isize> {
    #[cfg(windows)]
    {
        unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
            if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && cloaked == 0 {
                (*(out.0 as *mut Vec<HWND>)).push(hwnd);
            }
            BOOL(1)
        }
        let mut all: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
        }
        all.into_iter().filter(|h| get_process_basename(*h).eq_ignore_ascii_case(app)).map(|h| h.0 as isize).collect()
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Vec::new()
    }
}

/// The windows that can be switched to, the front one first: `(handle, process, title)`.
#[cfg(windows)]
pub fn open_windows() -> Vec<(isize, String, String)> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<(isize, String, String)>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if !IsWindowVisible(hwnd).as_bool() || pid == GetCurrentProcessId() {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if cloaked != 0 || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return BOOL(1);
        }
        let (title, app) = (get_window_title(hwnd), get_process_basename(hwnd));
        if !is_system_shell_window(&app, &title) {
            out.push((hwnd.0 as isize, app, title));
        }
        BOOL(1)
    }
    let mut out: Vec<(isize, String, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

#[cfg(not(windows))]
pub fn open_windows() -> Vec<(isize, String, String)> {
    Vec::new()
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
    let full = get_process_path(hwnd);
    std::path::Path::new(&full).file_name().map_or("unknown.exe".into(), |n| n.to_string_lossy().to_string())
}

/// The file a window's program was started from; empty when Windows does not tell.
#[cfg(windows)]
fn get_process_path(hwnd: HWND) -> String {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return String::new();
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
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
        if ok.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..size as usize])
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
    fn a_picture_is_made_to_fit() {
        // Noise is the hardest there is.
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        let frame = Frame::new(1920, 1080, (0..1920 * 1080 * 4).map(|_| noise()).collect()).shrunk(1280);
        assert_eq!((frame.width, frame.height), (1280, 720));
        for limit in [190 * 1024, 60 * 1024] {
            let jpeg = frame.jpeg(limit).unwrap();
            assert!(jpeg.len() <= limit && jpeg.starts_with(&[0xff, 0xd8]));
        }
    }

    /// What reaches the model has to show the screen: a black picture is how this once went wrong.
    #[test]
    #[ignore = "needs a desktop"]
    fn a_grab_shows_the_screen() {
        let (_, _, _, area) = window_in_front();
        let started = std::time::Instant::now();
        let frame = grab_screen(area, 1280).unwrap();
        let grabbed = started.elapsed();
        let jpeg = frame.jpeg(190 * 1024).unwrap();
        let shades: std::collections::HashSet<[u8; 3]> = frame.bgra.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
        println!("{}x{} 截屏 {grabbed:?} 连压缩 {:?} {} 字节 {} 种颜色", frame.width, frame.height, started.elapsed(), jpeg.len(), shades.len());
        assert!(shades.len() > 50);
    }
}
