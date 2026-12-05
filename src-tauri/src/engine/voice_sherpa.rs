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

// ---------- offline TTS ----------

#[repr(C)]
struct OfflineTtsVits {
    model: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: f32,
    noise_scale_w: f32,
    length_scale: f32,
    dict_dir: *const c_char,
}

#[repr(C)]
struct OfflineTtsMatcha {
    acoustic_model: *const c_char,
    vocoder: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: f32,
    length_scale: f32,
    dict_dir: *const c_char,
}

#[repr(C)]
struct OfflineTtsKokoro {
    model: *const c_char,
    voices: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    length_scale: f32,
    dict_dir: *const c_char,
    lexicon: *const c_char,
    lang: *const c_char,
}

#[repr(C)]
struct OfflineTtsKitten {
    model: *const c_char,
    voices: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    length_scale: f32,
    lexicon: *const c_char,
}

#[repr(C)]
struct OfflineTtsZipvoice {
    tokens: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    vocoder: *const c_char,
    data_dir: *const c_char,
    lexicon: *const c_char,
    feat_scale: f32,
    t_shift: f32,
    target_rms: f32,
    guidance_scale: f32,
}

#[repr(C)]
struct OfflineTtsPocket {
    lm_flow: *const c_char,
    lm_main: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    text_conditioner: *const c_char,
    vocab_json: *const c_char,
    token_scores_json: *const c_char,
    voice_embedding_cache_capacity: i32,
}

#[repr(C)]
struct OfflineTtsSupertonic {
    duration_predictor: *const c_char,
    text_encoder: *const c_char,
    vector_estimator: *const c_char,
    vocoder: *const c_char,
    tts_json: *const c_char,
    unicode_indexer: *const c_char,
    voice_style: *const c_char,
}

#[repr(C)]
struct OfflineTtsModelConfig {
    vits: OfflineTtsVits,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    matcha: OfflineTtsMatcha,
    kokoro: OfflineTtsKokoro,
    kitten: OfflineTtsKitten,
    zipvoice: OfflineTtsZipvoice,
    pocket: OfflineTtsPocket,
    supertonic: OfflineTtsSupertonic,
}

#[repr(C)]
struct OfflineTtsConfig {
    model: OfflineTtsModelConfig,
    rule_fsts: *const c_char,
    max_num_sentences: i32,
    rule_fars: *const c_char,
    silence_scale: f32,
}

#[repr(C)]
struct GeneratedAudio {
    samples: *const f32,
    n: i32,
    sample_rate: i32,
}

#[repr(C)]
struct GenerationConfig {
    silence_scale: f32,
    speed: f32,
    sid: i32,
    reference_audio: *const f32,
    reference_audio_len: i32,
    reference_sample_rate: i32,
    reference_text: *const c_char,
    num_steps: i32,
    extra: *const c_char,
    phoneme_codepoints: *const i32,
    phoneme_codepoints_lens: *const i32,
    phoneme_codepoints_num_sentences: i32,
    tokens: *const *const c_char,
    tokens_lens: *const i32,
    tokens_num_sentences: i32,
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

    create_tts: Option<unsafe extern "C" fn(*const OfflineTtsConfig) -> Ptr>,
    destroy_tts: Option<unsafe extern "C" fn(Ptr)>,
    tts_generate_with_config: Option<
        unsafe extern "C" fn(Ptr, *const c_char, *const GenerationConfig, *const c_void, *mut c_void) -> *const GeneratedAudio,
    >,
    tts_destroy_audio: Option<unsafe extern "C" fn(*const GeneratedAudio)>,
}

/// The loaded DLL stays loaded for the life of the process: engines hold plain function
/// pointers into it, and the runtime folder only moves when the user migrates models.
static API: OnceLock<Mutex<Option<(PathBuf, &'static Api)>>> = OnceLock::new();

pub fn runtime_dll(model_dir: &Path) -> Option<PathBuf> {
    let mut dlls = Vec::new();
    collect(&model_dir.join("runtime"), &mut |p: &Path| {
        if p.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("sherpa-onnx-c-api.dll")) {
            dlls.push(p.to_path_buf());
        }
    });
    // Prefer the full TTS-enabled runtime over `-no-tts` when both exist.
    dlls.sort_by_key(|p| (p.to_string_lossy().contains("-no-tts"), p.clone()));
    dlls.into_iter().next()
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
    macro_rules! opt_sym {
        ($name:literal) => {{
            GetProcAddress(module, PCSTR(concat!($name, "\0").as_ptr()))
                .map(|p| std::mem::transmute(p))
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
        create_tts: opt_sym!("SherpaOnnxCreateOfflineTts"),
        destroy_tts: opt_sym!("SherpaOnnxDestroyOfflineTts"),
        tts_generate_with_config: opt_sym!("SherpaOnnxOfflineTtsGenerateWithConfig"),
        tts_destroy_audio: opt_sym!("SherpaOnnxDestroyOfflineTtsGeneratedAudio"),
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
            "strict" => (1.8_f32, 0.20_f32),
            "sensitive" => (3.2, 0.065),
            _ => (2.6, 0.11),
        };
        unsafe {
            let mut cfg: KeywordSpotterConfig = std::mem::zeroed();
            cfg.feat_config = FeatureConfig { sample_rate: 16000, feature_dim: 80 };
            cfg.model_config.transducer = OnlineTransducer { encoder: c_enc.as_ptr(), decoder: c_dec.as_ptr(), joiner: c_join.as_ptr() };
            cfg.model_config.tokens = c_tok.as_ptr();
            cfg.model_config.num_threads = 2;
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
                // Slightly below Silero's 0.5 default for laptop/far-field mics while rejecting ambient hum.
                threshold: 0.45,
                min_silence_duration: 0.35,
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

// ---------- offline TTS ----------

pub struct LocalTts {
    api: &'static Api,
    tts: Ptr,
    pub id: String,
}

unsafe impl Send for LocalTts {}

impl LocalTts {
    pub fn new(model_dir: &Path, tts_id: &str) -> Result<Self, String> {
        let api = api(model_dir)?;
        let create_tts = api
            .create_tts
            .ok_or("当前语音运行时不支持本地朗读，请在 设置 → 语音 重新下载本地朗读模型")?;
        if api.destroy_tts.is_none() || api.tts_generate_with_config.is_none() || api.tts_destroy_audio.is_none() {
            return Err("当前语音运行时缺少本地朗读接口，请重新下载本地朗读模型".into());
        }
        let dir = crate::engine::voice::model_root(model_dir, tts_id);
        if !dir.is_dir() {
            return Err("还没有下载本地朗读模型".into());
        }

        let tokens = find_file_recursive(&dir, |n| n == "tokens.txt")
            .ok_or("本地朗读模型缺少 tokens.txt")?;
        let mut fsts: Vec<PathBuf> = Vec::new();
        collect(&dir, &mut |p: &Path| {
            if p.extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("fst")) {
                fsts.push(p.to_path_buf());
            }
        });
        fsts.sort();
        let rule_fsts = if fsts.is_empty() {
            None
        } else {
            Some(fsts.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join(","))
        };

        let threads = std::thread::available_parallelism().map(|n| n.get().clamp(2, 4) as i32).unwrap_or(2);
        let c_cpu = lit("cpu");
        let c_tok = cstr(&tokens)?;
        let c_fsts = rule_fsts.as_deref().map(|s| CString::new(s).map_err(|e| e.to_string())).transpose()?;
        let mut keep: Vec<CString> = Vec::new();

        unsafe {
            let mut cfg: OfflineTtsConfig = std::mem::zeroed();
            cfg.model.num_threads = threads;
            cfg.model.provider = c_cpu.as_ptr();
            cfg.max_num_sentences = 2;
            cfg.silence_scale = 0.2;
            if let Some(ref f) = c_fsts {
                cfg.rule_fsts = f.as_ptr();
            }

            if tts_id.contains("matcha") {
                let acoustic = find_file_recursive(&dir, |n| n == "model-steps-3.onnx")
                    .or_else(|| find_file_recursive(&dir, |n| n.starts_with("model") && n.ends_with(".onnx") && !n.contains("vocos")))
                    .ok_or("Matcha 声学模型文件缺失")?;
                let vocoder = find_file_recursive(&dir, |n| n.starts_with("vocos") && n.ends_with(".onnx"))
                    .ok_or("Matcha 声码器 vocos-16khz-univ.onnx 缺失，请重新下载模型")?;
                let lexicon = find_file_recursive(&dir, |n| n == "lexicon.txt")
                    .ok_or("Matcha 词典 lexicon.txt 缺失")?;
                let bilingual_lex = build_matcha_bilingual_lexicon(&dir, &lexicon, &tokens)?;
                let (c_ac, c_voc, c_lex) = (cstr(&acoustic)?, cstr(&vocoder)?, cstr(&bilingual_lex)?);
                cfg.model.matcha.acoustic_model = c_ac.as_ptr();
                cfg.model.matcha.vocoder = c_voc.as_ptr();
                cfg.model.matcha.tokens = c_tok.as_ptr();
                cfg.model.matcha.lexicon = c_lex.as_ptr();
                cfg.model.matcha.noise_scale = 0.667;
                cfg.model.matcha.length_scale = 1.0;
                keep.extend([c_ac, c_voc, c_lex]);
            } else {
                let model = if tts_id.contains("fp32") {
                    find_file_recursive(&dir, |n| n == "model.onnx")
                        .or_else(|| find_file_recursive(&dir, |n| n == "model.int8.onnx"))
                } else {
                    find_file_recursive(&dir, |n| n == "model.int8.onnx")
                        .or_else(|| find_file_recursive(&dir, |n| n == "model.onnx"))
                }
                .ok_or("Kokoro 模型文件缺失")?;
                let voices = find_file_recursive(&dir, |n| n == "voices.bin")
                    .ok_or("Kokoro 音色库 voices.bin 缺失")?;
                let mut lexs: Vec<PathBuf> = Vec::new();
                collect(&dir, &mut |p: &Path| {
                    if p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.starts_with("lexicon") && n.ends_with(".txt"))
                    {
                        lexs.push(p.to_path_buf());
                    }
                });
                lexs.sort();
                let lex_joined = lexs.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join(",");
                let (c_mod, c_voi) = (cstr(&model)?, cstr(&voices)?);
                cfg.model.kokoro.model = c_mod.as_ptr();
                cfg.model.kokoro.voices = c_voi.as_ptr();
                cfg.model.kokoro.tokens = c_tok.as_ptr();
                if !lex_joined.is_empty() {
                    let c_lex = CString::new(lex_joined).map_err(|e| e.to_string())?;
                    cfg.model.kokoro.lexicon = c_lex.as_ptr();
                    keep.push(c_lex);
                }
                cfg.model.kokoro.length_scale = 1.0;
                keep.extend([c_mod, c_voi]);
            }

            let tts = create_tts(&cfg);
            drop(keep);
            if tts.is_null() {
                return Err("本地朗读模型加载失败，请重新下载一次".into());
            }
            Ok(Self { api, tts, id: tts_id.to_string() })
        }
    }

    pub fn synthesize(&self, text: &str, sid: i32, speed: f32) -> Result<(Vec<i16>, u32), String> {
        let gen_fn = self.api.tts_generate_with_config.ok_or("缺少本地朗读合成函数")?;
        let free_fn = self.api.tts_destroy_audio.ok_or("缺少本地朗读释放函数")?;
        let c_text = CString::new(text).map_err(|e| e.to_string())?;
        unsafe {
            let mut gcfg: GenerationConfig = std::mem::zeroed();
            gcfg.silence_scale = 0.2;
            gcfg.speed = speed;
            gcfg.sid = sid;
            let audio = gen_fn(self.tts, c_text.as_ptr(), &gcfg, std::ptr::null(), std::ptr::null_mut());
            if audio.is_null() {
                return Err("本地朗读合成返回空".into());
            }
            let n = (*audio).n.max(0) as usize;
            let sr = (*audio).sample_rate.max(8000) as u32;
            let pcm = if n == 0 || (*audio).samples.is_null() {
                Vec::new()
            } else {
                let slice = std::slice::from_raw_parts((*audio).samples, n);
                slice.iter().map(|&x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
            };
            free_fn(audio);
            if pcm.is_empty() {
                return Err("本地朗读合成音频为空".into());
            }
            Ok((pcm, sr))
        }
    }
}

impl Drop for LocalTts {
    fn drop(&mut self) {
        if let Some(destroy) = self.api.destroy_tts {
            unsafe { destroy(self.tts) }
        }
    }
}

/// Builds a combined Chinese + English lexicon for Matcha (`sherpa-onnx v2.0.3` ignores
/// `espeak-ng-data`, so English words need explicit entries matching `tokens.txt`).
fn build_matcha_bilingual_lexicon(
    dir: &Path,
    base_lexicon: &Path,
    tokens_path: &Path,
) -> Result<PathBuf, String> {
    use std::collections::HashSet;
    use std::io::Write as _;

    let en_lex = find_file_recursive(dir, |n| n == "lexicon-en-us.txt");
    let out_path = base_lexicon.parent().unwrap_or(dir).join("lexicon-zh-en.txt");

    let stale = if !out_path.is_file() {
        true
    } else {
        let out_m = std::fs::metadata(&out_path).and_then(|m| m.modified()).ok();
        let base_m = std::fs::metadata(base_lexicon).and_then(|m| m.modified()).ok();
        let en_m = en_lex.as_deref().and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        match (out_m, base_m, en_m) {
            (Some(om), Some(bm), Some(em)) => bm > om || em > om,
            (Some(om), Some(bm), None) => bm > om,
            _ => true,
        }
    };
    if !stale {
        return Ok(out_path);
    }

    let tok_raw = std::fs::read_to_string(tokens_path).map_err(|e| format!("读取 tokens.txt 失败：{e}"))?;
    let tokens: HashSet<String> = tok_raw
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect();
    let base_raw = std::fs::read_to_string(base_lexicon).map_err(|e| format!("读取 lexicon.txt 失败：{e}"))?;

    let mut out = String::with_capacity(base_raw.len() + if en_lex.is_some() { 4_500_000 } else { 1024 });
    out.push_str(&base_raw);
    if !out.ends_with('\n') {
        out.push('\n');
    }

    let mut seen_en = HashSet::new();
    if let Some(en_path) = en_lex {
        if let Ok(en_raw) = std::fs::read_to_string(&en_path) {
            for line in en_raw.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let Some((word, phones_raw)) = t.split_once("||") else {
                    continue;
                };
                let w = word.trim().to_ascii_lowercase();
                if w.is_empty() || w.contains(' ') || !seen_en.insert(w.clone()) {
                    continue;
                }
                let mut mapped = Vec::new();
                for p in phones_raw.split_whitespace() {
                    if tokens.contains(p) {
                        mapped.push(p.to_string());
                    } else {
                        for ch in p.chars() {
                            let s = ch.to_string();
                            if tokens.contains(&s) {
                                mapped.push(s);
                            }
                        }
                    }
                }
                if !mapped.is_empty() {
                    out.push_str(&w);
                    for tok in mapped {
                        out.push(' ');
                        out.push_str(&tok);
                    }
                    out.push('\n');
                }
            }
        }
    }

    // Ensure common tech terms like "glimpse" work even before lexicon-en-us.txt is present.
    let builtins = [
        ("glimpse", &["ɡ", "l", "ɪ", "m", "p", "s"][..]),
        ("ai", &["ˈ", "e", "ɪ", "a", "ɪ"][..]),
        ("api", &["ˈ", "e", "ɪ", "p", "iː", "a", "ɪ"][..]),
        ("tts", &["t", "iː", "t", "iː", "ɛ", "s"][..]),
        ("ui", &["j", "uː", "a", "ɪ"][..]),
    ];
    for (w, raw_toks) in builtins {
        if !seen_en.insert(w.to_string()) {
            continue;
        }
        let valid: Vec<&str> = raw_toks.iter().copied().filter(|t| tokens.contains(*t)).collect();
        if !valid.is_empty() {
            out.push_str(w);
            for t in valid {
                out.push(' ');
                out.push_str(t);
            }
            out.push('\n');
        }
    }

    let tmp_path = out_path.with_extension("txt.tmp");
    {
        let mut f = std::fs::File::create(&tmp_path).map_err(|e| format!("写入双语词典失败：{e}"))?;
        f.write_all(out.as_bytes()).map_err(|e| format!("写入双语词典失败：{e}"))?;
    }
    let _ = std::fs::rename(&tmp_path, &out_path);
    Ok(out_path)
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

    #[test]
    #[ignore]
    fn local_matcha_pronounces_english_and_chinese() {
        let model_dir = PathBuf::from(r"D:\GlimpseModels");
        let tts = LocalTts::new(&model_dir, "tts-matcha-zh-en").expect("LocalTts load failed");
        let (zh_only, sr1) = tts.synthesize("你好，我是，随时帮你。", 0, 1.0).unwrap();
        let (mixed, sr2) = tts.synthesize("你好，我是 Glimpse，随时帮你。", 0, 1.0).unwrap();
        println!("zh_only={} ({}Hz), mixed={} ({}Hz)", zh_only.len(), sr1, mixed.len(), sr2);
        assert!(mixed.len() > zh_only.len() + 2000, "English word Glimpse was not synthesized");
    }

    #[test]
    #[ignore]
    fn local_kokoro_pronounces_english_and_chinese() {
        let model_dir = PathBuf::from(r"D:\GlimpseModels");
        let tts = LocalTts::new(&model_dir, "tts-kokoro-zh-en").expect("Kokoro LocalTts load failed");
        let (pcm, sr) = tts.synthesize("你好，我是 Glimpse，随时帮你。", 0, 1.0).unwrap();
        println!("kokoro pcm={} ({}Hz)", pcm.len(), sr);
        assert_eq!(sr, 24000);
        assert!(pcm.len() > 20_000);
    }

    fn read_pcm16_wav(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).unwrap();
        let mut i = 12;
        while i + 8 <= bytes.len() {
            let id = &bytes[i..i + 4];
            let sz = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
            let data_start = i + 8;
            if id == b"data" {
                let end = (data_start + sz).min(bytes.len());
                return bytes[data_start..end]
                    .chunks_exact(2)
                    .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                    .collect();
            }
            i = data_start + sz + (sz % 2);
        }
        panic!("no data chunk in {}", path.display());
    }

    #[test]
    #[ignore]
    fn kws_detects_sample_wavs_cleanly() {
        let model_dir = PathBuf::from(r"D:\GlimpseModels");
        let kws_dir = crate::engine::voice::model_root(&model_dir, "kws-bilingual-std");
        let kw_file = find_file_recursive(&kws_dir, |n| n == "keywords.txt").expect("test_wavs/keywords.txt");
        let en0 = find_file_recursive(&kws_dir, |n| n == "en_0.wav").expect("en_0.wav");
        let zh0 = find_file_recursive(&kws_dir, |n| n == "zh_0.wav").expect("zh_0.wav");
        let zh1 = find_file_recursive(&kws_dir, |n| n == "zh_1.wav").expect("zh_1.wav");
        let zh3 = find_file_recursive(&kws_dir, |n| n == "zh_3.wav").expect("zh_3.wav");
        let zh4 = find_file_recursive(&kws_dir, |n| n == "zh_4.wav").expect("zh_4.wav");

        let mut spotter = KeywordSpotter::new(&model_dir, &kws_dir, &kw_file, "sensitive").unwrap();
        let mut total_audio_s = 0.0_f32;
        let t0 = std::time::Instant::now();
        for wav in [&en0, &zh3, &zh4] {
            spotter.reset();
            let mut samples = read_pcm16_wav(wav);
            samples.extend(std::iter::repeat(0.0_f32).take(8000));
            total_audio_s += samples.len() as f32 / 16000.0;
            let hit = samples.chunks(800).find_map(|c| spotter.feed(c));
            println!("positive {} -> {:?}", wav.file_name().unwrap().to_string_lossy(), hit);
            assert!(hit.is_some(), "expected wake hit on {}", wav.display());
        }
        for wav in [&zh0, &zh1] {
            spotter.reset();
            let samples = read_pcm16_wav(wav);
            total_audio_s += samples.len() as f32 / 16000.0;
            let hit = samples.chunks(800).find_map(|c| spotter.feed(c));
            println!("negative {} -> {:?}", wav.file_name().unwrap().to_string_lossy(), hit);
            assert!(hit.is_none(), "unexpected false wake hit on {}: {hit:?}", wav.display());
        }
        let rtf = t0.elapsed().as_secs_f32() / total_audio_s.max(0.1);
        println!("kws sample rtf={rtf:.3}");
        assert!(rtf < 0.5, "KWS decode too slow: rtf={rtf}");
    }

    #[test]
    #[ignore]
    fn vad_detects_speech_and_ignores_silence() {
        let model_dir = PathBuf::from(r"D:\GlimpseModels");
        let silero = model_dir.join("vad").join("silero_vad.onnx");
        let kws_dir = crate::engine::voice::model_root(&model_dir, "kws-bilingual-std");
        let zh0 = find_file_recursive(&kws_dir, |n| n == "zh_0.wav").expect("zh_0.wav");
        let mut audio = read_pcm16_wav(&zh0);
        audio.extend(std::iter::repeat(0.002_f32).take(16000 * 2));

        let mut vad = Vad::new(&model_dir, &silero).unwrap();
        let hum: Vec<f32> = (0..VAD_WINDOW * 8).map(|i| 0.008 * ((i as f32 * 0.05).sin())).collect();
        for w in hum.chunks_exact(VAD_WINDOW) {
            assert!(!vad.speaking(w), "ambient hum triggered VAD");
        }
        vad.reset();

        let (mut first, mut last) = (None, 0);
        for (i, w) in audio.chunks_exact(VAD_WINDOW).enumerate() {
            if vad.speaking(w) {
                first.get_or_insert(i * VAD_WINDOW);
                last = i * VAD_WINDOW;
            }
        }
        println!("vad speech from {:?} to {} of {}", first, last, audio.len());
        assert!(first.is_some());
        assert!(last < audio.len() - 16000, "VAD stayed latched into trailing silence");
    }
}
