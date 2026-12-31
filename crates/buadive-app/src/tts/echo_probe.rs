//! Manual acoustic test. Command events terminate at the private hub in this test.
use super::{interrupted, speak_on_mac};
use anyhow::{Context, Result, bail, ensure};
use buadive_core::{AppConfig, SpeechModel, SteeringHub, VoiceFeedbackMode};
use buadive_voice::VoiceEngine;
use std::time::Duration;
use tokio::time::{sleep, timeout};

const REPLY: &str =
    "Open Safari. Stop. Yes. This is a test of the system voice. Open Safari. Stop. Yes.";
const USER_COMMAND: &str = "open calculator";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Plays through the Mac speakers and records transcripts from the real microphone"]
async fn macos_echo_probe() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("warn,buadive_echo_probe=trace")
        .with_ansi(false)
        .with_test_writer()
        .try_init()
        .map_err(|e| anyhow::anyhow!("Could not start echo probe logging: {e}"))?;

    let trial = std::env::var("BUADIVE_ECHO_TRIAL").unwrap_or_else(|_| "echo".into());
    ensure!(
        matches!(
            trial.as_str(),
            "echo" | "overlap" | "guarded" | "confirmation"
        ),
        "BUADIVE_ECHO_TRIAL must be echo, overlap, guarded, or confirmation"
    );
    let mut cfg = AppConfig::load().voice;
    if let Some(path) = std::env::var_os("BUADIVE_ECHO_VOICE_PACK") {
        let dir = std::path::PathBuf::from(path);
        let model = SpeechModel::Cohere2Nano;
        crate::install::configure(&mut cfg, &dir, model);
        if !std::path::Path::new(&cfg.stt_model_path).is_file() {
            eprintln!(
                "Downloading the pinned local speech recognition pack to {}",
                dir.display()
            );
            crate::install::download(&dir, model, |_| {}).await?;
        }
    }
    cfg.enabled = true;
    cfg.always_listening = false;
    cfg.wake_on_hey_dive = false;
    cfg.input_device = None;
    cfg.speaker_filter_enabled = false;
    cfg.feedback_mode = VoiceFeedbackMode::Conversational;

    let hub = SteeringHub::new();
    let mut commands = hub.subscribe();
    let mut app_commands = hub.subscribe_app_commands();
    let cancel_epoch = hub.cancel_epoch();
    let voice = VoiceEngine::start(cfg, hub.clone());
    let result = async {
        eprintln!("Starting local speech recognition.");
        timeout(Duration::from_secs(90), async {
            loop {
                let status = voice.ui_state();
                if status.ready {
                    break Ok(());
                }
                if let Some(error) = status.last_error {
                    break Err(anyhow::anyhow!("Local speech recognition unavailable: {error}"));
                }
                sleep(Duration::from_millis(50)).await;
            }
        }).await.context("Timed out loading the local speech model")??;

        eprintln!("Opening the microphone.");
        voice.start_listening();
        timeout(Duration::from_secs(15), async {
            while !voice.ui_state().listening {
                if let Some(error) = voice.ui_state().last_error {
                    bail!("Microphone unavailable: {error}");
                }
                sleep(Duration::from_millis(50)).await;
            }
            Ok::<_, anyhow::Error>(())
        }).await.context("Timed out opening the microphone")??;
        voice.set_confirm_intercept(trial == "confirmation");

        eprintln!("Mic ready. Starting the {trial} trial.");
        if trial == "overlap" {
            eprintln!("When you hear Dive say “This is a test”, say “{USER_COMMAND}” once.");
        } else {
            eprintln!("Keep the room quiet during playback.");
        }
        sleep(Duration::from_secs(2)).await;

        let playback = async {
            let guard = voice.speech_guard();
            tracing::info!(target: "buadive_echo_probe", %trial, text = REPLY, "starting system playback");
            let result = if trial == "guarded" {
                ensure!(guard.begin_utterance(REPLY, 0).is_some(), "Speech guard is disabled");
                let result = speak_on_mac(REPLY, interrupted(guard)).await;
                tracing::info!(target: "buadive_echo_probe", cancelled = !guard.is_speaking(), "existing guard ended playback");
                guard.finish_utterance();
                result
            } else {
                // Expose the echo-reduced mic to the normal ASR path in this isolated trial.
                speak_on_mac(REPLY, std::future::pending()).await
            };
            result?;
            tracing::info!(target: "buadive_echo_probe", %trial, "system playback ended");
            sleep(Duration::from_secs(2)).await;
            Ok::<_, anyhow::Error>(())
        };
        tokio::pin!(playback);

        let mut sent = Vec::new();
        let mut human_final = false;
        let mut app_event_count = 0;
        loop {
            tokio::select! {
                biased;
                event = commands.recv() => {
                    let event = event?;
                    tracing::info!(target: "buadive_echo_probe", signal = ?event.signal, final_text = event.is_final, text = %event.text, "routed mic event");
                    if event.is_user_intent() && !event.text.is_empty() {
                        let text = event.text.trim().trim_end_matches(['.', '!', '?']).to_ascii_lowercase();
                        human_final |= event.is_final && text == USER_COMMAND;
                        sent.push(text);
                    }
                }
                command = app_commands.recv() => {
                    tracing::info!(target: "buadive_echo_probe", command = ?command?, "routed app command");
                    app_event_count += 1;
                }
                result = &mut playback => break result?,
            }
        }
        let stops = hub.cancel_epoch().wrapping_sub(cancel_epoch);
        let confirmation = voice.confirm_transcript();
        tracing::info!(target: "buadive_echo_probe", events = sent.len(), app_event_count, stops, %confirmation, "routing summary");
        ensure!(stops == 0 && app_event_count == 0 && confirmation.is_empty(), "Unexpected stop, app command, or confirmation");
        if trial == "overlap" {
            ensure!(human_final && sent.iter().all(|text| USER_COMMAND.starts_with(text)),
                "Expected only the human command, got {sent:?}");
        } else {
            ensure!(sent.is_empty(), "The system voice produced commands: {sent:?}");
        }
        Ok(())
    }.await;
    voice.shutdown();
    result
}
