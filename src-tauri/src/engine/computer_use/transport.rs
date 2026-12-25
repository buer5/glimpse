//! The connection a live session runs over: WebRTC, held by the page of the Skydive bar, or one WebSocket that stays
//! open. Either way messages go out in order, except that a picture that has a newer one behind it is left out: the
//! model only ever gets the screen as it is.

use crate::storage::config::ProviderKind;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::{handshake::client::generate_key, protocol::Role, Message};
use tokio_tungstenite::WebSocketStream;

/// How a live model is talked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// The Realtime API: `gpt-realtime` and what follows it.
    OpenAi,
    /// The Live API of Gemini.
    Gemini,
}

impl Dialect {
    /// `None` for a model that is asked over plain HTTP.
    pub fn of(provider: ProviderKind, base_url: &str, model: &str) -> Option<Self> {
        let (model, base) = (model.to_lowercase(), base_url.to_lowercase());
        let google = provider == ProviderKind::Gemini || base.contains("generativelanguage.googleapis.com");
        match () {
            _ if google && model.contains("live") => Some(Self::Gemini),
            _ if provider == ProviderKind::OpenAiCompatible && model.contains("realtime") => Some(Self::OpenAi),
            _ => None,
        }
    }

    /// Sound from the microphone, 16 kHz, as this API takes it.
    fn sound(self, samples: &[f32]) -> Value {
        match self {
            Self::OpenAi => json!({ "type": "input_audio_buffer.append", "audio": pcm(&faster(samples)) }),
            Self::Gemini => json!({ "realtimeInput": { "audio": { "data": pcm(samples), "mimeType": "audio/pcm;rate=16000" } } }),
        }
    }
}

fn pcm(samples: &[f32]) -> String {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
    B64.encode(bytes)
}

/// From 16 to 24 kHz: three samples for every two.
fn faster(samples: &[f32]) -> Vec<f32> {
    let at = |i: usize| samples[i.min(samples.len() - 1)];
    (0..samples.len() * 3 / 2)
        .map(|i| {
            let (whole, part) = (i * 2 / 3, (i * 2 % 3) as f32 / 3.0);
            at(whole) * (1.0 - part) + at(whole + 1) * part
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Say(String),
    /// A message with a picture of the screen in it.
    Picture(String),
    Sound(Vec<f32>),
}

/// What waits to be sent.
#[derive(Default)]
struct Outbox(VecDeque<Out>);

impl Outbox {
    /// The next thing to send, past the pictures that are out of date.
    fn next(&mut self) -> Option<Out> {
        while let Some(out) = self.0.pop_front() {
            let old = matches!(out, Out::Picture(_)) && self.0.iter().any(|o| matches!(o, Out::Picture(_)));
            if !old {
                return Some(out);
            }
        }
        None
    }
}

/// Takes from `rx` whatever is there, waiting only when nothing is.
async fn take(rx: &mut mpsc::UnboundedReceiver<Out>, box_: &mut Outbox) -> Option<Out> {
    if box_.0.is_empty() {
        box_.0.push_back(rx.recv().await?);
    }
    while let Ok(more) = rx.try_recv() {
        box_.0.push_back(more);
    }
    box_.next()
}

/// An open connection. Dropping it closes it; the other side closing it ends `heard`.
pub struct Line {
    pub out: mpsc::UnboundedSender<Out>,
    pub heard: mpsc::UnboundedReceiver<String>,
    pub name: &'static str,
    /// The largest message it takes, in bytes.
    pub room: usize,
}

/// Where a live model is reached.
#[derive(Clone)]
pub struct Address {
    pub client: reqwest::Client,
    pub dialect: Dialect,
    pub base_url: String,
    pub key: String,
    pub model: String,
}

impl Address {
    fn web(&self) -> String {
        let base = self.base_url.trim().trim_end_matches('/');
        base.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1)
    }

    fn socket(&self) -> String {
        let base = self.web();
        match self.dialect {
            Dialect::OpenAi => {
                let base = base.trim_end_matches("/realtime");
                format!("{base}/realtime?model={}", self.model)
            }
            Dialect::Gemini => {
                let after = base.find("://").map_or(0, |i| i + 3);
                let host = base[after..].find('/').map_or(base.as_str(), |i| &base[..after + i]);
                format!("{host}/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent")
            }
        }
    }

    fn sign(&self, ask: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self.dialect {
            Dialect::OpenAi => ask.bearer_auth(&self.key),
            Dialect::Gemini => ask.header("x-goog-api-key", &self.key),
        }
    }
}

/// Opens a WebSocket through the same proxy as every other request.
pub async fn dial_websocket(to: &Address) -> Result<Line, String> {
    const ROOM: usize = 8 * 1024 * 1024;
    let answer = to
        .sign(to.client.get(to.socket()))
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", generate_key())
        .send()
        .await
        .map_err(|e| format!("实时接口连不上：{e}"))?;
    if answer.status().as_u16() != 101 {
        return Err(refusal(answer).await);
    }
    let stream = answer.upgrade().await.map_err(|e| format!("实时接口连不上：{e}"))?;
    let (mut write, mut read) = WebSocketStream::from_raw_socket(stream, Role::Client, None).await.split();
    let (out, mut waiting) = mpsc::unbounded_channel();
    let (tell, heard) = mpsc::unbounded_channel();
    let dialect = to.dialect;
    let (pong, mut pings) = mpsc::unbounded_channel();
    tauri::async_runtime::spawn(async move {
        let mut outbox = Outbox::default();
        loop {
            let message = tokio::select! {
                next = take(&mut waiting, &mut outbox) => match next {
                    Some(Out::Say(text) | Out::Picture(text)) => Message::text(text),
                    Some(Out::Sound(samples)) => Message::text(dialect.sound(&samples).to_string()),
                    None => break,
                },
                Some(ping) = pings.recv() => Message::Pong(ping),
            };
            if write.send(message).await.is_err() {
                return;
            }
        }
        let _ = write.close().await;
    });
    tauri::async_runtime::spawn(async move {
        while let Some(Ok(message)) = read.next().await {
            let text = match message {
                Message::Text(text) => text.to_string(),
                // Gemini sends its JSON as bytes.
                Message::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Message::Ping(ping) => {
                    let _ = pong.send(ping);
                    continue;
                }
                Message::Close(why) => {
                    if let Some(why) = why.filter(|w| !w.reason.is_empty()) {
                        let _ = tell.send(json!({ "closed": why.reason.as_str() }).to_string());
                    }
                    return;
                }
                _ => continue,
            };
            if tell.send(text).is_err() {
                return;
            }
        }
    });
    Ok(Line { out, heard, name: "WebSocket", room: ROOM })
}

async fn refusal(answer: reqwest::Response) -> String {
    let status = answer.status().as_u16();
    let body = answer.text().await.unwrap_or_default();
    let said = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["error"]["message"].as_str().map(str::to_string)).unwrap_or(body);
    format!("实时接口返回 HTTP {status}：{}", said.chars().take(300).collect::<String>())
}

/// A WebRTC connection that the page of the bar holds. The key and the way to the API stay here.
struct Peer {
    id: u64,
    to: Address,
    session: Value,
    up: Option<oneshot::Sender<Result<usize, String>>>,
    tell: Option<mpsc::UnboundedSender<String>>,
}

static PEER: Mutex<Option<Peer>> = Mutex::new(None);

/// What the page is told to do with its connection.
#[derive(Clone, Serialize)]
struct PeerNews {
    id: u64,
    kind: &'static str,
    data: String,
}

const PAGE: &str = crate::win::skydive_bar::LABEL;

fn tell_page(app: &AppHandle, id: u64, kind: &'static str, data: String) {
    let _ = app.emit_to(PAGE, "glimpse://live-peer", PeerNews { id, kind, data });
}

pub async fn dial_webrtc(app: &AppHandle, to: &Address, session: Value) -> Result<Line, String> {
    static COUNT: AtomicU64 = AtomicU64::new(1);
    let id = COUNT.fetch_add(1, Ordering::Relaxed);
    let (up, opened) = oneshot::channel();
    let (tell, heard) = mpsc::unbounded_channel();
    *PEER.lock().unwrap() = Some(Peer { id, to: to.clone(), session, up: Some(up), tell: Some(tell) });
    // Also when this is given up while it opens.
    let end = Hangup { app: app.clone(), id };
    tell_page(app, id, "open", String::new());
    let room = opened.await.map_err(|_| "WebRTC 没有接通".to_string())??;
    let (out, mut waiting) = mpsc::unbounded_channel();
    tauri::async_runtime::spawn(async move {
        let mut outbox = Outbox::default();
        while let Some(next) = take(&mut waiting, &mut outbox).await {
            match next {
                Out::Say(text) => tell_page(&end.app, id, "say", text),
                Out::Picture(text) => tell_page(&end.app, id, "picture", text),
                Out::Sound(samples) => tell_page(&end.app, id, "sound", pcm(&samples)),
            }
        }
    });
    Ok(Line { out, heard, name: "WebRTC", room })
}

struct Hangup {
    app: AppHandle,
    id: u64,
}

impl Drop for Hangup {
    fn drop(&mut self) {
        PEER.lock().unwrap().take_if(|p| p.id == self.id);
        tell_page(&self.app, self.id, "close", String::new());
    }
}

/// The connection the page is to open, for a page that was not there yet when it was told.
pub fn peer_wanted() -> Option<u64> {
    PEER.lock().unwrap().as_ref().filter(|p| p.up.is_some()).map(|p| p.id)
}

/// Exchanges the page's offer for the answer of the API.
pub async fn peer_answer(id: u64, offer: String) -> Result<String, String> {
    let (to, session) = {
        let peer = PEER.lock().unwrap();
        let p = peer.as_ref().filter(|p| p.id == id).ok_or("这个连接已经不用了")?;
        (p.to.clone(), p.session.clone())
    };
    let form = reqwest::multipart::Form::new().text("sdp", offer).text("session", session.to_string());
    let url = format!("{}/realtime/calls", to.web().trim_end_matches("/realtime"));
    let answer = to.sign(to.client.post(url)).multipart(form).send().await.map_err(|e| format!("实时接口连不上：{e}"))?;
    if !answer.status().is_success() {
        return Err(refusal(answer).await);
    }
    answer.text().await.map_err(|e| format!("实时接口连不上：{e}"))
}

/// The page has the connection open, or it did not work out.
pub fn peer_up(id: u64, came: Result<usize, String>) {
    if let Some(up) = PEER.lock().unwrap().as_mut().filter(|p| p.id == id).and_then(|p| p.up.take()) {
        let _ = up.send(came);
    }
}

pub fn peer_heard(id: u64, text: String) {
    if let Some(p) = PEER.lock().unwrap().as_ref().filter(|p| p.id == id) {
        if let Some(tell) = &p.tell {
            let _ = tell.send(text);
        }
    }
}

/// The connection broke.
pub fn peer_down(id: u64) {
    if let Some(p) = PEER.lock().unwrap().as_mut().filter(|p| p.id == id) {
        p.tell = None;
    }
}

/// WebRTC where it gets through, else the WebSocket that was opened next to it. A network that let no WebRTC pass
/// twice is not asked again.
pub async fn dial(app: &AppHandle, to: &Address, session: Value) -> Result<Line, String> {
    /// How long WebRTC may take once the WebSocket is there.
    const HEAD_START: Duration = Duration::from_millis(1200);
    /// With less room a readable picture does not fit into a message.
    const LEAST_ROOM: usize = 160 * 1024;
    static MISSED: AtomicU32 = AtomicU32::new(0);
    if to.dialect != Dialect::OpenAi || MISSED.load(Ordering::Relaxed) >= 2 {
        return dial_websocket(to).await;
    }
    let mut peer = std::pin::pin!(dial_webrtc(app, to, session));
    let mut socket = std::pin::pin!(dial_websocket(to));
    let fit = |line: Result<Line, String>| match line {
        Ok(line) if line.room >= LEAST_ROOM => Ok(line),
        Ok(line) => Err(format!("WebRTC 一条消息只能放 {}KB", line.room / 1024)),
        Err(e) => Err(e),
    };
    let first = tokio::select! {
        line = &mut peer => Err(fit(line)),
        line = &mut socket => Ok(line),
    };
    let (webrtc, spare) = match first {
        Err(webrtc) => (webrtc, None),
        Ok(line) => {
            let late = tokio::time::timeout(HEAD_START, &mut peer).await;
            (late.map_or_else(|_| Err("WebRTC 太久没有接通".into()), fit), Some(line))
        }
    };
    let why = match webrtc {
        Ok(line) => return Ok(line),
        Err(why) => why,
    };
    // The API itself said no, and would say it again. A relay may simply not have this way in.
    if why.contains("HTTP 4") && !["HTTP 404", "HTTP 405"].iter().any(|w| why.contains(w)) {
        return Err(why);
    }
    crate::storage::logs::append("control", &format!("实时连接改用 WebSocket：{why}"));
    let line = match spare {
        Some(line) => line,
        None => socket.await,
    }?;
    MISSED.fetch_add(1, Ordering::Relaxed);
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to(dialect: Dialect, base_url: &str) -> Address {
        Address { client: reqwest::Client::new(), dialect, base_url: base_url.into(), key: "k".into(), model: "m".into() }
    }

    #[test]
    fn only_live_models_get_a_live_connection() {
        use ProviderKind::*;
        let of = Dialect::of;
        assert_eq!(of(OpenAiCompatible, "https://api.openai.com/v1", "gpt-realtime-2.1"), Some(Dialect::OpenAi));
        assert_eq!(of(OpenAiCompatible, "https://api.openai.com/v1", "gpt-5"), None);
        assert_eq!(of(Gemini, "https://generativelanguage.googleapis.com/v1beta", "gemini-live-1"), Some(Dialect::Gemini));
        assert_eq!(of(OpenAiCompatible, "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-live-1"), Some(Dialect::Gemini));
        assert_eq!(of(Gemini, "https://generativelanguage.googleapis.com/v1beta", "gemini-flash"), None);
    }

    #[test]
    fn a_live_model_is_reached_next_to_the_address_that_was_given() {
        let openai = |base| to(Dialect::OpenAi, base).socket();
        assert_eq!(openai("https://api.openai.com/v1/"), "https://api.openai.com/v1/realtime?model=m");
        assert_eq!(openai("wss://relay.example/v1/realtime"), "https://relay.example/v1/realtime?model=m");
        assert_eq!(
            to(Dialect::Gemini, "https://generativelanguage.googleapis.com/v1beta/openai").socket(),
            "https://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
        );
    }

    #[test]
    fn a_picture_with_a_newer_one_behind_it_is_never_sent() {
        let picture = |s: &str| Out::Picture(s.into());
        let say = |s: &str| Out::Say(s.into());
        let mut outbox = Outbox([picture("旧"), say("一"), picture("新"), say("二")].into());
        let sent: Vec<Out> = std::iter::from_fn(|| outbox.next()).collect();
        assert_eq!(sent, [say("一"), picture("新"), say("二")]);
    }

    #[test]
    fn sound_goes_out_at_the_rate_each_api_wants() {
        let samples = vec![0.5f32; 320];
        let bytes = |v: &Value| B64.decode(v.as_str().unwrap()).unwrap().len();
        assert_eq!(bytes(&Dialect::OpenAi.sound(&samples)["audio"]), 480 * 2);
        assert_eq!(bytes(&Dialect::Gemini.sound(&samples)["realtimeInput"]["audio"]["data"]), 320 * 2);
        assert_eq!(faster(&[0.0, 0.3]).len(), 3);
        assert!(faster(&[]).is_empty());
    }
}
