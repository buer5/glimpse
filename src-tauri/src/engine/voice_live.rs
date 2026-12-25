//! The voice loop. One microphone thread listens for the wake word and, once woken (or asked
//! by the hotkey or a mic button), records until the user stops talking; one recognizer thread
//! keeps the speech model loaded and turns the recording into text while the user is still
//! speaking, then once more in full when they finish.
//!
//! Everything runs in process on the sherpa-onnx runtime: Silero VAD decides when speech ends,
//! SenseVoice (or Paraformer / Whisper) does the transcription.
use crate::commands::SendChatInput;
use crate::state::{derive_visual_state, emit_state, AppState, VisualState};
use crate::storage::config::AppMode;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const RATE: usize = 16_000;
/// 50 ms per microphone buffer: fine enough for a lively level meter.
const BUF_SAMPLES: usize = 800;
/// Audio kept from just before a hotkey or wake hit, so the first syllable is not clipped.
const PREROLL: usize = RATE / 2;
/// The start chime is not speech; the detector ignores this much audio at the start.
const CHIME_GUARD: Duration = Duration::from_millis(220);
/// Silence after speech that ends a request. Dictation waits longer between sentences.
const END_SILENCE: Duration = Duration::from_millis(1000);
const END_SILENCE_DICTATION: Duration = Duration::from_millis(1600);
/// Speech shorter than this, followed by silence, was a cough or a click: keep waiting.
const MIN_SPEECH: Duration = Duration::from_millis(280);
/// Give up when nothing is said this long after the start.
const NO_SPEECH_TIMEOUT: Duration = Duration::from_secs(7);
const MAX_SESSION: Duration = Duration::from_secs(30);
const MAX_DICTATION: Duration = Duration::from_secs(90);
/// How often the partial transcript is refreshed while the user talks.
const PARTIAL_EVERY: Duration = Duration::from_millis(350);
const PARTIAL_EVERY_LONG: Duration = Duration::from_millis(650);
/// A hotkey held at least this long is push-to-talk: releasing it sends right away.
const HOLD_THRESHOLD: Duration = Duration::from_millis(450);
/// A spoken request continues the conversation the user was in if it moved this recently.
const VOICE_CONTINUE_SECS: i64 = 15 * 60;
/// The recognizer is unloaded after this long without use (when the setting allows).
const ASR_IDLE: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// Ask Glimpse: the text is sent as a message.
    Assistant,
    /// Type into the composer: the text is only handed back.
    Dictation,
    /// Global select-to-rewrite or external-window voice dictation.
    Rewrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Wake,
    Hotkey,
    Button,
    FollowUp,
    Duplex,
    BargeIn,
}

/// `glimpse://voice`, the one event both the orb and the panel follow.
#[derive(Debug, Clone, Serialize)]
pub struct VoiceEvent {
    /// listening · thinking · final · error · idle
    pub phase: &'static str,
    pub target: Target,
    pub text: String,
    /// 0..1 microphone level while listening.
    pub level: f32,
    /// For a finished request: `panel` when the open panel sends it, `orb` when it was already
    /// sent and the orb shows the answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deliver: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The hotkey is being held: release to send.
    pub hold: bool,
    /// Optional metadata tag (`followup`, `barge_in`, `local_cmd`, `retranscribe`, etc.).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
}

/// `glimpse://voice-brief`, streamed short spoken reply shown on the orb island.
#[derive(Debug, Clone, Serialize)]
pub struct VoiceBriefEvent {
    pub session_id: String,
    pub delta: String,
    pub done: bool,
    pub error: Option<String>,
    #[serde(default)]
    pub spoken_by_backend: bool,
    #[serde(default)]
    pub should_speak: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceDuplexEvent {
    pub active: bool,
    pub phase: String,
    pub turns: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceRewriteEvent {
    pub original: String,
    pub instruction: String,
    pub rewritten: String,
    pub mode: String,
}

#[derive(Debug, Clone)]
pub struct LiveStatus {
    pub running: bool,
    pub status: String,
}

enum Cmd {
    Start { target: Target, trigger: Trigger },
    StartFollowUp { timeout_secs: u8 },
    Finish,
    Cancel,
    HotkeyUp { held: Duration },
}

struct Controller {
    tx: Option<Sender<Cmd>>,
    stop: Option<Arc<AtomicBool>>,
    handle: Option<std::thread::JoinHandle<()>>,
    status: LiveStatus,
    hotkey_pressed_at: Option<Instant>,
}

static CTRL: OnceLock<Mutex<Controller>> = OnceLock::new();
static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static REPLY_SEQ: AtomicU64 = AtomicU64::new(0);
static DUPLEX_ACTIVE: AtomicBool = AtomicBool::new(false);
static DUPLEX_TURNS: AtomicU64 = AtomicU64::new(0);
static LAST_AUDIO: OnceLock<Mutex<Option<(Instant, Target, Vec<f32>)>>> = OnceLock::new();
static PENDING_REWRITE_SELECTION: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static LATEST_PARTIAL: OnceLock<Mutex<String>> = OnceLock::new();
static LAST_ASR_MS: AtomicU64 = AtomicU64::new(0);

fn latest_partial_store() -> &'static Mutex<String> {
    LATEST_PARTIAL.get_or_init(|| Mutex::new(String::new()))
}

pub fn last_asr_ms() -> u64 {
    LAST_ASR_MS.load(Ordering::Relaxed)
}

pub(crate) fn adaptive_end_silence(target: Target, speech_dur: Duration, partial_text: &str) -> Duration {
    if target == Target::Dictation {
        return Duration::from_millis(1550);
    }
    let pt = partial_text.trim();
    if !pt.is_empty() {
        let is_closed_cmd = crate::engine::voice_text::parse_local_voice_command(pt).is_some_and(|cmd| {
            !matches!(
                cmd,
                crate::engine::voice_text::LocalVoiceCmd::AddNote(_)
                    | crate::engine::voice_text::LocalVoiceCmd::AddReminder { .. }
            )
        });
        if is_closed_cmd || crate::engine::voice_text::parse_approval_voice(pt).is_some() {
            return Duration::from_millis(520);
        }
        // "嗯……让我想想那个" is a pause to think, not the end of the request.
        if crate::engine::voice_text::sounds_unfinished(pt) {
            return Duration::from_millis(1800);
        }
    }
    if speech_dur < Duration::from_millis(1800) {
        Duration::from_millis(720)
    } else {
        Duration::from_millis(950)
    }
}

fn last_audio_store() -> &'static Mutex<Option<(Instant, Target, Vec<f32>)>> {
    LAST_AUDIO.get_or_init(|| Mutex::new(None))
}

fn pending_rewrite_store() -> &'static Mutex<Option<String>> {
    PENDING_REWRITE_SELECTION.get_or_init(|| Mutex::new(None))
}

pub fn is_duplex_active() -> bool {
    DUPLEX_ACTIVE.load(Ordering::Acquire)
}

fn emit_duplex(app: &AppHandle, phase: &str) {
    if crate::win::skydive_bar::is_visible() {
        return;
    }
    let _ = app.emit(
        "glimpse://voice-duplex",
        VoiceDuplexEvent {
            active: is_duplex_active(),
            phase: phase.to_string(),
            turns: DUPLEX_TURNS.load(Ordering::Relaxed) as u32,
        },
    );
}

/// Immediately cancels any in-flight spoken voice reply and stops TTS audio playback.
pub fn interrupt_reply() {
    REPLY_SEQ.fetch_add(1, Ordering::AcqRel);
    crate::win::tts::stop();
}

pub fn set_duplex_mode(app: &AppHandle, active: bool) -> bool {
    let prev = DUPLEX_ACTIVE.swap(active, Ordering::AcqRel);
    if active {
        if !prev {
            DUPLEX_TURNS.store(0, Ordering::Relaxed);
        }
        emit_duplex(app, "listening");
        if !SESSION_ACTIVE.load(Ordering::Relaxed) {
            send(app, Cmd::StartFollowUp { timeout_secs: 18 });
        }
    } else {
        interrupt_reply();
        if SESSION_ACTIVE.load(Ordering::Relaxed) {
            send(app, Cmd::Cancel);
        }
        emit_duplex(app, "idle");
    }
    active
}

pub fn toggle_duplex(app: &AppHandle) -> bool {
    let next = !is_duplex_active();
    set_duplex_mode(app, next)
}

pub fn continue_duplex(app: &AppHandle) {
    if is_duplex_active() && !SESSION_ACTIVE.load(Ordering::Relaxed) {
        emit_duplex(app, "listening");
        send(app, Cmd::StartFollowUp { timeout_secs: 18 });
    }
}

pub fn hotkey_rewrite_down(app: &AppHandle) {
    {
        let mut c = ctrl().lock().unwrap();
        if c.hotkey_pressed_at.is_some() {
            return;
        }
        c.hotkey_pressed_at = Some(Instant::now());
    }
    if SESSION_ACTIVE.load(Ordering::Relaxed) {
        send(app, Cmd::Finish);
    } else {
        crate::win::tts::stop();
        let app_c = app.clone();
        std::thread::spawn(move || {
            let selected = crate::win::audio_tools::capture_selection_text();
            *pending_rewrite_store().lock().unwrap() = selected;
            send(&app_c, Cmd::Start { target: Target::Rewrite, trigger: Trigger::Hotkey });
        });
    }
}

pub fn retranscribe_last(app: &AppHandle) -> Result<(), String> {
    let entry = last_audio_store().lock().unwrap().clone();
    let Some((at, target, audio)) = entry else {
        return Err("没有可重译的最近语音录音".into());
    };
    if at.elapsed() > Duration::from_secs(30) {
        return Err("最近录音已超过 30 秒缓存窗口".into());
    }
    let asr = AsrWorker::get(app);
    set_visual(app, Some(VisualState::Transcribing));
    let mut ev = event("thinking", target, "");
    ev.meta = Some("retranscribe".to_string());
    emit(app, ev);
    let boosted: Vec<f32> = normalize(&audio)
        .into_iter()
        .map(|v| (v * 1.35).clamp(-1.0, 1.0))
        .collect();
    asr.finish(target, boosted, rms(&audio));
    Ok(())
}

fn ctrl() -> &'static Mutex<Controller> {
    CTRL.get_or_init(|| {
        Mutex::new(Controller {
            tx: None,
            stop: None,
            handle: None,
            status: LiveStatus { running: false, status: "未开启".into() },
            hotkey_pressed_at: None,
        })
    })
}

pub fn live_status() -> LiveStatus {
    ctrl().lock().unwrap().status.clone()
}

fn set_status(running: bool, status: impl Into<String>) {
    ctrl().lock().unwrap().status = LiveStatus { running, status: status.into() };
}

pub fn silero_path(model_dir: &Path) -> PathBuf {
    model_dir.join("vad").join("silero_vad.onnx")
}

// ---------- public controls ----------

/// Starts listening (from a mic button or the panel). A running request is finished instead.
pub fn start(app: &AppHandle, target: Target) {
    if SESSION_ACTIVE.load(Ordering::Relaxed) {
        send(app, Cmd::Finish);
    } else {
        if target == Target::Assistant {
            interrupt_reply();
        }
        send(app, Cmd::Start { target, trigger: Trigger::Button });
    }
}

/// Stops listening and transcribes what was said.
pub fn finish(app: &AppHandle) {
    send(app, Cmd::Finish);
}

pub fn cancel(app: &AppHandle) {
    send(app, Cmd::Cancel);
}

pub fn hotkey_down(app: &AppHandle) {
    {
        let mut c = ctrl().lock().unwrap();
        if c.hotkey_pressed_at.is_some() {
            return; // key repeat while held
        }
        c.hotkey_pressed_at = Some(Instant::now());
    }
    if SESSION_ACTIVE.load(Ordering::Relaxed) {
        send(app, Cmd::Finish);
    } else {
        interrupt_reply();
        send(app, Cmd::Start { target: Target::Assistant, trigger: Trigger::Hotkey });
    }
}

pub fn hotkey_up(app: &AppHandle) {
    let pressed = ctrl().lock().unwrap().hotkey_pressed_at.take();
    if let Some(at) = pressed {
        send(app, Cmd::HotkeyUp { held: at.elapsed() });
    }
}

/// Restarts the microphone thread after the voice settings or models changed.
pub fn sync(app: &AppHandle) {
    let (stop, handle) = {
        let mut c = ctrl().lock().unwrap();
        c.tx = None;
        (c.stop.take(), c.handle.take())
    };
    if let Some(s) = stop {
        s.store(true, Ordering::Relaxed);
    }
    if let Some(h) = handle {
        let _ = h.join();
    }
    let wake = app.state::<AppState>().runtime.lock().unwrap().config.voice.wake_enabled;
    if wake && !crate::engine::live_transcript::is_running() {
        let (ready_tx, ready_rx) = channel::<()>();
        ensure_thread_with_ready(app, Some(ready_tx));
        let _ = ready_rx.recv_timeout(Duration::from_millis(2000));
    } else if crate::engine::live_transcript::is_running() {
        set_status(false, "实时转录占用中");
    } else {
        set_status(false, "未开启");
    }
}

fn send(app: &AppHandle, cmd: Cmd) {
    let tx = ensure_thread(app);
    let _ = tx.send(cmd);
}

fn ensure_thread(app: &AppHandle) -> Sender<Cmd> {
    ensure_thread_with_ready(app, None)
}

fn ensure_thread_with_ready(app: &AppHandle, ready: Option<Sender<()>>) -> Sender<Cmd> {
    let mut c = ctrl().lock().unwrap();
    if let Some(tx) = c.tx.as_ref() {
        if let Some(r) = ready {
            let _ = r.send(());
        }
        return tx.clone();
    }
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (app2, stop2) = (app.clone(), stop.clone());
    c.handle = Some(std::thread::spawn(move || mic_thread(app2, rx, stop2, ready)));
    c.stop = Some(stop);
    c.tx = Some(tx.clone());
    tx
}

// ---------- events ----------

fn emit(app: &AppHandle, ev: VoiceEvent) {
    // Keep Skydive completely independent from Glimpse's bottom-left voice/STT capsule UI,
    // while forwarding Assistant transcripts to Skydive's own subtitle channel.
    if crate::win::skydive_bar::is_visible() && ev.target == Target::Assistant {
        #[derive(serde::Serialize, Clone)]
        struct SkydiveVoicePayload<'a> {
            phase: &'a str,
            text: &'a str,
        }
        let _ = app.emit(
            "glimpse://skydive-voice",
            SkydiveVoicePayload {
                phase: ev.phase,
                text: &ev.text,
            },
        );
        return;
    }
    let _ = app.emit("glimpse://voice", ev);
}

fn event(phase: &'static str, target: Target, text: impl Into<String>) -> VoiceEvent {
    VoiceEvent {
        phase,
        target,
        text: text.into(),
        level: 0.0,
        deliver: None,
        session_id: None,
        hold: false,
        meta: None,
    }
}

fn set_visual(app: &AppHandle, vs: Option<VisualState>) {
    if crate::win::skydive_bar::is_visible() {
        return;
    }
    {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        rt.visual_state = vs.unwrap_or_else(|| derive_visual_state(rt.config.mode, rt.temp_privacy_until));
        rt.hook_phrase = None;
    }
    emit_state(app);
}

fn reset_chatting_state(rt: &mut crate::state::RuntimeState) -> bool {
    if rt.visual_state != VisualState::Chatting {
        return false;
    }
    rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
    rt.hook_phrase = None;
    true
}

/// Restores the orb from `Chatting` back to its resting state after a voice reply finishes.
pub fn clear_chatting_visual(app: &AppHandle) {
    let changed = {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        reset_chatting_state(&mut rt)
    };
    if changed {
        emit_state(app);
    }
}

// ---------- the microphone thread ----------

struct Session {
    target: Target,
    trigger: Trigger,
    hold: bool,
    chime_played: bool,
    no_speech_timeout: Duration,
    silent_on_timeout: bool,
    meta: Option<String>,
    audio: Vec<f32>,
    vad_pending: Vec<f32>,
    vad_dc: DcBlocker,
    speech_from: Option<usize>,
    speech_started: Instant,
    last_voice: Instant,
    started: Instant,
    last_partial: Instant,
    partial_len: usize,
    noise: f32,
    loud_run: usize,
    energy_frames: usize,
    vad_seen: bool,
    energy_mode: bool,
    /// Loudest buffer, for the log: tells a silent microphone from a quiet speaker.
    peak: f32,
}

pub(crate) fn energy_speech(level: f32, noise: f32) -> bool {
    level > (noise * 3.5).max(0.025)
}

fn mic_thread(app: AppHandle, rx: Receiver<Cmd>, stop: Arc<AtomicBool>, mut ready: Option<Sender<()>>) {
    let cfg = app.state::<AppState>().runtime.lock().unwrap().config.voice.clone();
    let model_dir = PathBuf::from(&cfg.model_dir);
    let asr = AsrWorker::get(&app);

    let mut kws = None;
    if cfg.wake_enabled {
        match build_spotter(&model_dir, &cfg.active_kws_id, &cfg.wake_phrases, &cfg.sensitivity) {
            Ok((spotter, labels, skipped)) => {
                let mut status = format!("在听 · {}", labels.join("、"));
                if !skipped.is_empty() {
                    status.push_str(&format!(" · 太短未启用：{}", skipped.join("、")));
                }
                set_status(true, status);
                kws = Some(spotter);
            }
            Err(e) => set_status(false, e),
        }
        if crate::engine::voice_sherpa::runtime_dll(&model_dir).is_some()
            && crate::engine::voice::model_root(&model_dir, &cfg.active_asr_id).is_dir()
        {
            asr.preload();
        }
    }
    let mut vad = {
        let silero = silero_path(&model_dir);
        if silero.is_file() {
            crate::engine::voice_sherpa::Vad::new(&model_dir, &silero).ok()
        } else {
            None
        }
    };

    let mut mic = match Mic::open(&cfg.mic_device) {
        Ok(m) => {
            if let Some(tx) = ready.take() {
                let _ = tx.send(());
            }
            m
        }
        Err(e) => {
            set_status(false, e.clone());
            if let Some(tx) = ready.take() {
                let _ = tx.send(());
            }
            {
                let mut c = ctrl().lock().unwrap();
                c.tx = None;
                c.stop = None;
                c.handle = None;
            }
            // Requests that arrived while opening hear back.
            while let Ok(cmd) = rx.try_recv() {
                if let Cmd::Start { target, .. } = cmd {
                    emit(&app, event("error", target, e.clone()));
                }
            }
            return;
        }
    };

    let mut preroll: VecDeque<f32> = VecDeque::with_capacity(PREROLL);
    let mut session: Option<Session> = None;
    let mut kws_agc = KwsAgc::new();
    let mut kws_dirty = false;
    let mut last_level_emit = Instant::now();
    let mut idle_since = Instant::now();
    let mut inbox: VecDeque<Cmd> = VecDeque::new();
    let mut read_timeouts = 0usize;
    let mut barge_hits = 0usize;
    let mut barge_vad_pending: Vec<f32> = Vec::new();
    let mut barge_dc = DcBlocker::new();
    let mut barge_echo_floor: f32 = 0.012;
    let mut aec = crate::engine::aec::AecProcessor::new();

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // Commands first, so a press is answered within one buffer.
        inbox.extend(rx.try_iter());
        while let Some(cmd) = inbox.pop_front() {
            match cmd {
                Cmd::Start { target, trigger } => {
                    if session.is_none() {
                        session = Some(begin(
                            &app,
                            target,
                            trigger,
                            &preroll,
                            vad.as_mut(),
                            NO_SPEECH_TIMEOUT,
                            false,
                            None,
                        ));
                        asr.preload();
                    }
                }
                Cmd::StartFollowUp { timeout_secs } => {
                    if session.is_none() && timeout_secs > 0 {
                        let trig = if is_duplex_active() { Trigger::Duplex } else { Trigger::FollowUp };
                        let tag = if is_duplex_active() { Some("duplex".to_string()) } else { Some("followup".to_string()) };
                        session = Some(begin(
                            &app,
                            Target::Assistant,
                            trig,
                            &preroll,
                            vad.as_mut(),
                            Duration::from_secs(timeout_secs as u64),
                            true,
                            tag,
                        ));
                        asr.preload();
                    }
                }
                Cmd::Finish => {
                    if let Some(s) = session.take() {
                        end(&app, s, &asr);
                    } else {
                        SESSION_ACTIVE.store(false, Ordering::Relaxed);
                    }
                }
                Cmd::Cancel => {
                    if let Some(s) = session.take() {
                        log_session(&s, "cancelled");
                        abandon(&app, s.target, None);
                    }
                }
                Cmd::HotkeyUp { held } => {
                    let push_to_talk = session.as_ref().is_some_and(|s| s.trigger == Trigger::Hotkey && s.hold);
                    if push_to_talk {
                        if held >= HOLD_THRESHOLD {
                            let s = session.take().expect("checked above");
                            end(&app, s, &asr);
                        } else if let Some(s) = session.as_mut() {
                            s.hold = false; // a tap: carry on until the user stops talking
                        }
                    }
                }
            }
        }

        let Some(samples) = mic.read(150) else {
            read_timeouts += 1;
            // Without wake word and request, the microphone is let go after a short while.
            if kws.is_none() && session.is_none() && !is_duplex_active() && idle_since.elapsed() > Duration::from_secs(3) {
                // Under the lock no new request can be queued while we decide to leave.
                let mut c = ctrl().lock().unwrap();
                inbox.extend(rx.try_iter());
                if inbox.is_empty() {
                    c.tx = None;
                    c.stop = None;
                    c.handle = None;
                    break;
                }
            }
            // Auto-recover from sleep/device hot-swap when audio stops arriving.
            if (kws.is_some() || session.is_some()) && read_timeouts >= 14 {
                read_timeouts = 0;
                let dev_name = app.state::<AppState>().runtime.lock().unwrap().config.voice.mic_device.clone();
                drop(mic);
                match Mic::open(&dev_name) {
                    Ok(reopened) => {
                        mic = reopened;
                        kws_dirty = true;
                        crate::engine::voice::log_voice("mic hot-swap recovered");
                    }
                    Err(e) => {
                        crate::engine::voice::log_voice(&format!("mic reopen failed: {e}"));
                        std::thread::sleep(Duration::from_secs(2));
                        match Mic::open(&dev_name) {
                            Ok(reopened) => mic = reopened,
                            Err(_) => break,
                        }
                    }
                }
            }
            continue;
        };
        read_timeouts = 0;

        if let Some(s) = session.as_mut() {
            kws_dirty = true;
            idle_since = Instant::now();
            let aec_on = app.state::<AppState>().runtime.lock().unwrap().config.voice.aec_enabled;
            let (frame_samples, echo_only) = if aec_on && crate::engine::aec::has_active_reference() {
                let out = aec.process_with_global_ref(&samples);
                (out.cleaned, out.echo_only)
            } else {
                (samples, false)
            };
            let level = rms(&frame_samples);
            s.peak = s.peak.max(level);
            if last_level_emit.elapsed() >= Duration::from_millis(60) {
                last_level_emit = Instant::now();
                let mut ev = event("listening", s.target, "");
                ev.level = if echo_only { 0.0 } else { (level * 9.0).sqrt().min(1.0) };
                ev.hold = s.hold;
                ev.meta = s.meta.clone();
                emit(&app, ev);
            }
            let offset = s.audio.len();
            s.audio.extend_from_slice(&frame_samples);
            if s.target == Target::Assistant && !echo_only {
                crate::engine::computer_use::hear(&frame_samples);
            }
            let guarded = s.chime_played && s.started.elapsed() < CHIME_GUARD;
            let vad_speaking = if echo_only {
                false
            } else {
                match vad.as_mut() {
                    Some(v) => {
                        let vad_samples = s.vad_dc.process(&frame_samples);
                        s.vad_pending.extend_from_slice(&vad_samples);
                        let mut any = false;
                        while s.vad_pending.len() >= crate::engine::voice_sherpa::VAD_WINDOW {
                            let w: Vec<f32> = s.vad_pending.drain(..crate::engine::voice_sherpa::VAD_WINDOW).collect();
                            any |= v.speaking(&w);
                        }
                        any
                    }
                    None => level > (s.noise * 3.0).max(0.012),
                }
            };
            let loud = !echo_only && energy_speech(level, s.noise);
            if !guarded {
                if vad.is_some() && vad_speaking {
                    s.vad_seen = true;
                }
                if loud {
                    s.loud_run += 1;
                    s.energy_frames += 1;
                } else {
                    s.loud_run = 0;
                }
                if vad.is_some() && !s.vad_seen && s.loud_run >= 8 {
                    s.energy_mode = true;
                }
            }
            let speaking = vad_speaking || (s.energy_mode && loud);
            if !guarded && !speaking {
                s.noise = s.noise * 0.95 + level * 0.05;
            }
            if speaking && !guarded {
                s.last_voice = Instant::now();
                if s.speech_from.is_none() {
                    s.speech_from = Some(if s.trigger == Trigger::Wake && offset < RATE {
                        0
                    } else {
                        offset.saturating_sub(RATE * 3 / 10)
                    });
                    s.speech_started = Instant::now();
                    if s.target == Target::Assistant {
                        crate::engine::computer_use::barge_in(&app);
                    }
                }
            }

            let max = if s.target == Target::Dictation { MAX_DICTATION } else { MAX_SESSION };
            let end_silence = if s.speech_from.is_some() {
                let pt = latest_partial_store().lock().unwrap().clone();
                adaptive_end_silence(s.target, s.last_voice.duration_since(s.speech_started), &pt)
            } else if s.target == Target::Dictation {
                END_SILENCE_DICTATION
            } else {
                END_SILENCE
            };
            let mut done_talking = !s.hold && s.speech_from.is_some() && s.last_voice.elapsed() >= end_silence;
            if done_talking && s.last_voice.duration_since(s.speech_started) < MIN_SPEECH {
                s.speech_from = None;
                done_talking = false;
                crate::engine::computer_use::heard_nothing(&app);
            }
            let too_long = s.started.elapsed() >= max;
            let nothing_said = s.speech_from.is_none() && !s.hold && s.started.elapsed() >= s.no_speech_timeout;
            let partial_from = s.speech_from.or_else(|| (s.hold && s.audio.len() >= RATE / 2).then_some(0));
            let partial_every = if s.audio.len() > RATE * 8 { PARTIAL_EVERY_LONG } else { PARTIAL_EVERY };
            if let Some(from) = partial_from.filter(|_| !done_talking && !too_long) {
                if s.last_partial.elapsed() >= partial_every && s.audio.len() > s.partial_len + RATE / 6 && asr.idle() {
                    s.last_partial = Instant::now();
                    s.partial_len = s.audio.len();
                    asr.partial(s.target, s.audio[from..].to_vec());
                }
            }
            if done_talking || too_long {
                let s = session.take().expect("session is set");
                end(&app, s, &asr);
            } else if nothing_said {
                let s = session.take().expect("session is set");
                if s.energy_frames >= 6 {
                    crate::engine::voice::log_voice(&format!(
                        "{:?} rescue decode: energy {} frames",
                        s.trigger, s.energy_frames
                    ));
                    end(&app, s, &asr);
                } else {
                    log_session(&s, "nothing heard");
                    if s.silent_on_timeout {
                        if matches!(s.trigger, Trigger::FollowUp | Trigger::Duplex) && is_duplex_active() {
                            set_duplex_mode(&app, false);
                        }
                        abandon(&app, s.target, None);
                    } else {
                        abandon(&app, s.target, Some("没听到声音"));
                    }
                }
            }
            continue;
        }

        // Standby: run acoustic echo cancellation whenever TTS playback or its reverb tail is active,
        // keeping only clean near-end audio in preroll so speaker output is never mistaken for user speech.
        let (barge_enabled, aec_enabled) = {
            let st = app.state::<AppState>();
            let rt = st.runtime.lock().unwrap();
            let barge = rt.config.voice.barge_in_enabled
                && rt.config.mode != AppMode::PrivacyClosed
                && !(rt.config.voice.auto_pause_in_meeting && rt.auto_privacy_closed);
            (barge, rt.config.voice.aec_enabled)
        };
        let ref_active = aec_enabled && crate::engine::aec::has_active_reference();
        let (clean_samples, echo_only) = if ref_active {
            let out = aec.process_with_global_ref(&samples);
            (out.cleaned, out.echo_only)
        } else {
            (samples, false)
        };

        if !echo_only {
            for &x in &clean_samples {
                if preroll.len() == PREROLL {
                    preroll.pop_front();
                }
                preroll.push_back(x);
            }
        } else if crate::win::tts::is_speaking() {
            // Drop pure speaker echo from preroll so interrupting syllables start clean.
            preroll.clear();
        }

        // Barge-In: if TTS is speaking and user speaks above cancelled echo, immediately cancel
        // the active stream + TTS playback and start listening with the clean interrupting audio.
        if crate::win::tts::is_speaking() {
            idle_since = Instant::now();
            if echo_only {
                barge_hits = 0;
                barge_vad_pending.clear();
                barge_dc.reset();
                kws_dirty = true;
                continue;
            }
            let frame_rms = rms(&clean_samples);
            let (barge_thresh, required_hits) = if ref_active {
                // With AEC active, speaker echo is already subtracted; near-end voice triggers cleanly.
                (0.016_f32, 3usize)
            } else {
                ((barge_echo_floor * 1.85).clamp(0.030, 0.14), 4usize)
            };
            if barge_enabled && frame_rms > barge_thresh {
                let vad_hit = match vad.as_mut() {
                    Some(v) => {
                        let clean = barge_dc.process(&clean_samples);
                        barge_vad_pending.extend_from_slice(&clean);
                        let mut any = false;
                        while barge_vad_pending.len() >= crate::engine::voice_sherpa::VAD_WINDOW {
                            let w: Vec<f32> = barge_vad_pending.drain(..crate::engine::voice_sherpa::VAD_WINDOW).collect();
                            any |= v.speaking(&w);
                        }
                        any
                    }
                    None => true,
                };
                if vad_hit {
                    barge_hits += 1;
                    if barge_hits >= required_hits {
                        barge_hits = 0;
                        barge_vad_pending.clear();
                        barge_dc.reset();
                        barge_echo_floor = 0.012;
                        interrupt_reply();
                        aec.reset();
                        kws_dirty = true;
                        if is_duplex_active() {
                            emit_duplex(&app, "interrupted");
                        }
                        session = Some(begin(
                            &app,
                            Target::Assistant,
                            Trigger::BargeIn,
                            &preroll,
                            vad.as_mut(),
                            NO_SPEECH_TIMEOUT,
                            false,
                            Some("barge_in".to_string()),
                        ));
                        asr.preload();
                        continue;
                    }
                } else {
                    barge_hits = 0;
                }
            } else {
                barge_echo_floor = (barge_echo_floor * 0.90 + frame_rms * 0.10).clamp(0.008, 0.08);
                barge_hits = 0;
                barge_vad_pending.clear();
                barge_dc.reset();
            }
            kws_dirty = true;
            continue;
        }
        barge_hits = 0;
        barge_echo_floor = 0.012;

        if echo_only {
            kws_dirty = true;
            continue;
        }

        let Some(spotter) = kws.as_mut() else { continue };
        if standby_paused(&app) {
            kws_dirty = true;
            continue;
        }
        if kws_dirty {
            spotter.reset();
            kws_agc.reset();
            kws_dirty = false;
        }
        let boosted = kws_agc.process(&clean_samples);
        if let Some(word) = spotter.feed(&boosted) {
            crate::engine::voice::log_voice(&format!("wake word: {word}"));
            let keep = preroll.len().min(RATE * 9 / 20);
            while preroll.len() > keep {
                preroll.pop_front();
            }
            kws_dirty = true;
            session = Some(begin(
                &app,
                Target::Assistant,
                Trigger::Wake,
                &preroll,
                vad.as_mut(),
                NO_SPEECH_TIMEOUT,
                true,
                None,
            ));
            preroll.clear();
            asr.preload();
        }
    }
    if let Some(s) = session.take() {
        abandon(&app, s.target, None);
    }
    SESSION_ACTIVE.store(false, Ordering::Relaxed);
    set_status(false, "未开启");
}

fn standby_paused(app: &AppHandle) -> bool {
    if crate::engine::live_transcript::is_running()
        || crate::win::tts::is_speaking()
        || crate::win::tts::recently_spoke(Duration::from_millis(350))
    {
        return true;
    }
    let st = app.state::<AppState>();
    let rt = st.runtime.lock().unwrap();
    rt.config.mode == AppMode::PrivacyClosed || (rt.config.voice.auto_pause_in_meeting && rt.auto_privacy_closed)
}

fn begin(
    app: &AppHandle,
    target: Target,
    trigger: Trigger,
    preroll: &VecDeque<f32>,
    vad: Option<&mut crate::engine::voice_sherpa::Vad>,
    no_speech_timeout: Duration,
    silent_on_timeout: bool,
    meta: Option<String>,
) -> Session {
    SESSION_ACTIVE.store(true, Ordering::Relaxed);
    latest_partial_store().lock().unwrap().clear();
    crate::win::tts::stop();
    if let Some(v) = vad {
        v.reset();
    }
    let sound = app.state::<AppState>().runtime.lock().unwrap().config.sound_enabled;
    let chime_played = sound
        && target == Target::Assistant
        && !matches!(trigger, Trigger::FollowUp | Trigger::Duplex);
    if chime_played {
        crate::win::sound::play_soft_chime();
    }
    set_visual(app, Some(VisualState::Listening));
    let mut ev = event("listening", target, "");
    ev.hold = trigger == Trigger::Hotkey;
    ev.meta = meta.clone();
    emit(app, ev);
    let now = Instant::now();
    Session {
        target,
        trigger,
        hold: trigger == Trigger::Hotkey,
        chime_played,
        no_speech_timeout,
        silent_on_timeout,
        meta,
        audio: if matches!(trigger, Trigger::FollowUp | Trigger::Duplex) {
            Vec::new()
        } else {
            preroll.iter().copied().collect()
        },
        vad_pending: Vec::new(),
        vad_dc: DcBlocker::new(),
        speech_from: None,
        speech_started: now,
        last_voice: now,
        started: now,
        last_partial: now,
        partial_len: 0,
        noise: 0.004,
        loud_run: 0,
        energy_frames: 0,
        vad_seen: false,
        energy_mode: false,
        peak: 0.0,
    }
}

fn log_session(s: &Session, outcome: &str) {
    crate::engine::voice::log_voice(&format!(
        "{:?}/{:?} {outcome}: {:.1}s, peak level {:.3}, speech {}",
        s.trigger,
        s.target,
        s.started.elapsed().as_secs_f32(),
        s.peak,
        s.speech_from.map_or("none".to_string(), |i| format!("from {:.1}s", i as f32 / RATE as f32)),
    ));
}

fn end(app: &AppHandle, s: Session, asr: &AsrWorker) {
    SESSION_ACTIVE.store(false, Ordering::Relaxed);
    log_session(&s, "finished");
    // A push-to-talk press may hold speech the detector never flagged (very short words).
    let from = s.speech_from.unwrap_or(0);
    if s.speech_from.is_none() && rms(&s.audio) < 0.004 {
        abandon(app, s.target, Some("没听到声音"));
        return;
    }
    let slice = s.audio[from.min(s.audio.len())..].to_vec();
    *last_audio_store().lock().unwrap() = Some((Instant::now(), s.target, slice.clone()));
    set_visual(app, Some(VisualState::Transcribing));
    emit(app, event("thinking", s.target, ""));
    asr.finish(s.target, slice, s.peak);
}

fn abandon(app: &AppHandle, target: Target, why: Option<&str>) {
    SESSION_ACTIVE.store(false, Ordering::Relaxed);
    latest_partial_store().lock().unwrap().clear();
    set_visual(app, None);
    if target == Target::Assistant {
        crate::engine::computer_use::heard_nothing(app);
    }
    match why {
        Some(msg) => emit(app, event("error", target, msg)),
        None => emit(app, event("idle", target, "")),
    }
}

fn build_spotter(
    model_dir: &Path,
    kws_id: &str,
    phrases: &str,
    sensitivity: &str,
) -> Result<(crate::engine::voice_sherpa::KeywordSpotter, Vec<String>, Vec<String>), String> {
    let kws_dir = crate::engine::voice::model_root(model_dir, kws_id);
    if !kws_dir.is_dir() {
        return Err("先在下面下载一个唤醒词模型".into());
    }
    let compiled = crate::engine::voice_kws::compile_wake_keywords(phrases, &kws_dir)?;
    let file = crate::engine::voice::temp_download_dir(model_dir).join("active_keywords.txt");
    std::fs::create_dir_all(file.parent().expect("has parent")).map_err(|e| e.to_string())?;
    std::fs::write(&file, &compiled.text).map_err(|e| format!("写入唤醒词表失败：{e}"))?;
    let spotter = crate::engine::voice_sherpa::KeywordSpotter::new(model_dir, &kws_dir, &file, sensitivity)?;
    Ok((spotter, compiled.labels, compiled.skipped))
}

fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Streaming 1-pole DC blocker with unity gain (safe for Silero VAD).
struct DcBlocker {
    prev_in: f32,
    prev_out: f32,
}

impl DcBlocker {
    fn new() -> Self {
        Self { prev_in: 0.0, prev_out: 0.0 }
    }

    fn reset(&mut self) {
        self.prev_in = 0.0;
        self.prev_out = 0.0;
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

/// Streaming DC blocker + adaptive gain for quiet laptop microphones feeding the KWS engine.
/// Uses fast downward attack and a per-buffer clip guard so loud vowels never hard-clip.
struct KwsAgc {
    dc: DcBlocker,
    noise_floor: f32,
    gain: f32,
}

impl KwsAgc {
    fn new() -> Self {
        Self { dc: DcBlocker::new(), noise_floor: 0.004, gain: 1.0 }
    }

    fn reset(&mut self) {
        self.dc.reset();
        self.noise_floor = 0.004;
        self.gain = 1.0;
    }

    fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        if samples.is_empty() {
            return Vec::new();
        }
        let mut dc_clean = self.dc.process(samples);
        let peak = dc_clean.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
        if peak > (self.noise_floor * 3.0).max(0.014) {
            let target_gain = (0.38 / peak).clamp(1.0, 4.0);
            if target_gain < self.gain {
                self.gain = self.gain * 0.2 + target_gain * 0.8;
            } else {
                self.gain = self.gain * 0.8 + target_gain * 0.2;
            }
        } else {
            self.noise_floor = (self.noise_floor * 0.96 + peak * 0.04).clamp(0.001, 0.025);
            self.gain = self.gain * 0.92 + 1.0 * 0.08;
        }
        let applied = if peak > 1e-6 { self.gain.min(0.85 / peak) } else { 1.0 };
        for s in &mut dc_clean {
            *s = (*s * applied).clamp(-0.95, 0.95);
        }
        dc_clean
    }
}

/// Removes DC offset and lifts quiet recordings using 99th-percentile robust peak + soft limiter
/// so single transient clicks never crush speech volume and loud vowels never hard-clip.
pub fn normalize(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    let mut mags: Vec<f32> = samples
        .iter()
        .map(|v| (v - mean).abs())
        .filter(|v| v.is_finite())
        .collect();
    if mags.is_empty() {
        return vec![0.0; samples.len()];
    }
    let idx = ((mags.len() - 1) * 99) / 100;
    let p99 = *mags
        .select_nth_unstable_by(idx, |a, b| a.total_cmp(b))
        .1;
    let gain = if p99 > 0.0025 && p99 < 0.55 {
        (0.72 / p99).min(10.0)
    } else {
        1.0
    };
    samples
        .iter()
        .map(|v| {
            let y = (v - mean) * gain;
            let abs_y = y.abs();
            if abs_y <= 0.88 {
                y
            } else {
                y.signum() * (0.88 + 0.12 * ((abs_y - 0.88) / 0.12).tanh())
            }
        })
        .collect()
}

/// SenseVoice tags, stray spaces between Chinese characters, repeated punctuation and empty output.
pub fn clean_text(raw: &str) -> String {
    let mut s = String::new();
    let mut rest = raw;
    while let Some(i) = rest.find("<|") {
        s.push_str(&rest[..i]);
        match rest[i..].find("|>") {
            Some(j) => rest = &rest[i + j + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    s.push_str(rest);
    let chars: Vec<char> = s.trim().chars().collect();
    let cjk = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。？！、：；".contains(c);
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' {
            let prev = out.chars().last();
            let next = chars.get(i + 1).copied();
            if prev.is_some_and(cjk) || next.is_some_and(cjk) || prev == Some(' ') {
                continue;
            }
        }
        if matches!(c, '。' | '，') && out.chars().last() == Some(c) {
            continue;
        }
        out.push(c);
    }
    if out.chars().all(|c| !c.is_alphanumeric()) {
        return String::new();
    }
    out
}

// ---------- microphone ----------

#[cfg(windows)]
struct Mic {
    hwi: windows::Win32::Media::Audio::HWAVEIN,
    event: windows::Win32::Foundation::HANDLE,
    bufs: Vec<Box<[i16; BUF_SAMPLES]>>,
    headers: Vec<Box<windows::Win32::Media::Audio::WAVEHDR>>,
    next: usize,
}

#[cfg(windows)]
impl Mic {
    const BUFS: usize = 8;

    fn open(device_name: &str) -> Result<Self, String> {
        use windows::Win32::Media::Audio::*;
        use windows::Win32::System::Threading::CreateEventW;
        let event = unsafe { CreateEventW(None, false, false, None) }.map_err(|e| format!("麦克风事件创建失败：{e}"))?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: (RATE * 2) as u32,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let dev_id = crate::win::audio_tools::find_mic_device_id(device_name);
        let mut hwi = HWAVEIN::default();
        let res = unsafe { waveInOpen(Some(&mut hwi), dev_id, &format, event.0 as usize, 0, CALLBACK_EVENT) };
        if res != 0 {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(event);
            }
            return Err(format!("打不开麦克风（错误码 {res}），检查 Windows 设置 → 隐私 → 麦克风"));
        }
        let mut mic = Mic { hwi, event, bufs: Vec::new(), headers: Vec::new(), next: 0 };
        for _ in 0..Self::BUFS {
            let mut buf = Box::new([0i16; BUF_SAMPLES]);
            let mut hdr = Box::new(WAVEHDR {
                lpData: windows::core::PSTR(buf.as_mut_ptr() as *mut u8),
                dwBufferLength: (BUF_SAMPLES * 2) as u32,
                ..Default::default()
            });
            unsafe {
                let _ = waveInPrepareHeader(hwi, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
                let _ = waveInAddBuffer(hwi, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            mic.bufs.push(buf);
            mic.headers.push(hdr);
        }
        if unsafe { waveInStart(hwi) } != 0 {
            return Err("麦克风没能开始录音".into());
        }
        Ok(mic)
    }

    /// The next filled buffer in order, waiting at most `ms`.
    fn read(&mut self, ms: u32) -> Option<Vec<f32>> {
        use windows::Win32::Media::Audio::{waveInAddBuffer, WAVEHDR, WHDR_DONE};
        use windows::Win32::System::Threading::WaitForSingleObject;
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            let hdr = self.headers[self.next].as_mut();
            if hdr.dwFlags & WHDR_DONE != 0 {
                let n = (hdr.dwBytesRecorded as usize / 2).min(BUF_SAMPLES);
                let out: Vec<f32> = self.bufs[self.next][..n].iter().map(|&s| s as f32 / 32768.0).collect();
                hdr.dwFlags &= !WHDR_DONE;
                hdr.dwBytesRecorded = 0;
                unsafe {
                    let _ = waveInAddBuffer(self.hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
                }
                self.next = (self.next + 1) % Self::BUFS;
                return Some(out);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            unsafe {
                WaitForSingleObject(self.event, left.as_millis() as u32);
            }
        }
    }
}

#[cfg(windows)]
impl Drop for Mic {
    fn drop(&mut self) {
        use windows::Win32::Media::Audio::*;
        unsafe {
            let _ = waveInStop(self.hwi);
            let _ = waveInReset(self.hwi);
            for hdr in &mut self.headers {
                let _ = waveInUnprepareHeader(self.hwi, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            let _ = waveInClose(self.hwi);
            let _ = windows::Win32::Foundation::CloseHandle(self.event);
        }
    }
}

// ---------- the recognizer thread ----------

enum Job {
    Preload,
    Partial { target: Target, samples: Vec<f32> },
    Final { target: Target, samples: Vec<f32>, peak_rms: f32 },
}

struct AsrWorker {
    tx: Sender<Job>,
    busy: Arc<AtomicBool>,
}

static ASR: OnceLock<AsrWorker> = OnceLock::new();
/// Bumped on every final job so a partial finishing late never overwrites the final text.
static FINAL_SEQ: AtomicU64 = AtomicU64::new(0);

impl AsrWorker {
    fn get(app: &AppHandle) -> &'static AsrWorker {
        ASR.get_or_init(|| {
            let (tx, rx) = channel();
            let busy = Arc::new(AtomicBool::new(false));
            let (app2, busy2) = (app.clone(), busy.clone());
            std::thread::spawn(move || asr_thread(app2, rx, busy2));
            AsrWorker { tx, busy }
        })
    }

    fn idle(&self) -> bool {
        !self.busy.load(Ordering::Relaxed)
    }

    fn preload(&self) {
        let _ = self.tx.send(Job::Preload);
    }

    fn partial(&self, target: Target, samples: Vec<f32>) {
        self.busy.store(true, Ordering::Relaxed);
        let _ = self.tx.send(Job::Partial { target, samples });
    }

    fn finish(&self, target: Target, samples: Vec<f32>, peak_rms: f32) {
        FINAL_SEQ.fetch_add(1, Ordering::Relaxed);
        let _ = self.tx.send(Job::Final { target, samples, peak_rms });
    }
}

fn asr_thread(app: AppHandle, rx: Receiver<Job>, busy: Arc<AtomicBool>) {
    let mut rec: Option<crate::engine::voice_sherpa::Recognizer> = None;
    let mut load_error: Option<String> = None;
    let mut last_used = Instant::now();
    let mut deferred: Option<Job> = None;
    loop {
        let mut job = match deferred.take() {
            Some(j) => j,
            None => match rx.recv_timeout(Duration::from_secs(30)) {
                Ok(j) => j,
                Err(RecvTimeoutError::Timeout) => {
                    let (unload, wake_enabled) = {
                        let st = app.state::<AppState>();
                        let rt = st.runtime.lock().unwrap();
                        (rt.config.voice.asr_idle_unload, rt.config.voice.wake_enabled)
                    };
                    if unload && !wake_enabled && rec.is_some() && last_used.elapsed() >= ASR_IDLE {
                        rec = None;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        if matches!(job, Job::Partial { .. }) {
            while let Ok(next) = rx.try_recv() {
                if matches!(next, Job::Partial { .. }) {
                    job = next;
                } else {
                    deferred = Some(next);
                    break;
                }
            }
        }
        last_used = Instant::now();
        let (model_dir, asr_id) = {
            let st = app.state::<AppState>();
            let rt = st.runtime.lock().unwrap();
            (PathBuf::from(&rt.config.voice.model_dir), rt.config.voice.active_asr_id.clone())
        };
        let local_ready = crate::engine::voice_sherpa::runtime_dll(&model_dir).is_some();
        if local_ready && rec.as_ref().map_or(true, |r| r.id != asr_id) {
            rec = None;
            let t = Instant::now();
            match crate::engine::voice_sherpa::Recognizer::new(&model_dir, &asr_id) {
                Ok(r) => {
                    crate::engine::voice::log_voice(&format!("loaded {asr_id} in {} ms", t.elapsed().as_millis()));
                    rec = Some(r);
                    load_error = None;
                }
                Err(e) => {
                    crate::engine::voice::log_voice(&format!("load {asr_id} from {} failed: {e}", model_dir.display()));
                    load_error = Some(e);
                }
            }
        }
        match job {
            Job::Preload => {}
            Job::Partial { target, samples } => {
                if !matches!(deferred, Some(Job::Final { .. })) && SESSION_ACTIVE.load(Ordering::Relaxed) {
                    let seq = FINAL_SEQ.load(Ordering::Relaxed);
                    // Whisper is too slow to re-run while the user talks; it only does the final pass.
                    if let Some(r) = rec.as_ref().filter(|r| !r.id.contains("whisper")) {
                        let text = clean_text(&r.decode(&normalize(&samples)));
                        if !text.is_empty() && FINAL_SEQ.load(Ordering::Relaxed) == seq && SESSION_ACTIVE.load(Ordering::Relaxed) {
                            *latest_partial_store().lock().unwrap() = text.clone();
                            emit(&app, event("listening", target, text));
                        }
                    }
                }
                busy.store(false, Ordering::Relaxed);
            }
            Job::Final { target, samples, peak_rms } => {
                let t0 = Instant::now();
                let secs = samples.len() as f32 / RATE as f32;
                let (source, text) = match rec.as_ref() {
                    Some(r) => ("local", Ok(clean_text(&r.decode(&normalize(&samples))))),
                    // A machine with the runtime is meant to recognise locally; say why it can't.
                    None if local_ready => ("local", Err(load_error.clone().unwrap_or_else(|| "语音识别模型没能加载".into()))),
                    None => ("cloud", tauri::async_runtime::block_on(crate::engine::voice::transcribe_cloud(&app, &samples))),
                };
                let elapsed_ms = t0.elapsed().as_millis() as u64;
                if text.is_ok() {
                    LAST_ASR_MS.store(elapsed_ms, Ordering::Relaxed);
                }
                crate::engine::voice::log_voice(&match &text {
                    Ok(t) => format!("final {secs:.1}s audio, {source}, {elapsed_ms} ms: {} chars", t.chars().count()),
                    Err(e) => format!("final {secs:.1}s audio, {source}, failed: {e}"),
                });
                match text {
                    Ok(raw_text) if !raw_text.is_empty() => {
                        let vcfg = app.state::<AppState>().runtime.lock().unwrap().config.voice.clone();
                        let mut text = crate::engine::voice_text::strip_wake_prefix(&raw_text, &vcfg.wake_phrases);
                        text = crate::engine::voice_text::apply_personal_lexicon(&text, &vcfg.lexicon_rules);
                        if vcfg.filler_cleanup {
                            text = crate::engine::voice_text::clean_filler_words(&text);
                        }
                        if crate::engine::voice_text::is_noise_hallucination(&text, secs, peak_rms) {
                            crate::engine::voice::log_voice("ignored short noise hallucination");
                            set_visual(&app, None);
                            emit(&app, event("idle", target, ""));
                            crate::engine::computer_use::heard_nothing(&app);
                        } else if text.is_empty() {
                            set_visual(&app, None);
                            emit(&app, event("error", target, "没听清，再说一次"));
                            crate::engine::computer_use::heard_nothing(&app);
                        } else {
                            deliver(&app, target, text);
                        }
                    }
                    Ok(_) => {
                        set_visual(&app, None);
                        emit(&app, event("error", target, "没听清，再说一次"));
                        crate::engine::computer_use::heard_nothing(&app);
                    }
                    Err(e) => {
                        set_visual(&app, None);
                        emit(&app, event("error", target, e));
                        crate::engine::computer_use::heard_nothing(&app);
                    }
                }
            }
        }
    }
}

/// Emits an immediate local receipt on the orb island without hitting any cloud LLM.
fn emit_local_receipt(app: &AppHandle, target: Target, user_text: &str, receipt: &str, meta: &str) {
    if crate::win::skydive_bar::is_visible() {
        return;
    }
    let sid = format!("local-{}", uuid::Uuid::new_v4());
    set_visual(app, Some(VisualState::Chatting));
    let mut ev = event("final", target, user_text);
    ev.deliver = Some("orb");
    ev.session_id = Some(sid.clone());
    ev.meta = Some(meta.to_string());
    emit(app, ev);
    let _ = app.emit(
        "glimpse://voice-brief",
        VoiceBriefEvent {
            session_id: sid,
            delta: receipt.to_string(),
            done: true,
            error: None,
            spoken_by_backend: false,
            should_speak: false,
        },
    );
    let app_reset = app.clone();
    let seq = REPLY_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        if REPLY_SEQ.load(Ordering::Relaxed) == seq {
            clear_chatting_visual(&app_reset);
        }
    });
}

fn execute_local_command(app: &AppHandle, cmd: crate::engine::voice_text::LocalVoiceCmd, user_text: &str) {
    use crate::engine::voice_text::LocalVoiceCmd;
    let receipt = cmd.receipt();
    match cmd {
        LocalVoiceCmd::PrivacyClosed => {
            let _ = crate::commands::set_mode(app.clone(), app.state::<AppState>(), AppMode::PrivacyClosed);
        }
        LocalVoiceCmd::ResumeScan => {
            let _ = crate::commands::set_mode(app.clone(), app.state::<AppState>(), AppMode::NormalScan);
        }
        LocalVoiceCmd::PauseWake => {
            let st = app.state::<AppState>();
            {
                let mut rt = st.runtime.lock().unwrap();
                rt.config.voice.wake_enabled = false;
                let _ = crate::storage::config::save_config_to_disk(&rt.config);
            }
            sync(app);
        }
        LocalVoiceCmd::Focus(mins) => {
            let _ = crate::commands::set_focus_timer(
                app.clone(),
                app.state::<AppState>(),
                Some(mins),
                Some("专注".to_string()),
            );
        }
        LocalVoiceCmd::ClearFocus => {
            let _ = crate::commands::set_focus_timer(app.clone(), app.state::<AppState>(), None, None);
        }
        LocalVoiceCmd::OpenPanel => {
            crate::state::open_panel_window(app, None);
        }
        LocalVoiceCmd::ClosePanel => {
            crate::state::close_panel_window(app);
        }
        LocalVoiceCmd::NewChat => {
            crate::state::open_panel_window(app, Some("chat"));
            let _ = app.emit("glimpse://new-chat", ());
        }
        LocalVoiceCmd::StopTts => {
            crate::win::tts::stop();
        }
        LocalVoiceCmd::ManualScan => {
            let _ = crate::commands::trigger_manual_scan(app.clone(), app.state::<AppState>());
        }
        LocalVoiceCmd::SwitchTier(tier) => {
            let _ = crate::commands::set_model_tier(app.clone(), app.state::<AppState>(), tier);
        }
        LocalVoiceCmd::ToggleDuplex(active) => {
            set_duplex_mode(app, active);
        }
        LocalVoiceCmd::OpenTranscript => {
            crate::state::open_panel_window(app, Some("chat"));
            let _ = app.emit("glimpse://open-transcript", ());
        }
        LocalVoiceCmd::ReadBrief => {
            let app = app.clone();
            let user_text = user_text.to_string();
            tauri::async_runtime::spawn(async move {
                let st = app.state::<AppState>();
                let manual = st.runtime.lock().unwrap().config.location.clone();
                let brief = crate::engine::today::brief(manual, false).await;
                let today = chrono::Local::now().date_naive();
                let reminders = crate::engine::reminders::pending(&st.db.lock().unwrap()).unwrap_or_default();
                let due_today: Vec<(String, String)> = reminders
                    .into_iter()
                    .filter_map(|r| {
                        let due = chrono::DateTime::from_timestamp(r.due_at, 0)?.with_timezone(&chrono::Local);
                        (due.date_naive() == today).then(|| (due.format("%H:%M").to_string(), r.text))
                    })
                    .collect();
                let waiting = crate::commands::list_pending_cards(app.state()).map(|c| c.len()).unwrap_or(0);
                let text = crate::engine::today::spoken_brief(&brief, &due_today, waiting);
                emit_local_receipt(&app, Target::Assistant, &user_text, &text, "local_cmd");
                crate::commands::voice_speak(app.state(), text);
            });
            return;
        }
        LocalVoiceCmd::AddNote(content) => {
            let st = app.state::<AppState>();
            let res = {
                let conn = st.db.lock().unwrap();
                crate::storage::life::add_note(&conn, &content)
            };
            match res {
                Ok(_) => {
                    let _ = crate::events::life_updated(&app);
                }
                Err(e) => {
                    emit_local_receipt(app, Target::Assistant, user_text, &format!("随手记保存失败：{e}"), "local_cmd");
                    return;
                }
            }
        }
        LocalVoiceCmd::AddReminder { when, text } => {
            let st = app.state::<AppState>();
            let res = {
                let conn = st.db.lock().unwrap();
                crate::engine::reminders::add(&conn, &when, &text, None)
            };
            match res {
                Ok(msg) => {
                    let _ = crate::events::life_updated(&app);
                    emit_local_receipt(app, Target::Assistant, user_text, &msg, "local_cmd");
                    return;
                }
                Err(e) => {
                    emit_local_receipt(app, Target::Assistant, user_text, &format!("提醒时间未识别：{e}"), "local_cmd");
                    return;
                }
            }
        }
    }
    emit_local_receipt(app, Target::Assistant, user_text, &receipt, "local_cmd");
}

fn try_voice_approval(app: &AppHandle, text: &str) -> bool {
    let Some(approve) = crate::engine::voice_text::parse_approval_voice(text) else {
        return false;
    };
    let pending_proposal = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        rt.pending_approval.as_ref().map(|p| p.id.clone())
    };
    if let Some(id) = pending_proposal {
        let _ = crate::commands::respond_approval(app.clone(), app.state::<AppState>(), id, approve);
        let msg = if approve { "已批准当前建议操作" } else { "已拒绝当前建议操作" };
        emit_local_receipt(app, Target::Assistant, text, msg, "approval");
        return true;
    }
    let waiting: Vec<String> = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        // A question (`Ask`) is answered in the panel, not with a spoken yes or no.
        rt.agent_approvals.iter().filter(|(_, a)| matches!(a.answer, crate::state::Answer::Approve(_))).map(|(id, _)| id.clone()).collect()
    };
    match waiting.as_slice() {
        [] => false,
        [id] => {
            let _ = crate::commands::respond_agent_tool(app.clone(), id.clone(), approve);
            let msg = if approve { "已批准这次操作" } else { "已拒绝这次操作" };
            emit_local_receipt(app, Target::Assistant, text, msg, "approval");
            true
        }
        // Which one the user means is not something to guess.
        _ => {
            emit_local_receipt(app, Target::Assistant, text, "有几项操作在等你批准，请在面板里逐个处理", "approval");
            true
        }
    }
}

/// A finished request: rewrite/dictate goes to the active window or composer; a question goes
/// to the open panel, or is sent from here with a fast concise spoken brief next to the orb
/// followed by a silent full answer saved into the conversation.
fn deliver(app: &AppHandle, target: Target, text: String) {
    if target == Target::Rewrite {
        let selected = pending_rewrite_store().lock().unwrap().take();
        let Some(orig) = selected.filter(|s| !s.trim().is_empty()) else {
            let res = crate::win::audio_tools::paste_text_into_active_window(&text);
            match res {
                Ok(()) => emit_local_receipt(app, Target::Rewrite, &text, "已直输听写到当前光标处", "dictate"),
                Err(e) => {
                    set_visual(app, None);
                    emit(app, event("error", Target::Rewrite, e));
                }
            }
            return;
        };
        let app_rw = app.clone();
        let instruction = text.clone();
        set_visual(app, Some(VisualState::Chatting));
        tauri::async_runtime::spawn(async move {
            let st = app_rw.state::<AppState>();
            let Ok((cfg, _tier, api_key)) = crate::commands::resolve_model_and_key(&st) else {
                set_visual(&app_rw, None);
                emit(&app_rw, event("error", Target::Rewrite, "未配置模型密钥，无法改写"));
                return;
            };
            let sys = "你是文本改写助手。请严格按用户的语音指令改写给定原文，只输出改写后的最终正文，不要解释、不要引号、不要客套。";
            let msgs = vec![crate::llm::provider::ChatMessageInput {
                role: "user".to_string(),
                content: format!("【改写指令】{instruction}\n\n【原文】\n{orig}"),
                image: None,
            }];
            let voice_model = cfg.effective_voice_model();
            match crate::llm::provider::stream_completion_thinking(
                &st.http_client,
                cfg.provider,
                &cfg.base_url,
                &api_key,
                &voice_model,
                sys,
                &msgs,
                Some(crate::llm::provider::ThinkingLevel::Low),
                |_| {},
            )
            .await
            {
                Ok((rewritten, usage)) => {
                    {
                        let conn = st.db.lock().unwrap();
                        let _ = crate::llm::quota::record_usage(&conn, &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::VOICE, session_id: None });
                    }
                    let clean = rewritten.trim().to_string();
                    let _ = app_rw.emit(
                        "glimpse://voice-rewrite",
                        VoiceRewriteEvent {
                            original: orig,
                            instruction,
                            rewritten: clean,
                            mode: "rewrite".to_string(),
                        },
                    );
                }
                Err(e) => {
                    set_visual(&app_rw, None);
                    emit(&app_rw, event("error", Target::Rewrite, e));
                }
            }
        });
        return;
    }

    if target == Target::Assistant && try_voice_approval(app, &text) {
        return;
    }

    let is_control_mode = app.state::<AppState>().runtime.lock().unwrap().config.interaction_mode
        == crate::storage::config::InteractionMode::Control;
    if target == Target::Assistant && is_control_mode {
        set_visual(app, None);
        if let Err(err) = crate::engine::computer_use::steer_from_voice(app, &text) {
            emit(app, event("error", target, err));
        } else {
            emit(app, event("final", target, text.clone()));
        }
        if is_duplex_active() && !SESSION_ACTIVE.load(Ordering::Relaxed) {
            send(app, Cmd::StartFollowUp { timeout_secs: 25 });
        }
        return;
    }

    if target == Target::Assistant {
        if let Some(cmd) = crate::engine::voice_text::parse_local_voice_command(&text) {
            let valid = match &cmd {
                crate::engine::voice_text::LocalVoiceCmd::AddReminder { when, .. } => {
                    crate::engine::reminders::parse_when(when, chrono::Local::now()).is_ok()
                }
                _ => true,
            };
            if valid {
                execute_local_command(app, cmd, &text);
                return;
            }
        }
    }

    let panel_open = app.state::<AppState>().runtime.lock().unwrap().panel_open;
    if target == Target::Dictation || panel_open {
        set_visual(app, None);
        if panel_open && is_duplex_active() {
            DUPLEX_TURNS.fetch_add(1, Ordering::Relaxed);
            emit_duplex(app, "speaking");
        }
        let mut ev = event("final", target, text);
        ev.deliver = (target == Target::Assistant).then_some("panel");
        emit(app, ev);
        return;
    }

    let st = app.state::<AppState>();
    // A spoken follow-up continues the conversation the user was just in, typed or spoken, so a
    // question about the topic at hand is answered with that topic in view.
    let previous = {
        let active = st.runtime.lock().unwrap().active_session_id.clone();
        let since = chrono::Utc::now().timestamp() - VOICE_CONTINUE_SECS;
        active.filter(|sid| {
            crate::storage::history::is_recent_chat_session(&st.db.lock().unwrap(), sid, since).unwrap_or(false)
        })
    };
    let (cfg, _tier_model, api_key) = match crate::commands::resolve_model_and_key(&st) {
        Ok(v) => v,
        Err(e) => {
            set_visual(app, None);
            emit(app, event("error", target, e));
            return;
        }
    };

    let (session_id, history_msgs) = {
        let conn = st.db.lock().unwrap();
        let created = if let Some(existing) = previous.filter(|s| !s.trim().is_empty()) {
            let _ = crate::storage::history::append_message(&conn, &existing, "user", &text);
            let _ = crate::storage::history::sync_session_on_user_turn(&conn, &existing, &text, false);
            Ok(existing)
        } else {
            let title: String = text.chars().take(26).collect();
            crate::storage::history::create_session_with_message(
                &conn,
                if title.is_empty() { "语音对话" } else { &title },
                "杂活",
                "Glimpse",
                crate::storage::history::ORIGIN_USER,
                "user",
                &text,
                chrono::Utc::now().timestamp(),
            )
        };
        match created {
            Ok(sid) => {
                let msgs = crate::storage::history::get_session_messages(&conn, &sid).unwrap_or_default();
                (sid, msgs)
            }
            Err(e) => {
                set_visual(app, None);
                emit(app, event("error", target, e));
                return;
            }
        }
    };

    // Speaking moves the conversation just like sending from the panel does.
    st.runtime.lock().unwrap().active_session_id = Some(session_id.clone());
    let reply_seq = REPLY_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let duplex_now = is_duplex_active();
    if duplex_now {
        DUPLEX_TURNS.fetch_add(1, Ordering::Relaxed);
        emit_duplex(app, "speaking");
    }

    let vcfg = cfg.voice.clone();
    let attach_screen = vcfg.screen_vision_auto && crate::engine::voice_text::detect_screen_vision_intent(&text);

    set_visual(app, Some(VisualState::Chatting));
    let mut ev = event("final", target, text.clone());
    ev.deliver = Some("orb");
    ev.session_id = Some(session_id.clone());
    if attach_screen {
        ev.meta = Some("vision".to_string());
    }
    emit(app, ev);

    let app_brief = app.clone();
    let sid_brief = session_id.clone();
    let user_text = text.clone();
    tauri::async_runtime::spawn(async move {
        let st = app_brief.state::<AppState>();
        let voice_sys = "你是 Glimpse 语音助手。请直接用一句话、20到45个字以内口语化回答用户，方便立即朗读：不要用 Markdown、列表、代码块、链接或客套开场，只说最核心的结论。用户要你记事、设提醒、改日程或查天气这类实时信息时，这句话之后才会真正去办：只说你这就去办（如「好，这就帮你记上」），不要说已经办好，也不要编造查询结果。";
        let mut brief_msgs: Vec<crate::llm::provider::ChatMessageInput> = history_msgs
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| crate::llm::provider::ChatMessageInput {
                role: m.role.clone(),
                content: if m.role == "assistant" {
                    crate::storage::history::strip_voice_brief_meta(&m.content)
                } else {
                    m.content.clone()
                },
                image: None,
            })
            .collect();
        if brief_msgs.is_empty() {
            brief_msgs.push(crate::llm::provider::ChatMessageInput {
                role: "user".to_string(),
                content: user_text.clone(),
                image: None,
            });
        }

        let captured_screen = if attach_screen {
            match crate::win::capture::capture_on_demand(&cfg.blacklist_processes, &cfg.blacklist_keywords) {
                Ok(crate::win::capture::CaptureOutcome::Captured(frame)) => Some(frame),
                _ => None,
            }
        } else {
            None
        };
        if let (Some(last_msg), Some(cap)) = (brief_msgs.last_mut(), captured_screen.as_ref()) {
            last_msg.content = format!(
                "{}\n[当前窗口：{} — {}]",
                last_msg.content, cap.app_name, cap.window_title
            );
            last_msg.image = Some(crate::llm::provider::ImageInput {
                mime_type: "image/jpeg".to_string(),
                base64_data: cap.jpeg_base64.clone(),
            });
        }

        let should_speak = vcfg.speak_replies && !vcfg.silent_subtitle;
        let use_streaming_tts = should_speak && vcfg.sentence_streaming_tts;
        let tts_opts = crate::win::tts::TtsOptions {
            voice: vcfg.tts_voice.clone(),
            model_dir: vcfg.model_dir.clone(),
            active_tts_id: vcfg.active_tts_id.clone(),
            kokoro_speaker: vcfg.kokoro_speaker.clone(),
            speed: vcfg.tts_speed,
        };
        let stream_gen = if use_streaming_tts {
            Some(crate::win::tts::start_stream())
        } else {
            None
        };
        let tts_buf = Arc::new(Mutex::new(String::new()));
        let tts_buf_cb = tts_buf.clone();
        let tts_opts_cb = tts_opts.clone();

        let sid_emit = sid_brief.clone();
        let app_delta = app_brief.clone();
        let voice_model = cfg.effective_voice_model();
        let res = crate::llm::provider::stream_completion_thinking(
            &st.http_client,
            cfg.provider,
            &cfg.base_url,
            &api_key,
            &voice_model,
            voice_sys,
            &brief_msgs,
            Some(crate::llm::provider::ThinkingLevel::Low),
            move |delta| {
                // Stop speaking and streaming immediately if the user interrupted this turn.
                if REPLY_SEQ.load(Ordering::Acquire) != reply_seq {
                    return;
                }
                if let Some(gen) = stream_gen {
                    let mut buf = tts_buf_cb.lock().unwrap();
                    buf.push_str(delta);
                    for sentence in crate::engine::voice_text::drain_complete_sentences(&mut buf, 4) {
                        if REPLY_SEQ.load(Ordering::Acquire) != reply_seq {
                            return;
                        }
                        let clean = sentence
                            .replace(crate::storage::history::VOICE_BRIEF_START, "")
                            .replace(crate::storage::history::VOICE_BRIEF_END, "")
                            .replace(crate::storage::history::VOICE_PENDING_TAG, "");
                        if !clean.trim().is_empty() {
                            crate::win::tts::enqueue_sentence(gen, clean.trim(), tts_opts_cb.clone());
                        }
                    }
                }
                let _ = app_delta.emit(
                    "glimpse://voice-brief",
                    VoiceBriefEvent {
                        session_id: sid_emit.clone(),
                        delta: delta.to_string(),
                        done: false,
                        error: None,
                        spoken_by_backend: use_streaming_tts,
                        should_speak,
                    },
                );
            },
        )
        .await;

        match res {
            Ok((reply, usage)) => {
                if REPLY_SEQ.load(Ordering::Acquire) != reply_seq {
                    if let Some(gen) = stream_gen {
                        crate::win::tts::finish_stream(gen);
                    }
                    let conn = st.db.lock().unwrap();
                    let _ = crate::llm::quota::record_usage(
                        &conn,
                        &usage,
                        false,
                        crate::storage::ledger::Origin {
                            source: crate::storage::ledger::source::VOICE,
                            session_id: Some(&sid_brief),
                        },
                    );
                    let _ = app_brief.emit(
                        "glimpse://voice-brief",
                        VoiceBriefEvent {
                            session_id: sid_brief,
                            delta: String::new(),
                            done: true,
                            error: None,
                            spoken_by_backend: use_streaming_tts,
                            should_speak: false,
                        },
                    );
                    return;
                }
                if let Some(gen) = stream_gen {
                    let rem = tts_buf
                        .lock()
                        .unwrap()
                        .replace(crate::storage::history::VOICE_BRIEF_START, "")
                        .replace(crate::storage::history::VOICE_BRIEF_END, "")
                        .replace(crate::storage::history::VOICE_PENDING_TAG, "")
                        .trim()
                        .to_string();
                    if !rem.is_empty() {
                        crate::win::tts::enqueue_sentence(gen, &rem, tts_opts.clone());
                    }
                    crate::win::tts::finish_stream(gen);
                }
                let brief = reply
                    .replace(crate::storage::history::VOICE_BRIEF_START, "")
                    .replace(crate::storage::history::VOICE_BRIEF_END, "")
                    .replace(crate::storage::history::VOICE_PENDING_TAG, "")
                    .trim()
                    .to_string();
                let placeholder = crate::storage::history::format_voice_reply(&brief, None);
                let msg_id = {
                    let conn = st.db.lock().unwrap();
                    let _ = crate::llm::quota::record_usage(&conn, &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::VOICE, session_id: Some(&sid_brief) });
                    crate::storage::history::append_message(&conn, &sid_brief, "assistant", &placeholder)
                        .ok()
                        .map(|m| m.id)
                };
                let _ = crate::events::session_updated(&app_brief, sid_brief.clone());
                let _ = crate::events::life_updated(&app_brief);
                let _ = app_brief.emit(
                    "glimpse://voice-brief",
                    VoiceBriefEvent {
                        session_id: sid_brief.clone(),
                        delta: String::new(),
                        done: true,
                        error: None,
                        spoken_by_backend: use_streaming_tts,
                        should_speak,
                    },
                );

                // Launch Stage 2 (full normal answer) sequentially after Stage 1 finishes so two
                // streams never compete on the provider's QPS limit.
                if let Some(mid) = msg_id {
                    let full_input = SendChatInput {
                        session_id: Some(sid_brief.clone()),
                        project_id: None,
                        text: user_text.clone(),
                        attach_screen,
                        image_base64: None,
                        image_mime: None,
                        allow_web: true,
                        skip_append_user: true,
                        voice_brief_msg_id: Some(mid.clone()),
                        voice_brief_text: Some(brief.clone()),
                        use_voice_model: true,
                        window: None,
                        attach_recent_scans: false,
                    };
                    if let Err(e) = crate::commands::send_chat_message(
                        app_brief.clone(),
                        app_brief.state::<AppState>(),
                        full_input,
                    ) {
                        crate::engine::voice::log_voice(&format!("voice stage2 launch failed: {e}"));
                        let fallback = crate::storage::history::format_voice_reply(&brief, Some(&brief));
                        let _ = crate::storage::history::update_message_content(
                            &st.db.lock().unwrap(),
                            &mid,
                            &sid_brief,
                            &fallback,
                        );
                        let _ = crate::events::session_updated(&app_brief, sid_brief.clone());
                        let _ = crate::events::life_updated(&app_brief);
                    }
                }
                // Wait for TTS playback to finish, then optionally enter follow-up / duplex listening.
                let app_reset = app_brief.clone();
                let follow_up_secs = vcfg.follow_up_secs;
                tauri::async_runtime::spawn(async move {
                    if should_speak {
                        tokio::time::sleep(Duration::from_millis(750)).await;
                        let start = Instant::now();
                        while crate::win::tts::is_speaking() && start.elapsed() < Duration::from_secs(35) {
                            tokio::time::sleep(Duration::from_millis(250)).await;
                        }
                        if REPLY_SEQ.load(Ordering::Relaxed) == reply_seq && !SESSION_ACTIVE.load(Ordering::Relaxed) {
                            if is_duplex_active() {
                                emit_duplex(&app_reset, "listening");
                                send(&app_reset, Cmd::StartFollowUp { timeout_secs: 18 });
                                return;
                            }
                            if follow_up_secs > 0 {
                                send(&app_reset, Cmd::StartFollowUp { timeout_secs: follow_up_secs });
                                return;
                            }
                        }
                    } else if is_duplex_active()
                        && REPLY_SEQ.load(Ordering::Relaxed) == reply_seq
                        && !SESSION_ACTIVE.load(Ordering::Relaxed)
                    {
                        tokio::time::sleep(Duration::from_millis(1800)).await;
                        emit_duplex(&app_reset, "listening");
                        send(&app_reset, Cmd::StartFollowUp { timeout_secs: 18 });
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(6)).await;
                    if REPLY_SEQ.load(Ordering::Relaxed) == reply_seq {
                        clear_chatting_visual(&app_reset);
                    }
                });
            }
            Err(err) => {
                if let Some(gen) = stream_gen {
                    crate::win::tts::finish_stream(gen);
                }
                let _ = app_brief.emit(
                    "glimpse://voice-brief",
                    VoiceBriefEvent {
                        session_id: sid_brief,
                        delta: String::new(),
                        done: true,
                        error: Some(err),
                        spoken_by_backend: false,
                        should_speak: false,
                    },
                );
                clear_chatting_visual(&app_brief);
            }
        }
    });
}

/// Where the Silero model comes from; fetched with the runtime when it is missing.
pub const SILERO_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_recognizer_output() {
        assert_eq!(clean_text("<|zh|><|NEUTRAL|><|Speech|><|withitn|>明天 下午三点提醒我开会。"), "明天下午三点提醒我开会。");
        assert_eq!(clean_text(" 打开 VS Code 的 设置 "), "打开VS Code的设置");
        assert_eq!(clean_text("。"), "");
        assert_eq!(clean_text("hello  world"), "hello world");
    }

    fn read_wav(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).unwrap();
        bytes[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
    }

    /// Runs the real runtime and models in `GLIMPSE_VOICE_MODELS` (with `vad/silero_vad.onnx`):
    /// `cargo test real_voice_pipeline -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn real_voice_pipeline() {
        use crate::engine::voice_sherpa::{KeywordSpotter, Recognizer, Vad, VAD_WINDOW};
        let dir = PathBuf::from(std::env::var("GLIMPSE_VOICE_MODELS").expect("GLIMPSE_VOICE_MODELS"));
        let vad_dir = PathBuf::from(std::env::var("GLIMPSE_VOICE_VAD").unwrap_or_else(|_| dir.display().to_string()));
        let wav_dir = crate::engine::voice::model_root(&dir, "asr-sensevoice-small").join("test_wavs");

        let t = Instant::now();
        let rec = Recognizer::new(&dir, "asr-sensevoice-small").unwrap();
        println!("sensevoice loaded in {} ms", t.elapsed().as_millis());
        for name in ["zh.wav", "en.wav"] {
            let audio = read_wav(&wav_dir.join(name));
            let t = Instant::now();
            let text = clean_text(&rec.decode(&normalize(&audio)));
            println!("{name} ({:.1}s) -> {text} [{} ms]", audio.len() as f32 / 16000.0, t.elapsed().as_millis());
            assert!(!text.is_empty());
        }

        // Speech-end detection on the Chinese sample padded with a second of silence.
        let mut audio = read_wav(&wav_dir.join("zh.wav"));
        audio.extend(std::iter::repeat(0.0).take(16000));
        let mut vad = Vad::new(&dir, &silero_path(&vad_dir)).unwrap();
        let (mut first, mut last) = (None, 0);
        for (i, w) in audio.chunks_exact(VAD_WINDOW).enumerate() {
            if vad.speaking(w) {
                first.get_or_insert(i * VAD_WINDOW);
                last = i * VAD_WINDOW;
            }
        }
        println!("speech from {:?} to {last} of {}", first, audio.len());
        assert!(first.is_some() && last < audio.len() - 8000);

        // Wake word on the spotter's own sample.
        let kws_dir = dir.join("kws-bilingual-std");
        let compiled = crate::engine::voice_kws::compile_wake_keywords("light up", &kws_dir).unwrap();
        let kw_file = std::env::temp_dir().join(format!("glimpse-kws-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&kw_file, compiled.text).unwrap();
        let mut spotter = KeywordSpotter::new(&dir, &kws_dir, &kw_file, "balanced").unwrap();
        let en0 = crate::engine::voice::find_file_recursive(&kws_dir, |n| n == "en_0.wav").unwrap();
        let hit = read_wav(&en0).chunks(800).find_map(|c| spotter.feed(c));
        let _ = std::fs::remove_file(&kw_file);
        println!("wake word -> {hit:?}");
        assert_eq!(hit.as_deref(), Some("light up"));
    }

    #[test]
    fn normalizes_quiet_audio() {
        let quiet: Vec<f32> = (0..1600).map(|i| 0.1 * ((i as f32) * 0.1).sin() + 0.01).collect();
        let out = normalize(&quiet);
        let peak = out.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.7 && peak <= 0.81, "peak {peak}");
        let mean = out.iter().sum::<f32>() / out.len() as f32;
        assert!(mean.abs() < 0.01);
    }

    #[test]
    fn reset_chatting_state_only_clears_chatting() {
        let app_state = AppState::new(false).unwrap();
        let mut rt = app_state.runtime.lock().unwrap();
        rt.visual_state = VisualState::Chatting;
        rt.hook_phrase = Some("temp".to_string());
        assert!(reset_chatting_state(&mut rt));
        assert_eq!(rt.visual_state, derive_visual_state(rt.config.mode, rt.temp_privacy_until));
        assert!(rt.hook_phrase.is_none());

        rt.visual_state = VisualState::Listening;
        assert!(!reset_chatting_state(&mut rt));
        assert_eq!(rt.visual_state, VisualState::Listening);
    }

    #[test]
    fn send_chat_input_defaults_skip_append_user_false() {
        let parsed: SendChatInput = serde_json::from_str(
            r#"{"session_id":null,"text":"hello","attach_screen":false,"image_base64":null,"image_mime":null}"#,
        )
        .unwrap();
        assert!(!parsed.skip_append_user);
    }

    #[test]
    fn kws_agc_removes_dc_boosts_quiet_speech_and_ignores_silence() {
        let mut agc = KwsAgc::new();
        let quiet_noise = vec![0.001_f32; 800];
        let out_noise = agc.process(&quiet_noise);
        let noise_peak = out_noise.iter().map(|v| v.abs()).fold(0.0_f32, f32::max);
        assert!(noise_peak < 0.005, "noise should stay quiet, got {noise_peak}");

        let speech: Vec<f32> = (0..800)
            .map(|i| 0.05 + 0.04 * ((i as f32 * 0.1).sin()))
            .collect();
        let mut speech_peak = 0.0_f32;
        for _ in 0..8 {
            let out = agc.process(&speech);
            speech_peak = out.iter().map(|v| v.abs()).fold(0.0_f32, f32::max);
        }
        assert!(speech_peak > 0.12 && speech_peak <= 0.86, "expected boosted speech peak, got {speech_peak}");
    }

    #[test]
    fn kws_agc_never_clips_loud_vowel_after_quiet_onset() {
        let mut agc = KwsAgc::new();
        let quiet_onset: Vec<f32> = (0..800).map(|i| 0.03 * ((i as f32 * 0.1).sin())).collect();
        for _ in 0..6 {
            agc.process(&quiet_onset);
        }
        let loud_vowel: Vec<f32> = (0..800).map(|i| 0.55 * ((i as f32 * 0.1).sin())).collect();
        let out = agc.process(&loud_vowel);
        let peak = out.iter().map(|v| v.abs()).fold(0.0_f32, f32::max);
        assert!(peak <= 0.86, "loud vowel clipped at {peak}");
    }

    #[test]
    fn dc_blocker_removes_offset_without_amplifying() {
        let mut dc = DcBlocker::new();
        let input: Vec<f32> = (0..2400).map(|i| 0.2 + 0.05 * ((i as f32 * 0.15).sin())).collect();
        let out = dc.process(&input);
        let tail = &out[1600..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        let peak = tail.iter().map(|v| v.abs()).fold(0.0_f32, f32::max);
        assert!(mean.abs() < 0.01, "expected DC removed, got mean={mean}");
        assert!(peak <= 0.06, "expected unity gain, got peak={peak}");
    }

    #[test]
    fn normalize_resists_single_click_outlier() {
        let mut samples: Vec<f32> = (0..1600).map(|i| 0.04 * ((i as f32 * 0.1).sin())).collect();
        samples[400] = 0.95; // single transient click
        let out = normalize(&samples);
        assert!(out.iter().all(|v| v.is_finite() && *v >= -1.0 && *v <= 1.0));
        let speech_rms = rms(&out[600..1500]);
        assert!(speech_rms > 0.25, "expected speech lifted despite click outlier, got {speech_rms}");
    }

    #[test]
    fn adaptive_end_silence_waits_out_a_thinking_pause() {
        assert_eq!(
            adaptive_end_silence(Target::Assistant, Duration::from_millis(2500), "帮我找一下嗯……那个"),
            Duration::from_millis(1800)
        );
    }

    #[test]
    fn adaptive_end_silence_shortens_for_commands_and_short_speech() {
        assert_eq!(
            adaptive_end_silence(Target::Dictation, Duration::from_millis(800), "闭眼"),
            Duration::from_millis(1550)
        );
        assert_eq!(
            adaptive_end_silence(Target::Assistant, Duration::from_millis(700), "闭眼"),
            Duration::from_millis(520)
        );
        assert_eq!(
            adaptive_end_silence(Target::Assistant, Duration::from_millis(900), "记一下买菜"),
            Duration::from_millis(720)
        );
        assert_eq!(
            adaptive_end_silence(Target::Assistant, Duration::from_millis(2500), "帮我查一下今天的工作安排"),
            Duration::from_millis(950)
        );
    }

    #[test]
    fn energy_speech_gate_tracks_noise_floor() {
        assert!(!energy_speech(0.01, 0.004));
        assert!(energy_speech(0.06, 0.004));
        assert!(!energy_speech(0.08, 0.03));
        assert!(energy_speech(0.12, 0.03));
    }
}
