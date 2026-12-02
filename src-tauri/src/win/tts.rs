//! Reads short replies aloud using Microsoft Edge Neural TTS (with MP3 decode + Win32 waveOut)
//! and automatically falls back to the local Windows SAPI voice when offline or requested.
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const DEFAULT_EDGE_VOICE: &str = "zh-CN-XiaoxiaoNeural";
const EDGE_AUDIO_FORMAT: &str = "audio-24khz-48kbitrate-mono-mp3";
const LOCAL_TTS_IDLE: Duration = Duration::from_secs(15 * 60);

enum Cmd {
    Speak {
        text: String,
        voice: String,
        model_dir: String,
        active_tts_id: String,
        gen: u64,
    },
    Stop,
}

static TX: OnceLock<Mutex<Option<Sender<Cmd>>>> = OnceLock::new();
static SPEAKING: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static LAST_SPEAK_END_MS: AtomicU64 = AtomicU64::new(0);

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
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let gen = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    SPEAKING.store(true, Ordering::Release);
    let voice = if voice.trim().is_empty() { DEFAULT_EDGE_VOICE } else { voice.trim() };
    let active_tts_id = if active_tts_id.trim().is_empty() { "tts-kokoro-zh-en" } else { active_tts_id.trim() };
    send(Cmd::Speak {
        text: text.to_string(),
        voice: voice.to_string(),
        model_dir: model_dir.trim().to_string(),
        active_tts_id: active_tts_id.to_string(),
        gen,
    });
}

pub fn stop() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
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

fn synthesize_edge(text: &str, voice: &str) -> Result<Vec<u8>, String> {
    use msedge_tts::tts::{client::connect, SpeechConfig};

    let config = SpeechConfig {
        voice_name: edge_voice_full_name(voice),
        audio_format: EDGE_AUDIO_FORMAT.to_string(),
        pitch: 0,
        rate: 0,
        volume: 0,
    };
    let mut client = connect().map_err(|e| format!("Edge TTS connect failed: {e}"))?;
    let audio = client
        .synthesize(text, &config)
        .map_err(|e| format!("Edge TTS synthesize failed: {e}"))?;
    if audio.audio_bytes.is_empty() {
        return Err("Edge TTS returned empty audio".to_string());
    }
    Ok(audio.audio_bytes)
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
    for s in pcm {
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

    loop {
        if GENERATION.load(Ordering::Acquire) != gen {
            unsafe {
                let _ = waveOutReset(hwo);
            }
            break;
        }
        if (hdr.dwFlags & WHDR_DONE) != 0 {
            break;
        }
        unsafe {
            let _ = WaitForSingleObject(event, 50);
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
fn speak_sapi_blocking(voice: &windows::Win32::Media::Speech::ISpVoice, text: &str, gen: u64) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Media::Speech::{SPF_ASYNC, SPF_IS_XML, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Threading::WaitForSingleObject;

    let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    let xml = format!("<voice required=\"Language=804\">{}</voice>", xml_escape(text));
    unsafe {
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
fn speak_local_cached(
    cache: &mut Option<(PathBuf, crate::engine::voice_sherpa::LocalTts)>,
    last_used: &mut Instant,
    model_dir_str: &str,
    active_tts_id: &str,
    text: &str,
    gen: u64,
) -> Result<(), String> {
    if model_dir_str.is_empty() {
        return Err("未配置本地模型目录".into());
    }
    let dir = PathBuf::from(model_dir_str);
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
    let tts = &cache.as_ref().expect("cache populated").1;
    let sid = if effective_id.contains("kokoro") { 3 } else { 0 };
    let (pcm, sr) = tts.synthesize(text, sid, 1.0)?;
    play_pcm_blocking(&pcm, sr, 1, gen)
}

#[cfg(windows)]
fn run(rx: Receiver<Cmd>) {
    use windows::core::HSTRING;
    use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    let sapi_voice: Option<ISpVoice> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok()
    };
    let purge_flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    let mut local_cache: Option<(PathBuf, crate::engine::voice_sherpa::LocalTts)> = None;
    let mut last_local_use = Instant::now();

    loop {
        let mut cmd = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => {
                if local_cache.is_some() && last_local_use.elapsed() >= LOCAL_TTS_IDLE {
                    local_cache = None;
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while let Ok(newer) = rx.try_recv() {
            cmd = newer;
        }
        match cmd {
            Cmd::Stop => {
                if let Some(ref v) = sapi_voice {
                    unsafe {
                        let _ = v.Speak(&HSTRING::new(), purge_flags, None);
                    }
                }
                if SPEAKING.swap(false, Ordering::AcqRel) {
                    mark_speak_ended();
                }
            }
            Cmd::Speak {
                text,
                voice,
                model_dir,
                active_tts_id,
                gen,
            } => {
                if GENERATION.load(Ordering::Acquire) != gen {
                    continue;
                }
                let mut played = false;
                if voice.eq_ignore_ascii_case("local") {
                    match speak_local_cached(
                        &mut local_cache,
                        &mut last_local_use,
                        &model_dir,
                        &active_tts_id,
                        &text,
                        gen,
                    ) {
                        Ok(()) => played = true,
                        Err(e) => {
                            crate::engine::voice::log_voice(&format!("local tts fallback to sapi: {e}"));
                        }
                    }
                } else if !voice.eq_ignore_ascii_case("sapi") {
                    match synthesize_edge(&text, &voice)
                        .and_then(|mp3| decode_mp3(&mp3))
                        .and_then(|(pcm, sr, ch)| play_pcm_blocking(&pcm, sr, ch, gen))
                    {
                        Ok(()) => played = true,
                        Err(e) => {
                            crate::engine::voice::log_voice(&format!("edge tts failed: {e}"));
                            if !model_dir.is_empty() && GENERATION.load(Ordering::Acquire) == gen {
                                if let Ok(()) = speak_local_cached(
                                    &mut local_cache,
                                    &mut last_local_use,
                                    &model_dir,
                                    &active_tts_id,
                                    &text,
                                    gen,
                                ) {
                                    played = true;
                                }
                            }
                        }
                    }
                }
                if !played && GENERATION.load(Ordering::Acquire) == gen {
                    if let Some(ref v) = sapi_voice {
                        speak_sapi_blocking(v, &text, gen);
                    }
                }
                if GENERATION.load(Ordering::Acquire) == gen {
                    SPEAKING.store(false, Ordering::Release);
                    mark_speak_ended();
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
    #[ignore]
    fn edge_tts_live_synthesizes_and_decodes_mp3() {
        let mp3 = synthesize_edge("你好，测试微软神经语音。", "zh-CN-XiaoxiaoNeural")
            .expect("Edge TTS synthesis failed");
        println!("mp3_bytes={}", mp3.len());
        assert!(!mp3.is_empty());
        let (pcm, sr, ch) = decode_mp3(&mp3).expect("MP3 decode failed");
        println!("decoded_samples={}, sample_rate={}, channels={}", pcm.len(), sr, ch);
        assert!(!pcm.is_empty());
        assert_eq!(sr, 24_000);
    }
}
