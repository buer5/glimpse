//! Win32 audio device enumeration, 2.5s acoustic calibration, and clipboard/SendInput
//! helpers for global select-to-rewrite and external dictation.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct MicCalibrationResult {
    pub device: String,
    pub noise_floor: f32,
    pub speech_peak: f32,
    pub snr_db: f32,
    pub recommended_sensitivity: String,
    pub summary: String,
}

#[cfg(windows)]
pub fn list_mic_devices() -> Vec<String> {
    use windows::Win32::Media::Audio::{waveInGetDevCapsW, waveInGetNumDevs, WAVEINCAPSW};

    let count = unsafe { waveInGetNumDevs() };
    let mut devices = Vec::with_capacity(count as usize);
    for id in 0..count {
        let mut caps = WAVEINCAPSW::default();
        let res = unsafe { waveInGetDevCapsW(id as usize, &mut caps, std::mem::size_of::<WAVEINCAPSW>() as u32) };
        if res == 0 {
            let pname = caps.szPname;
            let end = pname.iter().position(|&c| c == 0).unwrap_or(pname.len());
            let name = String::from_utf16_lossy(&pname[..end]).trim().to_string();
            if !name.is_empty() {
                devices.push(name);
            }
        }
    }
    devices
}

#[cfg(not(windows))]
pub fn list_mic_devices() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
pub fn find_mic_device_id(name: &str) -> u32 {
    use windows::Win32::Media::Audio::{waveInGetDevCapsW, waveInGetNumDevs, WAVEINCAPSW, WAVE_MAPPER};

    let target = name.trim();
    if target.is_empty() || target == "系统默认麦克风" {
        return WAVE_MAPPER;
    }
    let target_lower = target.to_lowercase();
    let count = unsafe { waveInGetNumDevs() };
    let mut partial_match: Option<u32> = None;
    for id in 0..count {
        let mut caps = WAVEINCAPSW::default();
        let res = unsafe { waveInGetDevCapsW(id as usize, &mut caps, std::mem::size_of::<WAVEINCAPSW>() as u32) };
        if res == 0 {
            let pname = caps.szPname;
            let end = pname.iter().position(|&c| c == 0).unwrap_or(pname.len());
            let dev_name = String::from_utf16_lossy(&pname[..end]).trim().to_string();
            if dev_name == target {
                return id;
            }
            if partial_match.is_none() && dev_name.to_lowercase().contains(&target_lower) {
                partial_match = Some(id);
            }
        }
    }
    partial_match.unwrap_or(WAVE_MAPPER)
}

#[cfg(not(windows))]
pub fn find_mic_device_id(_name: &str) -> u32 {
    0
}

#[cfg(windows)]
pub fn calibrate_microphone(device_name: &str) -> Result<MicCalibrationResult, String> {
    use windows::core::PSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    const RATE: u32 = 16_000;
    const FRAME_SAMPLES: usize = 800; // 50ms
    const FRAMES: usize = 50; // 2.5s
    const BUF_COUNT: usize = 4;

    let dev_id = find_mic_device_id(device_name);
    let resolved_label = if device_name.trim().is_empty() {
        "系统默认麦克风".to_string()
    } else {
        device_name.trim().to_string()
    };

    let event = unsafe { CreateEventW(None, false, false, None) }
        .map_err(|e| format!("声学自检事件创建失败：{e}"))?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut hwi = HWAVEIN::default();
    let res = unsafe { waveInOpen(Some(&mut hwi), dev_id, &format, event.0 as usize, 0, CALLBACK_EVENT) };
    if res != 0 {
        unsafe {
            let _ = CloseHandle(event);
        }
        return Err(format!("无法打开麦克风（错误码 {res}）"));
    }

    let mut bufs: Vec<Box<[i16; FRAME_SAMPLES]>> = Vec::with_capacity(BUF_COUNT);
    let mut hdrs: Vec<Box<WAVEHDR>> = Vec::with_capacity(BUF_COUNT);
    for _ in 0..BUF_COUNT {
        let mut buf = Box::new([0i16; FRAME_SAMPLES]);
        let mut hdr = Box::new(WAVEHDR {
            lpData: PSTR(buf.as_mut_ptr() as *mut u8),
            dwBufferLength: (FRAME_SAMPLES * 2) as u32,
            ..Default::default()
        });
        unsafe {
            let _ = waveInPrepareHeader(hwi, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            let _ = waveInAddBuffer(hwi, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
        }
        bufs.push(buf);
        hdrs.push(hdr);
    }

    if unsafe { waveInStart(hwi) } != 0 {
        unsafe {
            let _ = waveInClose(hwi);
            let _ = CloseHandle(event);
        }
        return Err("麦克风启动录音失败".into());
    }

    let mut frame_rms = Vec::with_capacity(FRAMES);
    let mut next = 0usize;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(3200);
    while frame_rms.len() < FRAMES && std::time::Instant::now() < deadline {
        let hdr = hdrs[next].as_mut();
        if (hdr.dwFlags & WHDR_DONE) != 0 {
            let n = (hdr.dwBytesRecorded as usize / 2).min(FRAME_SAMPLES);
            if n > 0 {
                let samples = &bufs[next][..n];
                let mean = samples.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / n as f32;
                let rms = (samples
                    .iter()
                    .map(|&s| {
                        let v = s as f32 / 32768.0 - mean;
                        v * v
                    })
                    .sum::<f32>()
                    / n as f32)
                    .sqrt();
                frame_rms.push(rms);
            }
            hdr.dwFlags &= !WHDR_DONE;
            hdr.dwBytesRecorded = 0;
            unsafe {
                let _ = waveInAddBuffer(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
            }
            next = (next + 1) % BUF_COUNT;
        } else {
            unsafe {
                WaitForSingleObject(event, 80);
            }
        }
    }

    unsafe {
        let _ = waveInStop(hwi);
        let _ = waveInReset(hwi);
        for hdr in &mut hdrs {
            let _ = waveInUnprepareHeader(hwi, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
        }
        let _ = waveInClose(hwi);
        let _ = CloseHandle(event);
    }

    if frame_rms.is_empty() {
        return Err("未采集到有效的麦克风音频帧".into());
    }
    frame_rms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let low_idx = ((frame_rms.len() as f32) * 0.3).floor() as usize;
    let noise_floor = frame_rms[low_idx.min(frame_rms.len() - 1)];
    let speech_peak = *frame_rms.last().unwrap_or(&noise_floor);
    let snr_db = 20.0 * (speech_peak.max(0.0005) / noise_floor.max(0.0005)).log10();

    let (recommended_sensitivity, summary) = if noise_floor > 0.015 {
        ("strict".to_string(), "环境底噪偏高，建议采用「严格防误触」模式".to_string())
    } else if noise_floor < 0.005 {
        ("sensitive".to_string(), "环境安静且底噪极低，可启用「灵敏唤醒」".to_string())
    } else {
        ("balanced".to_string(), "麦克风信噪比良好，推荐使用「均衡」模式".to_string())
    };

    Ok(MicCalibrationResult {
        device: resolved_label,
        noise_floor: (noise_floor * 1000.0).round() / 1000.0,
        speech_peak: (speech_peak * 1000.0).round() / 1000.0,
        snr_db: (snr_db * 10.0).round() / 10.0,
        recommended_sensitivity,
        summary,
    })
}

#[cfg(not(windows))]
pub fn calibrate_microphone(device_name: &str) -> Result<MicCalibrationResult, String> {
    Ok(MicCalibrationResult {
        device: device_name.to_string(),
        noise_floor: 0.004,
        speech_peak: 0.18,
        snr_db: 33.0,
        recommended_sensitivity: "balanced".to_string(),
        summary: "默认均衡模式".to_string(),
    })
}

#[cfg(windows)]
fn open_clipboard_with_retry() -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::DataExchange::OpenClipboard;

    let mut last_err = String::new();
    for attempt in 0..5 {
        match unsafe { OpenClipboard(HWND::default()) } {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
    }
    Err(format!("打开剪贴板失败：{last_err}"))
}

#[cfg(windows)]
pub fn read_clipboard_text() -> Option<String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return None;
        }
        if open_clipboard_with_retry().is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let handle: HANDLE = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 1_000_000 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let _ = GlobalUnlock(hglobal);
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn read_clipboard_text() -> Option<String> {
    None
}

#[cfg(windows)]
pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_UNICODETEXT: u32 = 13;
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = utf16.len() * 2;
    unsafe {
        open_clipboard_with_retry()?;
        let res = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| format!("清空剪贴板失败：{e}"))?;
            let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| format!("分配剪贴板内存失败：{e}"))?;
            let ptr = GlobalLock(hglobal) as *mut u16;
            if ptr.is_null() {
                return Err("锁定剪贴板内存失败".into());
            }
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
            let _ = GlobalUnlock(hglobal);
            SetClipboardData(CF_UNICODETEXT, HANDLE(hglobal.0))
                .map_err(|e| format!("写入剪贴板失败：{e}"))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}

#[cfg(not(windows))]
pub fn write_clipboard_text(_text: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn send_ctrl_chord(vk_code: u16) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RMENU,
        VK_RSHIFT,
    };

    let make = |vk: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };

    let mut inputs: Vec<INPUT> = Vec::with_capacity(9);
    // Release Alt/Shift keys if physically held from global shortcut (e.g. Alt+D) so Ctrl+C/V lands cleanly.
    for mod_vk in [VK_LMENU, VK_RMENU, VK_MENU, VK_LSHIFT, VK_RSHIFT] {
        let down = unsafe { (GetAsyncKeyState(mod_vk.0 as i32) as u16 & 0x8000) != 0 };
        if down {
            inputs.push(make(mod_vk.0, KEYEVENTF_KEYUP));
        }
    }
    inputs.push(make(VK_CONTROL.0, KEYBD_EVENT_FLAGS(0)));
    inputs.push(make(vk_code, KEYBD_EVENT_FLAGS(0)));
    inputs.push(make(vk_code, KEYEVENTF_KEYUP));
    inputs.push(make(VK_CONTROL.0, KEYEVENTF_KEYUP));
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Captures the currently selected text in the foreground window using `Ctrl+C`,
/// while preserving and restoring the user's previous clipboard text.
#[cfg(windows)]
pub fn capture_selection_text() -> Option<String> {
    let prev = read_clipboard_text();
    let _ = write_clipboard_text("");
    send_ctrl_chord(0x43); // 'C'
    std::thread::sleep(std::time::Duration::from_millis(110));
    let selected = read_clipboard_text();
    if let Some(old) = prev {
        let _ = write_clipboard_text(&old);
    }
    selected.filter(|s| !s.trim().is_empty())
}

#[cfg(not(windows))]
pub fn capture_selection_text() -> Option<String> {
    None
}

/// Pastes text into the active external window via `Ctrl+V`, then restores the prior clipboard.
#[cfg(windows)]
pub fn paste_text_into_active_window(text: &str) -> Result<(), String> {
    let prev = read_clipboard_text();
    write_clipboard_text(text)?;
    send_ctrl_chord(0x56); // 'V'
    if let Some(old) = prev {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(220));
            let _ = write_clipboard_text(&old);
        });
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn paste_text_into_active_window(_text: &str) -> Result<(), String> {
    Ok(())
}
