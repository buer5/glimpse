//! Full-duplex transport layer for Skydive / ComputerUse:
//! prefers WebRTC (UDP latest-frame semantics + 16kHz PCM audio + DataChannel actions),
//! degrading cleanly to persistent WebSocket or HTTP streaming when WebRTC is unavailable.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DuplexTransportKind {
    WebRtc,
    WebSocket,
    HttpStream,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplexFramePacket {
    pub seq: u64,
    pub epoch: u64,
    pub width: u32,
    pub height: u32,
    pub jpeg_base64: String,
    #[serde(default)]
    pub crop_zoom_base64: Option<String>,
    #[serde(default)]
    pub pcm_16khz_b64: Option<String>,
    #[serde(default)]
    pub thinking_enabled: bool,
}

#[derive(Debug, Default)]
pub struct DuplexChannelState {
    pub kind: Option<DuplexTransportKind>,
    pub latest_frame: Option<DuplexFramePacket>,
    pub dropped_stale_frames: u64,
    pub pushed_frames: u64,
}

static FRAME_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn next_frame_seq() -> u64 {
    FRAME_SEQ.fetch_add(1, Ordering::AcqRel)
}

/// Selects the lowest-latency transport supported by `base_url`:
/// `webrtc://` -> WebRTC (UDP drop-stale), `ws://` / `wss://` -> persistent WebSocket,
/// otherwise HTTP streaming fallback.
pub fn negotiate_transport(base_url: &str) -> DuplexTransportKind {
    let lower = base_url.trim().to_ascii_lowercase();
    if lower.starts_with("webrtc://") || lower.contains("/realtime/calls") {
        DuplexTransportKind::WebRtc
    } else if lower.starts_with("ws://") || lower.starts_with("wss://") || lower.contains("/realtime") {
        DuplexTransportKind::WebSocket
    } else {
        DuplexTransportKind::HttpStream
    }
}

/// Pushes a frame packet into the latest-frame slot; older unconsumed frames are dropped
/// immediately (WebRTC/UDP semantics) so the model only ever inspects the freshest screen.
pub fn push_latest_frame(slot: &Mutex<DuplexChannelState>, packet: DuplexFramePacket) {
    let mut st = slot.lock().unwrap();
    if st.latest_frame.is_some() {
        st.dropped_stale_frames += 1;
    }
    st.pushed_frames += 1;
    st.latest_frame = Some(packet);
}

/// Takes the freshest frame only if its `epoch` matches the active turn epoch.
pub fn pop_fresh_frame(slot: &Mutex<DuplexChannelState>, active_epoch: u64) -> Option<DuplexFramePacket> {
    let mut st = slot.lock().unwrap();
    let pkt = st.latest_frame.take()?;
    if pkt.epoch != active_epoch {
        st.dropped_stale_frames += 1;
        return None;
    }
    Some(pkt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiates_webrtc_then_websocket_then_http() {
        assert_eq!(
            negotiate_transport("https://api.openai.com/v1/realtime/calls"),
            DuplexTransportKind::WebRtc
        );
        assert_eq!(
            negotiate_transport("wss://api.example.com/v1/realtime"),
            DuplexTransportKind::WebSocket
        );
        assert_eq!(
            negotiate_transport("http://127.0.0.1:11434/v1"),
            DuplexTransportKind::HttpStream
        );
    }

    #[test]
    fn latest_frame_slot_drops_stale_frames_and_rejects_old_epoch() {
        let slot = Mutex::new(DuplexChannelState::default());
        let p1 = DuplexFramePacket {
            seq: 1,
            epoch: 1,
            width: 1280,
            height: 720,
            jpeg_base64: "old".into(),
            crop_zoom_base64: None,
            pcm_16khz_b64: None,
            thinking_enabled: false,
        };
        let p2 = DuplexFramePacket {
            seq: 2,
            epoch: 1,
            width: 1280,
            height: 720,
            jpeg_base64: "new".into(),
            crop_zoom_base64: None,
            pcm_16khz_b64: None,
            thinking_enabled: false,
        };
        push_latest_frame(&slot, p1);
        push_latest_frame(&slot, p2);
        assert_eq!(slot.lock().unwrap().dropped_stale_frames, 1);
        assert!(pop_fresh_frame(&slot, 2).is_none());
    }
}
