use crate::engine::voice::find_file_recursive;
use crate::state::{emit_state, open_panel_window, AppState, VisualState};
use crate::storage::config::AppMode;
use pinyin::ToPinyinMulti;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone)]
pub struct KwsLiveStatus {
    pub running: bool,
    pub status: String,
    pub compiled_count: usize,
}

impl Default for KwsLiveStatus {
    fn default() -> Self {
        Self {
            running: false,
            status: "未开启".to_string(),
            compiled_count: 0,
        }
    }
}

struct KwsController {
    stop: Option<Arc<AtomicBool>>,
    paused: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    live: KwsLiveStatus,
}

static CONTROLLER: OnceLock<Mutex<KwsController>> = OnceLock::new();

fn controller() -> &'static Mutex<KwsController> {
    CONTROLLER.get_or_init(|| {
        Mutex::new(KwsController {
            stop: None,
            paused: Arc::new(AtomicBool::new(false)),
            handle: None,
            live: KwsLiveStatus::default(),
        })
    })
}

pub fn kws_live_status() -> KwsLiveStatus {
    controller().lock().unwrap().live.clone()
}

pub fn set_kws_paused(paused: bool) {
    let ctrl = controller().lock().unwrap();
    ctrl.paused.store(paused, Ordering::Relaxed);
}

fn load_tokens_set(tokens_path: &Path) -> Result<HashSet<String>, String> {
    let raw = fs::read_to_string(tokens_path).map_err(|e| format!("读取 tokens.txt 失败：{e}"))?;
    let mut set = HashSet::new();
    for line in raw.lines() {
        if let Some(tok) = line.split_whitespace().next() {
            set.insert(tok.to_string());
        }
    }
    Ok(set)
}

fn load_en_phone(en_phone_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(raw) = fs::read_to_string(en_phone_path) else {
        return map;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(";;;") {
            continue;
        }
        if let Some((word, phones)) = trimmed.split_once(' ') {
            let clean_word = word.split('(').next().unwrap_or(word).trim().to_ascii_uppercase();
            if !clean_word.is_empty() {
                map.entry(clean_word).or_insert_with(|| phones.trim().to_string());
            }
        }
    }
    map
}

fn split_ppinyin_syllable(syllable: &str, tokens: &HashSet<String>) -> Vec<String> {
    let s = syllable.trim().to_lowercase();
    if s.is_empty() {
        return Vec::new();
    }
    if tokens.contains(&s) {
        return vec![s];
    }
    for initial in ["zh", "ch", "sh"] {
        if let Some(rest) = s.strip_prefix(initial) {
            if tokens.contains(initial) && tokens.contains(rest) {
                return vec![initial.to_string(), rest.to_string()];
            }
        }
    }
    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        let initial = first.to_string();
        let rest: String = chars.collect();
        if !rest.is_empty() && tokens.contains(&initial) && tokens.contains(&rest) {
            return vec![initial, rest];
        }
    }
    Vec::new()
}

fn bpe_encode_word(word: &str, tokens: &HashSet<String>) -> Vec<String> {
    let upper = word.to_ascii_uppercase();
    let prefixed = format!("▁{upper}");
    let chars: Vec<char> = prefixed.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let mut matched: Option<(usize, String)> = None;
        for end in (i + 1..=chars.len()).rev() {
            let cand: String = chars[i..end].iter().collect();
            if tokens.contains(&cand) {
                matched = Some((end, cand));
                break;
            }
        }
        if let Some((next_i, tok)) = matched {
            out.push(tok);
            i = next_i;
        } else {
            return Vec::new();
        }
    }
    out
}

fn compile_single_phrase(
    phrase: &str,
    tokens: &HashSet<String>,
    en_phone: &HashMap<String, String>,
) -> Vec<String> {
    let label = phrase.trim().replace(' ', "_");
    if label.is_empty() {
        return Vec::new();
    }

    let mut variants: Vec<Vec<String>> = vec![Vec::new()];
    let mut ascii_word = String::new();

    let flush_ascii = |buf: &mut String, vars: &mut Vec<Vec<String>>| {
        if buf.is_empty() {
            return;
        }
        let w = std::mem::take(buf);
        let upper = w.to_ascii_uppercase();
        let pieces: Vec<String> = if let Some(phones) = en_phone.get(&upper) {
            phones
                .split_whitespace()
                .filter(|t| tokens.contains(*t))
                .map(str::to_string)
                .collect()
        } else {
            bpe_encode_word(&w, tokens)
        };
        if !pieces.is_empty() {
            for v in vars.iter_mut() {
                v.extend(pieces.clone());
            }
        }
    };

    for ch in phrase.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '\'' {
            ascii_word.push(ch);
            continue;
        }
        flush_ascii(&mut ascii_word, &mut variants);
        if ch.is_whitespace() {
            continue;
        }
        if let Some(multi) = ch.to_pinyin_multi() {
            let mut char_options: Vec<Vec<String>> = Vec::new();
            for py in multi.into_iter().take(2) {
                let tone = py.with_tone();
                let split = split_ppinyin_syllable(tone, tokens);
                if !split.is_empty() && !char_options.contains(&split) {
                    char_options.push(split);
                }
            }
            if !char_options.is_empty() {
                let mut next_vars = Vec::new();
                for existing in &variants {
                    for opt in &char_options {
                        if next_vars.len() >= 4 {
                            break;
                        }
                        let mut combined = existing.clone();
                        combined.extend(opt.clone());
                        next_vars.push(combined);
                    }
                }
                variants = next_vars;
            }
        } else {
            let s = ch.to_string();
            if tokens.contains(&s) {
                for v in variants.iter_mut() {
                    v.push(s.clone());
                }
            }
        }
    }
    flush_ascii(&mut ascii_word, &mut variants);

    variants
        .into_iter()
        .filter(|v| !v.is_empty())
        .map(|v| format!("{} @{label}", v.join(" ")))
        .collect()
}

pub fn compile_wake_keywords(
    phrases: &str,
    kws_dir: &Path,
) -> Result<(String, Vec<String>), String> {
    let tokens_path = find_file_recursive(kws_dir, |n| n == "tokens.txt")
        .ok_or_else(|| "唤醒词模型目录缺少 tokens.txt".to_string())?;
    let tokens = load_tokens_set(&tokens_path)?;
    let en_phone = find_file_recursive(kws_dir, |n| n == "en.phone")
        .map(|p| load_en_phone(&p))
        .unwrap_or_default();

    let mut lines = Vec::new();
    let mut labels = Vec::new();
    for raw in phrases.split([',', '，', ';', '；', '\n']) {
        let clean = raw.trim();
        if clean.is_empty() {
            continue;
        }
        let compiled = compile_single_phrase(clean, &tokens, &en_phone);
        if !compiled.is_empty() {
            labels.push(clean.to_string());
            lines.extend(compiled);
        }
    }
    if lines.is_empty() {
        return Err("未能从当前唤醒词生成有效音素序列，请尝试常见中文词或英文单词".into());
    }
    Ok((lines.join("\n"), labels))
}

#[repr(C)]
struct SherpaOnnxFeatureConfig {
    sample_rate: i32,
    feature_dim: i32,
}

#[repr(C)]
struct SherpaOnnxOnlineTransducerModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
}

#[repr(C)]
struct SherpaOnnxOnlineParaformerModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
struct SherpaOnnxOnlineZipformer2CtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
struct SherpaOnnxOnlineNemoCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
struct SherpaOnnxOnlineToneCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
struct SherpaOnnxOnlineModelConfig {
    transducer: SherpaOnnxOnlineTransducerModelConfig,
    paraformer: SherpaOnnxOnlineParaformerModelConfig,
    zipformer2_ctc: SherpaOnnxOnlineZipformer2CtcModelConfig,
    tokens: *const c_char,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    tokens_buf: *const c_char,
    tokens_buf_size: i32,
    nemo_ctc: SherpaOnnxOnlineNemoCtcModelConfig,
    t_one_ctc: SherpaOnnxOnlineToneCtcModelConfig,
}

#[repr(C)]
struct SherpaOnnxKeywordSpotterConfig {
    feat_config: SherpaOnnxFeatureConfig,
    model_config: SherpaOnnxOnlineModelConfig,
    max_active_paths: i32,
    num_trailing_blanks: i32,
    keywords_score: f32,
    keywords_threshold: f32,
    keywords_file: *const c_char,
    keywords_buf: *const c_char,
    keywords_buf_size: i32,
}

type FnCreateSpotter = unsafe extern "C" fn(*const SherpaOnnxKeywordSpotterConfig) -> *const c_void;
type FnDestroySpotter = unsafe extern "C" fn(*const c_void);
type FnCreateStream = unsafe extern "C" fn(*const c_void) -> *const c_void;
type FnDestroyStream = unsafe extern "C" fn(*const c_void);
type FnAcceptWaveform = unsafe extern "C" fn(*const c_void, i32, *const f32, i32);
type FnIsReady = unsafe extern "C" fn(*const c_void, *const c_void) -> i32;
type FnDecode = unsafe extern "C" fn(*const c_void, *const c_void);
type FnReset = unsafe extern "C" fn(*const c_void, *const c_void);
type FnGetResultJson = unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_char;
type FnFreeJson = unsafe extern "C" fn(*const c_char);

#[cfg(windows)]
pub struct SherpaKwsEngine {
    module: windows::Win32::Foundation::HMODULE,
    spotter: *const c_void,
    stream: *const c_void,
    destroy_spotter: FnDestroySpotter,
    destroy_stream: FnDestroyStream,
    accept_waveform: FnAcceptWaveform,
    is_ready: FnIsReady,
    decode: FnDecode,
    reset: FnReset,
    get_result_json: FnGetResultJson,
    free_json: FnFreeJson,
}

#[cfg(windows)]
unsafe impl Send for SherpaKwsEngine {}

#[cfg(windows)]
unsafe fn resolve_sym<T: Copy>(
    module: windows::Win32::Foundation::HMODULE,
    name: &[u8],
) -> Result<T, String> {
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    let sym = GetProcAddress(module, PCSTR(name.as_ptr()))
        .ok_or_else(|| format!("缺少 sherpa-onnx 导出函数：{}", String::from_utf8_lossy(name)))?;
    Ok(std::mem::transmute_copy(&sym))
}

#[cfg(windows)]
impl SherpaKwsEngine {
    pub fn load(
        model_dir: &Path,
        kws_dir: &Path,
        keywords_file: &Path,
        sensitivity: &str,
    ) -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::FreeLibrary;
        use windows::Win32::System::LibraryLoader::{
            LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH,
        };

        let dll_path = find_file_recursive(&model_dir.join("runtime"), |n| {
            n.eq_ignore_ascii_case("sherpa-onnx-c-api.dll")
        })
        .ok_or_else(|| "未找到 sherpa-onnx-c-api.dll 运行时".to_string())?;

        let encoder = find_file_recursive(kws_dir, |n| {
            n.contains("encoder") && n.ends_with(".int8.onnx")
        })
        .or_else(|| find_file_recursive(kws_dir, |n| n.contains("encoder") && n.ends_with(".onnx")))
        .ok_or_else(|| "唤醒词模型缺少 encoder.onnx".to_string())?;
        let decoder = find_file_recursive(kws_dir, |n| {
            n.contains("decoder") && n.ends_with(".onnx")
        })
        .ok_or_else(|| "唤醒词模型缺少 decoder.onnx".to_string())?;
        let joiner = find_file_recursive(kws_dir, |n| {
            n.contains("joiner") && n.ends_with(".int8.onnx")
        })
        .or_else(|| find_file_recursive(kws_dir, |n| n.contains("joiner") && n.ends_with(".onnx")))
        .ok_or_else(|| "唤醒词模型缺少 joiner.onnx".to_string())?;
        let tokens = find_file_recursive(kws_dir, |n| n == "tokens.txt")
            .ok_or_else(|| "唤醒词模型缺少 tokens.txt".to_string())?;

        let wide_dll: Vec<u16> = dll_path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let module = unsafe {
            LoadLibraryExW(PCWSTR(wide_dll.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH)
        }
        .map_err(|e| format!("加载 sherpa-onnx-c-api.dll 失败：{e}"))?;

        let init = (|| -> Result<Self, String> {
            unsafe {
                let create_spotter: FnCreateSpotter =
                    resolve_sym(module, b"SherpaOnnxCreateKeywordSpotter\0")?;
                let destroy_spotter: FnDestroySpotter =
                    resolve_sym(module, b"SherpaOnnxDestroyKeywordSpotter\0")?;
                let create_stream: FnCreateStream =
                    resolve_sym(module, b"SherpaOnnxCreateKeywordStream\0")?;
                let destroy_stream: FnDestroyStream =
                    resolve_sym(module, b"SherpaOnnxDestroyOnlineStream\0")?;
                let accept_waveform: FnAcceptWaveform =
                    resolve_sym(module, b"SherpaOnnxOnlineStreamAcceptWaveform\0")?;
                let is_ready: FnIsReady =
                    resolve_sym(module, b"SherpaOnnxIsKeywordStreamReady\0")?;
                let decode: FnDecode =
                    resolve_sym(module, b"SherpaOnnxDecodeKeywordStream\0")?;
                let reset: FnReset =
                    resolve_sym(module, b"SherpaOnnxResetKeywordStream\0")?;
                let get_result_json: FnGetResultJson =
                    resolve_sym(module, b"SherpaOnnxGetKeywordResultAsJson\0")?;
                let free_json: FnFreeJson =
                    resolve_sym(module, b"SherpaOnnxFreeKeywordResultJson\0")?;

                let c_enc = CString::new(encoder.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                let c_dec = CString::new(decoder.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                let c_join = CString::new(joiner.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                let c_tok = CString::new(tokens.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                let c_kw = CString::new(keywords_file.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                let c_prov = CString::new("cpu").unwrap();
                let c_empty = CString::new("").unwrap();
                let c_unit = CString::new("cjkchar").unwrap();

                let (score, threshold) = match sensitivity {
                    "strict" => (1.2_f32, 0.40_f32),
                    "sensitive" => (2.4_f32, 0.15_f32),
                    _ => (1.8_f32, 0.25_f32),
                };

                let cfg = SherpaOnnxKeywordSpotterConfig {
                    feat_config: SherpaOnnxFeatureConfig {
                        sample_rate: 16000,
                        feature_dim: 80,
                    },
                    model_config: SherpaOnnxOnlineModelConfig {
                        transducer: SherpaOnnxOnlineTransducerModelConfig {
                            encoder: c_enc.as_ptr(),
                            decoder: c_dec.as_ptr(),
                            joiner: c_join.as_ptr(),
                        },
                        paraformer: SherpaOnnxOnlineParaformerModelConfig {
                            encoder: c_empty.as_ptr(),
                            decoder: c_empty.as_ptr(),
                        },
                        zipformer2_ctc: SherpaOnnxOnlineZipformer2CtcModelConfig {
                            model: c_empty.as_ptr(),
                        },
                        tokens: c_tok.as_ptr(),
                        num_threads: 1,
                        provider: c_prov.as_ptr(),
                        debug: 0,
                        model_type: c_empty.as_ptr(),
                        modeling_unit: c_unit.as_ptr(),
                        bpe_vocab: c_empty.as_ptr(),
                        tokens_buf: std::ptr::null(),
                        tokens_buf_size: 0,
                        nemo_ctc: SherpaOnnxOnlineNemoCtcModelConfig {
                            model: c_empty.as_ptr(),
                        },
                        t_one_ctc: SherpaOnnxOnlineToneCtcModelConfig {
                            model: c_empty.as_ptr(),
                        },
                    },
                    max_active_paths: 4,
                    num_trailing_blanks: 1,
                    keywords_score: score,
                    keywords_threshold: threshold,
                    keywords_file: c_kw.as_ptr(),
                    keywords_buf: std::ptr::null(),
                    keywords_buf_size: 0,
                };

                let spotter = create_spotter(&cfg);
                if spotter.is_null() {
                    return Err("初始化本地唤醒词引擎失败（请检查唤醒词模型完整性）".into());
                }
                let stream = create_stream(spotter);
                if stream.is_null() {
                    destroy_spotter(spotter);
                    return Err("创建唤醒词音频流失败".into());
                }

                Ok(Self {
                    module,
                    spotter,
                    stream,
                    destroy_spotter,
                    destroy_stream,
                    accept_waveform,
                    is_ready,
                    decode,
                    reset,
                    get_result_json,
                    free_json,
                })
            }
        })();

        if init.is_err() {
            unsafe {
                let _ = FreeLibrary(module);
            }
        }
        init
    }

    pub fn feed_samples(&mut self, samples: &[f32]) -> Option<String> {
        unsafe {
            (self.accept_waveform)(self.stream, 16000, samples.as_ptr(), samples.len() as i32);
            while (self.is_ready)(self.spotter, self.stream) != 0 {
                (self.decode)(self.spotter, self.stream);
            }
            let json_ptr = (self.get_result_json)(self.spotter, self.stream);
            if json_ptr.is_null() {
                return None;
            }
            let raw = CStr::from_ptr(json_ptr).to_string_lossy().into_owned();
            (self.free_json)(json_ptr);
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                if let Some(kw) = val["keyword"].as_str() {
                    let clean = kw.trim();
                    if !clean.is_empty() {
                        (self.reset)(self.spotter, self.stream);
                        return Some(clean.replace('_', " "));
                    }
                }
            }
        }
        None
    }
}

#[cfg(windows)]
impl Drop for SherpaKwsEngine {
    fn drop(&mut self) {
        use windows::Win32::Foundation::FreeLibrary;
        unsafe {
            if !self.stream.is_null() {
                (self.destroy_stream)(self.stream);
            }
            if !self.spotter.is_null() {
                (self.destroy_spotter)(self.spotter);
            }
            let _ = FreeLibrary(self.module);
        }
    }
}

#[cfg(windows)]
fn run_windows_mic_kws_loop(
    app: AppHandle,
    mut engine: SherpaKwsEngine,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    labels: Vec<String>,
) {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::Media::Audio::{
        waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart,
        waveInStop, waveInUnprepareHeader, CALLBACK_EVENT, HWAVEIN, WAVEFORMATEX, WAVEHDR,
        WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    const NUM_BUFS: usize = 6;
    const SAMPLES_PER_BUF: usize = 1600; // 100ms @ 16kHz

    let event = unsafe { CreateEventW(None, false, false, None) };
    let Ok(event) = event else {
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: "创建音频事件失败".to_string(),
            compiled_count: labels.len(),
        };
        return;
    };

    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: 16000,
        nAvgBytesPerSec: 32000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };

    let mut hwi = HWAVEIN::default();
    let open_res = unsafe {
        waveInOpen(
            Some(&mut hwi),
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
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: format!("打开系统麦克风失败（错误码 {open_res}）"),
            compiled_count: labels.len(),
        };
        return;
    }

    let mut pcm_bufs: Vec<Vec<i16>> = (0..NUM_BUFS).map(|_| vec![0i16; SAMPLES_PER_BUF]).collect();
    let mut headers: Vec<WAVEHDR> = pcm_bufs
        .iter_mut()
        .map(|buf| WAVEHDR {
            lpData: windows::core::PSTR(buf.as_mut_ptr() as *mut u8),
            dwBufferLength: (SAMPLES_PER_BUF * 2) as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: std::ptr::null_mut(),
            reserved: 0,
        })
        .collect();

    for hdr in &mut headers {
        unsafe {
            let _ = waveInPrepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
            let _ = waveInAddBuffer(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
        }
    }

    if unsafe { waveInStart(hwi) } != 0 {
        unsafe {
            let _ = waveInReset(hwi);
            for hdr in &mut headers {
                let _ = waveInUnprepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
            }
            let _ = waveInClose(hwi);
            let _ = CloseHandle(event);
        }
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: "启动麦克风监听失败".to_string(),
            compiled_count: labels.len(),
        };
        return;
    }

    {
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: true,
            status: format!("离线监听中 · {} 个唤醒词", labels.len()),
            compiled_count: labels.len(),
        };
    }

    let mut f32_buf = vec![0.0_f32; SAMPLES_PER_BUF];
    let mut last_hit = Instant::now() - Duration::from_secs(10);

    while !stop.load(Ordering::Relaxed) {
        let wait = unsafe { WaitForSingleObject(event, 150) };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if wait != WAIT_OBJECT_0 {
            continue;
        }

        for (idx, hdr) in headers.iter_mut().enumerate() {
            if (hdr.dwFlags & WHDR_DONE) == 0 {
                continue;
            }
            let recorded_samples = (hdr.dwBytesRecorded as usize / 2).min(SAMPLES_PER_BUF);
            let sys_paused = {
                let st = app.state::<AppState>();
                let rt = st.runtime.lock().unwrap();
                paused.load(Ordering::Relaxed)
                    || rt.config.mode == AppMode::PrivacyClosed
                    || (rt.config.voice.auto_pause_in_meeting && rt.auto_privacy_closed)
            };

            if !sys_paused && recorded_samples > 0 {
                for (i, s) in pcm_bufs[idx][..recorded_samples].iter().enumerate() {
                    f32_buf[i] = (*s as f32) / 32768.0;
                }
                if let Some(kw) = engine.feed_samples(&f32_buf[..recorded_samples]) {
                    if last_hit.elapsed() >= Duration::from_millis(2500) {
                        last_hit = Instant::now();
                        paused.store(true, Ordering::Relaxed);
                        let sound_on = {
                            let st = app.state::<AppState>();
                            let mut rt = st.runtime.lock().unwrap();
                            rt.visual_state = VisualState::Listening;
                            rt.hook_phrase = Some(format!("已唤醒 · 「{kw}」"));
                            rt.config.sound_enabled
                        };
                        if sound_on {
                            crate::win::sound::play_soft_chime();
                        }
                        emit_state(&app);
                        open_panel_window(&app, Some("chat"));
                        let _ = app.emit("glimpse://voice-trigger", "wake");
                    }
                }
            }

            hdr.dwFlags &= !WHDR_DONE;
            hdr.dwBytesRecorded = 0;
            unsafe {
                let _ = waveInAddBuffer(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
            }
        }
    }

    unsafe {
        let _ = waveInStop(hwi);
        let _ = waveInReset(hwi);
        for hdr in &mut headers {
            let _ = waveInUnprepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
        }
        let _ = waveInClose(hwi);
        let _ = CloseHandle(event);
    }
}

pub fn sync_kws_worker(app: &AppHandle) {
    let (prev_stop, prev_handle, paused) = {
        let mut ctrl = controller().lock().unwrap();
        let s = ctrl.stop.take();
        if let Some(flag) = &s {
            flag.store(true, Ordering::Relaxed);
        }
        let h = ctrl.handle.take();
        ctrl.paused.store(false, Ordering::Relaxed);
        (s, h, ctrl.paused.clone())
    };
    drop(prev_stop);
    if let Some(h) = prev_handle {
        let _ = h.join();
    }

    let voice_cfg = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        rt.config.voice.clone()
    };

    if !voice_cfg.wake_enabled {
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: "未开启".to_string(),
            compiled_count: 0,
        };
        return;
    }

    let model_dir = PathBuf::from(&voice_cfg.model_dir);
    let kws_dir = model_dir.join(&voice_cfg.active_kws_id);
    if !kws_dir.exists()
        || find_file_recursive(&model_dir.join("runtime"), |n| {
            n.eq_ignore_ascii_case("sherpa-onnx-c-api.dll")
        })
        .is_none()
    {
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: "请先下载本地唤醒词模型".to_string(),
            compiled_count: 0,
        };
        return;
    }

    let (compiled_text, labels) = match compile_wake_keywords(&voice_cfg.wake_phrases, &kws_dir) {
        Ok(res) => res,
        Err(err) => {
            let mut ctrl = controller().lock().unwrap();
            ctrl.live = KwsLiveStatus {
                running: false,
                status: err,
                compiled_count: 0,
            };
            return;
        }
    };

    let tmp_dir = crate::engine::voice::temp_download_dir(&model_dir);
    if let Err(e) = fs::create_dir_all(&tmp_dir) {
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: format!("创建唤醒词缓存失败：{e}"),
            compiled_count: 0,
        };
        return;
    }
    let kw_file = tmp_dir.join("active_keywords.txt");
    if let Err(e) = fs::write(&kw_file, &compiled_text) {
        let mut ctrl = controller().lock().unwrap();
        ctrl.live = KwsLiveStatus {
            running: false,
            status: format!("写入唤醒词表失败：{e}"),
            compiled_count: 0,
        };
        return;
    }

    #[cfg(windows)]
    {
        match SherpaKwsEngine::load(&model_dir, &kws_dir, &kw_file, &voice_cfg.sensitivity) {
            Ok(engine) => {
                let stop = Arc::new(AtomicBool::new(false));
                let stop_clone = stop.clone();
                let app_clone = app.clone();
                let labels_clone = labels.clone();
                let handle = std::thread::spawn(move || {
                    run_windows_mic_kws_loop(app_clone, engine, stop_clone, paused, labels_clone);
                });
                let mut ctrl = controller().lock().unwrap();
                ctrl.stop = Some(stop);
                ctrl.handle = Some(handle);
                ctrl.live = KwsLiveStatus {
                    running: true,
                    status: format!("离线监听中 · {} 个唤醒词", labels.len()),
                    compiled_count: labels.len(),
                };
            }
            Err(err) => {
                let mut ctrl = controller().lock().unwrap();
                ctrl.live = KwsLiveStatus {
                    running: false,
                    status: err,
                    compiled_count: 0,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_chinese_and_english_wake_phrases() {
        let dir = std::env::temp_dir().join(format!("glimpse-kws-compile-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("tokens.txt"),
            "<blk> 0\nh 1\nāi 2\nēi 3\nsh 4\nǎn 5\nn 6\niàn 7\nHH 8\nEY1 9\nG 10\nL 11\nIH1 12\nM 13\nP 14\nS 15\n",
        )
        .unwrap();
        fs::write(dir.join("en.phone"), "HEY HH EY1\nGLIMPSE G L IH1 M P S\n").unwrap();

        let (text, labels) = compile_wake_keywords("嗨闪念, Hey Glimpse", &dir).unwrap();
        assert_eq!(labels.len(), 2);
        assert!(text.contains("h āi sh ǎn n iàn @嗨闪念"));
        assert!(text.contains("HH EY1 G L IH1 M P S @Hey_Glimpse"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn live_dll_kws_detects_keyword_in_real_wav() {
        let model_dir = Path::new("D:\\GlimpseModels");
        let kws_dir = model_dir.join("kws-bilingual-std");
        if !kws_dir.exists() {
            return;
        }
        let Some(wav_path) = find_file_recursive(&kws_dir, |n| n == "en_0.wav") else {
            return;
        };
        let (kw_text, _) = compile_wake_keywords("light up", &kws_dir).unwrap();
        let tmp_kw = std::env::temp_dir().join(format!("glimpse-kws-live-{}.txt", uuid::Uuid::new_v4()));
        fs::write(&tmp_kw, kw_text).unwrap();

        let mut engine = SherpaKwsEngine::load(model_dir, &kws_dir, &tmp_kw, "balanced").unwrap();
        let bytes = fs::read(&wav_path).unwrap();
        let mut samples = Vec::with_capacity((bytes.len().saturating_sub(44)) / 2);
        for chunk in bytes[44..].chunks_exact(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]);
            samples.push((s as f32) / 32768.0);
        }

        let mut detected = None;
        for frame in samples.chunks(1600) {
            if let Some(hit) = engine.feed_samples(frame) {
                detected = Some(hit);
                break;
            }
        }
        let _ = fs::remove_file(&tmp_kw);
        assert_eq!(detected.as_deref(), Some("light up"));
    }
}
