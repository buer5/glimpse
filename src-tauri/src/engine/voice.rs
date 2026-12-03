use crate::state::AppState;
use crate::storage::config::{save_config_to_disk, ProviderKind, VoiceConfig};
use crate::win::crypto::decrypt_secret;
use base64::Engine as _;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct VoiceModelEntry {
    pub id: &'static str,
    pub kind: &'static str,
    pub name: &'static str,
    /// One line for the settings list: languages and trade-off.
    pub note: &'static str,
    pub size_mb: f64,
    #[serde(skip)]
    pub url: &'static str,
    /// Folder inside the archive; an older or different export in the same slot is replaced.
    #[serde(skip)]
    pub folder: &'static str,
}

pub const VOICE_RUNTIME_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-win-x64-shared-MT-MinSizeRel.tar.bz2";
pub const VOICE_RUNTIME_SIZE_MB: f64 = 28.0;
pub const VOCOS_16K_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/vocoder-models/vocos-16khz-univ.onnx";
pub const LEXICON_EN_US_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/lexicon-en-us.txt";

pub const VOICE_MODELS: &[VoiceModelEntry] = &[
    VoiceModelEntry {
        id: "kws-bilingual-std",
        kind: "kws",
        name: "中英双语唤醒",
        note: "中文和英文唤醒词都能用",
        size_mb: 31.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20.tar.bz2",
        folder: "sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20",
    },
    VoiceModelEntry {
        id: "kws-tiny-zh",
        kind: "kws",
        name: "中文轻量唤醒",
        note: "只认中文唤醒词，占用更小",
        size_mb: 14.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-wenetspeech-3.3M-2024-01-01-mobile.tar.bz2",
        folder: "sherpa-onnx-kws-zipformer-wenetspeech-3.3M-2024-01-01-mobile",
    },
    VoiceModelEntry {
        id: "asr-sensevoice-small",
        kind: "asr",
        name: "SenseVoice",
        note: "普通话、英文、粤语、日韩语，带标点，边说边出字",
        size_mb: 155.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2",
        folder: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
    },
    VoiceModelEntry {
        id: "asr-paraformer-mini",
        kind: "asr",
        name: "Paraformer 中文",
        note: "只认中文，最小最快，不带标点",
        size_mb: 74.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-paraformer-zh-small-2024-03-09.tar.bz2",
        folder: "sherpa-onnx-paraformer-zh-small-2024-03-09",
    },
    VoiceModelEntry {
        id: "asr-whisper-v3-turbo",
        kind: "asr",
        name: "Whisper Turbo",
        note: "多语言，说完后才出字，较慢",
        size_mb: 537.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-turbo.tar.bz2",
        folder: "sherpa-onnx-whisper-turbo",
    },
    VoiceModelEntry {
        id: "tts-kokoro-zh-en",
        kind: "tts",
        name: "Kokoro 多音色（24kHz · 推荐）",
        note: "中英混读自然清晰，103 音色量化版，纯离线",
        size_mb: 141.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_1.tar.bz2",
        folder: "kokoro-int8-multi-lang-v1_1",
    },
    VoiceModelEntry {
        id: "tts-kokoro-fp32",
        kind: "tts",
        name: "Kokoro 高清原版（24kHz）",
        note: "未量化原精度，本地最高音质，中英混读，纯离线",
        size_mb: 348.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_1.tar.bz2",
        folder: "kokoro-multi-lang-v1_1",
    },
    VoiceModelEntry {
        id: "tts-matcha-zh-en",
        kind: "tts",
        name: "Matcha 中英轻量（16kHz）",
        note: "体积小、CPU 合成最快，音质偏基础，纯离线",
        size_mb: 133.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/matcha-icefall-zh-en.tar.bz2",
        folder: "matcha-icefall-zh-en",
    },
];

#[derive(Debug, Clone, Serialize)]
pub struct VoiceStatusView {
    pub config: VoiceConfig,
    pub catalog: &'static [VoiceModelEntry],
    pub installed_ids: Vec<String>,
    /// Installed with a different export than the catalog's (an earlier download): replace it.
    pub outdated_ids: Vec<String>,
    pub vad_ready: bool,
    pub runtime_ready: bool,
    pub free_mb: u64,
    pub temp_dir: String,
    pub meeting_paused: bool,
    pub kws_running: bool,
    pub kws_status: String,
    pub active_downloads: HashMap<String, u8>,
    pub tts_route: crate::win::tts::TtsRouteStatus,
    pub last_asr_ms: u64,
}

static ACTIVE_DOWNLOADS: OnceLock<Mutex<HashMap<String, u8>>> = OnceLock::new();

fn active_downloads_map() -> &'static Mutex<HashMap<String, u8>> {
    ACTIVE_DOWNLOADS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn active_downloads_snapshot() -> HashMap<String, u8> {
    active_downloads_map().lock().unwrap().clone()
}

fn set_download_pct(id: &str, pct: u8) {
    active_downloads_map().lock().unwrap().insert(id.to_string(), pct);
}

fn clear_download(id: &str) {
    active_downloads_map().lock().unwrap().remove(id);
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceDownloadEvent {
    pub model_id: String,
    pub pct: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub done: bool,
    pub error: Option<String>,
}

pub fn find_model(id: &str) -> Option<&'static VoiceModelEntry> {
    VOICE_MODELS.iter().find(|m| m.id == id)
}

pub fn temp_download_dir(model_dir: &Path) -> PathBuf {
    model_dir.join(".downloads")
}

/// Returns free space in MiB for the filesystem containing `dir`.
pub fn disk_free_mb(dir: &Path) -> u64 {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let mut probe = dir.to_path_buf();
        while !probe.exists() {
            if !probe.pop() {
                break;
            }
        }
        let target = if probe.as_os_str().is_empty() {
            PathBuf::from("C:\\")
        } else {
            probe
        };
        let wide: Vec<u16> = target.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut free_avail: u64 = 0;
        let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free_avail), None, None).is_ok() };
        if ok {
            free_avail / (1024 * 1024)
        } else {
            0
        }
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        0
    }
}

pub fn check_space_for_download(free_mb: u64, size_mb: f64) -> Result<(), String> {
    let required = (size_mb * 1.3).ceil() as u64;
    if free_mb > 0 && free_mb < required {
        return Err(format!(
            "目标目录可用空间仅 {free_mb} MB，低于安全阈值 {required} MB，请切换到空间更充足的盘符（如 D: 或 E:）"
        ));
    }
    Ok(())
}

pub fn scan_installed_models(model_dir: &Path) -> Vec<String> {
    VOICE_MODELS
        .iter()
        .filter(|m| fs::read_dir(model_dir.join(m.id)).is_ok_and(|mut it| it.any(|e| e.is_ok_and(|e| e.path().is_dir()))))
        .map(|m| m.id.to_string())
        .collect()
}

/// Installed models whose folder is not the catalog's export or missing required TTS assets.
pub fn outdated_models(model_dir: &Path) -> Vec<String> {
    VOICE_MODELS
        .iter()
        .filter(|m| {
            let dir = model_dir.join(m.id);
            let wrong_folder = dir.is_dir() && !dir.join(m.folder).is_dir();
            let missing_matcha_en = m.id == "tts-matcha-zh-en"
                && dir.join(m.folder).is_dir()
                && !dir.join(m.folder).join("lexicon-en-us.txt").is_file();
            wrong_folder || missing_matcha_en
        })
        .filter(|m| scan_installed_models(model_dir).iter().any(|id| id == m.id))
        .map(|m| m.id.to_string())
        .collect()
}

pub fn resolve_installed_tts_id(model_dir: &Path, preferred_id: &str) -> Option<String> {
    let installed = scan_installed_models(model_dir);
    if !preferred_id.is_empty() && installed.iter().any(|id| id == preferred_id) {
        return Some(preferred_id.to_string());
    }
    VOICE_MODELS
        .iter()
        .filter(|m| m.kind == "tts")
        .find(|m| installed.iter().any(|id| id == m.id))
        .map(|m| m.id.to_string())
}

/// The folder a model is loaded from: the catalog's export when present.
pub fn model_root(model_dir: &Path, id: &str) -> PathBuf {
    let dir = model_dir.join(id);
    match find_model(id).map(|m| dir.join(m.folder)).filter(|p| p.is_dir()) {
        Some(p) => p,
        None => dir,
    }
}

pub fn find_file_recursive(root: &Path, predicate: impl Fn(&str) -> bool + Copy) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        } else if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if predicate(name) {
                return Some(path);
            }
        }
    }
    for d in dirs {
        if let Some(found) = find_file_recursive(&d, predicate) {
            return Some(found);
        }
    }
    None
}

fn runtime_dll_present(model_dir: &Path) -> bool {
    find_file_recursive(&model_dir.join("runtime"), |n| n.eq_ignore_ascii_case("sherpa-onnx-c-api.dll")).is_some()
}

pub fn runtime_supports_tts(model_dir: &Path) -> bool {
    #[cfg(windows)]
    {
        crate::engine::voice_sherpa::runtime_dll(model_dir)
            .is_some_and(|p| !p.to_string_lossy().contains("-no-tts"))
    }
    #[cfg(not(windows))]
    {
        let _ = model_dir;
        false
    }
}

/// One line in `logs/voice.log`: load and decode timings, wake hits, failures. No audio, no text.
pub fn log_voice(line: &str) {
    let dir = crate::storage::logs::logs_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("voice.log");
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{stamp} {line}");
    }
}

/// The Silero voice-activity model (about 0.6 MB) that decides when the user stopped talking.
pub async fn ensure_vad_model(client: &reqwest::Client, model_dir: &Path) -> Result<(), String> {
    let dest = crate::engine::voice_live::silero_path(model_dir);
    if dest.is_file() {
        return Ok(());
    }
    let bytes = client
        .get(crate::engine::voice_live::SILERO_URL)
        .header("User-Agent", "Glimpse-Voice-Downloader")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("说话检测模型下载失败：{e}"))?
        .bytes()
        .await
        .map_err(|e| format!("说话检测模型下载失败：{e}"))?;
    if bytes.len() < 100_000 {
        return Err("说话检测模型下载不完整".into());
    }
    fs::create_dir_all(dest.parent().expect("has parent")).map_err(|e| e.to_string())?;
    fs::write(&dest, &bytes).map_err(|e| format!("保存说话检测模型失败：{e}"))
}

pub fn build_status_view(state: &AppState) -> VoiceStatusView {
    let rt = state.runtime.lock().unwrap();
    let cfg = rt.config.voice.clone();
    let dir = PathBuf::from(&cfg.model_dir);
    let installed_ids = scan_installed_models(&dir);
    let outdated_ids = outdated_models(&dir);
    let vad_ready = crate::engine::voice_live::silero_path(&dir).is_file();
    let runtime_ready = runtime_dll_present(&dir);
    let free_mb = disk_free_mb(&dir);
    let temp_dir = temp_download_dir(&dir).to_string_lossy().to_string();
    let meeting_paused = cfg.auto_pause_in_meeting && rt.auto_privacy_closed;
    let kws_live = crate::engine::voice_live::live_status();
    VoiceStatusView {
        config: cfg,
        catalog: VOICE_MODELS,
        installed_ids,
        outdated_ids,
        vad_ready,
        runtime_ready,
        free_mb,
        temp_dir,
        meeting_paused,
        kws_running: kws_live.running,
        kws_status: kws_live.status,
        active_downloads: active_downloads_snapshot(),
        tts_route: crate::win::tts::route_status(),
        last_asr_ms: crate::engine::voice_live::last_asr_ms(),
    }
}

fn extract_tar_bz2(archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("创建解压目录失败：{e}"))?;
    let mut cmd = std::process::Command::new("tar");
    cmd.arg("-xjf").arg(archive).arg("-C").arg(dest);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("调用 tar 解压失败：{e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("解压模型包失败：{err}"));
    }
    let _ = fs::remove_file(archive);
    Ok(())
}

async fn stream_to_file(
    app: &AppHandle,
    client: &reqwest::Client,
    url: &str,
    dest_file: &Path,
    event_id: &str,
    fallback_mb: f64,
) -> Result<u64, String> {
    let resp = client
        .get(url)
        .header("User-Agent", "Glimpse-Voice-Downloader")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("下载失败：{e}"))?;

    let total_bytes = resp
        .content_length()
        .unwrap_or((fallback_mb * 1024.0 * 1024.0) as u64);
    let mut file = fs::File::create(dest_file).map_err(|e| format!("写入缓存文件失败：{e}"))?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(dest_file);
                return Err(format!("下载中断：{e}"));
            }
        };
        file.write_all(&chunk).map_err(|e| format!("写入缓存失败：{e}"))?;
        downloaded += chunk.len() as u64;
        let pct = ((downloaded.saturating_mul(100)) / total_bytes.max(1)).min(99) as u8;
        if pct >= last_pct.saturating_add(2) || last_pct == 0 {
            last_pct = pct;
            set_download_pct(event_id, pct);
            let _ = app.emit(
                "glimpse://voice-download",
                VoiceDownloadEvent {
                    model_id: event_id.to_string(),
                    pct,
                    downloaded_bytes: downloaded,
                    total_bytes,
                    done: false,
                    error: None,
                },
            );
        }
    }
    Ok(downloaded)
}

async fn run_download_job(
    app: &AppHandle,
    entry: &'static VoiceModelEntry,
    model_dir: PathBuf,
    client: reqwest::Client,
) -> Result<u64, String> {
    let need_runtime = !runtime_dll_present(&model_dir) || (entry.kind == "tts" && !runtime_supports_tts(&model_dir));
    let tmp_dir = temp_download_dir(&model_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建模型缓存目录失败：{e}"))?;

    if need_runtime {
        let rt_archive = tmp_dir.join("runtime.tar.bz2");
        stream_to_file(app, &client, VOICE_RUNTIME_URL, &rt_archive, entry.id, VOICE_RUNTIME_SIZE_MB).await?;
        let rt_dest = model_dir.join("runtime");
        let rt_dest_clean = rt_dest.clone();
        tokio::task::spawn_blocking(move || extract_tar_bz2(&rt_archive, &rt_dest))
            .await
            .map_err(|e| format!("解压运行时异常：{e}"))??;
        if let Ok(rd) = fs::read_dir(&rt_dest_clean) {
            for e in rd.flatten() {
                if e.path().is_dir() && e.file_name().to_string_lossy().contains("-no-tts") {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
    }

    if let Err(e) = ensure_vad_model(&client, &model_dir).await {
        log_voice(&e);
    }

    let part_path = tmp_dir.join(format!("{}.tar.bz2", entry.id));
    let downloaded = stream_to_file(app, &client, entry.url, &part_path, entry.id, entry.size_mb).await?;

    let target_dir = model_dir.join(entry.id);
    let part_clone = part_path.clone();
    let target_clone = target_dir.clone();
    tokio::task::spawn_blocking(move || extract_tar_bz2(&part_clone, &target_clone))
        .await
        .map_err(|e| format!("解压模型异常：{e}"))??;

    if let Ok(rd) = fs::read_dir(&target_dir) {
        for e in rd.flatten() {
            if e.path().is_dir() && e.file_name().to_string_lossy() != entry.folder {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    if entry.id == "tts-matcha-zh-en" {
        let model_folder = target_dir.join(entry.folder);
        let vocoder_dest = model_folder.join("vocos-16khz-univ.onnx");
        if !vocoder_dest.is_file() {
            stream_to_file(app, &client, VOCOS_16K_URL, &vocoder_dest, entry.id, 52.0).await?;
        }
        let en_lex_dest = model_folder.join("lexicon-en-us.txt");
        if !en_lex_dest.is_file() {
            stream_to_file(app, &client, LEXICON_EN_US_URL, &en_lex_dest, entry.id, 6.0).await?;
        }
    }

    let manifest = json!({
        "id": entry.id,
        "kind": entry.kind,
        "name": entry.name,
        "size_mb": entry.size_mb,
        "bytes": downloaded,
        "url": entry.url,
    });
    fs::write(
        target_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|e| format!("写入模型清单失败：{e}"))?;

    let st = app.state::<AppState>();
    {
        let mut rt = st.runtime.lock().unwrap();
        if entry.kind == "kws" {
            rt.config.voice.active_kws_id = entry.id.to_string();
        } else if entry.kind == "tts" {
            rt.config.voice.active_tts_id = entry.id.to_string();
        } else {
            rt.config.voice.active_asr_id = entry.id.to_string();
        }
        save_config_to_disk(&rt.config)?;
    }

    crate::engine::voice_live::sync(app);
    Ok(downloaded)
}

pub async fn download_model(app: AppHandle, model_id: String) -> Result<VoiceStatusView, String> {
    let entry = find_model(&model_id).ok_or_else(|| format!("未知语音模型：{model_id}"))?;
    let (model_dir_str, client) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        (rt.config.voice.model_dir.clone(), st.http_client.clone())
    };
    let model_dir = PathBuf::from(&model_dir_str);
    let need_runtime = !runtime_dll_present(&model_dir) || (entry.kind == "tts" && !runtime_supports_tts(&model_dir));
    let total_needed_mb = entry.size_mb + if need_runtime { VOICE_RUNTIME_SIZE_MB } else { 0.0 };
    check_space_for_download(disk_free_mb(&model_dir), total_needed_mb)?;

    {
        let mut active = active_downloads_map().lock().unwrap();
        if active.contains_key(&model_id) {
            return Ok(build_status_view(&app.state::<AppState>()));
        }
        active.insert(model_id.clone(), 0);
    }

    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        let res = run_download_job(&app_bg, entry, model_dir, client).await;
        clear_download(entry.id);
        match res {
            Ok(downloaded) => {
                let _ = app_bg.emit(
                    "glimpse://voice-download",
                    VoiceDownloadEvent {
                        model_id: entry.id.to_string(),
                        pct: 100,
                        downloaded_bytes: downloaded,
                        total_bytes: downloaded,
                        done: true,
                        error: None,
                    },
                );
            }
            Err(err) => {
                log_voice(&format!("download {} failed: {err}", entry.id));
                let _ = app_bg.emit(
                    "glimpse://voice-download",
                    VoiceDownloadEvent {
                        model_id: entry.id.to_string(),
                        pct: 0,
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        done: true,
                        error: Some(err),
                    },
                );
            }
        }
    });

    Ok(build_status_view(&app.state::<AppState>()))
}

async fn transcribe_via_cloud_fallback(
    client: &reqwest::Client,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    wav_bytes: Vec<u8>,
    wav_base64: &str,
) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    match provider {
        ProviderKind::OpenAiCompatible => {
            let part = reqwest::multipart::Part::bytes(wav_bytes)
                .file_name("voice.wav")
                .mime_str("audio/wav")
                .map_err(|e| e.to_string())?;
            let form = reqwest::multipart::Form::new()
                .text("model", "whisper-1")
                .text("language", "zh")
                .part("file", part);
            let resp = client
                .post(format!("{base}/audio/transcriptions"))
                .bearer_auth(api_key)
                .multipart(form)
                .send()
                .await
                .map_err(|e| format!("云端转写请求失败：{e}"))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!("云端转写失败 ({status})：{}", text.chars().take(160).collect::<String>()));
            }
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("解析转写结果失败：{e}"))?;
            Ok(val["text"].as_str().unwrap_or_default().trim().to_string())
        }
        ProviderKind::Gemini => {
            let url = format!("{base}/v1beta/models/{model}:generateContent");
            let body = json!({
                "contents": [{
                    "parts": [
                        { "text": "请原样转写这段语音为简体中文或英文，只输出转写文本本身，不要添加解释或引号。" },
                        { "inlineData": { "mimeType": "audio/wav", "data": wav_base64 } }
                    ]
                }]
            });
            let resp = client
                .post(url)
                .header("x-goog-api-key", api_key)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Gemini 语音转写失败：{e}"))?;
            let val: Value = resp.json().await.map_err(|e| format!("解析 Gemini 响应失败：{e}"))?;
            Ok(val["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string())
        }
        ProviderKind::Claude => Err("Claude 接口暂不支持音频直传，请先在「设置 → 语音」下载本地 ASR 模型".into()),
    }
}

/// 16 kHz mono 16-bit WAV bytes.
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&16_000u32.to_le_bytes());
    out.extend_from_slice(&32_000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &x in samples {
        out.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Used only when no local recognizer is installed: the configured provider transcribes.
pub async fn transcribe_cloud(app: &AppHandle, samples: &[f32]) -> Result<String, String> {
    let (provider, base_url, light_model, api_key, client) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let key = rt
            .config
            .api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|enc| decrypt_secret(enc).ok())
            .unwrap_or_default();
        (rt.config.provider, rt.config.base_url.clone(), rt.config.light_model.clone(), key, st.http_client.clone())
    };
    if api_key.trim().is_empty() {
        return Err("还没有下载语音识别模型，先在 设置 → 语音 下载 SenseVoice".into());
    }
    let wav = wav_bytes(&crate::engine::voice_live::normalize(samples));
    let b64 = base64::engine::general_purpose::STANDARD.encode(&wav);
    let text = transcribe_via_cloud_fallback(&client, provider, &base_url, &api_key, &light_model, wav, &b64).await?;
    Ok(crate::engine::voice_live::clean_text(&text))
}

pub fn uninstall_model(state: &AppState, model_id: &str) -> Result<VoiceStatusView, String> {
    let entry = find_model(model_id).ok_or_else(|| format!("未知语音模型：{model_id}"))?;
    let model_dir = {
        let rt = state.runtime.lock().unwrap();
        PathBuf::from(&rt.config.voice.model_dir)
    };
    let target = model_dir.join(entry.id);
    if target.exists() {
        fs::remove_dir_all(&target).map_err(|e| format!("卸载模型失败：{e}"))?;
    }

    let installed = scan_installed_models(&model_dir);
    {
        let mut rt = state.runtime.lock().unwrap();
        if entry.kind == "kws" && rt.config.voice.active_kws_id == entry.id {
            if let Some(next) = VOICE_MODELS
                .iter()
                .find(|m| m.kind == "kws" && installed.iter().any(|x| x == m.id))
            {
                rt.config.voice.active_kws_id = next.id.to_string();
            }
        } else if entry.kind == "asr" && rt.config.voice.active_asr_id == entry.id {
            if let Some(next) = VOICE_MODELS
                .iter()
                .find(|m| m.kind == "asr" && installed.iter().any(|x| x == m.id))
            {
                rt.config.voice.active_asr_id = next.id.to_string();
            }
        }
        save_config_to_disk(&rt.config)?;
    }
    Ok(build_status_view(state))
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst_path)?;
        } else {
            fs::copy(entry.path(), &dst_path)?;
        }
    }
    Ok(())
}

pub fn migrate_models(state: &AppState, target_dir: &str) -> Result<VoiceStatusView, String> {
    let clean = target_dir.trim();
    if clean.is_empty() {
        return Err("目标目录不能为空".into());
    }
    let old_dir = {
        let rt = state.runtime.lock().unwrap();
        PathBuf::from(&rt.config.voice.model_dir)
    };
    let new_dir = PathBuf::from(clean);
    if old_dir != new_dir {
        let installed = scan_installed_models(&old_dir);
        let needed_mb: f64 = VOICE_MODELS
            .iter()
            .filter(|m| installed.iter().any(|id| id == m.id))
            .map(|m| m.size_mb)
            .sum();
        if needed_mb > 0.0 {
            check_space_for_download(disk_free_mb(&new_dir), needed_mb)?;
        }
        fs::create_dir_all(&new_dir).map_err(|e| format!("创建目标目录失败：{e}"))?;
        let mut to_move = installed;
        if old_dir.join("runtime").exists() {
            to_move.push("runtime".to_string());
        }
        for id in to_move {
            let src = old_dir.join(&id);
            let dst = new_dir.join(&id);
            if src.exists() {
                if dst.exists() {
                    let _ = fs::remove_dir_all(&dst);
                }
                if fs::rename(&src, &dst).is_err() {
                    copy_dir_all(&src, &dst).map_err(|e| format!("迁移 {id} 失败：{e}"))?;
                    let _ = fs::remove_dir_all(&src);
                }
            }
        }
    }
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.voice.model_dir = clean.to_string();
        save_config_to_disk(&rt.config)?;
    }
    Ok(build_status_view(state))
}

pub fn open_model_dir(state: &AppState) -> Result<(), String> {
    let dir = {
        let rt = state.runtime.lock().unwrap();
        PathBuf::from(&rt.config.voice.model_dir)
    };
    fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败：{e}"))?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("打开目录失败：{e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lists_wake_and_speech_models() {
        assert_eq!(VOICE_MODELS.iter().filter(|m| m.kind == "kws").count(), 2);
        assert_eq!(VOICE_MODELS.iter().filter(|m| m.kind == "asr").count(), 3);
        assert_eq!(VOICE_MODELS.iter().filter(|m| m.kind == "tts").count(), 3);
        assert!(VOICE_MODELS.iter().all(|m| m.url.ends_with(&format!("{}.tar.bz2", m.folder)) || m.kind == "tts"));
    }

    #[test]
    fn space_guard_blocks_tight_drive_and_allows_ample_drive() {
        assert!(check_space_for_download(42, 228.0).is_err());
        assert!(check_space_for_download(1024, 228.0).is_ok());
    }

    #[test]
    fn scan_and_migrate_models_between_directories() {
        let base = std::env::temp_dir().join(format!("glimpse-voice-test-{}", uuid::Uuid::new_v4()));
        let src = base.join("src_models");
        let dst = base.join("dst_models");
        fs::create_dir_all(src.join("kws-bilingual-std").join("sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20")).unwrap();
        fs::write(src.join("kws-bilingual-std").join("manifest.json"), "{}").unwrap();

        assert_eq!(scan_installed_models(&src), vec!["kws-bilingual-std".to_string()]);
        copy_dir_all(&src.join("kws-bilingual-std"), &dst.join("kws-bilingual-std")).unwrap();
        assert_eq!(scan_installed_models(&dst), vec!["kws-bilingual-std".to_string()]);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn voice_config_defaults_are_privacy_first() {
        let cfg = VoiceConfig::default();
        assert!(!cfg.wake_enabled);
        assert!(cfg.asr_idle_unload);
        assert!(cfg.auto_pause_in_meeting);
        assert!(cfg.voice_safe_guard);
    }

    #[test]
    fn writes_wav_header() {
        let wav = wav_bytes(&[0.0, 0.5, -0.5]);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 16_000);
    }

    #[test]
    fn finds_nested_model_files() {
        let base = std::env::temp_dir().join(format!("glimpse-voice-find-{}", uuid::Uuid::new_v4()));
        let nested = base.join("sherpa-onnx-sense-voice").join("sub");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("tokens.txt"), "a 0\n").unwrap();
        let found = find_file_recursive(&base, |n| n == "tokens.txt");
        assert!(found.is_some());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn tracks_and_clears_active_downloads() {
        set_download_pct("tts-kokoro-zh-en", 42);
        assert_eq!(active_downloads_snapshot().get("tts-kokoro-zh-en"), Some(&42));
        clear_download("tts-kokoro-zh-en");
        assert!(!active_downloads_snapshot().contains_key("tts-kokoro-zh-en"));
    }
}
