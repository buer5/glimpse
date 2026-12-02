//! In-process bindings to the sherpa-onnx C API (`sherpa-onnx-c-api.dll` from the runtime the
//! voice settings download). Struct layouts mirror `c-api.h` of v2.0.3 field for field; every
//! config is zero-initialised first, as the header asks, and only the fields we use are set.
#![cfg(windows)]

use crate::engine::voice::find_file_recursive;
use serde_json::Value;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// ---------- shared ----------

#[repr(C)]
struct FeatureConfig {
    sample_rate: i32,
    feature_dim: i32,
}

// ---------- online (keyword spotter) ----------

#[repr(C)]
struct OnlineTransducer {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
}

#[repr(C)]
struct OnlineParaformer {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
struct OneModel {
    model: *const c_char,
}

#[repr(C)]
struct OnlineModelConfig {
    transducer: OnlineTransducer,
    paraformer: OnlineParaformer,
    zipformer2_ctc: OneModel,
    tokens: *const c_char,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    tokens_buf: *const c_char,
    tokens_buf_size: i32,
    nemo_ctc: OneModel,
    t_one_ctc: OneModel,
}

#[repr(C)]
struct KeywordSpotterConfig {
    feat_config: FeatureConfig,
    model_config: OnlineModelConfig,
    max_active_paths: i32,
    num_trailing_blanks: i32,
    keywords_score: f32,
    keywords_threshold: f32,
    keywords_file: *const c_char,
    keywords_buf: *const c_char,
    keywords_buf_size: i32,
}

// ---------- offline recognizer ----------

#[repr(C)]
struct OfflineWhisper {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    task: *const c_char,
    tail_paddings: i32,
    enable_token_timestamps: i32,
    enable_segment_timestamps: i32,
}

#[repr(C)]
struct OfflineCanary {
    encoder: *const c_char,
    decoder: *const c_char,
    src_lang: *const c_char,
    tgt_lang: *const c_char,
    use_pnc: i32,
}

#[repr(C)]
struct OfflineCohere {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    use_punct: i32,
    use_itn: i32,
}

#[repr(C)]
struct OfflineEncDec {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
struct OfflineMoonshine {
    preprocessor: *const c_char,
    encoder: *const c_char,
    uncached_decoder: *const c_char,
    cached_decoder: *const c_char,
    merged_decoder: *const c_char,
}

#[repr(C)]
struct OfflineSenseVoice {
    model: *const c_char,
    language: *const c_char,
    use_itn: i32,
}

#[repr(C)]
struct OfflineFunAsrNano {
    encoder_adaptor: *const c_char,
    llm: *const c_char,
    embedding: *const c_char,
    tokenizer: *const c_char,
    system_prompt: *const c_char,
    user_prompt: *const c_char,
    max_new_tokens: i32,
    temperature: f32,
    top_p: f32,
    seed: i32,
    language: *const c_char,
    itn: i32,
    hotwords: *const c_char,
}

#[repr(C)]
struct OfflineQwen3 {
    conv_frontend: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    tokenizer: *const c_char,
    max_total_len: i32,
    max_new_tokens: i32,
    temperature: f32,
    top_p: f32,
    seed: i32,
    hotwords: *const c_char,
}

#[repr(C)]
struct OfflineModelConfig {
    transducer: OnlineTransducer,
    paraformer: OneModel,
    nemo_ctc: OneModel,
    whisper: OfflineWhisper,
    tdnn: OneModel,
    tokens: *const c_char,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    telespeech_ctc: *const c_char,
    sense_voice: OfflineSenseVoice,
    moonshine: OfflineMoonshine,
    fire_red_asr: OfflineEncDec,
    dolphin: OneModel,
    zipformer_ctc: OneModel,
    canary: OfflineCanary,
    wenet_ctc: OneModel,
    omnilingual: OneModel,
    medasr: OneModel,
    funasr_nano: OfflineFunAsrNano,
    fire_red_asr_ctc: OneModel,
    qwen3_asr: OfflineQwen3,
    cohere_transcribe: OfflineCohere,
}

#[repr(C)]
struct OfflineLm {
    model: *const c_char,
    scale: f32,
}

#[repr(C)]
struct HomophoneReplacer {
    dict_dir: *const c_char,
    lexicon: *const c_char,
    rule_fsts: *const c_char,
}

#[repr(C)]
struct CtcFstDecoder {
    graph: *const c_char,
    max_active: i32,
}

#[repr(C)]
struct OfflineRecognizerConfig {
    feat_config: FeatureConfig,
    model_config: OfflineModelConfig,
    lm_config: OfflineLm,
    decoding_method: *const c_char,
    max_active_paths: i32,
    hotwords_file: *const c_char,
    hotwords_score: f32,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: f32,
    hr: HomophoneReplacer,
    ctc_fst_decoder_config: CtcFstDecoder,
}

/// Only the leading `text` field of `SherpaOnnxOfflineRecognizerResult` is read.
#[repr(C)]
struct OfflineResultHead {
    text: *const c_char,
}

// ---------- VAD ----------

#[repr(C)]
struct SileroVad {
    model: *const c_char,
    threshold: f32,
    min_silence_duration: f32,
    min_speech_duration: f32,
    window_size: i32,
    max_speech_duration: f32,
}

#[repr(C)]
struct VadModelConfig {
    silero_vad: SileroVad,
    sample_rate: i32,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    ten_vad: SileroVad,
}

type Ptr = *const c_void;

struct Api {
    create_spotter: unsafe extern "C" fn(*const KeywordSpotterConfig) -> Ptr,
    destroy_spotter: unsafe extern "C" fn(Ptr),
    create_kw_stream: unsafe extern "C" fn(Ptr) -> Ptr,
    destroy_online_stream: unsafe extern "C" fn(Ptr),
    online_accept: unsafe extern "C" fn(Ptr, i32, *const f32, i32),
    kw_ready: unsafe extern "C" fn(Ptr, Ptr) -> i32,
    kw_decode: unsafe extern "C" fn(Ptr, Ptr),
    kw_reset: unsafe extern "C" fn(Ptr, Ptr),
    kw_result_json: unsafe extern "C" fn(Ptr, Ptr) -> *const c_char,
    kw_free_json: unsafe extern "C" fn(*const c_char),

    create_offline: unsafe extern "C" fn(*const OfflineRecognizerConfig) -> Ptr,
    destroy_offline: unsafe extern "C" fn(Ptr),
    create_offline_stream: unsafe extern "C" fn(Ptr) -> Ptr,
    destroy_offline_stream: unsafe extern "C" fn(Ptr),
    offline_accept: unsafe extern "C" fn(Ptr, i32, *const f32, i32),
    offline_decode: unsafe extern "C" fn(Ptr, Ptr),
    offline_result: unsafe extern "C" fn(Ptr) -> *const OfflineResultHead,
    offline_free_result: unsafe extern "C" fn(*const OfflineResultHead),

    create_vad: unsafe extern "C" fn(*const VadModelConfig, f32) -> Ptr,
    destroy_vad: unsafe extern "C" fn(Ptr),
    vad_accept: unsafe extern "C" fn(Ptr, *const f32, i32),
    vad_empty: unsafe extern "C" fn(Ptr) -> i32,
    vad_detected: unsafe extern "C" fn(Ptr) -> i32,
    vad_clear: unsafe extern "C" fn(Ptr),
    vad_reset: unsafe extern "C" fn(Ptr),
}

/// The loaded DLL stays loaded for the life of the process: engines hold plain function
/// pointers into it, and the runtime folder only moves when the user migrates models.
static API: OnceLock<Mutex<Option<(PathBuf, &'static Api)>>> = OnceLock::new();

pub fn runtime_dll(model_dir: &Path) -> Option<PathBuf> {
    find_file_recursive(&model_dir.join("runtime"), |n| n.eq_ignore_ascii_case("sherpa-onnx-c-api.dll"))
}

fn api(model_dir: &Path) -> Result<&'static Api, String> {
    let dll = runtime_dll(model_dir).ok_or("还没有安装语音运行时，先在 设置 → 语音 下载一个模型")?;
    let mut slot = API.get_or_init(|| Mutex::new(None)).lock().unwrap();
    if let Some((path, api)) = slot.as_ref() {
        if *path == dll {
            return Ok(api);
        }
    }
    let loaded: &'static Api = Box::leak(Box::new(unsafe { load_api(&dll)? }));
    *slot = Some((dll, loaded));
    Ok(loaded)
}

unsafe fn load_api(dll: &Path) -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};

    let wide: Vec<u16> = dll.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let module = LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH)
        .map_err(|e| format!("加载语音运行时失败：{e}"))?;
    macro_rules! sym {
        ($name:literal) => {{
            let p = GetProcAddress(module, PCSTR(concat!($name, "\0").as_ptr()))
                .ok_or(concat!("语音运行时缺少函数 ", $name))?;
            std::mem::transmute(p)
        }};
    }
    Ok(Api {
        create_spotter: sym!("SherpaOnnxCreateKeywordSpotter"),
        destroy_spotter: sym!("SherpaOnnxDestroyKeywordSpotter"),
        create_kw_stream: sym!("SherpaOnnxCreateKeywordStream"),
        destroy_online_stream: sym!("SherpaOnnxDestroyOnlineStream"),
        online_accept: sym!("SherpaOnnxOnlineStreamAcceptWaveform"),
        kw_ready: sym!("SherpaOnnxIsKeywordStreamReady"),
        kw_decode: sym!("SherpaOnnxDecodeKeywordStream"),
        kw_reset: sym!("SherpaOnnxResetKeywordStream"),
        kw_result_json: sym!("SherpaOnnxGetKeywordResultAsJson"),
        kw_free_json: sym!("SherpaOnnxFreeKeywordResultJson"),
        create_offline: sym!("SherpaOnnxCreateOfflineRecognizer"),
        destroy_offline: sym!("SherpaOnnxDestroyOfflineRecognizer"),
        create_offline_stream: sym!("SherpaOnnxCreateOfflineStream"),
        destroy_offline_stream: sym!("SherpaOnnxDestroyOfflineStream"),
        offline_accept: sym!("SherpaOnnxAcceptWaveformOffline"),
        offline_decode: sym!("SherpaOnnxDecodeOfflineStream"),
        offline_result: sym!("SherpaOnnxGetOfflineStreamResult"),
        offline_free_result: sym!("SherpaOnnxDestroyOfflineRecognizerResult"),
        create_vad: sym!("SherpaOnnxCreateVoiceActivityDetector"),
        destroy_vad: sym!("SherpaOnnxDestroyVoiceActivityDetector"),
        vad_accept: sym!("SherpaOnnxVoiceActivityDetectorAcceptWaveform"),
        vad_empty: sym!("SherpaOnnxVoiceActivityDetectorEmpty"),
        vad_detected: sym!("SherpaOnnxVoiceActivityDetectorDetected"),
        vad_clear: sym!("SherpaOnnxVoiceActivityDetectorClear"),
        vad_reset: sym!("SherpaOnnxVoiceActivityDetectorReset"),
    })
}

fn cstr(p: &Path) -> Result<CString, String> {
    CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

fn lit(s: &str) -> CString {
    CString::new(s).expect("literal has no NUL")
}

/// The encoder, decoder and joiner of one export: the KWS packages ship two chunk sizes side by
/// side, and mixing files from different exports quietly ruins detection.
pub fn transducer_files(dir: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let mut encoders = Vec::new();
    collect(dir, &mut |p: &Path| {
        let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if n.starts_with("encoder") && n.ends_with(".onnx") {
            encoders.push(p.to_path_buf());
        }
    });
    // FP32 encoders first for KWS accuracy, then larger chunk-16 before chunk-8.
    encoders.sort_by_key(|p| {
        let n = p.file_name().unwrap().to_string_lossy().to_string();
        (n.contains(".int8."), !n.contains("chunk-16"), n)
    });
    for enc in encoders {
        let name = enc.file_name()?.to_string_lossy().to_string();
        let stem = name.strip_prefix("encoder")?.trim_end_matches(".onnx").trim_end_matches(".int8").to_string();
        let parent = enc.parent()?;
        let find = |part: &str, int8_first: bool| {
            let (q, f) = (parent.join(format!("{part}{stem}.int8.onnx")), parent.join(format!("{part}{stem}.onnx")));
            let order = if int8_first { [q, f] } else { [f, q] };
            order.into_iter().find(|p| p.is_file())
        };
        if let (Some(dec), Some(join)) = (find("decoder", false), find("joiner", false)) {
            return Some((enc, dec, join));
        }
    }
    None
}

fn collect(dir: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, f);
        } else {
            f(&p);
        }
    }
}

// ---------- keyword spotter ----------

pub struct KeywordSpotter {
    api: &'static Api,
    spotter: Ptr,
    stream: Ptr,
}

unsafe impl Send for KeywordSpotter {}

impl KeywordSpotter {
    pub fn new(model_dir: &Path, kws_dir: &Path, keywords_file: &Path, sensitivity: &str) -> Result<Self, String> {
        let api = api(model_dir)?;
        let (enc, dec, join) = transducer_files(kws_dir).ok_or("唤醒词模型文件不完整，重新下载一次")?;
        let tokens = find_file_recursive(kws_dir, |n| n == "tokens.txt").ok_or("唤醒词模型缺少 tokens.txt")?;
        let (c_enc, c_dec, c_join, c_tok, c_kw) = (cstr(&enc)?, cstr(&dec)?, cstr(&join)?, cstr(&tokens)?, cstr(keywords_file)?);
        let (c_cpu, c_unit) = (lit("cpu"), lit("cjkchar"));
        // Lower threshold = easier to trigger; the score boosts the keyword path.
        let (score, threshold) = match sensitivity {
            "strict" => (1.6_f32, 0.24_f32),
            "sensitive" => (3.2, 0.06),
            _ => (2.4, 0.12),
        };
        unsafe {
            let mut cfg: KeywordSpotterConfig = std::mem::zeroed();
            cfg.feat_config = FeatureConfig { sample_rate: 16000, feature_dim: 80 };
            cfg.model_config.transducer = OnlineTransducer { encoder: c_enc.as_ptr(), decoder: c_dec.as_ptr(), joiner: c_join.as_ptr() };
            cfg.model_config.tokens = c_tok.as_ptr();
            cfg.model_config.num_threads = 1;
            cfg.model_config.provider = c_cpu.as_ptr();
            cfg.model_config.modeling_unit = c_unit.as_ptr();
            cfg.max_active_paths = 8;
            cfg.num_trailing_blanks = 1;
            cfg.keywords_score = score;
            cfg.keywords_threshold = threshold;
            cfg.keywords_file = c_kw.as_ptr();
            let spotter = (api.create_spotter)(&cfg);
            if spotter.is_null() {
                return Err("唤醒词引擎没能启动，可能是唤醒词表或模型文件有问题".into());
            }
            let stream = (api.create_kw_stream)(spotter);
            if stream.is_null() {
                (api.destroy_spotter)(spotter);
                return Err("唤醒词音频流创建失败".into());
            }
            Ok(Self { api, spotter, stream })
        }
    }

    /// Feeds 16 kHz samples; returns the keyword when one was just spoken.
    pub fn feed(&mut self, samples: &[f32]) -> Option<String> {
        unsafe {
            (self.api.online_accept)(self.stream, 16000, samples.as_ptr(), samples.len() as i32);
            while (self.api.kw_ready)(self.spotter, self.stream) != 0 {
                (self.api.kw_decode)(self.spotter, self.stream);
            }
            let p = (self.api.kw_result_json)(self.spotter, self.stream);
            if p.is_null() {
                return None;
            }
            let raw = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.kw_free_json)(p);
            let kw = serde_json::from_str::<Value>(&raw).ok()?["keyword"].as_str()?.trim().to_string();
            if kw.is_empty() {
                return None;
            }
            (self.api.kw_reset)(self.spotter, self.stream);
            Some(kw.replace('_', " "))
        }
    }

    pub fn reset(&mut self) {
        unsafe {
            (self.api.kw_reset)(self.spotter, self.stream);
        }
    }
}

impl Drop for KeywordSpotter {
    fn drop(&mut self) {
        unsafe {
            (self.api.destroy_online_stream)(self.stream);
            (self.api.destroy_spotter)(self.spotter);
        }
    }
}

// ---------- offline recognizer ----------

pub struct Recognizer {
    api: &'static Api,
    rec: Ptr,
    pub id: String,
}

unsafe impl Send for Recognizer {}

impl Recognizer {
    pub fn new(model_dir: &Path, asr_id: &str) -> Result<Self, String> {
        let api = api(model_dir)?;
        let dir = crate::engine::voice::model_root(model_dir, asr_id);
        if !dir.is_dir() {
            return Err("还没有下载语音识别模型，先在 设置 → 语音 下载 SenseVoice".into());
        }
        let tokens = find_file_recursive(&dir, |n| n.ends_with("tokens.txt")).ok_or("识别模型缺少 tokens.txt")?;
        let model = find_file_recursive(&dir, |n| n == "model.int8.onnx")
            .or_else(|| find_file_recursive(&dir, |n| n == "model.onnx"));
        let enc = find_file_recursive(&dir, |n| n.contains("encoder") && n.ends_with(".int8.onnx"))
            .or_else(|| find_file_recursive(&dir, |n| n.contains("encoder") && n.ends_with(".onnx")));
        let dec = find_file_recursive(&dir, |n| n.contains("decoder") && n.ends_with(".int8.onnx"))
            .or_else(|| find_file_recursive(&dir, |n| n.contains("decoder") && n.ends_with(".onnx")));

        let c_tok = cstr(&tokens)?;
        let (c_cpu, c_greedy, c_auto, c_zh, c_task) = (lit("cpu"), lit("greedy_search"), lit("auto"), lit("zh"), lit("transcribe"));
        let threads = std::thread::available_parallelism().map(|n| n.get().clamp(2, 4) as i32).unwrap_or(2);
        let mut keep: Vec<CString> = Vec::new();
        unsafe {
            let mut cfg: OfflineRecognizerConfig = std::mem::zeroed();
            cfg.feat_config = FeatureConfig { sample_rate: 16000, feature_dim: 80 };
            cfg.model_config.tokens = c_tok.as_ptr();
            cfg.model_config.num_threads = threads;
            cfg.model_config.provider = c_cpu.as_ptr();
            cfg.decoding_method = c_greedy.as_ptr();
            cfg.max_active_paths = 4;
            if asr_id.contains("sensevoice") {
                let m = cstr(&model.ok_or("SenseVoice 模型文件缺失")?)?;
                cfg.model_config.sense_voice = OfflineSenseVoice { model: m.as_ptr(), language: c_auto.as_ptr(), use_itn: 1 };
                keep.push(m);
            } else if asr_id.contains("paraformer") {
                let m = cstr(&model.ok_or("Paraformer 模型文件缺失")?)?;
                cfg.model_config.paraformer = OneModel { model: m.as_ptr() };
                keep.push(m);
            } else {
                let (e, d) = (cstr(&enc.ok_or("Whisper 编码器缺失")?)?, cstr(&dec.ok_or("Whisper 解码器缺失")?)?);
                cfg.model_config.whisper.encoder = e.as_ptr();
                cfg.model_config.whisper.decoder = d.as_ptr();
                cfg.model_config.whisper.language = c_zh.as_ptr();
                cfg.model_config.whisper.task = c_task.as_ptr();
                cfg.model_config.whisper.tail_paddings = -1;
                keep.push(e);
                keep.push(d);
            }
            let rec = (api.create_offline)(&cfg);
            drop(keep);
            if rec.is_null() {
                return Err("语音识别模型加载失败，重新下载一次模型试试".into());
            }
            Ok(Self { api, rec, id: asr_id.to_string() })
        }
    }

    pub fn decode(&self, samples: &[f32]) -> String {
        if samples.is_empty() {
            return String::new();
        }
        unsafe {
            let stream = (self.api.create_offline_stream)(self.rec);
            if stream.is_null() {
                return String::new();
            }
            (self.api.offline_accept)(stream, 16000, samples.as_ptr(), samples.len() as i32);
            (self.api.offline_decode)(self.rec, stream);
            let r = (self.api.offline_result)(stream);
            let text = if r.is_null() || (*r).text.is_null() {
                String::new()
            } else {
                CStr::from_ptr((*r).text).to_string_lossy().into_owned()
            };
            if !r.is_null() {
                (self.api.offline_free_result)(r);
            }
            (self.api.destroy_offline_stream)(stream);
            text
        }
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        unsafe { (self.api.destroy_offline)(self.rec) }
    }
}

// ---------- voice activity detection ----------

pub const VAD_WINDOW: usize = 512;

pub struct Vad {
    api: &'static Api,
    vad: Ptr,
}

unsafe impl Send for Vad {}

impl Vad {
    pub fn new(model_dir: &Path, silero: &Path) -> Result<Self, String> {
        let api = api(model_dir)?;
        let (c_model, c_cpu) = (cstr(silero)?, lit("cpu"));
        unsafe {
            let mut cfg: VadModelConfig = std::mem::zeroed();
            cfg.silero_vad = SileroVad {
                model: c_model.as_ptr(),
                // A little below Silero's default 0.5: laptop and far-field microphones are quiet.
                threshold: 0.4,
                min_silence_duration: 0.3,
                min_speech_duration: 0.15,
                window_size: VAD_WINDOW as i32,
                max_speech_duration: 30.0,
            };
            cfg.sample_rate = 16000;
            cfg.num_threads = 1;
            cfg.provider = c_cpu.as_ptr();
            let vad = (api.create_vad)(&cfg, 40.0);
            if vad.is_null() {
                return Err("说话检测模型加载失败".into());
            }
            Ok(Self { api, vad })
        }
    }

    /// Feeds one window; true while speech is going on.
    pub fn speaking(&mut self, window: &[f32]) -> bool {
        unsafe {
            (self.api.vad_accept)(self.vad, window.as_ptr(), window.len() as i32);
            // Finished segments are not used; drop them so the queue never grows.
            if (self.api.vad_empty)(self.vad) == 0 {
                (self.api.vad_clear)(self.vad);
            }
            (self.api.vad_detected)(self.vad) != 0
        }
    }

    pub fn reset(&mut self) {
        unsafe { (self.api.vad_reset)(self.vad) }
    }
}

impl Drop for Vad {
    fn drop(&mut self) {
        unsafe { (self.api.destroy_vad)(self.vad) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn kws_loads_fp32_model_on_disk() {
        let model_dir = PathBuf::from(r"D:\GlimpseModels");
        let kws_dir = crate::engine::voice::model_root(&model_dir, "kws-bilingual-std");
        let (enc, dec, join) = transducer_files(&kws_dir).expect("transducer files");
        println!("enc={}, dec={}, join={}", enc.display(), dec.display(), join.display());
        assert!(!enc.to_string_lossy().contains(".int8."));
        assert!(!join.to_string_lossy().contains(".int8."));
        let compiled = crate::engine::voice_kws::compile_wake_keywords("嗨闪念, Hey Glimpse", &kws_dir).unwrap();
        let kw_path = std::env::temp_dir().join("glimpse-kws-test-active.txt");
        std::fs::write(&kw_path, &compiled.text).unwrap();
        let _spotter = KeywordSpotter::new(&model_dir, &kws_dir, &kw_path, "balanced").unwrap();
        let _ = std::fs::remove_file(&kw_path);
    }
}
