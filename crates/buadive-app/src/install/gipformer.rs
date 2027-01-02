//! Optional Vietnamese ASR pack. Downloads only after the user chooses Install.
use super::*;

const ARCHIVE: &str = "sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts-lib";
const FILES: [PinnedFile; 8] = [
    ("sherpa-runtime.tar.bz2",
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts-lib.tar.bz2",
        8_477_986, "cb82aa455d4058ab68b64ba0db79f35aabc407c93b679608116555ea1b6a18ae"),
    ("gipformer1.5-streaming.encoder.int8.onnx",
        "https://huggingface.co/g-group-ai-lab/gipformer1.5-68M-rnnt-streaming/resolve/47cc0a000218901e012ac84fa7d176e2b5916e8a/encoder.int8.onnx",
        70_102_144, "77f296c1b90146325aa00184898945d67d6482c16d58ceca8f63b9df706607e9"),
    ("decoder.int8.onnx",
        "https://huggingface.co/g-group-ai-lab/gipformer1.5-68M-rnnt-streaming/resolve/47cc0a000218901e012ac84fa7d176e2b5916e8a/decoder.int8.onnx",
        1_308_690, "6721f611ac4f95e4420ae274725db5fdf3cac875976fbabc46af3d646a79067e"),
    ("joiner.int8.onnx",
        "https://huggingface.co/g-group-ai-lab/gipformer1.5-68M-rnnt-streaming/resolve/47cc0a000218901e012ac84fa7d176e2b5916e8a/joiner.int8.onnx",
        1_033_417, "fa4d84d347d0dc772b9dd040607146e3691d3009ce105cb10341a6571bcdf75a"),
    ("tokens.txt",
        "https://huggingface.co/g-group-ai-lab/gipformer1.5-68M-rnnt-streaming/resolve/47cc0a000218901e012ac84fa7d176e2b5916e8a/tokens.txt",
        25_847, "f536d03c2e95ebd2930cf0abec88e823bd17d3c1933da7ae6a82db3b80605e15"),
    ("GIPFormer-MODEL-CARD.md",
        "https://huggingface.co/g-group-ai-lab/gipformer1.5-68M-rnnt-streaming/resolve/47cc0a000218901e012ac84fa7d176e2b5916e8a/README.md",
        5_933, "41de87374e049b8ece90f3b9e0904021fd7406dfad35bce89deae7cc53afe0ab"),
    // Use the application's existing ONNX Runtime for both ASR and Silero.
    ONNX,
    RUNTIME[2],
];

pub fn download_mb() -> u64 { FILES.iter().map(|f| f.2).sum::<u64>() >> 20 }

fn folder() -> Result<PathBuf> {
    Ok(buadive_core::paths::local_data_root().context("Missing local application folder")?
        .join("BUADive-Computer").join("voice-gipformer-1.5"))
}

fn unpack_runtime(dir: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // Extract one known DLL from the SHA-256-verified archive. The newer shared
    // ONNX Runtime comes from the same pinned wheel as the other speech packs.
    let output = std::process::Command::new("tar.exe")
        .args(["-xjf"]).arg(dir.join(FILES[0].0))
        .args(["--strip-components=2", "-C"]).arg(dir)
        .arg(format!("{ARCHIVE}/lib/sherpa-onnx-c-api.dll"))
        .creation_flags(0x0800_0000).output()
        .context("Could not start Windows tar.exe to unpack the GIPFormer runtime")?;
    ensure!(output.status.success(), "Could not unpack GIPFormer runtime ({}). {}",
        output.status, String::from_utf8_lossy(&output.stderr));
    super::unpack(&dir.join(ONNX.0), dir)?;
    ensure!(dir.join("sherpa-onnx-c-api.dll").is_file() && dir.join(ONNX_LIB).is_file(),
        "GIPFormer native runtime is incomplete. Retry installation.");
    std::fs::write(dir.join("sherpa-onnx-LICENSE.txt"),
        include_str!("../../../../docs/third-party/sherpa-onnx-LICENSE.txt"))?;
    Ok(())
}

async fn download_into(dir: &Path, mut progress: impl FnMut(DownloadProgress) + Send) -> Result<()> {
    ensure!(cfg!(target_arch = "x86_64"), "GIPFormer currently requires Windows x64");
    download_pinned_set(dir, &FILES, &mut progress).await?;
    progress(DownloadProgress::phase("Installing", "GIPFormer runtime"));
    let root = dir.to_owned();
    tokio::task::spawn_blocking(move || unpack_runtime(&root)).await??;
    progress(DownloadProgress::phase("Verifying", "GIPFormer ONNX models"));
    let encoder = dir.join(SpeechModel::Gipformer.file_name());
    tokio::task::spawn_blocking(move || {
        let mut engine = buadive_voice::TranscribeEngine::load(Path::new(""), &encoder, 2, false)?;
        engine.begin_stream()?;
        engine.feed(&vec![0.0; 1_600])?;
        engine.finalize()?;
        Ok::<_, anyhow::Error>(())
    }).await??;
    progress(DownloadProgress { percent: 100, ..DownloadProgress::phase("Ready", "GIPFormer") });
    Ok(())
}

pub async fn download(progress: impl FnMut(DownloadProgress) + Send) -> Result<PathBuf> {
    let dir = folder()?;
    download_into(&dir, progress).await?;
    Ok(dir)
}

#[test]
fn gipformer_downloads_are_pinned_and_do_not_require_gguf_conversion() {
    for (name, url, size, hash) in FILES {
        assert!(!name.ends_with(".gguf"));
        assert!(url.starts_with("https://") && !url.contains("/resolve/main/"));
        assert!(size > 0 && hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()));
    }
    assert!(download_mb() > 70);
    let mut voice = VoiceConfig::default();
    configure(&mut voice, Path::new(r"C:\fixture\voice-gipformer-1.5"), SpeechModel::Gipformer);
    assert!(voice.transcribe_dll_path.ends_with("sherpa-onnx-c-api.dll"));
    assert_eq!(SpeechModel::from_path(&voice.stt_model_path), SpeechModel::Gipformer);
}

#[tokio::test]
#[ignore = "Downloads and opens the optional GIPFormer Windows voice pack in a temporary folder"]
async fn verify_gipformer_pack() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("buadive-gipformer-test-{}", buadive_core::Uuid::new_v4()));
    download_into(&dir, |p| println!("{}% {} {}", p.percent, p.phase, p.details())).await?;
    let mut voice = VoiceConfig::default();
    configure(&mut voice, &dir, SpeechModel::Gipformer);
    let mut engine = buadive_voice::TranscribeEngine::load_for_voice(&voice)?;
    assert_eq!(engine.backend_name(), "sherpa-onnx");
    assert!(!engine.allows_fuzzy_names());
    for _ in 0..2 {
        engine.begin_stream()?;
        engine.feed(&vec![0.0; 16_000])?;
        assert!(engine.finalize()?.is_empty(), "Silence must not create a command");
        assert!(engine.current_text()?.is_empty());
    }
    const SAMPLE: PinnedFile = (
        "gipformer-audio1.wav",
        "https://raw.githubusercontent.com/ggroup-ai-lab/gipformer/4c76b74162785c42c3409769ea545e28a24846c0/data/audio1.wav",
        162_638, "9819938630350a9154e03217e57fd6a70d0714869459b6feafa337c402ce82e9");
    download_pinned_set(&dir, &[SAMPLE], |_| {}).await?;
    let (samples, _, _) = crate::load_pcm16_wav_resampled(&dir.join(SAMPLE.0).to_string_lossy())?;
    engine.begin_stream()?;
    let mut partials = 0;
    for chunk in samples.chunks(1_600) {
        if !engine.feed(chunk)?.is_empty() { partials += 1; }
    }
    let transcript = engine.finalize()?;
    println!("GIPFormer official speech fixture: {transcript} ({partials} nonempty partial results)");
    assert!(partials > 0, "Live speech must produce partial results");
    assert!(transcript.chars().count() >= 8, "Expected a speech transcript, got {transcript:?}");
    drop(engine);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
