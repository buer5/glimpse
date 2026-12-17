//! Reads short replies aloud using Microsoft Edge Neural TTS (with MP3 decode + Win32 waveOut)
//! and automatically falls back to the local Windows SAPI voice when offline or requested.
use std::collections::VecDeque;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const DEFAULT_EDGE_VOICE: &str = "zh-CN-XiaoxiaoNeural";
const EDGE_AUDIO_FORMAT: &str = "audio-24khz-48kbitrate-mono-mp3";
const LOCAL_TTS_IDLE: Duration = Duration::from_secs(15 * 60);
const EDGE_TTS_TIMEOUT: Duration = Duration::from_millis(3500);
const CLOUD_COOLDOWN_MS: u64 = 60_000;

#[derive(Debug, Clone, serde::Serialize)]
pub struct TtsRouteStatus {
    pub last_route: String,
    pub last_detail: String,
    pub fallback_active: bool,
    pub cloud_cooldown_secs: u64,
}

#[derive(Debug, Clone)]
pub struct TtsOptions {
    pub voice: String,
    pub model_dir: String,
    pub active_tts_id: String,
    pub kokoro_speaker: String,
    pub speed: f32,
}

impl Default for TtsOptions {
    fn default() -> Self {
        Self {
            voice: DEFAULT_EDGE_VOICE.to_string(),
            model_dir: String::new(),
            active_tts_id: "tts-kokoro-zh-en".to_string(),
            kokoro_speaker: "zf_xiaobei".to_string(),
            speed: 1.0,
        }
    }
}

impl TtsOptions {
    fn normalized(mut self) -> Self {
        if self.voice.trim().is_empty() {
            self.voice = DEFAULT_EDGE_VOICE.to_string();
        } else {
            self.voice = self.voice.trim().to_string();
        }
        self.model_dir = self.model_dir.trim().to_string();
        if self.active_tts_id.trim().is_empty() {
            self.active_tts_id = "tts-kokoro-zh-en".to_string();
        } else {
            self.active_tts_id = self.active_tts_id.trim().to_string();
        }
        if self.kokoro_speaker.trim().is_empty() {
            self.kokoro_speaker = "zf_xiaobei".to_string();
        } else {
            self.kokoro_speaker = self.kokoro_speaker.trim().to_string();
        }
        self.speed = self.speed.clamp(0.85, 1.3);
        self
    }
}

pub fn kokoro_speaker_sid(name: &str) -> i32 {
    match name.trim() {
        "zf_xiaobei" => 3,
        "zf_xiaoni" => 10,
        "zm_yunjian" => 48,
        "zm_yunxi" => 52,
        "af_heart" => 0,
        _ => 3,
    }
}

pub fn edge_rate_percent(speed: f32) -> i32 {
    ((speed.clamp(0.85, 1.3) - 1.0) * 100.0).round().clamp(-30.0, 50.0) as i32
}

enum Cmd {
    Speak {
        text: String,
        opts: TtsOptions,
        gen: u64,
    },
    Enqueue {
        text: String,
        opts: TtsOptions,
        gen: u64,
    },
    FinishStream {
        gen: u64,
    },
    PreloadLocal {
        model_dir: String,
        active_tts_id: String,
    },
    Stop,
}

static TX: OnceLock<Mutex<Option<Sender<Cmd>>>> = OnceLock::new();
static SPEAKING: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static LAST_SPEAK_END_MS: AtomicU64 = AtomicU64::new(0);
static CLOUD_COOLDOWN_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static CLOUD_LAST_REASON: OnceLock<Mutex<String>> = OnceLock::new();
static ROUTE_STATUS: OnceLock<Mutex<TtsRouteStatus>> = OnceLock::new();

fn route_store() -> &'static Mutex<TtsRouteStatus> {
    ROUTE_STATUS.get_or_init(|| {
        Mutex::new(TtsRouteStatus {
            last_route: "idle".to_string(),
            last_detail: String::new(),
            fallback_active: false,
            cloud_cooldown_secs: 0,
        })
    })
}

fn cloud_reason_store() -> &'static Mutex<String> {
    CLOUD_LAST_REASON.get_or_init(|| Mutex::new(String::new()))
}

fn set_route_status(route: &str, detail: impl Into<String>, fallback_active: bool) {
    let mut st = route_store().lock().unwrap();
    st.last_route = route.to_string();
    st.last_detail = detail.into();
    st.fallback_active = fallback_active;
}

pub fn route_status() -> TtsRouteStatus {
    let mut st = route_store().lock().unwrap().clone();
    let until = CLOUD_COOLDOWN_UNTIL_MS.load(Ordering::Acquire);
    let now = now_epoch_ms();
    st.cloud_cooldown_secs = if until > now { (until - now + 999) / 1000 } else { 0 };
    st
}

pub fn reset_cloud_cooldown() {
    CLOUD_COOLDOWN_UNTIL_MS.store(0, Ordering::Release);
    *cloud_reason_store().lock().unwrap() = String::new();
}

fn trip_cloud_cooldown(reason: &str) {
    CLOUD_COOLDOWN_UNTIL_MS.store(now_epoch_ms().saturating_add(CLOUD_COOLDOWN_MS), Ordering::Release);
    *cloud_reason_store().lock().unwrap() = reason.to_string();
}

fn active_cloud_cooldown_reason() -> Option<String> {
    let until = CLOUD_COOLDOWN_UNTIL_MS.load(Ordering::Acquire);
    if until > now_epoch_ms() {
        let r = cloud_reason_store().lock().unwrap().clone();
        Some(if r.is_empty() { "云端冷却中".to_string() } else { r })
    } else {
        None
    }
}

pub fn preload_local(model_dir: &str, active_tts_id: &str) {
    let dir = model_dir.trim();
    if dir.is_empty() {
        return;
    }
    send(Cmd::PreloadLocal {
        model_dir: dir.to_string(),
        active_tts_id: active_tts_id.trim().to_string(),
    });
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn mark_speak_ended() {
    LAST_SPEAK_END_MS.store(now_epoch_ms(), Ordering::Release);
}

/// True while a reply is being read out; the wake-word listener stays deaf meanwhile so the
/// speaker cannot wake it.
pub fn is_speaking() -> bool {
    SPEAKING.load(Ordering::Acquire)
}

/// True for a short grace window right after TTS playback ends so speaker echo tails don't
/// re-trigger wake-word spotting.
pub fn recently_spoke(grace: Duration) -> bool {
    let last = LAST_SPEAK_END_MS.load(Ordering::Acquire);
    last > 0 && now_epoch_ms().saturating_sub(last) < grace.as_millis() as u64
}

#[allow(dead_code)]
pub fn speak(text: &str) {
    speak_configured(text, DEFAULT_EDGE_VOICE, "", "");
}

#[allow(dead_code)]
pub fn speak_with_voice(text: &str, voice: &str) {
    speak_configured(text, voice, "", "");
}

pub fn speak_configured(text: &str, voice: &str, model_dir: &str, active_tts_id: &str) {
    speak_with_options(
        text,
        TtsOptions {
            voice: voice.to_string(),
            model_dir: model_dir.to_string(),
            active_tts_id: active_tts_id.to_string(),
            ..Default::default()
        },
    );
}

pub fn speak_with_options(text: &str, opts: TtsOptions) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let gen = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    SPEAKING.store(true, Ordering::Release);
    send(Cmd::Speak {
        text: text.to_string(),
        opts: opts.normalized(),
        gen,
    });
}

/// Starts a sentence-streaming TTS session, cancelling any prior playback.
/// Does not mark `SPEAKING = true` until a non-empty sentence is actually enqueued.
pub fn start_stream() -> u64 {
    let gen = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    if SPEAKING.swap(false, Ordering::AcqRel) {
        mark_speak_ended();
    }
    gen
}

/// Queues a completed sentence into an active streaming session.
pub fn enqueue_sentence(stream_gen: u64, text: &str, opts: TtsOptions) {
    let text = text.trim();
    if text.is_empty() || GENERATION.load(Ordering::Acquire) != stream_gen {
        return;
    }
    SPEAKING.store(true, Ordering::Release);
    send(Cmd::Enqueue {
        text: text.to_string(),
        opts: opts.normalized(),
        gen: stream_gen,
    });
}

/// Marks the streaming session complete so `SPEAKING` turns false once all queued sentences finish.
pub fn finish_stream(stream_gen: u64) {
    if GENERATION.load(Ordering::Acquire) != stream_gen {
        return;
    }
    send(Cmd::FinishStream { gen: stream_gen });
}

pub fn stop() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    crate::engine::aec::clear_reference();
    if SPEAKING.swap(false, Ordering::AcqRel) {
        mark_speak_ended();
    }
    send(Cmd::Stop);
}

fn send(cmd: Cmd) {
    let mut slot = TX.get_or_init(|| Mutex::new(None)).lock().unwrap();
    let cmd = match slot.as_ref() {
        Some(tx) => match tx.send(cmd) {
            Ok(()) => return,
            Err(e) => e.0,
        },
        None => cmd,
    };
    let (tx, rx) = channel::<Cmd>();
    let _ = tx.send(cmd);
    *slot = Some(tx);
    std::thread::spawn(move || run(rx));
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub(crate) fn edge_voice_full_name(short: &str) -> String {
    let s = short.trim();
    if s.starts_with("Microsoft Server Speech Text to Speech Voice") {
        return s.to_string();
    }
    if let Some((lang, region, name)) = split_short_voice(s) {
        return format!("Microsoft Server Speech Text to Speech Voice ({lang}-{region}, {name})");
    }
    "Microsoft Server Speech Text to Speech Voice (zh-CN, XiaoxiaoNeural)".to_string()
}

fn split_short_voice(s: &str) -> Option<(&str, &str, &str)> {
    let mut parts = s.splitn(3, '-');
    let lang = parts.next()?;
    let region = parts.next()?;
    let name = parts.next()?;
    if lang.is_empty() || region.is_empty() || name.is_empty() {
        return None;
    }
    Some((lang, region, name))
}

pub(crate) fn sanitize_for_ssml(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut prev_space = false;
    for ch in text.chars() {
        if ch.is_control() || (ch as u32) > 0xFFFF {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
        } else {
            cleaned.push(ch);
            prev_space = false;
        }
    }
    xml_escape(cleaned.trim())
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn should_trip_cloud_cooldown(err: &str) -> bool {
    let lower = err.to_lowercase();
    !(lower.contains("empty audio") || lower.contains("empty text") || lower.contains("0 samples"))
}

fn synthesize_edge(text: &str, voice: &str, speed: f32) -> Result<Vec<u8>, String> {
    use msedge_tts::tts::{client::connect, SpeechConfig};

    let safe_text = sanitize_for_ssml(text);
    if safe_text.is_empty() {
        return Err("Edge TTS empty text".to_string());
    }
    let config = SpeechConfig {
        voice_name: edge_voice_full_name(voice),
        audio_format: EDGE_AUDIO_FORMAT.to_string(),
        pitch: 0,
        rate: edge_rate_percent(speed),
        volume: 0,
    };
    let mut client = connect().map_err(|e| format!("Edge TTS connect failed: {e}"))?;
    let audio = client
        .synthesize(&safe_text, &config)
        .map_err(|e| format!("Edge TTS synthesize failed: {e}"))?;
    if audio.audio_bytes.is_empty() {
        return Err("Edge TTS returned empty audio".to_string());
    }
    Ok(audio.audio_bytes)
}

fn run_with_timeout<T: Send + 'static>(
    timeout: Duration,
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    match rx.recv_timeout(timeout) {
        Ok(res) => res,
        Err(RecvTimeoutError::Timeout) => Err(format!("云端超时（>{}ms）", timeout.as_millis())),
        Err(RecvTimeoutError::Disconnected) => Err("云端合成线程异常中断".to_string()),
    }
}

fn synthesize_edge_with_timeout(
    text: &str,
    voice: &str,
    speed: f32,
    timeout: Duration,
) -> Result<(Vec<i16>, u32, u16), String> {
    let t = text.to_string();
    let v = voice.to_string();
    run_with_timeout(timeout, move || {
        let mp3 = synthesize_edge(&t, &v, speed)?;
        decode_mp3(&mp3)
    })
}

pub(crate) fn summarize_cloud_error(err: &str) -> String {
    let lower = err.to_lowercase();
    if lower.contains("超时") || lower.contains("timeout") || lower.contains("timed out") {
        "请求超时".to_string()
    } else if lower.contains("403") || lower.contains("401") || lower.contains("forbidden") || lower.contains("unauthorized") {
        "鉴权/403 拒绝".to_string()
    } else if lower.contains("429") || lower.contains("too many") || lower.contains("rate") {
        "限流 429".to_string()
    } else if lower.contains("mp3") || lower.contains("decode") || lower.contains("empty audio") || lower.contains("0 samples") {
        "音频解码异常".to_string()
    } else if lower.contains("connect") || lower.contains("dns") || lower.contains("tls") || lower.contains("websocket") || lower.contains("reset") {
        "连接失败".to_string()
    } else {
        let short: String = err.trim().chars().take(24).collect();
        if short.is_empty() { "云端异常".to_string() } else { short }
    }
}

fn decode_mp3(bytes: &[u8]) -> Result<(Vec<i16>, u32, u16), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let cursor = Cursor::new(bytes.to_vec());
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("MP3 probe failed: {e}"))?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "No audio track in MP3".to_string())?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(24_000);
    let channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(1);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("MP3 decoder init failed: {e}"))?;

    let mut pcm = Vec::new();
    let mut sample_buf: Option<SampleBuffer<i16>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => continue,
            Err(e) => return Err(format!("MP3 read failed: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                if sample_buf.is_none() {
                    sample_buf = Some(SampleBuffer::<i16>::new(decoded.capacity() as u64, *decoded.spec()));
                }
                if let Some(buf) = sample_buf.as_mut() {
                    buf.copy_interleaved_ref(decoded);
                    pcm.extend_from_slice(buf.samples());
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("MP3 decode failed: {e}")),
        }
    }
    if pcm.is_empty() {
        return Err("MP3 decoded 0 samples".to_string());
    }
    Ok((pcm, sample_rate, channels))
}

/// Applies a 5ms fade-in/fade-out and appends 40ms of trailing silence to avoid start/stop clicks
/// and clipped endings on waveOut playback.
fn prepare_pcm_for_playback(pcm: &[i16], sample_rate: u32, channels: u16) -> Vec<i16> {
    if pcm.is_empty() {
        return Vec::new();
    }
    let ch = channels.max(1) as usize;
    let total_frames = pcm.len() / ch;
    let fade_frames = ((sample_rate as usize * 5) / 1000).min(total_frames / 2);
    let pad_frames = (sample_rate as usize * 40) / 1000;
    let mut out = Vec::with_capacity(pcm.len() + pad_frames * ch);
    out.extend_from_slice(pcm);
    if fade_frames > 0 {
        for f in 0..fade_frames {
            let gain = (f + 1) as f32 / fade_frames as f32;
            for c in 0..ch {
                let idx = f * ch + c;
                out[idx] = (out[idx] as f32 * gain).round() as i16;
            }
        }
        for f in 0..fade_frames {
            let gain = (fade_frames - f - 1) as f32 / fade_frames as f32;
            let frame_idx = total_frames - fade_frames + f;
            for c in 0..ch {
                let idx = frame_idx * ch + c;
                out[idx] = (out[idx] as f32 * gain).round() as i16;
            }
        }
    }
    out.resize(pcm.len() + pad_frames * ch, 0);
    out
}

#[cfg(windows)]
fn play_pcm_blocking(pcm: &[i16], sample_rate: u32, channels: u16, gen: u64) -> Result<(), String> {
    use windows::core::PSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Media::Audio::{
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
        waveOutWrite, CALLBACK_EVENT, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM,
        WAVE_MAPPER, WHDR_DONE,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    if pcm.is_empty() {
        return Ok(());
    }
    if GENERATION.load(Ordering::Acquire) != gen {
        return Ok(());
    }
    let pcm = prepare_pcm_for_playback(pcm, sample_rate, channels);

    let event = unsafe { CreateEventW(None, false, false, None) }
        .map_err(|e| format!("waveOut event failed: {e}"))?;
    let block_align = channels.max(1) * 2;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: channels.max(1),
        nSamplesPerSec: sample_rate,
        nAvgBytesPerSec: sample_rate * block_align as u32,
        nBlockAlign: block_align,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut hwo = HWAVEOUT::default();
    let open_res = unsafe {
        waveOutOpen(
            Some(&mut hwo),
            WAVE_MAPPER,
            &format,
            event.0 as usize,
            0,
            CALLBACK_EVENT,
        )
    };
    if open_res != 0 {
        unsafe {
            let _ = CloseHandle(event);
        }
        return Err(format!("waveOutOpen failed ({open_res})"));
    }

    let mut bytes: Vec<u8> = Vec::with_capacity(pcm.len() * 2);
    for &s in &pcm {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    let mut hdr = Box::new(WAVEHDR {
        lpData: PSTR(bytes.as_mut_ptr()),
        dwBufferLength: bytes.len() as u32,
        ..Default::default()
    });
    let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;
    unsafe {
        let prep = waveOutPrepareHeader(hwo, hdr.as_mut(), hdr_size);
        if prep != 0 {
            let _ = waveOutClose(hwo);
            let _ = CloseHandle(event);
            return Err(format!("waveOutPrepareHeader failed ({prep})"));
        }
        let wr = waveOutWrite(hwo, hdr.as_mut(), hdr_size);
        if wr != 0 {
            let _ = waveOutUnprepareHeader(hwo, hdr.as_mut(), hdr_size);
            let _ = waveOutClose(hwo);
            let _ = CloseHandle(event);
            return Err(format!("waveOutWrite failed ({wr})"));
        }
    }

    let play_started = Instant::now();
    let ch_count = channels.max(1) as usize;
    // Prime the AEC far-end reference buffer with the first ~80ms so the adaptive filter
    // has reference samples ready as soon as the acoustic wave hits the microphone.
    let initial_samples = ((sample_rate as usize * 80) / 1000 * ch_count).min(pcm.len());
    if initial_samples > 0 {
        crate::engine::aec::push_reference_pcm_i16(&pcm[..initial_samples], sample_rate, channels);
    }
    let mut fed_samples = initial_samples;

    loop {
        if GENERATION.load(Ordering::Acquire) != gen {
            unsafe {
                let _ = waveOutReset(hwo);
            }
            crate::engine::aec::clear_reference();
            break;
        }
        let target_samples = (((play_started.elapsed().as_secs_f64() + 0.08) * sample_rate as f64)
            as usize
            * ch_count)
            .min(pcm.len());
        if target_samples > fed_samples {
            crate::engine::aec::push_reference_pcm_i16(
                &pcm[fed_samples..target_samples],
                sample_rate,
                channels,
            );
            fed_samples = target_samples;
        }
        if (hdr.dwFlags & WHDR_DONE) != 0 {
            if fed_samples < pcm.len() {
                crate::engine::aec::push_reference_pcm_i16(
                    &pcm[fed_samples..],
                    sample_rate,
                    channels,
                );
            }
            break;
        }
        unsafe {
            let _ = WaitForSingleObject(event, 30);
        }
    }

    unsafe {
        let _ = waveOutUnprepareHeader(hwo, hdr.as_mut(), hdr_size);
        let _ = waveOutClose(hwo);
        let _ = CloseHandle(event);
    }
    Ok(())
}

#[cfg(windows)]
fn speak_sapi_blocking(
    voice: &windows::Win32::Media::Speech::ISpVoice,
    text: &str,
    speed: f32,
    gen: u64,
) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Media::Speech::{SPF_ASYNC, SPF_IS_XML, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Threading::WaitForSingleObject;

    let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    let xml = format!("<voice required=\"Language=804\">{}</voice>", xml_escape(text));
    let sapi_rate = ((speed.clamp(0.85, 1.3) - 1.0) * 6.0).round().clamp(-4.0, 4.0) as i32;
    unsafe {
        let _ = voice.SetRate(sapi_rate);
        let ok = voice
            .Speak(&HSTRING::from(xml), flags | SPF_IS_XML.0 as u32, None)
            .is_ok()
            || voice.Speak(&HSTRING::from(text), flags, None).is_ok();
        if !ok {
            return;
        }
        loop {
            if GENERATION.load(Ordering::Acquire) != gen {
                let _ = voice.Speak(&HSTRING::new(), flags, None);
                break;
            }
            if WaitForSingleObject(voice.SpeakCompleteEvent(), 50) == WAIT_OBJECT_0 {
                break;
            }
        }
    }
}

#[cfg(windows)]
enum PlayItem {
    Pcm {
        pcm: Vec<i16>,
        sr: u32,
        ch: u16,
        gen: u64,
        finish_gen: bool,
    },
    Sapi {
        text: String,
        speed: f32,
        gen: u64,
        finish_gen: bool,
    },
    EndStream {
        gen: u64,
    },
    Stop,
}

#[cfg(windows)]
fn ensure_local_loaded(
    cache: &mut Option<(PathBuf, crate::engine::voice_sherpa::LocalTts)>,
    last_used: &mut Instant,
    model_dir: &str,
    active_tts_id: &str,
) -> Result<String, String> {
    if model_dir.is_empty() {
        return Err("未配置本地模型目录".into());
    }
    let dir = PathBuf::from(model_dir);
    let effective_id = crate::engine::voice::resolve_installed_tts_id(&dir, active_tts_id)
        .ok_or_else(|| "未安装本地朗读模型".to_string())?;
    let need_reload = cache
        .as_ref()
        .map_or(true, |(d, t)| *d != dir || t.id != effective_id);
    if need_reload {
        *cache = None;
        let loaded = crate::engine::voice_sherpa::LocalTts::new(&dir, &effective_id)?;
        *cache = Some((dir, loaded));
    }
    *last_used = Instant::now();
    Ok(effective_id)
}

#[cfg(windows)]
fn synthesize_local_cached(
    cache: &mut Option<(PathBuf, crate::engine::voice_sherpa::LocalTts)>,
    last_used: &mut Instant,
    opts: &TtsOptions,
    text: &str,
) -> Result<(Vec<i16>, u32, String), String> {
    let effective_id = ensure_local_loaded(cache, last_used, &opts.model_dir, &opts.active_tts_id)?;
    let tts = &cache.as_ref().expect("cache populated").1;
    let sid = if effective_id.contains("kokoro") {
        kokoro_speaker_sid(&opts.kokoro_speaker)
    } else {
        0
    };
    let (pcm, sr) = tts.synthesize(text, sid, opts.speed)?;
    Ok((pcm, sr, effective_id))
}

#[cfg(windows)]
fn synthesize_utterance(
    local_cache: &mut Option<(PathBuf, crate::engine::voice_sherpa::LocalTts)>,
    last_local_use: &mut Instant,
    text: &str,
    opts: &TtsOptions,
    gen: u64,
    finish_gen: bool,
) -> PlayItem {
    if GENERATION.load(Ordering::Acquire) != gen {
        return PlayItem::EndStream { gen };
    }
    if opts.voice.eq_ignore_ascii_case("local") {
        match synthesize_local_cached(local_cache, last_local_use, opts, text) {
            Ok((pcm, sr, id)) => {
                set_route_status("local", id, false);
                return PlayItem::Pcm { pcm, sr, ch: 1, gen, finish_gen };
            }
            Err(e) => {
                crate::engine::voice::log_voice(&format!("local tts fallback to sapi: {e}"));
                set_route_status("sapi", format!("本地模型异常，已回退系统音：{e}"), true);
            }
        }
    } else if opts.voice.eq_ignore_ascii_case("sapi") {
        set_route_status("sapi", "Windows 系统音", false);
    } else {
        let mut fallback_reason = active_cloud_cooldown_reason();
        if fallback_reason.is_none() {
            match synthesize_edge_with_timeout(text, &opts.voice, opts.speed, EDGE_TTS_TIMEOUT) {
                Ok((pcm, sr, ch)) => {
                    reset_cloud_cooldown();
                    set_route_status("cloud", &opts.voice, false);
                    return PlayItem::Pcm { pcm, sr, ch, gen, finish_gen };
                }
                Err(e) => {
                    let reason = summarize_cloud_error(&e);
                    if should_trip_cloud_cooldown(&e) {
                        trip_cloud_cooldown(&reason);
                    }
                    crate::engine::voice::log_voice(&format!("edge tts error -> fallback ({reason}): {e}"));
                    fallback_reason = Some(reason);
                }
            }
        }
        let reason = fallback_reason.unwrap_or_else(|| "云端异常".to_string());
        if !opts.model_dir.is_empty() && GENERATION.load(Ordering::Acquire) == gen {
            if let Ok((pcm, sr, id)) = synthesize_local_cached(local_cache, last_local_use, opts, text) {
                set_route_status("local", format!("云端异常，已自动回退本地 {id}（{reason}）"), true);
                return PlayItem::Pcm { pcm, sr, ch: 1, gen, finish_gen };
            }
        }
        set_route_status("sapi", format!("云端异常，已自动回退系统音（{reason}）"), true);
    }
    PlayItem::Sapi {
        text: text.to_string(),
        speed: opts.speed,
        gen,
        finish_gen,
    }
}

#[cfg(windows)]
fn player_loop(play_rx: Receiver<PlayItem>) {
    use windows::core::HSTRING;
    use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    let sapi_voice: Option<ISpVoice> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok()
    };
    let purge_flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;

    while let Ok(item) = play_rx.recv() {
        match item {
            PlayItem::Stop => {
                if let Some(ref v) = sapi_voice {
                    unsafe {
                        let _ = v.Speak(&HSTRING::new(), purge_flags, None);
                    }
                }
                if SPEAKING.swap(false, Ordering::AcqRel) {
                    mark_speak_ended();
                }
            }
            PlayItem::Pcm { pcm, sr, ch, gen, finish_gen } => {
                if GENERATION.load(Ordering::Acquire) != gen {
                    continue;
                }
                SPEAKING.store(true, Ordering::Release);
                let _ = play_pcm_blocking(&pcm, sr, ch, gen);
                if finish_gen && GENERATION.load(Ordering::Acquire) == gen {
                    if SPEAKING.swap(false, Ordering::AcqRel) {
                        mark_speak_ended();
                    }
                }
            }
            PlayItem::Sapi { text, speed, gen, finish_gen } => {
                if GENERATION.load(Ordering::Acquire) != gen {
                    continue;
                }
                if let Some(ref v) = sapi_voice {
                    SPEAKING.store(true, Ordering::Release);
                    speak_sapi_blocking(v, &text, speed, gen);
                }
                if finish_gen && GENERATION.load(Ordering::Acquire) == gen {
                    if SPEAKING.swap(false, Ordering::AcqRel) {
                        mark_speak_ended();
                    }
                }
            }
            PlayItem::EndStream { gen } => {
                if GENERATION.load(Ordering::Acquire) == gen {
                    if SPEAKING.swap(false, Ordering::AcqRel) {
                        mark_speak_ended();
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn run(rx: Receiver<Cmd>) {
    use std::sync::mpsc::sync_channel;

    let (play_tx, play_rx) = sync_channel::<PlayItem>(4);
    std::thread::spawn(move || player_loop(play_rx));

    let mut local_cache: Option<(PathBuf, crate::engine::voice_sherpa::LocalTts)> = None;
    let mut last_local_use = Instant::now();
    let mut queue: VecDeque<Cmd> = VecDeque::new();

    loop {
        if queue.is_empty() {
            match rx.recv_timeout(Duration::from_secs(30)) {
                Ok(c) => queue.push_back(c),
                Err(RecvTimeoutError::Timeout) => {
                    if local_cache.is_some() && last_local_use.elapsed() >= LOCAL_TTS_IDLE {
                        local_cache = None;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        while let Ok(newer) = rx.try_recv() {
            match newer {
                Cmd::Stop | Cmd::Speak { .. } => {
                    queue.clear();
                    queue.push_back(newer);
                }
                Cmd::Enqueue { .. } | Cmd::FinishStream { .. } | Cmd::PreloadLocal { .. } => {
                    queue.push_back(newer);
                }
            }
        }
        let Some(cmd) = queue.pop_front() else {
            continue;
        };
        match cmd {
            Cmd::Stop => {
                let _ = play_tx.send(PlayItem::Stop);
            }
            Cmd::PreloadLocal { model_dir, active_tts_id } => {
                let _ = ensure_local_loaded(&mut local_cache, &mut last_local_use, &model_dir, &active_tts_id);
            }
            Cmd::Speak { text, opts, gen } => {
                if GENERATION.load(Ordering::Acquire) != gen {
                    continue;
                }
                let item = synthesize_utterance(&mut local_cache, &mut last_local_use, &text, &opts, gen, true);
                if GENERATION.load(Ordering::Acquire) == gen {
                    let _ = play_tx.send(item);
                }
            }
            Cmd::Enqueue { text, opts, gen } => {
                if GENERATION.load(Ordering::Acquire) != gen {
                    continue;
                }
                let item = synthesize_utterance(&mut local_cache, &mut last_local_use, &text, &opts, gen, false);
                if GENERATION.load(Ordering::Acquire) == gen {
                    let _ = play_tx.send(item);
                }
            }
            Cmd::FinishStream { gen } => {
                if GENERATION.load(Ordering::Acquire) == gen {
                    let _ = play_tx.send(PlayItem::EndStream { gen });
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn run(_rx: Receiver<Cmd>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_edge_voice_names() {
        assert_eq!(
            edge_voice_full_name("zh-CN-XiaoxiaoNeural"),
            "Microsoft Server Speech Text to Speech Voice (zh-CN, XiaoxiaoNeural)"
        );
        assert_eq!(
            edge_voice_full_name("zh-CN-YunxiNeural"),
            "Microsoft Server Speech Text to Speech Voice (zh-CN, YunxiNeural)"
        );
        assert_eq!(
            edge_voice_full_name("Microsoft Server Speech Text to Speech Voice (zh-CN, XiaoyiNeural)"),
            "Microsoft Server Speech Text to Speech Voice (zh-CN, XiaoyiNeural)"
        );
    }

    #[test]
    fn escapes_xml() {
        assert_eq!(xml_escape("a<b>&c"), "a&lt;b&gt;&amp;c");
    }

    #[test]
    fn prepare_pcm_adds_fade_and_tail_silence() {
        let input = vec![10_000_i16; 2400]; // 100ms at 24kHz mono
        let out = prepare_pcm_for_playback(&input, 24_000, 1);
        let pad_samples = (24_000 * 40) / 1000;
        assert_eq!(out.len(), input.len() + pad_samples);
        assert!(out[0] < input[0], "expected fade-in at sample 0, got {}", out[0]);
        assert!(out[input.len() - 1] == 0, "expected fade-out to 0 at end of speech");
        assert!(out[input.len()..].iter().all(|&s| s == 0), "expected trailing silence");
    }

    #[test]
    fn recently_spoke_respects_grace_window() {
        mark_speak_ended();
        assert!(recently_spoke(Duration::from_millis(500)));
        assert!(!recently_spoke(Duration::ZERO));
    }

    #[test]
    fn maps_kokoro_speaker_and_edge_rate() {
        assert_eq!(kokoro_speaker_sid("zf_xiaobei"), 3);
        assert_eq!(kokoro_speaker_sid("zm_yunxi"), 52);
        assert_eq!(kokoro_speaker_sid("af_heart"), 0);
        assert_eq!(edge_rate_percent(1.0), 0);
        assert_eq!(edge_rate_percent(1.15), 15);
        assert_eq!(edge_rate_percent(0.85), -15);
    }

    #[test]
    fn start_stream_does_not_mark_speaking_before_enqueue() {
        stop();
        let g = start_stream();
        assert!(g > 0);
        assert!(!is_speaking());
    }

    #[test]
    fn summarize_cloud_error_classifies_common_failures() {
        assert_eq!(summarize_cloud_error("云端超时（>3500ms）"), "请求超时");
        assert_eq!(summarize_cloud_error("Edge TTS connect failed: HTTP 403 Forbidden"), "鉴权/403 拒绝");
        assert_eq!(summarize_cloud_error("HTTP 429 too many requests"), "限流 429");
        assert_eq!(summarize_cloud_error("MP3 decode failed: invalid header"), "音频解码异常");
        assert_eq!(summarize_cloud_error("Edge TTS connect failed: dns error"), "连接失败");
    }

    #[test]
    fn cloud_cooldown_trips_and_resets() {
        reset_cloud_cooldown();
        assert!(active_cloud_cooldown_reason().is_none());
        assert_eq!(route_status().cloud_cooldown_secs, 0);

        trip_cloud_cooldown("鉴权/403 拒绝");
        assert_eq!(active_cloud_cooldown_reason().as_deref(), Some("鉴权/403 拒绝"));
        assert!(route_status().cloud_cooldown_secs > 0);

        reset_cloud_cooldown();
        assert!(active_cloud_cooldown_reason().is_none());
        assert_eq!(route_status().cloud_cooldown_secs, 0);
    }

    #[test]
    fn run_with_timeout_enforces_deadline() {
        let fast = run_with_timeout(Duration::from_millis(200), || Ok::<_, String>(42));
        assert_eq!(fast.unwrap(), 42);

        let slow = run_with_timeout(Duration::from_millis(40), || {
            std::thread::sleep(Duration::from_millis(200));
            Ok::<_, String>(7)
        });
        assert!(slow.is_err());
        assert!(slow.unwrap_err().contains("云端超时"));
    }

    #[test]
    fn sanitize_for_ssml_escapes_and_strips() {
        let out = sanitize_for_ssml("A&B <x> \"q\" 's' 😀\n好");
        assert!(out.contains("&amp;"));
        assert!(out.contains("&lt;x&gt;"));
        assert!(out.contains("&quot;q&quot;"));
        assert!(out.contains("&apos;s&apos;"));
        assert!(!out.contains('😀'));
        assert!(!out.contains('\n'));
    }

    #[test]
    fn cooldown_only_trips_for_service_errors() {
        assert!(!should_trip_cloud_cooldown("Edge TTS returned empty audio"));
        assert!(!should_trip_cloud_cooldown("Edge TTS empty text"));
        assert!(!should_trip_cloud_cooldown("MP3 decoded 0 samples"));
        assert!(should_trip_cloud_cooldown("Edge TTS connect failed: 403"));
        assert!(should_trip_cloud_cooldown("云端超时（>3500ms）"));
    }

    #[test]
    #[ignore]
    fn edge_tts_live_synthesizes_and_decodes_mp3() {
        let mp3 = synthesize_edge("你好，测试微软神经语音。", "zh-CN-XiaoxiaoNeural", 1.0)
            .expect("Edge TTS synthesis failed");
        println!("mp3_bytes={}", mp3.len());
        assert!(!mp3.is_empty());
        let (pcm, sr, ch) = decode_mp3(&mp3).expect("MP3 decode failed");
        println!("decoded_samples={}, sample_rate={}, channels={}", pcm.len(), sr, ch);
        assert!(!pcm.is_empty());
        assert_eq!(sr, 24_000);
    }
}
