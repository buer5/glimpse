use crate::state::AppState;
use crate::storage::config::{save_config_to_disk, ProviderKind, VoiceConfig};
use crate::win::crypto::decrypt_secret;
use base64::Engine as _;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy)]
pub struct VoiceModelEntry {
    pub id: &'static str,
    pub kind: &'static str,
    pub name: &'static str,
    pub size_mb: f64,
    pub url: &'static str,
}

pub const VOICE_RUNTIME_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-win-x64-shared-MT-MinSizeRel-no-tts.tar.bz2";
pub const VOICE_RUNTIME_SIZE_MB: f64 = 24.0;

pub const VOICE_MODELS: &[VoiceModelEntry] = &[
    VoiceModelEntry {
        id: "kws-tiny-zh",
        kind: "kws",
        name: "Zipformer-KWS Tiny",
        size_mb: 5.4,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-wenetspeech-3.3M-2024-01-01-mobile.tar.bz2",
    },
    VoiceModelEntry {
        id: "kws-bilingual-std",
        kind: "kws",
        name: "Zipformer-KWS Bilingual",
        size_mb: 11.8,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20.tar.bz2",
    },
    VoiceModelEntry {
        id: "kws-pro-noise",
        kind: "kws",
        name: "Zipformer-KWS Pro",
        size_mb: 24.5,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2",
    },
    VoiceModelEntry {
        id: "asr-paraformer-mini",
        kind: "asr",
        name: "Paraformer-zh Small (int8)",
        size_mb: 86.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-paraformer-zh-small-2024-03-09.tar.bz2",
    },
    VoiceModelEntry {
        id: "asr-sensevoice-small",
        kind: "asr",
        name: "SenseVoice-Small (int8)",
        size_mb: 228.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09.tar.bz2",
    },
    VoiceModelEntry {
        id: "asr-whisper-medium",
        kind: "asr",
        name: "Whisper-Medium (int8)",
        size_mb: 485.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-medium.tar.bz2",
    },
    VoiceModelEntry {
        id: "asr-whisper-v3-turbo",
        kind: "asr",
        name: "Whisper-large-v3-turbo (int8)",
        size_mb: 790.0,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-turbo.tar.bz2",
    },
];

#[derive(Debug, Clone, Serialize)]
pub struct VoiceStatusView {
    pub config: VoiceConfig,
    pub installed_ids: Vec<String>,
    pub runtime_ready: bool,
    pub free_mb: u64,
    pub temp_dir: String,
    pub meeting_paused: bool,
    pub kws_running: bool,
    pub kws_status: String,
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
    let mut out = Vec::new();
    for entry in VOICE_MODELS {
        let dir = model_dir.join(entry.id);
        if dir.join("manifest.json").is_file()
            || fs::read_dir(&dir).is_ok_and(|mut it| it.next().is_some())
        {
            out.push(entry.id.to_string());
        }
    }
    out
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

fn find_sherpa_offline_exe(model_dir: &Path) -> Option<PathBuf> {
    find_file_recursive(&model_dir.join("runtime"), |n| {
        n.eq_ignore_ascii_case("sherpa-onnx-offline.exe")
    })
}

pub fn build_status_view(state: &AppState) -> VoiceStatusView {
    let rt = state.runtime.lock().unwrap();
    let cfg = rt.config.voice.clone();
    let dir = PathBuf::from(&cfg.model_dir);
    let installed_ids = scan_installed_models(&dir);
    let runtime_ready = find_sherpa_offline_exe(&dir).is_some();
    let free_mb = disk_free_mb(&dir);
    let temp_dir = temp_download_dir(&dir).to_string_lossy().to_string();
    let meeting_paused = cfg.auto_pause_in_meeting && rt.auto_privacy_closed;
    let kws_live = crate::engine::voice_kws::kws_live_status();
    VoiceStatusView {
        config: cfg,
        installed_ids,
        runtime_ready,
        free_mb,
        temp_dir,
        meeting_paused,
        kws_running: kws_live.running,
        kws_status: kws_live.status,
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
                let _ = app.emit(
                    "glimpse://voice-download",
                    VoiceDownloadEvent {
                        model_id: event_id.to_string(),
                        pct: last_pct,
                        downloaded_bytes: downloaded,
                        total_bytes,
                        done: true,
                        error: Some(format!("下载中断：{e}")),
                    },
                );
                return Err(format!("下载中断：{e}"));
            }
        };
        file.write_all(&chunk).map_err(|e| format!("写入缓存失败：{e}"))?;
        downloaded += chunk.len() as u64;
        let pct = ((downloaded.saturating_mul(100)) / total_bytes.max(1)).min(99) as u8;
        if pct >= last_pct.saturating_add(2) || last_pct == 0 {
            last_pct = pct;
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

pub async fn download_model(app: AppHandle, model_id: String) -> Result<VoiceStatusView, String> {
    let entry = find_model(&model_id).ok_or_else(|| format!("未知语音模型：{model_id}"))?;
    let (model_dir_str, client) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        (rt.config.voice.model_dir.clone(), st.http_client.clone())
    };
    let model_dir = PathBuf::from(&model_dir_str);
    let need_runtime = find_sherpa_offline_exe(&model_dir).is_none();
    let total_needed_mb = entry.size_mb + if need_runtime { VOICE_RUNTIME_SIZE_MB } else { 0.0 };
    check_space_for_download(disk_free_mb(&model_dir), total_needed_mb)?;

    let tmp_dir = temp_download_dir(&model_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建模型缓存目录失败：{e}"))?;

    if need_runtime {
        let rt_archive = tmp_dir.join("runtime.tar.bz2");
        stream_to_file(&app, &client, VOICE_RUNTIME_URL, &rt_archive, &model_id, VOICE_RUNTIME_SIZE_MB).await?;
        let rt_dest = model_dir.join("runtime");
        tokio::task::spawn_blocking(move || extract_tar_bz2(&rt_archive, &rt_dest))
            .await
            .map_err(|e| format!("解压运行时异常：{e}"))??;
    }

    let part_path = tmp_dir.join(format!("{}.tar.bz2", entry.id));
    let downloaded = stream_to_file(&app, &client, entry.url, &part_path, &model_id, entry.size_mb).await?;

    let target_dir = model_dir.join(entry.id);
    let part_clone = part_path.clone();
    let target_clone = target_dir.clone();
    tokio::task::spawn_blocking(move || extract_tar_bz2(&part_clone, &target_clone))
        .await
        .map_err(|e| format!("解压模型异常：{e}"))??;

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
        } else {
            rt.config.voice.active_asr_id = entry.id.to_string();
        }
        save_config_to_disk(&rt.config)?;
    }

    let _ = app.emit(
        "glimpse://voice-download",
        VoiceDownloadEvent {
            model_id,
            pct: 100,
            downloaded_bytes: downloaded,
            total_bytes: downloaded,
            done: true,
            error: None,
        },
    );

    crate::engine::voice_kws::sync_kws_worker(&app);
    Ok(build_status_view(&st))
}

pub fn parse_sherpa_output(stdout: &str, stderr: &str) -> Option<String> {
    for stream in [stdout, stderr] {
        for line in stream.lines().rev() {
            let trimmed = line.trim();
            if trimmed.starts_with('{') {
                if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                    if let Some(txt) = val["text"].as_str() {
                        let clean = txt.trim();
                        if !clean.is_empty() {
                            return Some(clean.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

fn run_local_sherpa_asr(model_dir: &Path, active_asr_id: &str, wav_path: &Path) -> Result<String, String> {
    let exe = find_sherpa_offline_exe(model_dir)
        .ok_or_else(|| "未找到本地 sherpa-onnx-offline.exe 运行时".to_string())?;
    let asr_dir = model_dir.join(active_asr_id);
    if !asr_dir.exists() {
        return Err(format!("尚未下载本地 ASR 模型：{active_asr_id}"));
    }
    let tokens = find_file_recursive(&asr_dir, |n| n.eq_ignore_ascii_case("tokens.txt"))
        .ok_or_else(|| "模型目录缺少 tokens.txt".to_string())?;

    let mut cmd = std::process::Command::new(&exe);
    if let Some(parent) = exe.parent() {
        cmd.current_dir(parent);
    }
    cmd.arg("--num-threads=2").arg(format!("--tokens={}", tokens.display()));

    if active_asr_id.contains("sensevoice") {
        let model = find_file_recursive(&asr_dir, |n| n == "model.int8.onnx")
            .or_else(|| find_file_recursive(&asr_dir, |n| n == "model.onnx"))
            .ok_or_else(|| "SenseVoice 模型目录缺少 model.onnx".to_string())?;
        cmd.arg(format!("--sense-voice-model={}", model.display()))
            .arg("--sense-voice-use-itn=1");
    } else if active_asr_id.contains("paraformer") {
        let model = find_file_recursive(&asr_dir, |n| n == "model.int8.onnx")
            .or_else(|| find_file_recursive(&asr_dir, |n| n == "model.onnx"))
            .ok_or_else(|| "Paraformer 模型目录缺少 model.onnx".to_string())?;
        cmd.arg(format!("--paraformer={}", model.display()));
    } else {
        let encoder = find_file_recursive(&asr_dir, |n| n.contains("encoder") && n.ends_with(".int8.onnx"))
            .or_else(|| find_file_recursive(&asr_dir, |n| n.contains("encoder") && n.ends_with(".onnx")))
            .ok_or_else(|| "Whisper 模型目录缺少 encoder.onnx".to_string())?;
        let decoder = find_file_recursive(&asr_dir, |n| n.contains("decoder") && n.ends_with(".int8.onnx"))
            .or_else(|| find_file_recursive(&asr_dir, |n| n.contains("decoder") && n.ends_with(".onnx")))
            .ok_or_else(|| "Whisper 模型目录缺少 decoder.onnx".to_string())?;
        cmd.arg(format!("--whisper-encoder={}", encoder.display()))
            .arg(format!("--whisper-decoder={}", decoder.display()));
    }

    cmd.arg(wav_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = cmd.output().map_err(|e| format!("执行本地语音识别失败：{e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(format!("本地语音识别返回错误：{}", stderr.chars().take(200).collect::<String>()));
    }
    Ok(parse_sherpa_output(&stdout, &stderr).unwrap_or_default())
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

pub async fn transcribe_wav(app: AppHandle, wav_base64: String) -> Result<String, String> {
    let wav_bytes = base64::engine::general_purpose::STANDARD
        .decode(wav_base64.trim())
        .map_err(|e| format!("音频数据解码失败：{e}"))?;
    if wav_bytes.len() <= 44 {
        return Err("未录到有效声音".into());
    }

    let (model_dir_str, active_asr_id, provider, base_url, light_model, api_key, client) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let key = rt
            .config
            .api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|enc| decrypt_secret(enc).ok())
            .unwrap_or_default();
        (
            rt.config.voice.model_dir.clone(),
            rt.config.voice.active_asr_id.clone(),
            rt.config.provider,
            rt.config.base_url.clone(),
            rt.config.light_model.clone(),
            key,
            st.http_client.clone(),
        )
    };

    let model_dir = PathBuf::from(&model_dir_str);
    let local_ready = find_sherpa_offline_exe(&model_dir).is_some() && model_dir.join(&active_asr_id).exists();

    if local_ready {
        let tmp_dir = temp_download_dir(&model_dir);
        fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建临时音频目录失败：{e}"))?;
        let wav_path = tmp_dir.join(format!("utt-{}.wav", uuid::Uuid::new_v4()));
        fs::write(&wav_path, &wav_bytes).map_err(|e| format!("写入临时音频失败：{e}"))?;

        let md = model_dir.clone();
        let asr = active_asr_id.clone();
        let wp = wav_path.clone();
        let res = tokio::task::spawn_blocking(move || run_local_sherpa_asr(&md, &asr, &wp))
            .await
            .map_err(|e| format!("语音识别线程异常：{e}"));
        let _ = fs::remove_file(&wav_path);
        let text = res??;
        if text.trim().is_empty() {
            return Err("未检测到有效语音内容，请重试".into());
        }
        return Ok(text.trim().to_string());
    }

    if !api_key.trim().is_empty() {
        let text = transcribe_via_cloud_fallback(
            &client,
            provider,
            &base_url,
            &api_key,
            &light_model,
            wav_bytes,
            &wav_base64,
        )
        .await?;
        if text.trim().is_empty() {
            return Err("未检测到有效语音内容，请重试".into());
        }
        return Ok(text.trim().to_string());
    }

    Err("尚未下载本地语音转写模型，请先在「设置 → 语音」下载（推荐 SenseVoice-Small）".into())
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
    fn catalog_has_three_kws_and_four_asr_tiers() {
        let kws = VOICE_MODELS.iter().filter(|m| m.kind == "kws").count();
        let asr = VOICE_MODELS.iter().filter(|m| m.kind == "asr").count();
        assert_eq!(kws, 3);
        assert_eq!(asr, 4);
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
        fs::create_dir_all(src.join("kws-bilingual-std")).unwrap();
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
    fn parses_sherpa_json_output() {
        let stderr = "sherpa-onnx loading model...\n{\"text\":\" 明天下午三点开会 \",\"timestamps\":[]}\n";
        assert_eq!(parse_sherpa_output("", stderr).as_deref(), Some("明天下午三点开会"));
        assert_eq!(parse_sherpa_output("{\"text\":\"\"}", ""), None);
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
}
