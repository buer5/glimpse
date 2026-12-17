//! Real-time dual-channel meeting & voice transcript engine for LiveTranscriptView.
//! Supports parallel Windows WASAPI Loopback capture (system audio) and Win32 waveIn
//! microphone capture, each with DC blocking, 300ms preroll, and Silero VAD segmentation,
//! sharing a single Sherpa Recognizer to emit `glimpse://live-transcript` events.

use crate::engine::voice_text::{
    apply_personal_lexicon, clean_filler_words, extract_transcript_action_item,
};
use crate::state::AppState;
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const RATE: usize = 16_000;
const FRAME_SAMPLES: usize = 800; // 50ms
const PREROLL_SAMPLES: usize = RATE * 3 / 10; // 300ms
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
    handles: Vec<std::thread::JoinHandle<()>>,
}

static LIVE_CTRL: OnceLock<Mutex<LiveCtrl>> = OnceLock::new();
static LIVE_ACTIVE: AtomicBool = AtomicBool::new(false);

fn live_ctrl() -> &'static Mutex<LiveCtrl> {
    LIVE_CTRL.get_or_init(|| {
        Mutex::new(LiveCtrl {
            stop: None,
            handles: Vec::new(),
        })
    })
}

pub fn is_running() -> bool {
    LIVE_ACTIVE.load(Ordering::Acquire)
}

/// Converts multi-channel float samples at `src_rate` into 16kHz mono float32 samples.
pub fn resample_to_16k_mono(samples: &[f32], src_rate: u32, channels: u16) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    let ch = channels.max(1) as usize;
    let total_frames = samples.len() / ch;
    if total_frames == 0 {
        return Vec::new();
    }
    let mut mono = Vec::with_capacity(total_frames);
    for f in 0..total_frames {
        let mut sum = 0.0_f32;
        for c in 0..ch {
            sum += samples[f * ch + c];
        }
        mono.push(sum / ch as f32);
    }
    if src_rate == RATE as u32 {
        return mono;
    }
    let out_len = ((total_frames as u64 * RATE as u64) / src_rate as u64).max(1) as usize;
    let step = src_rate as f64 / RATE as f64;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = (pos.floor() as usize).min(total_frames - 1);
        let frac = (pos - idx as f64) as f32;
        let s0 = mono[idx];
        let s1 = mono[(idx + 1).min(total_frames - 1)];
        out.push(s0 + (s1 - s0) * frac);
    }
    out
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

    let rec = crate::engine::voice_sherpa::Recognizer::new(&model_dir, &cfg.active_asr_id)?;
    let shared_rec = Arc::new(Mutex::new(rec));

    LIVE_ACTIVE.store(true, Ordering::Release);
    // Release KWS microphone handle while live transcript owns the mic.
    crate::engine::voice_live::sync(app);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();
    let mut system_ok = false;

    let want_mic = source != "system";
    let want_sys = source == "both" || source == "system";

    #[cfg(windows)]
    if want_sys {
        let (tx_ready, rx_ready) = std::sync::mpsc::channel::<Result<(), String>>();
        let app_c = app.clone();
        let rec_c = shared_rec.clone();
        let stop_c = stop_flag.clone();
        let src_c = source.clone();
        let dir_c = model_dir.clone();
        let h = std::thread::spawn(move || {
            system_loopback_worker(app_c, dir_c, rec_c, src_c, stop_c, tx_ready);
        });
        if matches!(rx_ready.recv_timeout(Duration::from_millis(1200)), Ok(Ok(()))) {
            system_ok = true;
            handles.push(h);
        } else {
            let _ = h.join();
        }
    }

    if want_mic || (want_sys && !system_ok) {
        let app_c = app.clone();
        let rec_c = shared_rec.clone();
        let stop_c = stop_flag.clone();
        let src_c = source.clone();
        let dir_c = model_dir.clone();
        handles.push(std::thread::spawn(move || {
            mic_worker(app_c, dir_c, rec_c, src_c, stop_c);
        }));
    }

    if handles.is_empty() {
        LIVE_ACTIVE.store(false, Ordering::Release);
        crate::engine::voice_live::sync(app);
        return Err("无法启动实时转写采集通道".into());
    }

    {
        let mut c = live_ctrl().lock().unwrap();
        c.stop = Some(stop_flag);
        c.handles = handles;
    }

    if source == "both" {
        if system_ok {
            Ok("双路采集运行中（我 + 系统音频）".to_string())
        } else {
            Ok("系统音频不可用，已自动切至麦克风实时转写".to_string())
        }
    } else if source == "system" {
        if system_ok {
            Ok("系统音频通道实时转写中".to_string())
        } else {
            Ok("系统音频不可用，已回退麦克风近场拾音".to_string())
        }
    } else {
        Ok("麦克风通道实时转写中".to_string())
    }
}

pub fn stop(app: &AppHandle) {
    stop_inner(app, true);
}

fn stop_inner(app: &AppHandle, resync_kws: bool) {
    let (stop_flag, handles) = {
        let mut c = live_ctrl().lock().unwrap();
        (c.stop.take(), std::mem::take(&mut c.handles))
    };
    if let Some(s) = stop_flag {
        s.store(true, Ordering::Release);
    }
    for h in handles {
        let _ = h.join();
    }
    LIVE_ACTIVE.store(false, Ordering::Release);
    if resync_kws {
        crate::engine::voice_live::sync(app);
    }
    crate::engine::aec::clear_reference();
}

struct DcFilter {
    prev_in: f32,
    prev_out: f32,
}

impl DcFilter {
    fn new() -> Self {
        Self { prev_in: 0.0, prev_out: 0.0 }
    }

    fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(samples.len());
        for &x in samples {
            let y = x - self.prev_in + 0.995 * self.prev_out;
            self.prev_in = x;
            self.prev_out = y;
            out.push(y);
        }
        out
    }
}

const MAX_SPEAKERS: usize = 8;
const SPEAKER_MATCH_THRESHOLD: f32 = 0.72;
const SPEAKER_STICKY_BONUS: f32 = 0.05;
const SPEAKER_STICKY_WINDOW: Duration = Duration::from_millis(2500);

#[derive(Debug, Clone)]
struct SpeakerCluster {
    label: String,
    centroid: [f32; 8],
    count: usize,
}

/// Lightweight acoustic speaker diarizer for 16 kHz mono speech segments.
/// Extracts pitch (F0 via autocorrelation), vocal-tract tilt, ZCR, and 4 formant-band
/// Goertzel energies into an L2-normalized 8-D voiceprint and clusters turns online.
pub struct SpeakerTracker {
    clusters: Vec<SpeakerCluster>,
    last_idx: Option<usize>,
    last_time: Option<Instant>,
}

impl SpeakerTracker {
    pub fn new() -> Self {
        Self {
            clusters: Vec::new(),
            last_idx: None,
            last_time: None,
        }
    }

    pub fn identify(&mut self, samples: &[f32]) -> String {
        self.identify_at(samples, Instant::now())
    }

    fn identify_at(&mut self, samples: &[f32], now: Instant) -> String {
        let Some(feat) = extract_voiceprint(samples) else {
            return self
                .last_idx
                .and_then(|i| self.clusters.get(i))
                .map(|c| c.label.clone())
                .unwrap_or_else(|| "说话人 1".to_string());
        };

        let sticky_ok = self
            .last_time
            .map(|t| now.saturating_duration_since(t) <= SPEAKER_STICKY_WINDOW)
            .unwrap_or(false);

        let mut best_idx: Option<usize> = None;
        let mut best_score = -1.0_f32;
        for (i, cluster) in self.clusters.iter().enumerate() {
            let mut sim = dot8(&feat, &cluster.centroid);
            if sticky_ok && self.last_idx == Some(i) {
                sim += SPEAKER_STICKY_BONUS;
            }
            if sim > best_score {
                best_score = sim;
                best_idx = Some(i);
            }
        }

        let assigned = match best_idx {
            Some(i) if best_score >= SPEAKER_MATCH_THRESHOLD || self.clusters.len() >= MAX_SPEAKERS => {
                let c = &mut self.clusters[i];
                let alpha = (1.0 / (c.count as f32 + 1.0)).clamp(0.15, 0.35);
                for k in 0..8 {
                    c.centroid[k] = c.centroid[k] * (1.0 - alpha) + feat[k] * alpha;
                }
                normalize8(&mut c.centroid);
                c.count += 1;
                i
            }
            _ => {
                let id = self.clusters.len() + 1;
                self.clusters.push(SpeakerCluster {
                    label: format!("说话人 {id}"),
                    centroid: feat,
                    count: 1,
                });
                self.clusters.len() - 1
            }
        };

        self.last_idx = Some(assigned);
        self.last_time = Some(now);
        self.clusters[assigned].label.clone()
    }
}

fn dot8(a: &[f32; 8], b: &[f32; 8]) -> f32 {
    let mut s = 0.0_f32;
    for i in 0..8 {
        s += a[i] * b[i];
    }
    s
}

fn normalize8(v: &mut [f32; 8]) {
    let norm = dot8(v, v).sqrt();
    if norm > 1e-6 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

fn goertzel_power(frame: &[f32], target_hz: f32) -> f32 {
    let omega = 2.0 * std::f32::consts::PI * target_hz / RATE as f32;
    let coeff = 2.0 * omega.cos();
    let mut s1 = 0.0_f32;
    let mut s2 = 0.0_f32;
    for &x in frame {
        let s0 = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0) / (frame.len().max(1) as f32)
}

fn estimate_frame_pitch_hz(frame: &[f32]) -> Option<f32> {
    let n = frame.len();
    if n < 240 {
        return None;
    }
    let energy: f32 = frame.iter().map(|v| v * v).sum();
    if energy < 1e-4 {
        return None;
    }
    // Lag 45 (~355 Hz) to 210 (~76 Hz) covers adult human speech fundamentals.
    let min_lag = 45usize;
    let max_lag = 210.min(n - 1);
    let mut corrs = Vec::with_capacity(max_lag - min_lag + 1);
    let mut best_corr = 0.0_f32;
    let mut best_lag = 0usize;
    for lag in min_lag..=max_lag {
        let mut num = 0.0_f32;
        let mut e0 = 0.0_f32;
        let mut e1 = 0.0_f32;
        let len = n - lag;
        for i in 0..len {
            let a = frame[i];
            let b = frame[i + lag];
            num += a * b;
            e0 += a * a;
            e1 += b * b;
        }
        let denom = (e0 * e1).sqrt();
        let corr = if denom > 1e-6 { num / denom } else { 0.0 };
        if corr > best_corr {
            best_corr = corr;
            best_lag = lag;
        }
        corrs.push((lag, corr));
    }
    if best_corr < 0.42 || best_lag == 0 {
        return None;
    }
    // Prefer the shortest lag (fundamental F0) that forms a strong local peak (>= 88% of global max)
    // to prevent subharmonic octave-halving errors (picking 2*T instead of T).
    let peak_floor = (best_corr * 0.88).max(0.42);
    for idx in 1..corrs.len().saturating_sub(1) {
        let (lag, c) = corrs[idx];
        if c >= peak_floor && c >= corrs[idx - 1].1 && c >= corrs[idx + 1].1 {
            return Some(RATE as f32 / lag as f32);
        }
    }
    Some(RATE as f32 / best_lag as f32)
}

fn extract_voiceprint(samples: &[f32]) -> Option<[f32; 8]> {
    const WIN: usize = 480; // 30ms
    const HOP: usize = 240; // 15ms
    if samples.len() < WIN {
        return None;
    }

    let mut pitches = Vec::new();
    let mut zcr_sum = 0.0_f32;
    let mut r1_sum = 0.0_f32;
    let mut bands = [0.0_f32; 4];
    let mut voiced_frames = 0usize;

    let mut start = 0usize;
    while start + WIN <= samples.len() {
        let frame = &samples[start..start + WIN];
        let rms = (frame.iter().map(|v| v * v).sum::<f32>() / WIN as f32).sqrt();
        if rms > 0.012 {
            voiced_frames += 1;
            if let Some(f0) = estimate_frame_pitch_hz(frame) {
                pitches.push(f0);
            }
            let mut zc = 0usize;
            let mut r0 = 1e-8_f32;
            let mut r1 = 0.0_f32;
            for i in 1..WIN {
                if (frame[i] >= 0.0) != (frame[i - 1] >= 0.0) {
                    zc += 1;
                }
                r0 += frame[i] * frame[i];
                r1 += frame[i] * frame[i - 1];
            }
            zcr_sum += zc as f32 / WIN as f32;
            r1_sum += (r1 / r0).clamp(-1.0, 1.0);

            // 4 representative vocal formant bands
            bands[0] += goertzel_power(frame, 220.0) + goertzel_power(frame, 340.0);
            bands[1] += goertzel_power(frame, 550.0) + goertzel_power(frame, 850.0);
            bands[2] += goertzel_power(frame, 1300.0) + goertzel_power(frame, 1950.0);
            bands[3] += goertzel_power(frame, 2800.0) + goertzel_power(frame, 3800.0);
        }
        start += HOP;
    }

    if voiced_frames < 3 {
        return None;
    }

    let f0_median = if !pitches.is_empty() {
        pitches.sort_by(|a, b| a.total_cmp(b));
        pitches[pitches.len() / 2]
    } else {
        160.0
    };
    let f0_centered = ((f0_median - 175.0) / 100.0).clamp(-1.5, 1.5);
    let f0_spread = if pitches.len() >= 4 {
        let p25 = pitches[pitches.len() / 4];
        let p75 = pitches[(pitches.len() * 3) / 4];
        ((p75 - p25) / 120.0 - 0.25).clamp(-1.0, 1.0)
    } else {
        0.0
    };

    let vf = voiced_frames as f32;
    let zcr_centered = (((zcr_sum / vf) - 0.12) * 5.0).clamp(-1.5, 1.5);
    let tilt_centered = (((r1_sum / vf) - 0.65) * 2.5).clamp(-1.5, 1.5);

    let total_band = (bands.iter().sum::<f32>()).max(1e-8);
    let log_bands = [
        ((bands[0] / total_band) * 4.0).ln_1p(),
        ((bands[1] / total_band) * 4.0).ln_1p(),
        ((bands[2] / total_band) * 4.0).ln_1p(),
        ((bands[3] / total_band) * 4.0).ln_1p(),
    ];
    let band_mean = (log_bands[0] + log_bands[1] + log_bands[2] + log_bands[3]) * 0.25;

    // Zero-centered voiceprint: distinct voices span different directions in [-1, 1]^8.
    let mut feat = [
        f0_centered * 2.2,
        f0_spread * 0.6,
        zcr_centered * 1.1,
        tilt_centered * 1.0,
        (log_bands[0] - band_mean) * 1.8,
        (log_bands[1] - band_mean) * 1.8,
        (log_bands[2] - band_mean) * 1.8,
        (log_bands[3] - band_mean) * 1.8,
    ];
    normalize8(&mut feat);
    Some(feat)
}

struct Segmenter {
    dc: DcFilter,
    vad: Option<crate::engine::voice_sherpa::Vad>,
    vad_pending: Vec<f32>,
    preroll: VecDeque<f32>,
    segment: Vec<f32>,
    in_speech: bool,
    speech_started: Instant,
    last_voice: Instant,
    speaker: &'static str,
    diarizer: Option<SpeakerTracker>,
    source_mode: String,
}

impl Segmenter {
    fn new(model_dir: &PathBuf, speaker: &'static str, diarize: bool, source_mode: String) -> Self {
        let silero = crate::engine::voice_live::silero_path(model_dir);
        let vad = if silero.is_file() {
            crate::engine::voice_sherpa::Vad::new(model_dir, &silero).ok()
        } else {
            None
        };
        let now = Instant::now();
        Self {
            dc: DcFilter::new(),
            vad,
            vad_pending: Vec::new(),
            preroll: VecDeque::with_capacity(PREROLL_SAMPLES),
            segment: Vec::new(),
            in_speech: false,
            speech_started: now,
            last_voice: now,
            speaker,
            diarizer: diarize.then(SpeakerTracker::new),
            source_mode,
        }
    }

    fn push(
        &mut self,
        app: &AppHandle,
        rec: &Arc<Mutex<crate::engine::voice_sherpa::Recognizer>>,
        samples: &[f32],
    ) {
        if samples.is_empty() {
            return;
        }
        let clean = self.dc.process(samples);
        let rms = (clean.iter().map(|v| v * v).sum::<f32>() / clean.len() as f32).sqrt();
        let speaking = match self.vad.as_mut() {
            Some(v) => {
                self.vad_pending.extend_from_slice(&clean);
                let mut any = false;
                while self.vad_pending.len() >= crate::engine::voice_sherpa::VAD_WINDOW {
                    let w: Vec<f32> = self.vad_pending.drain(..crate::engine::voice_sherpa::VAD_WINDOW).collect();
                    any |= v.speaking(&w);
                }
                any
            }
            None => rms > 0.015,
        };

        if speaking {
            if !self.in_speech {
                self.in_speech = true;
                self.speech_started = Instant::now();
                self.segment.extend(self.preroll.iter().copied());
            }
            self.last_voice = Instant::now();
            self.segment.extend_from_slice(&clean);
        } else if self.in_speech {
            self.segment.extend_from_slice(&clean);
        } else {
            for &x in &clean {
                if self.preroll.len() == PREROLL_SAMPLES {
                    self.preroll.pop_front();
                }
                self.preroll.push_back(x);
            }
        }

        let flush = self.in_speech
            && (self.last_voice.elapsed() >= END_SILENCE || self.speech_started.elapsed() >= MAX_SEGMENT);
        if flush {
            self.in_speech = false;
            self.preroll.clear();
            let raw_audio = std::mem::take(&mut self.segment);
            if raw_audio.len() >= RATE / 3 {
                let norm = crate::engine::voice_live::normalize(&raw_audio);
                let raw_text = rec.lock().unwrap().decode(&norm);
                let mut text = crate::engine::voice_live::clean_text(&raw_text);
                if !text.is_empty() {
                    let cur_cfg = app.state::<AppState>().runtime.lock().unwrap().config.voice.clone();
                    text = apply_personal_lexicon(&text, &cur_cfg.lexicon_rules);
                    if cur_cfg.filler_cleanup {
                        text = clean_filler_words(&text);
                    }
                    if !text.is_empty() {
                        let speaker_label = match self.diarizer.as_mut() {
                            Some(tracker) => tracker.identify(&raw_audio),
                            None => self.speaker.to_string(),
                        };
                        let action_item = extract_transcript_action_item(&text);
                        let ev = LiveTranscriptEvent {
                            id: uuid::Uuid::new_v4().to_string(),
                            time: chrono::Local::now().format("%H:%M:%S").to_string(),
                            speaker: speaker_label,
                            text,
                            action_item,
                            source_mode: self.source_mode.clone(),
                        };
                        let _ = app.emit("glimpse://live-transcript", ev);
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn mic_worker(
    app: AppHandle,
    model_dir: PathBuf,
    rec: Arc<Mutex<crate::engine::voice_sherpa::Recognizer>>,
    source_mode: String,
    stop: Arc<AtomicBool>,
) {
    use windows::core::PSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    let mic_device = app.state::<AppState>().runtime.lock().unwrap().config.voice.mic_device.clone();
    let dev_id = crate::win::audio_tools::find_mic_device_id(&mic_device);
    let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else {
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
        return;
    }

    let mut next = 0usize;
    let use_aec = source_mode == "both";
    let mut aec = crate::engine::aec::AecProcessor::new();
    let mut seg = Segmenter::new(&model_dir, "我", false, source_mode);

    while !stop.load(Ordering::Acquire) {
        let hdr = hdrs[next].as_mut();
        if (hdr.dwFlags & WHDR_DONE) == 0 {
            unsafe {
                WaitForSingleObject(event, 80);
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
        if use_aec && crate::engine::aec::has_active_reference() {
            let aec_enabled = app.state::<AppState>().runtime.lock().unwrap().config.voice.aec_enabled;
            if aec_enabled {
                let out = aec.process_with_global_ref(&samples);
                if out.echo_only {
                    // Feed silence so speaker loopback leaking into the mic never duplicates remote speech onto "我".
                    let silence = vec![0.0_f32; out.cleaned.len()];
                    seg.push(&app, &rec, &silence);
                } else {
                    seg.push(&app, &rec, &out.cleaned);
                }
                continue;
            }
        }
        seg.push(&app, &rec, &samples);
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
}

#[cfg(not(windows))]
fn mic_worker(
    _app: AppHandle,
    _model_dir: PathBuf,
    _rec: Arc<Mutex<crate::engine::voice_sherpa::Recognizer>>,
    _source_mode: String,
    _stop: Arc<AtomicBool>,
) {}

#[cfg(windows)]
fn system_loopback_worker(
    app: AppHandle,
    model_dir: PathBuf,
    rec: Arc<Mutex<crate::engine::voice_sherpa::Recognizer>>,
    source_mode: String,
    stop: Arc<AtomicBool>,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let init_res = (|| -> Result<(IAudioClient, IAudioCaptureClient, u32, u16, bool), String> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("IMMDeviceEnumerator failed: {e}"))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("GetDefaultAudioEndpoint failed: {e}"))?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("Activate IAudioClient failed: {e}"))?;
            let mix_ptr = client
                .GetMixFormat()
                .map_err(|e| format!("GetMixFormat failed: {e}"))?;
            let fmt = &*mix_ptr;
            let sample_rate = fmt.nSamplesPerSec;
            let channels = fmt.nChannels;
            let bits = fmt.wBitsPerSample;
            let tag = fmt.wFormatTag;
            // WAVE_FORMAT_IEEE_FLOAT = 3, WAVE_FORMAT_EXTENSIBLE = 0xFFFE (Windows default mix is 32-bit float)
            let is_float = bits == 32 && (tag == 3 || tag == 0xFFFE);
            let res = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000, // 200ms buffer (100ns units)
                0,
                mix_ptr,
                None,
            );
            CoTaskMemFree(Some(mix_ptr as *const _));
            res.map_err(|e| format!("IAudioClient::Initialize loopback failed: {e}"))?;
            let capture: IAudioCaptureClient = client
                .GetService()
                .map_err(|e| format!("GetService IAudioCaptureClient failed: {e}"))?;
            client
                .Start()
                .map_err(|e| format!("IAudioClient::Start failed: {e}"))?;
            Ok((client, capture, sample_rate, channels, is_float))
        }
    })();

    let (client, capture, src_rate, channels, is_float) = match init_res {
        Ok(v) => {
            let _ = ready.send(Ok(()));
            v
        }
        Err(e) => {
            crate::engine::voice::log_voice(&format!("WASAPI loopback unavailable: {e}"));
            let _ = ready.send(Err(e));
            unsafe { CoUninitialize(); }
            return;
        }
    };

    let feed_aec_ref = source_mode == "both";
    let mut seg = Segmenter::new(&model_dir, "说话人 1", true, source_mode);
    while !stop.load(Ordering::Acquire) {
        let mut any_packet = false;
        loop {
            let packet_len = match unsafe { capture.GetNextPacketSize() } {
                Ok(n) => n,
                Err(_) => break,
            };
            if packet_len == 0 {
                break;
            }
            any_packet = true;
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut flags: u32 = 0;
            if unsafe { capture.GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None) }.is_err() {
                break;
            }
            if frames > 0 && !data_ptr.is_null() {
                let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
                let total_samples = frames as usize * channels.max(1) as usize;
                let floats: Vec<f32> = if is_silent {
                    vec![0.0_f32; total_samples]
                } else if is_float {
                    let s = unsafe { std::slice::from_raw_parts(data_ptr as *const f32, total_samples) };
                    s.to_vec()
                } else {
                    let s = unsafe { std::slice::from_raw_parts(data_ptr as *const i16, total_samples) };
                    s.iter().map(|&v| v as f32 / 32768.0).collect()
                };
                let mono_16k = resample_to_16k_mono(&floats, src_rate, channels);
                if feed_aec_ref && !is_silent {
                    crate::engine::aec::push_reference_16k(&mono_16k);
                }
                seg.push(&app, &rec, &mono_16k);
            }
            let _ = unsafe { capture.ReleaseBuffer(frames) };
        }
        if !any_packet {
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    unsafe {
        let _ = client.Stop();
        CoUninitialize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_stereo_48k_to_mono_16k() {
        // 480 stereo frames at 48kHz = 10ms -> 160 mono frames at 16kHz
        let mut input = Vec::with_capacity(480 * 2);
        for i in 0..480 {
            let v = (i as f32 * 0.05).sin() * 0.4;
            input.push(v);
            input.push(v);
        }
        let out = resample_to_16k_mono(&input, 48_000, 2);
        assert_eq!(out.len(), 160);
        let peak = out.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.3 && peak <= 0.41, "unexpected peak={peak}");
    }

    fn synth_voice(f0: f32, formant_hz: f32, seconds: f32) -> Vec<f32> {
        let len = (RATE as f32 * seconds) as usize;
        (0..len)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                0.30 * (2.0 * std::f32::consts::PI * f0 * t).sin()
                    + 0.16 * (2.0 * std::f32::consts::PI * (f0 * 2.0) * t).sin()
                    + 0.12 * (2.0 * std::f32::consts::PI * formant_hz * t).sin()
            })
            .collect()
    }

    #[test]
    fn diarization_separates_two_distinct_voices() {
        let mut tracker = SpeakerTracker::new();
        let t0 = Instant::now();
        let speaker_a1 = synth_voice(112.0, 520.0, 0.8);
        let speaker_b1 = synth_voice(255.0, 2400.0, 0.8);
        let speaker_a2 = synth_voice(118.0, 560.0, 0.8);
        let speaker_b2 = synth_voice(248.0, 2500.0, 0.8);

        let l1 = tracker.identify_at(&speaker_a1, t0);
        let l2 = tracker.identify_at(&speaker_b1, t0 + Duration::from_secs(4));
        let l3 = tracker.identify_at(&speaker_a2, t0 + Duration::from_secs(8));
        let l4 = tracker.identify_at(&speaker_b2, t0 + Duration::from_secs(12));

        assert_eq!(l1, "说话人 1");
        assert_eq!(l2, "说话人 2");
        assert_eq!(l3, "说话人 1");
        assert_eq!(l4, "说话人 2");
    }

    #[test]
    fn diarization_keeps_same_speaker_consistent() {
        let mut tracker = SpeakerTracker::new();
        let t0 = Instant::now();
        let turn1 = synth_voice(140.0, 700.0, 0.8);
        let turn2 = synth_voice(145.0, 740.0, 0.8);

        assert_eq!(tracker.identify_at(&turn1, t0), "说话人 1");
        assert_eq!(tracker.identify_at(&turn2, t0 + Duration::from_secs(5)), "说话人 1");
    }
}
