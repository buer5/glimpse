use crate::state::AppState;
use crate::storage::config::{save_config_to_disk, VoiceConfig};
use futures_util::StreamExt;
use serde::Serialize;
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
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2",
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
    pub free_mb: u64,
    pub temp_dir: String,
    pub meeting_paused: bool,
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

/// Returns free space in MiB for the filesystem containing `dir` (walking up to the nearest
/// existing ancestor so uncreated custom directories still resolve their target drive).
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

pub fn build_status_view(state: &AppState) -> VoiceStatusView {
    let rt = state.runtime.lock().unwrap();
    let cfg = rt.config.voice.clone();
    let dir = PathBuf::from(&cfg.model_dir);
    let installed_ids = scan_installed_models(&dir);
    let free_mb = disk_free_mb(&dir);
    let temp_dir = temp_download_dir(&dir).to_string_lossy().to_string();
    let meeting_paused = cfg.auto_pause_in_meeting && rt.auto_privacy_closed;
    VoiceStatusView {
        config: cfg,
        installed_ids,
        free_mb,
        temp_dir,
        meeting_paused,
    }
}

pub async fn download_model(app: AppHandle, model_id: String) -> Result<VoiceStatusView, String> {
    let entry = find_model(&model_id).ok_or_else(|| format!("未知语音模型：{model_id}"))?;
    let (model_dir_str, client) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        (rt.config.voice.model_dir.clone(), st.http_client.clone())
    };
    let model_dir = PathBuf::from(&model_dir_str);
    let free_mb = disk_free_mb(&model_dir);
    check_space_for_download(free_mb, entry.size_mb)?;

    let tmp_dir = temp_download_dir(&model_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建模型缓存目录失败：{e}"))?;
    let part_path = tmp_dir.join(format!("{}.part", entry.id));

    let resp = client
        .get(entry.url)
        .header("User-Agent", "Glimpse-Voice-Downloader")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("下载 {} 失败：{e}", entry.name))?;

    let total_bytes = resp
        .content_length()
        .unwrap_or((entry.size_mb * 1024.0 * 1024.0) as u64);
    let mut file = fs::File::create(&part_path).map_err(|e| format!("写入缓存文件失败：{e}"))?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                let _ = app.emit(
                    "glimpse://voice-download",
                    VoiceDownloadEvent {
                        model_id: model_id.clone(),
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
                    model_id: model_id.clone(),
                    pct,
                    downloaded_bytes: downloaded,
                    total_bytes,
                    done: false,
                    error: None,
                },
            );
        }
    }
    drop(file);

    let target_dir = model_dir.join(entry.id);
    fs::create_dir_all(&target_dir).map_err(|e| format!("创建模型目录失败：{e}"))?;
    let archive_path = target_dir.join("archive.tar.bz2");
    if archive_path.exists() {
        let _ = fs::remove_file(&archive_path);
    }
    fs::rename(&part_path, &archive_path).map_err(|e| format!("落盘模型包失败：{e}"))?;
    let manifest = serde_json::json!({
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
            total_bytes: downloaded.max(total_bytes),
            done: true,
            error: None,
        },
    );

    Ok(build_status_view(&st))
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
        for id in installed {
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
}
