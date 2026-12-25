//! Keeps looking at one monitor while the desktop is worked. The GPU hands over every new picture and shrinks it
//! (`DXGI Desktop Duplication`); a small grey copy tells whether anything on it matters, and only then is the picture
//! for the model read back. Whoever wants to see the screen takes the newest one without waiting for it.

use super::capture::{self, Frame};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

pub type Area = (i32, i32, i32, i32);

/// How wide the picture for the model is.
pub const PICTURE_WIDTH: i32 = 1280;
/// How wide the grey copy is at most.
const GLANCE_WIDTH: u32 = 400;
/// The pictures of the last moments, at up to 30 a second.
const KEPT: usize = 6;
const BEAT: Duration = Duration::from_millis(33);
/// The screen has come to rest when nothing moved for this long.
const REST: Duration = Duration::from_millis(80);

/// The screen, small and grey: enough to see that something moved.
struct Glance {
    /// Empty when there was no time to make one.
    grey: Vec<u8>,
}

impl Glance {
    fn of(bgra: &[u8]) -> Self {
        let grey = bgra.chunks_exact(4).map(|p| ((p[2] as u32 * 77 + p[1] as u32 * 150 + p[0] as u32 * 29) >> 8) as u8).collect();
        Self { grey }
    }

    fn changed(&self, before: &Glance) -> usize {
        const NOTICEABLE: u8 = 12;
        if self.grey.len() != before.grey.len() {
            return usize::MAX;
        }
        self.grey.iter().zip(&before.grey).filter(|(a, b)| a.abs_diff(**b) > NOTICEABLE).count()
    }

    /// Whether enough is different to matter: a caret that blinks does not count.
    fn differs_from(&self, before: &Glance) -> bool {
        self.changed(before) > 12
    }

    /// Whether it is as good as another screen.
    fn leapt_from(&self, before: &Glance) -> bool {
        self.changed(before) > self.grey.len() * 35 / 100
    }
}

/// One picture of the monitor `area`.
pub struct Shot {
    pub area: Area,
    pub frame: Frame,
    glance: Glance,
}

impl Shot {
    pub fn differs_from(&self, before: &Shot) -> bool {
        self.area != before.area || (self.comparable(before) && self.glance.differs_from(&before.glance))
    }

    pub fn leapt_from(&self, before: &Shot) -> bool {
        self.area != before.area || (self.comparable(before) && self.glance.leapt_from(&before.glance))
    }

    fn comparable(&self, before: &Shot) -> bool {
        !self.glance.grey.is_empty() && !before.glance.grey.is_empty()
    }
}

type CloseUp = (Area, oneshot::Sender<Result<Frame, String>>);

struct State {
    area: Area,
    shots: VecDeque<Arc<Shot>>,
    /// When the screen last changed in a way that matters.
    moved: Instant,
    /// A window is in front that nobody is to see.
    hidden: bool,
    close_up: Option<CloseUp>,
    over: bool,
}

/// Runs until it is dropped.
pub struct Feed(Arc<Mutex<State>>);

impl Feed {
    /// `private` says of a program and its title whether the screen is to stay dark while that window is in front.
    pub fn open(area: Area, private: impl Fn(&str, &str) -> bool + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State {
            area,
            shots: VecDeque::new(),
            moved: Instant::now(),
            hidden: false,
            close_up: None,
            over: false,
        }));
        let shared = state.clone();
        let _ = std::thread::Builder::new().name("glimpse-screen".into()).spawn(move || watch(&shared, private));
        Self(state)
    }

    /// Turns to another monitor, or to the same one after its size changed.
    pub fn follow(&self, area: Area) {
        let mut s = self.0.lock().unwrap();
        if s.area != area {
            s.area = area;
            s.shots.clear();
            s.moved = Instant::now();
        }
    }

    pub fn hidden(&self) -> bool {
        self.0.lock().unwrap().hidden
    }

    pub fn latest(&self) -> Option<Arc<Shot>> {
        self.0.lock().unwrap().shots.back().cloned()
    }

    /// The newest picture, waiting for the first one after a start or a turn to another monitor.
    pub async fn picture(&self) -> Result<Arc<Shot>, String> {
        const PATIENCE: Duration = Duration::from_millis(1500);
        let started = Instant::now();
        loop {
            if let Some(shot) = self.latest() {
                return Ok(shot);
            }
            if self.hidden() || started.elapsed() > PATIENCE {
                return Err("读不到屏幕".into());
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Waits until the screen has answered what was done at `last` and come to rest, and says whether it moved at all
    /// after `first`.
    pub async fn settled(&self, first: Instant, last: Instant, at_most: Duration) -> bool {
        /// Without an answer by now there will be none.
        const NOTHING: Duration = Duration::from_millis(280);
        loop {
            let moved = self.0.lock().unwrap().moved;
            let answered = moved > last;
            if (answered && moved.elapsed() >= REST) || (!answered && last.elapsed() >= NOTHING) || last.elapsed() >= at_most {
                return moved > first;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// A part of the monitor at full sharpness.
    pub async fn close_up(&self, part: Area) -> Result<Frame, String> {
        let (tx, rx) = oneshot::channel();
        self.0.lock().unwrap().close_up = Some((part, tx));
        match tokio::time::timeout(Duration::from_millis(1200), rx).await {
            Ok(Ok(frame)) => frame,
            _ => Err("读不到屏幕".into()),
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.0.lock().unwrap().over = true;
    }
}

fn watch(shared: &Mutex<State>, private: impl Fn(&str, &str) -> bool) {
    const LOOK_AGAIN: Duration = Duration::from_millis(100);
    let mut source: Option<(Area, Source)> = None;
    let mut front = (0isize, Instant::now() - LOOK_AGAIN);
    let mut hidden = false;
    loop {
        let began = Instant::now();
        let window = capture::front_handle();
        if window != front.0 || front.1.elapsed() >= LOOK_AGAIN {
            front = (window, began);
            let (_, process, title, _) = capture::window_in_front();
            hidden = private(&process, &title);
        }
        let (area, close_up) = {
            let mut s = shared.lock().unwrap();
            if s.over {
                return;
            }
            s.hidden = hidden;
            if hidden {
                s.shots.clear();
            }
            (s.area, s.close_up.take())
        };
        if hidden {
            // Nothing is read, and what the GPU still held is let go.
            source = None;
            if let Some((_, tx)) = close_up {
                let _ = tx.send(Err("前面是隐私窗口".into()));
            }
            std::thread::sleep(BEAT);
            continue;
        }
        if source.as_ref().is_none_or(|(of, _)| *of != area) {
            source = Some((area, Source::open(area)));
        }
        let Some((_, from)) = &mut source else { continue };
        if let Some((part, tx)) = close_up {
            let _ = tx.send(from.close_up(area, part));
        }
        let before = shared.lock().unwrap().shots.back().cloned();
        match from.next(area, before.as_deref()) {
            Ok(Some(shot)) => {
                let mut s = shared.lock().unwrap();
                if s.area == area {
                    if before.is_some_and(|b| b.comparable(&shot)) {
                        s.moved = Instant::now();
                    }
                    if s.shots.len() == KEPT {
                        s.shots.pop_front();
                    }
                    s.shots.push_back(Arc::new(shot));
                }
            }
            Ok(None) => {}
            // The resolution changed, the screen was locked, or a game took it over.
            Err(_) => source = None,
        }
        std::thread::sleep(BEAT.saturating_sub(began.elapsed()));
    }
}

enum Source {
    #[cfg(windows)]
    Gpu(gpu::Duplication),
    /// Remote desktops and turned monitors have no duplication.
    Copy,
}

impl Source {
    fn open(area: Area) -> Self {
        #[cfg(windows)]
        match gpu::Duplication::open(area) {
            Ok(d) => return Self::Gpu(d),
            Err(e) => crate::storage::logs::append("control", &format!("GPU 采集用不了，改用普通截屏：{e}")),
        }
        let _ = area;
        Self::Copy
    }

    /// The next picture, if it is another one than `before`.
    fn next(&mut self, area: Area, before: Option<&Shot>) -> Result<Option<Shot>, String> {
        let other = |glance: &Glance| before.is_none_or(|b| glance.differs_from(&b.glance));
        match self {
            // The first one is copied: the duplication only speaks up once something moves.
            #[cfg(windows)]
            Self::Gpu(d) if before.is_some() => {
                let Some(bgra) = d.glance()? else { return Ok(None) };
                let glance = Glance::of(&bgra);
                if !other(&glance) {
                    return Ok(None);
                }
                Ok(Some(Shot { area, frame: d.picture()?, glance }))
            }
            #[cfg(windows)]
            Self::Gpu(_) => Ok(Some(Shot { area, frame: capture::grab_screen(area, PICTURE_WIDTH)?, glance: Glance { grey: Vec::new() } })),
            Self::Copy => {
                let glance = Glance::of(capture::grab_screen(area, GLANCE_WIDTH as i32)?.bgra());
                if !other(&glance) {
                    return Ok(None);
                }
                Ok(Some(Shot { area, frame: capture::grab_screen(area, PICTURE_WIDTH)?, glance }))
            }
        }
    }

    fn close_up(&self, area: Area, part: Area) -> Result<Frame, String> {
        match self {
            #[cfg(windows)]
            Self::Gpu(d) if d.has_picture() => d.part((part.0 - area.0, part.1 - area.1, part.2 - area.0, part.3 - area.1)),
            _ => capture::grab_screen(part, PICTURE_WIDTH),
        }
    }
}

#[cfg(windows)]
mod gpu {
    use super::{Area, Frame, GLANCE_WIDTH, PICTURE_WIDTH};
    use windows::core::Interface;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    };

    /// One monitor, read through the GPU that shows it. Not to leave the thread it was opened on.
    pub struct Duplication {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        output: IDXGIOutputDuplication,
        /// The whole picture and its halves, quarters and so on, made by the GPU.
        sizes: ID3D11Texture2D,
        view: ID3D11ShaderResourceView,
        size: (u32, u32),
        filled: bool,
    }

    fn told(e: windows::core::Error) -> String {
        e.message()
    }

    impl Duplication {
        pub fn open(area: Area) -> Result<Self, String> {
            unsafe {
                let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(told)?;
                let mut n = 0;
                while let Ok(adapter) = factory.EnumAdapters1(n) {
                    n += 1;
                    let mut m = 0;
                    while let Ok(output) = adapter.EnumOutputs(m) {
                        m += 1;
                        let at = output.GetDesc().map_err(told)?.DesktopCoordinates;
                        if (at.left, at.top, at.right, at.bottom) != area {
                            continue;
                        }
                        let (mut device, mut context) = (None, None);
                        D3D11CreateDevice(
                            &adapter,
                            D3D_DRIVER_TYPE_UNKNOWN,
                            HMODULE::default(),
                            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            None,
                            D3D11_SDK_VERSION,
                            Some(&mut device),
                            None,
                            Some(&mut context),
                        )
                        .map_err(told)?;
                        let (device, context) = device.zip(context).ok_or("没有图形设备")?;
                        let output = output.cast::<IDXGIOutput1>().and_then(|o| o.DuplicateOutput(&device)).map_err(told)?;
                        let desc = output.GetDesc();
                        if ![DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED].contains(&desc.Rotation) {
                            return Err("屏幕是转过来的".into());
                        }
                        let size = (desc.ModeDesc.Width, desc.ModeDesc.Height);
                        let sizes = texture(&device, size, true)?;
                        let mut view = None;
                        device.CreateShaderResourceView(&sizes, None, Some(&mut view)).map_err(told)?;
                        return Ok(Self { device, context, output, sizes, view: view.ok_or("没有图形设备")?, size, filled: false });
                    }
                }
                Err("没有找到这块屏幕".into())
            }
        }

        pub fn has_picture(&self) -> bool {
            self.filled
        }

        /// Takes what is new on the screen and gives it back small: `None` when nothing is.
        pub fn glance(&mut self) -> Result<Option<Vec<u8>>, String> {
            unsafe {
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut got: Option<IDXGIResource> = None;
                match self.output.AcquireNextFrame(5, &mut info, &mut got) {
                    Ok(()) => {}
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                    Err(e) => return Err(told(e)),
                }
                // Without a time only the mouse pointer moved, except for the very first one.
                let new = info.LastPresentTime != 0 || !self.filled;
                if let (true, Some(screen)) = (new, got.as_ref().and_then(|g| g.cast::<ID3D11Texture2D>().ok())) {
                    self.context.CopySubresourceRegion(&self.sizes, 0, 0, 0, 0, &screen, 0, None);
                    self.context.GenerateMips(&self.view);
                }
                drop(got);
                self.output.ReleaseFrame().map_err(told)?;
                if !new {
                    return Ok(None);
                }
                let level = (0..12).find(|l| self.size.0 >> l <= GLANCE_WIDTH).unwrap_or(0);
                let (small, ..) = self.read(level, None)?;
                // One that was only just opened may hand out a black picture first.
                self.filled |= small.iter().enumerate().any(|(i, b)| i % 4 != 3 && *b != 0);
                Ok(self.filled.then_some(small))
            }
        }

        /// The last picture, as wide as the model gets it.
        pub fn picture(&self) -> Result<Frame, String> {
            let level = (0..12).rev().find(|l| self.size.0 >> l >= PICTURE_WIDTH as u32).unwrap_or(0);
            let (bgra, w, h) = self.read(level, None)?;
            Ok(Frame::new(w, h, bgra).shrunk(PICTURE_WIDTH as u32))
        }

        /// A part of the last picture as sharp as it is on the screen.
        pub fn part(&self, (left, top, right, bottom): Area) -> Result<Frame, String> {
            let (w, h) = (self.size.0 as i32, self.size.1 as i32);
            let cut = D3D11_BOX {
                left: left.clamp(0, w - 1) as u32,
                top: top.clamp(0, h - 1) as u32,
                front: 0,
                right: right.clamp(1, w) as u32,
                bottom: bottom.clamp(1, h) as u32,
                back: 1,
            };
            let (bgra, w, h) = self.read(0, Some(cut))?;
            Ok(Frame::new(w, h, bgra).shrunk(PICTURE_WIDTH as u32))
        }

        fn read(&self, level: u32, cut: Option<D3D11_BOX>) -> Result<(Vec<u8>, u32, u32), String> {
            let (w, h) = match &cut {
                Some(c) => (c.right - c.left, c.bottom - c.top),
                None => ((self.size.0 >> level).max(1), (self.size.1 >> level).max(1)),
            };
            unsafe {
                let ours = texture(&self.device, (w, h), false)?;
                self.context.CopySubresourceRegion(&ours, 0, 0, 0, 0, &self.sizes, level, cut.as_ref().map(|c| c as *const _));
                let mut rows = D3D11_MAPPED_SUBRESOURCE::default();
                self.context.Map(&ours, 0, D3D11_MAP_READ, 0, Some(&mut rows)).map_err(told)?;
                let mut bgra = Vec::with_capacity(w as usize * h as usize * 4);
                for y in 0..h as usize {
                    let row = (rows.pData as *const u8).add(y * rows.RowPitch as usize);
                    bgra.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
                }
                self.context.Unmap(&ours, 0);
                Ok((bgra, w, h))
            }
        }
    }

    /// One the GPU keeps with all its smaller sizes, or one that can be read from here.
    unsafe fn texture(device: &ID3D11Device, (w, h): (u32, u32), all_sizes: bool) -> Result<ID3D11Texture2D, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: if all_sizes { 0 } else { 1 },
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if all_sizes { D3D11_USAGE_DEFAULT } else { D3D11_USAGE_STAGING },
            BindFlags: if all_sizes { (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32 } else { 0 },
            CPUAccessFlags: if all_sizes { 0 } else { D3D11_CPU_ACCESS_READ.0 as u32 },
            MiscFlags: if all_sizes { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
        };
        let mut made = None;
        device.CreateTexture2D(&desc, None, Some(&mut made)).map_err(told)?;
        made.ok_or_else(|| "没有图形设备".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(area: Area, grey: Vec<u8>) -> Shot {
        Shot { area, frame: Frame::new(1, 1, vec![0; 4]), glance: Glance { grey } }
    }

    #[test]
    fn a_caret_does_not_count_and_another_page_does() {
        let area = (0, 0, 1920, 1080);
        let before = shot(area, vec![200; 1000]);
        let with = |n: usize| shot(area, (0..1000).map(|i| if i < n { 20 } else { 200 }).collect());
        assert!(!with(5).differs_from(&before));
        assert!(with(40).differs_from(&before) && !with(40).leapt_from(&before));
        assert!(with(600).leapt_from(&before));
        assert!(shot((1920, 0, 3840, 1080), vec![200; 1000]).leapt_from(&before));
        // The copy taken while the duplication starts has nothing to be compared with.
        assert!(!shot(area, Vec::new()).leapt_from(&before) && !with(600).differs_from(&shot(area, Vec::new())));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs a desktop where something moves"]
    fn the_gpu_keeps_up() {
        let area = capture::window_in_front().3;
        let mut gpu = gpu::Duplication::open(area).unwrap();
        let (mut looks, mut new, mut longest) = (0, 0, Duration::ZERO);
        let mut spent = Duration::ZERO;
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(3) {
            let started = Instant::now();
            new += gpu.glance().unwrap().is_some() as u32;
            looks += 1;
            // Waiting for something new takes no work.
            let took = started.elapsed();
            (spent, longest) = (spent + took, longest.max(took));
            std::thread::sleep(BEAT.saturating_sub(took));
        }
        println!("3 秒看了 {looks} 次，{new} 次有新画面，平均 {:?}，最长 {longest:?}", spent / looks);
        let started = Instant::now();
        let picture = gpu.picture().unwrap();
        println!("整张 {}x{} {:?}", picture.width, picture.height, started.elapsed());
        let started = Instant::now();
        let part = gpu.part((0, 0, 640, 360)).unwrap();
        println!("局部 {}x{} {:?}", part.width, part.height, started.elapsed());
        assert!(new > 0 && looks > 60);
        if let Ok(to) = std::env::var("GLIMPSE_FEED_OUT") {
            std::fs::write(to, picture.jpeg(190 * 1024).unwrap()).unwrap();
        }
    }

    #[tokio::test]
    #[ignore = "needs a desktop"]
    async fn the_feed_is_there_at_once_and_stays_dark_in_front_of_a_private_window() {
        let area = capture::window_in_front().3;
        let feed = Feed::open(area, |_, _| false);
        let started = Instant::now();
        let shot = feed.picture().await.unwrap();
        println!("第一张 {:?}，{}x{}", started.elapsed(), shot.frame.width, shot.frame.height);
        tokio::time::sleep(Duration::from_millis(400)).await;
        let started = Instant::now();
        let (l, t, ..) = area;
        let near = feed.close_up((l, t, l + 640, t + 360)).await.unwrap();
        assert_eq!((near.width, near.height), (640, 360));
        println!("局部 {:?}", started.elapsed());
        let jpeg = feed.latest().unwrap().frame.jpeg(190 * 1024).unwrap();
        println!("压缩后 {}KB", jpeg.len() / 1024);
        assert!(jpeg.len() <= 190 * 1024);
        if let Ok(to) = std::env::var("GLIMPSE_FEED_OUT") {
            std::fs::write(to, &jpeg).unwrap();
        }
        let dark = Feed::open(area, |_, _| true);
        assert!(dark.picture().await.is_err() && dark.hidden() && dark.latest().is_none());
    }
}
