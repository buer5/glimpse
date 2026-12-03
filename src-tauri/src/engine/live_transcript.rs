//! Real-time meeting & voice transcript worker for LiveTranscriptView.
//! Captures 16kHz microphone audio via Win32 waveIn, segments speech using Silero VAD
//! (or RMS fallback), transcribes via Sherpa Recognizer, and emits `glimpse://live-transcript`.

use crate::engine::voice_text::{
    apply_personal_lexicon, clean_filler_words, extract_transcript_action_item,
};
use crate::state::AppState;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const RATE: usize = 16_000;
const FRAME_SAMPLES: usize = 800; // 50ms
const END_SILENCE: Duration = Duration::from_millis(750);
const MAX_SEGMENT: Duration = Duration::from_secs(7);

#[derive(Debug, Clone, Serialize)]
pub struct LiveTranscriptEvent {
    pub id: String,
    pub time: String,
    pub speaker: String,
    pub text: String,
    pub action_item: Option<String>,
    pub source_mode: String,
}

struct LiveCtrl {
    stop: Option<Arc<AtomicBool>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

static LIVE_CTRL: OnceLock<Mutex<LiveCtrl>> = OnceLock::new();
static LIVE_ACTIVE: AtomicBool = AtomicBool::new(false);

fn live_ctrl() -> &'static Mutex<LiveCtrl> {
    LIVE_CTRL.get_or_init(|| {
        Mutex::new(LiveCtrl {
            stop: None,
            handle: None,
        })
    })
}

pub fn is_running() -> bool {
    LIVE_ACTIVE.load(Ordering::Acquire)
}

pub fn start(app: &AppHandle, source: String) -> Result<String, String> {
    stop_inner(app, false);

    let cfg = app.state::<AppState>().runtime.lock().unwrap().config.voice.clone();
    let model_dir = PathBuf::from(&cfg.model_dir);
    if cfg.active_asr_id.is_empty()
        || !crate::engine::voice::model_root(&model_dir, &cfg.active_asr_id).is_dir()
    {
        return Err("请先在语音设置中下载一个本地识别模型".into());
    }

    LIVE_ACTIVE.store(true, Ordering::Release);
    // Release KWS microphone handle while live transcript owns the mic.
    crate::engine::voice_live::sync(app);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = stop_flag.clone();
    let app_clone = app.clone();
    let src_clone = source.clone();

    let handle = std::thread::spawn(move || {
        worker(app_clone, src_clone, stop_clone);
    });

    {
        let mut c = live_ctrl().lock().unwrap();
        c.stop = Some(stop_flag);
        c.handle = Some(handle);
    }

    if source == "system" {
        Ok("当前系统环境使用麦克风通道进行实时转写（建议外放或近场拾音）".to_string())
    } else {
        Ok("已开启实时语音转写".to_string())
    }
}

pub fn stop(app: &AppHandle) {
    stop_inner(app, true);
}

fn stop_inner(app: &AppHandle, resync_kws: bool) {
    let (stop_flag, handle) = {
        let mut c = live_ctrl().lock().unwrap();
        (c.stop.take(), c.handle.take())
    };
    if let Some(s) = stop_flag {
        s.store(true, Ordering::Release);
    }
    if let Some(h) = handle {
        let _ = h.join();
    }
    LIVE_ACTIVE.store(false, Ordering::Release);
    if resync_kws {
        crate::engine::voice_live::sync(app);
    }
}

#[cfg(windows)]
fn worker(app: AppHandle, source_mode: String, stop: Arc<AtomicBool>) {
    use windows::core::PSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    let cfg = app.state::<AppState>().runtime.lock().unwrap().config.voice.clone();
    let model_dir = PathBuf::from(&cfg.model_dir);

    let rec = match crate::engine::voice_sherpa::Recognizer::new(&model_dir, &cfg.active_asr_id) {
        Ok(r) => r,
        Err(e) => {
            crate::engine::voice::log_voice(&format!("live_transcript recognizer error: {e}"));
            LIVE_ACTIVE.store(false, Ordering::Release);
            return;
        }
    };
    let silero = crate::engine::voice_live::silero_path(&model_dir);
    let mut vad = if silero.is_file() {
        crate::engine::voice_sherpa::Vad::new(&model_dir, &silero).ok()
    } else {
        None
    };

    let dev_id = crate::win::audio_tools::find_mic_device_id(&cfg.mic_device);
    let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else {
        LIVE_ACTIVE.store(false, Ordering::Release);
        return;
    };
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: (RATE * 2) as u32,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut hwi = HWAVEIN::default();
    if unsafe { waveInOpen(Some(&mut hwi), dev_id, &format, event.0 as usize, 0, CALLBACK_EVENT) } != 0 {
        unsafe {
            let _ = CloseHandle(event);
        }
        LIVE_ACTIVE.store(false, Ordering::Release);
        return;
    }

    const BUFS: usize = 6;
    let mut bufs: Vec<Box<[i16; FRAME_SAMPLES]>> = Vec::with_capacity(BUFS);
    let mut hdrs: Vec<Box<WAVEHDR>> = Vec::with_capacity(BUFS);
    for _ in 0..BUFS {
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
        LIVE_ACTIVE.store(false, Ordering::Release);
        return;
    }

    let mut next = 0usize;
    let mut segment: Vec<f32> = Vec::new();
    let mut vad_pending: Vec<f32> = Vec::new();
    let mut in_speech = false;
    let mut speech_started = Instant::now();
    let mut last_voice = Instant::now();

    while !stop.load(Ordering::Acquire) {
        let hdr = hdrs[next].as_mut();
        if (hdr.dwFlags & WHDR_DONE) == 0 {
            unsafe {
                WaitForSingleObject(event, 100);
            }
            continue;
        }
        let n = (hdr.dwBytesRecorded as usize / 2).min(FRAME_SAMPLES);
        let samples: Vec<f32> = bufs[next][..n].iter().map(|&s| s as f32 / 32768.0).collect();
        hdr.dwFlags &= !WHDR_DONE;
        hdr.dwBytesRecorded = 0;
        unsafe {
            let _ = waveInAddBuffer(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
        }
        next = (next + 1) % BUFS;

        let rms = if samples.is_empty() {
            0.0
        } else {
            (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt()
        };

        let speaking = match vad.as_mut() {
            Some(v) => {
                vad_pending.extend_from_slice(&samples);
                let mut any = false;
                while vad_pending.len() >= crate::engine::voice_sherpa::VAD_WINDOW {
                    let w: Vec<f32> = vad_pending.drain(..crate::engine::voice_sherpa::VAD_WINDOW).collect();
                    any |= v.speaking(&w);
                }
                any
            }
            None => rms > 0.015,
        };

        if speaking {
            if !in_speech {
                in_speech = true;
                speech_started = Instant::now();
            }
            last_voice = Instant::now();
            segment.extend_from_slice(&samples);
        } else if in_speech {
            segment.extend_from_slice(&samples);
        }

        let flush = in_speech
            && (last_voice.elapsed() >= END_SILENCE || speech_started.elapsed() >= MAX_SEGMENT);
        if flush {
            in_speech = false;
            let raw_audio = std::mem::take(&mut segment);
            if raw_audio.len() >= RATE / 3 {
                let norm = crate::engine::voice_live::normalize(&raw_audio);
                let raw_text = rec.decode(&norm);
                let mut text = crate::engine::voice_live::clean_text(&raw_text);
                if !text.is_empty() {
                    let cur_cfg = app.state::<AppState>().runtime.lock().unwrap().config.voice.clone();
                    text = apply_personal_lexicon(&text, &cur_cfg.lexicon_rules);
                    if cur_cfg.filler_cleanup {
                        text = clean_filler_words(&text);
                    }
                    if !text.is_empty() {
                        let action_item = extract_transcript_action_item(&text);
                        let ev = LiveTranscriptEvent {
                            id: uuid::Uuid::new_v4().to_string(),
                            time: chrono::Local::now().format("%H:%M:%S").to_string(),
                            speaker: "我".to_string(),
                            text,
                            action_item,
                            source_mode: source_mode.clone(),
                        };
                        let _ = app.emit("glimpse://live-transcript", ev);
                    }
                }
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
    LIVE_ACTIVE.store(false, Ordering::Release);
}

#[cfg(not(windows))]
fn worker(_app: AppHandle, _source_mode: String, _stop: Arc<AtomicBool>) {
    LIVE_ACTIVE.store(false, Ordering::Release);
}
