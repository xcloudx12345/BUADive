//! GIPFormer 1.5 streaming transducer, using the pinned sherpa-onnx 2.0.4 C ABI.
//! ABI declarations follow k2-fsa/sherpa-onnx v2.0.4 (Apache-2.0).
use anyhow::{Context, Result, ensure};
use libloading::Library;
use std::{ffi::{CStr, CString, c_char, c_void}, path::Path, ptr};

pub(crate) const RUNTIME_VERSION: &str = "2.0.4";

#[repr(C)]
#[derive(Clone, Copy)]
struct ModelConfig {
    transducer: [*const c_char; 3],
    paraformer: [*const c_char; 2],
    zipformer2_ctc: *const c_char,
    tokens: *const c_char,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    tokens_buf: *const u8,
    tokens_buf_size: i32,
    nemo_ctc: *const c_char,
    tone_ctc: *const c_char,
    kaldi_model_dir: *const c_char,
}

#[repr(C)]
struct RecognizerConfig {
    features: [i32; 2],
    model: ModelConfig,
    decoding_method: *const c_char,
    max_active_paths: i32,
    enable_endpoint: i32,
    trailing_silence_1: f32,
    trailing_silence_2: f32,
    min_utterance: f32,
    hotwords_file: *const c_char,
    hotwords_score: f32,
    ctc_graph: *const c_char,
    ctc_max_active: i32,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: f32,
    hotwords_buf: *const u8,
    hotwords_buf_size: i32,
    homophone_replacer: [*const c_char; 3],
}

type Handle = *const c_void;
type Create = unsafe extern "C" fn(*const RecognizerConfig) -> Handle;
type Destroy = unsafe extern "C" fn(Handle);
type CreateStream = unsafe extern "C" fn(Handle) -> Handle;
type Accept = unsafe extern "C" fn(Handle, i32, *const f32, i32);
type Ready = unsafe extern "C" fn(Handle, Handle) -> i32;
type Decode = unsafe extern "C" fn(Handle, Handle);
type GetText = unsafe extern "C" fn(Handle, Handle) -> *const c_char;
type FreeText = unsafe extern "C" fn(*const c_char);

struct Api {
    create: Create,
    destroy: Destroy,
    create_stream: CreateStream,
    destroy_stream: Destroy,
    accept: Accept,
    ready: Ready,
    decode: Decode,
    text: GetText,
    free_text: FreeText,
    finish: Destroy,
    _library: Library,
}

impl Api {
    fn load(path: &Path) -> Result<Self> {
        // Search this verified runtime's directory for dependencies without changing process PATH.
        let library: Library = unsafe {
            libloading::os::windows::Library::load_with_flags(path, 0x0000_0100 | 0x0000_1000)
        }.with_context(|| format!("Could not load GIPFormer runtime at {}. Reinstall its voice pack.", path.display()))?.into();
        unsafe {
            let version: unsafe extern "C" fn() -> *const c_char = *library.get(b"SherpaOnnxGetVersionStr\0")?;
            let value = version();
            ensure!(!value.is_null(), "GIPFormer runtime did not report its version");
            let value = CStr::from_ptr(value).to_str()?;
            ensure!(value.trim_start_matches('v') == RUNTIME_VERSION,
                "GIPFormer needs sherpa-onnx {RUNTIME_VERSION}, found {value}. Reinstall its voice pack.");
            Ok(Self {
                create: *library.get(b"SherpaOnnxCreateOnlineRecognizer\0")?,
                destroy: *library.get(b"SherpaOnnxDestroyOnlineRecognizer\0")?,
                create_stream: *library.get(b"SherpaOnnxCreateOnlineStream\0")?,
                destroy_stream: *library.get(b"SherpaOnnxDestroyOnlineStream\0")?,
                accept: *library.get(b"SherpaOnnxOnlineStreamAcceptWaveform\0")?,
                ready: *library.get(b"SherpaOnnxIsOnlineStreamReady\0")?,
                decode: *library.get(b"SherpaOnnxDecodeOnlineStream\0")?,
                text: *library.get(b"SherpaOnnxGetOnlineStreamResultAsJson\0")?,
                free_text: *library.get(b"SherpaOnnxDestroyOnlineStreamResultJson\0")?,
                finish: *library.get(b"SherpaOnnxOnlineStreamInputFinished\0")?,
                _library: library,
            })
        }
    }
}

pub(crate) struct GipformerEngine {
    recognizer: Handle,
    stream: Handle,
    api: Api,
}

// The voice worker exclusively owns the recognizer and its stream.
unsafe impl Send for GipformerEngine {}

impl GipformerEngine {
    pub(crate) fn load(encoder: &Path, threads: i32) -> Result<Self> {
        ensure!(cfg!(target_arch = "x86_64"), "The GIPFormer voice pack requires Windows x64");
        let root = encoder.parent().context("GIPFormer model has no parent directory")?;
        let paths = [encoder.to_owned(), root.join("decoder.int8.onnx"), root.join("joiner.int8.onnx"), root.join("tokens.txt")];
        for path in &paths { ensure!(path.is_file(), "GIPFormer file missing at {}. Install its voice pack.", path.display()); }
        let paths = paths.iter().map(|p| CString::new(p.to_string_lossy().as_bytes())).collect::<std::result::Result<Vec<_>, _>>()?;
        let api = Api::load(&root.join("sherpa-onnx-c-api.dll"))?;
        // All optional C API pointers may be null. Creation copies the path strings.
        let mut config: RecognizerConfig = unsafe { std::mem::zeroed() };
        config.features = [16_000, 80];
        config.model.transducer = [paths[0].as_ptr(), paths[1].as_ptr(), paths[2].as_ptr()];
        config.model.tokens = paths[3].as_ptr();
        config.model.num_threads = threads.clamp(1, 16);
        config.model.provider = c"cpu".as_ptr();
        config.decoding_method = c"greedy_search".as_ptr();
        config.max_active_paths = 4;
        // The existing Silero/VAD pipeline owns sentence boundaries.
        config.enable_endpoint = 0;
        let recognizer = unsafe { (api.create)(&config) };
        ensure!(!recognizer.is_null(), "GIPFormer could not open its ONNX models. Reinstall the voice pack and check available memory.");
        Ok(Self { recognizer, stream: ptr::null(), api })
    }

    pub(crate) fn begin_stream(&mut self) -> Result<()> {
        self.reset();
        self.stream = unsafe { (self.api.create_stream)(self.recognizer) };
        ensure!(!self.stream.is_null(), "GIPFormer could not create an audio stream");
        Ok(())
    }

    pub(crate) fn feed(&mut self, samples: &[f32]) -> Result<String> {
        if self.stream.is_null() { self.begin_stream()?; }
        ensure!(samples.len() <= i32::MAX as usize, "GIPFormer audio chunk is too large");
        if !samples.is_empty() {
            unsafe { (self.api.accept)(self.stream, 16_000, samples.as_ptr(), samples.len() as i32); }
            self.decode();
        }
        self.current_text()
    }

    fn decode(&self) {
        unsafe {
            while (self.api.ready)(self.recognizer, self.stream) != 0 {
                (self.api.decode)(self.recognizer, self.stream);
            }
        }
    }

    pub(crate) fn current_text(&self) -> Result<String> {
        if self.stream.is_null() { return Ok(String::new()); }
        let json = unsafe { (self.api.text)(self.recognizer, self.stream) };
        ensure!(!json.is_null(), "GIPFormer returned no recognition result");
        let text = unsafe { CStr::from_ptr(json).to_bytes().to_owned() };
        unsafe { (self.api.free_text)(json); }
        let result: serde_json::Value = serde_json::from_slice(&text).context("GIPFormer returned an invalid recognition result")?;
        Ok(result["text"].as_str().context("GIPFormer result has no text")?.trim().to_owned())
    }

    pub(crate) fn finalize(&mut self) -> Result<String> {
        if self.stream.is_null() { return Ok(String::new()); }
        // The streaming encoder needs one second of tail audio to retain the last words.
        let tail = vec![0.0f32; 16_000];
        unsafe {
            (self.api.accept)(self.stream, 16_000, tail.as_ptr(), tail.len() as i32);
            (self.api.finish)(self.stream);
        }
        self.decode();
        let result = self.current_text();
        self.reset();
        result
    }

    pub(crate) fn reset(&mut self) {
        if !self.stream.is_null() {
            unsafe { (self.api.destroy_stream)(self.stream); }
            self.stream = ptr::null();
        }
    }
}

impl Drop for GipformerEngine {
    fn drop(&mut self) {
        self.reset();
        unsafe { (self.api.destroy)(self.recognizer); }
    }
}

#[test]
fn missing_pack_fails_before_loading_any_native_library() {
    let path = std::env::temp_dir().join(buadive_core::Uuid::new_v4().to_string())
        .join(buadive_core::SpeechModel::Gipformer.file_name());
    let error = GipformerEngine::load(&path, 4).err().unwrap().to_string();
    assert!(error.contains("GIPFormer file missing"), "{error}");
}
