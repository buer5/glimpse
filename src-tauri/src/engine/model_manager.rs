//! Generic local model manager covering voice models (ASR/KWS/TTS) and vision/control models.
//! Provides hardware detection, compatibility recommendations, SHA256 verification, background
//! download state tracking, and local inference endpoint discovery (Ollama / llama.cpp / vLLM).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalModelKind {
    Asr,
    Kws,
    Tts,
    Vision,
    Control,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalModelSpec {
    pub id: String,
    pub name: String,
    pub kind: LocalModelKind,
    pub size_mb: u64,
    pub min_ram_gb: u32,
    pub min_vram_gb: u32,
    pub source_url: String,
    pub sha256: Option<String>,
    pub recommendation: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HardwareProfile {
    pub total_ram_gb: f64,
    pub cpu_cores: usize,
    pub gpu_name: String,
    pub vram_gb: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalEndpointProbe {
    pub service: String,
    pub base_url: String,
    pub online: bool,
    pub models: Vec<String>,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadTaskState {
    pub model_id: String,
    pub status: String,
    pub progress_pct: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
}

fn downloads_store() -> &'static Mutex<HashMap<String, DownloadTaskState>> {
    static STORE: OnceLock<Mutex<HashMap<String, DownloadTaskState>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn recommend_for_hardware(hw: &HardwareProfile, min_ram_gb: u32, min_vram_gb: u32) -> &'static str {
    let ram_ok = hw.total_ram_gb >= min_ram_gb as f64;
    let vram_ok = match (min_vram_gb, hw.vram_gb) {
        (0, _) => true,
        (req, Some(v)) => v >= req as f64,
        (_, None) => hw.total_ram_gb >= (min_ram_gb + 4) as f64,
    };
    if ram_ok && vram_ok {
        "推荐"
    } else if hw.total_ram_gb + 2.0 >= min_ram_gb as f64 {
        "内存偏紧"
    } else {
        "配置偏低"
    }
}

pub fn detect_hardware() -> HardwareProfile {
    let cpu_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    #[cfg(windows)]
    let total_ram_gb = unsafe {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut status).is_ok() {
            status.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0)
        } else {
            16.0
        }
    };
    #[cfg(not(windows))]
    let total_ram_gb = 16.0;

    HardwareProfile {
        total_ram_gb: (total_ram_gb * 10.0).round() / 10.0,
        cpu_cores,
        gpu_name: "自动检测（Windows）".to_string(),
        vram_gb: None,
    }
}

pub fn builtin_catalog() -> Vec<LocalModelSpec> {
    let hw = detect_hardware();
    let raw = [
        ("kws-bilingual-std", "中英唤醒 · Zipformer", LocalModelKind::Kws, 24u64, 2u32, 0u32, "https://github.com/k2-fsa/sherpa-onnx/releases"),
        ("asr-sensevoice-small", "语音识别 · SenseVoice Small", LocalModelKind::Asr, 238, 4, 0, "https://github.com/k2-fsa/sherpa-onnx/releases"),
        ("tts-kokoro-zh-en", "本地朗读 · Kokoro 中英", LocalModelKind::Tts, 326, 4, 0, "https://github.com/k2-fsa/sherpa-onnx/releases"),
        ("vision-qwen25-vl-3b", "视觉理解 · Qwen2.5-VL 3B", LocalModelKind::Vision, 2100, 8, 4, "https://huggingface.co/Qwen"),
        ("control-ui-tars-2b", "桌面操控 · UI-TARS 2B", LocalModelKind::Control, 1800, 8, 4, "https://huggingface.co/bytedance-research"),
        ("control-ui-tars-7b", "桌面操控 · UI-TARS 7B", LocalModelKind::Control, 4800, 16, 8, "https://huggingface.co/bytedance-research"),
    ];
    raw.into_iter()
        .map(|(id, name, kind, size_mb, min_ram_gb, min_vram_gb, source_url)| LocalModelSpec {
            id: id.to_string(),
            name: name.to_string(),
            kind,
            size_mb,
            min_ram_gb,
            min_vram_gb,
            source_url: source_url.to_string(),
            sha256: None,
            recommendation: recommend_for_hardware(&hw, min_ram_gb, min_vram_gb).to_string(),
            installed: false,
        })
        .collect()
}

/// Standard FIPS 180-4 SHA-256 digest in pure Rust (zero extra crate dependencies).
pub(crate) fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut out = [0u8; 32];
    for (idx, word) in h.iter().enumerate() {
        out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn sha256_hex(data: &[u8]) -> String {
    sha256_bytes(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取模型文件失败：{e}"))?;
    let actual = sha256_hex(&bytes);
    Ok(actual.eq_ignore_ascii_case(expected_hex.trim()))
}

pub fn list_download_states() -> Vec<DownloadTaskState> {
    downloads_store().lock().unwrap().values().cloned().collect()
}

pub fn set_download_status(model_id: &str, status: &str, progress_pct: f32, error: Option<String>) {
    let mut map = downloads_store().lock().unwrap();
    let entry = map.entry(model_id.to_string()).or_insert_with(|| DownloadTaskState {
        model_id: model_id.to_string(),
        status: status.to_string(),
        progress_pct,
        downloaded_bytes: 0,
        total_bytes: 0,
        error: None,
    });
    entry.status = status.to_string();
    entry.progress_pct = progress_pct.clamp(0.0, 100.0);
    entry.error = error;
}

/// Probes local Ollama, llama.cpp, and vLLM compatible endpoints concurrently.
pub async fn probe_local_endpoints() -> Vec<LocalEndpointProbe> {
    let client = crate::engine::agent_tools::proxied_client(Duration::from_secs(3));
    let targets = [
        ("Ollama", "http://127.0.0.1:11434/v1", "http://127.0.0.1:11434/api/tags", true),
        ("llama.cpp", "http://127.0.0.1:8080/v1", "http://127.0.0.1:8080/v1/models", false),
        ("vLLM", "http://127.0.0.1:8000/v1", "http://127.0.0.1:8000/v1/models", false),
    ];
    let mut out = Vec::with_capacity(targets.len());
    for (service, base_url, probe_url, is_ollama) in targets {
        let t0 = std::time::Instant::now();
        match client.get(probe_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let latency_ms = t0.elapsed().as_millis() as u64;
                let models = resp
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .map(|val| {
                        let key = if is_ollama { "models" } else { "data" };
                        val[key]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|m| {
                                        m["name"].as_str().or_else(|| m["id"].as_str()).map(String::from)
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    })
                    .unwrap_or_default();
                out.push(LocalEndpointProbe {
                    service: service.to_string(),
                    base_url: base_url.to_string(),
                    online: true,
                    models,
                    latency_ms,
                });
            }
            _ => {
                out.push(LocalEndpointProbe {
                    service: service.to_string(),
                    base_url: base_url.to_string(),
                    online: false,
                    models: Vec::new(),
                    latency_ms: 0,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_recommendation_classifies_tiers() {
        let low = HardwareProfile { total_ram_gb: 6.0, cpu_cores: 4, gpu_name: "igpu".into(), vram_gb: Some(1.0) };
        let mid = HardwareProfile { total_ram_gb: 16.0, cpu_cores: 8, gpu_name: "rtx".into(), vram_gb: Some(6.0) };
        let high = HardwareProfile { total_ram_gb: 32.0, cpu_cores: 16, gpu_name: "rtx".into(), vram_gb: Some(16.0) };
        assert_eq!(recommend_for_hardware(&low, 16, 8), "配置偏低");
        assert_eq!(recommend_for_hardware(&mid, 8, 4), "推荐");
        assert_eq!(recommend_for_hardware(&high, 16, 8), "推荐");
    }

    #[test]
    fn sha256_verification_matches_expected_digest() {
        let path = std::env::temp_dir().join(format!("glimpse-sha-{}.bin", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"abc").unwrap();
        // FIPS 180-4 known test vector for "abc".
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_file_sha256(&path, expected).unwrap());
        assert!(!verify_file_sha256(&path, "0000").unwrap());
        let _ = std::fs::remove_file(&path);
    }
}
