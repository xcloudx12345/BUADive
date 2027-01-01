mod app_control;
mod dependencies;
mod i18n;
mod updates;
mod package;
mod art;
mod confirm;
mod connect;
mod install;
#[cfg(any(target_os = "macos", all(windows, target_arch = "x86_64")))]
mod tts;
mod companion;
mod instance;
mod mcp;
mod notch;
mod startup;
#[cfg(target_os = "linux")]
mod voice_route;

use anyhow::Result;
use buadive_agent::{
    run_dive_arena, run_sandbox_deterministic_tests, run_sandbox_window_process, run_test_case,
    AgentHarness, TestMode, ToolExecutor,
};
use buadive_core::{
    AppConfig, NetworkMonitor, ProviderKind, ReasoningEffort, SteerEvent, SteerSignal, SteeringHub,
    TraceStore,
};
use buadive_cursor::{AppCatalog, CursorAnimator};
use buadive_providers::{probe_all_providers, ProviderEngine};
use buadive_uia::{UiaEngine, UiaEventWatcher};
use buadive_voice::{TranscribeEngine, VoiceEngine};
use clap::{Parser, Subcommand};
use parking_lot::RwLock;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "buadive",
    version,
    about = "BUA Dive: Ultra-fast pure-Rust computer-use agent"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Control the running companion from a Linux desktop shortcut
    #[cfg(target_os = "linux")]
    Control {
        #[arg(value_parser = ["toggle-mic", "lens", "stop"])]
        action: String,
    },
    /// Launch Dynamic Notch + Full Companion Observability App (default)
    Gui {
        /// Start silently in the system tray with Dynamic Notch active (used for login startup)
        #[arg(long)]
        background: bool,
    },
    /// Run a live desktop task and print the full observability trace + timings
    Run {
        goal: String,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        /// Request Codex Fast mode for this run. May use more credits.
        #[arg(long)]
        fast: bool,
        /// Enable Dive 5 Real-time mode (0 ms cursor glide, steps-first streaming, Effort=Off if unset).
        #[arg(long)]
        realtime: bool,
        /// Enable Tier 0.5 Local Reflex (`Dive-Reflex-0.6B` CPU) before cloud LLM calls.
        #[arg(long)]
        local_reflex: bool,
        #[arg(long)]
        no_cursor: bool,
        /// Simulate a mid-flight 3-word voice steer after N milliseconds
        #[arg(long)]
        steer_after: Option<String>,
        #[arg(long, default_value_t = 1200)]
        steer_delay_ms: u64,
        #[arg(long)]
        trace_out: Option<String>,
    },
    /// Inspect foreground window accessibility DOM + estimated token count
    UiaDump {
        #[arg(long, default_value_t = 60)]
        max_nodes: usize,
    },
    /// Probe all BYOS subscription CLIs and models
    Providers {
        #[arg(long)]
        discover: bool,
    },
    /// Verify local streaming STT (transcribe.cpp + Moonshine Medium / Nemotron GGUF, optional --wav real speech test)
    TestStt {
        #[arg(long)]
        wav: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
    /// Benchmark local sub-1B CPU reflex model (`Dive-Reflex-0.6B`) against the live foreground window
    TestReflex {
        goal: String,
        /// Simulate mid-sentence partial speech instead of a final utterance
        #[arg(long)]
        partial: bool,
    },
    /// Install or benchmark local offline `OneJev-0.8B` multimodal judge (voice aside/nav + visual verification)
    TestOnejev {
        #[arg(default_value = "open youtube and search mrbeast")]
        goal: String,
        /// Download & SHA-256 verify the pinned 751 MB OneJev-0.8B pack if not already installed
        #[arg(long)]
        install: bool,
        /// Run a live 640x360 screenshot verification (`done` / `loading` / `blocker`) in addition to text tests
        #[arg(long)]
        vision: bool,
    },
    /// Probe the default microphone + 16 kHz resampler + VAD levels
    TestMic {
        #[arg(long, default_value_t = 1500)]
        ms: u64,
    },
    /// Run built-in Sandbox & Live Computer benchmark suite
    TestSuite {
        #[arg(long, default_value = "sandbox")]
        mode: String,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        /// Request Codex Fast mode for this run. May use more credits.
        #[arg(long)]
        fast: bool,
    },
    /// Run deterministic Dive Arena replay benchmark suite and optional local Win32 sandbox fixture check
    #[cfg_attr(target_os = "linux", command(about = "Run deterministic Dive Arena replay benchmark suite and optional local desktop sandbox fixture check"))]
    Arena {
        #[arg(long, default_value_t = 15)]
        trials: usize,
        /// Also run the real out-of-process Win32 accessible sandbox fixture suite
        #[cfg_attr(target_os = "linux", arg(help = "Also run the real out-of-process accessible sandbox fixture suite"))]
        #[arg(long)]
        live: bool,
    },
    /// Probe internet reachability & latency to distinguish weak Wi-Fi from slow AI providers
    NetCheck,
    /// Internal: run the out-of-process UIA helper bound to a supervisor job
    UiaHelper,
    /// Internal: run the out-of-process accessible sandbox target window
    SandboxWindow {
        #[arg(long)]
        state_file: String,
    },
    /// Run built-in MCP server (stdio by default, or `--http 127.0.0.1:8787` Streamable HTTP)
    Mcp {
        /// Optional Streamable HTTP bind address (e.g. `127.0.0.1:8787`); omits for stdio
        #[arg(long, num_args = 0..=1, default_missing_value = "127.0.0.1:8787")]
        http: Option<String>,
    },
    /// Register BUA Dive MCP server in Claude Code, Codex, Antigravity, Cursor, or OpenCode
    Connect {
        /// Target client: claude, codex, antigravity, cursor, opencode, or all
        #[arg(default_value = "all")]
        client: String,
        /// Print config updates without writing to disk
        #[arg(long)]
        dry_run: bool,
    },
    /// Generate an offline Ed25519 release signing keypair (keep the private key OFF GitHub!)
    ReleaseKeygen {
        /// Destination file for the PKCS#8 Ed25519 private key (outside the repo)
        #[arg(long)]
        out: String,
    },
    /// Sign a built Windows installer offline with your Ed25519 key to produce `BUA-Dive-Setup.exe.sig`
    SignRelease {
        /// Path to the offline PKCS#8 Ed25519 private key file
        #[arg(long)]
        key: String,
        /// Exact GitHub release tag (e.g. `v3.0.0`)
        #[arg(long)]
        tag: String,
        /// Path to the built installer (`target/release/BUA-Dive-Setup.exe`)
        #[arg(long)]
        file: String,
        /// Optional output path for the `.sig` file (defaults to `<file>.sig`)
        #[arg(long)]
        out: Option<String>,
    },
    /// Render the Rune UI headlessly to a PNG screenshot for visual inspection
    Snap {
        #[arg(long, default_value = "buadive-ui.png")]
        out: String,
        #[arg(long, default_value = "timeline")]
        tab: String,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,winit=warn,eframe=warn,egui_glow=warn".into()),
        )
        .init();

    // Ensure DPI awareness on Windows so UIA rects, BitBlt screenshots, and cursor overlay align 1:1!
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }

    let cli = Cli::parse();
    #[cfg(windows)]
    if cli.command.is_none() {
        let path = std::env::current_exe()?;
        if package::is_setup(&path) {
            let result = package::setup(&path, true);
            if let Err(e) = &result { package::report_error(e); }
            return result;
        }
    }
    #[cfg(windows)]
    if matches!(&cli.command, None | Some(Commands::Gui { .. })) {
        // Explorer creates a private console for console-subsystem executables.
        // Keep CLI output and any terminal the user actually launched from.
        use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
        unsafe {
            if GetConsoleProcessList(&mut [0; 2]) == 1 { let _ = FreeConsole(); }
        }
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    match cli.command.unwrap_or(Commands::Gui { background: false }) {
        #[cfg(target_os = "linux")]
        Commands::Control { action } => notch::control(&action),
        Commands::Gui { background } => run_gui(rt, background),
        Commands::Run {
            goal,
            provider,
            model,
            effort,
            fast,
            realtime,
            local_reflex,
            no_cursor,
            steer_after,
            steer_delay_ms,
            trace_out,
        } => run_desktop_task(&rt, run_cli_task(
            goal,
            provider,
            model,
            effort,
            fast,
            realtime,
            local_reflex,
            no_cursor,
            steer_after,
            steer_delay_ms,
            trace_out,
        )),
        Commands::UiaDump { max_nodes } => rt.block_on(run_uia_dump(max_nodes)),
        Commands::Providers { discover } => rt.block_on(run_providers_probe(discover)),
        Commands::TestStt { wav, model } => run_test_stt(wav, model),
        Commands::TestReflex { goal, partial } => rt.block_on(run_test_reflex(goal, partial)),
        Commands::TestOnejev { goal, install, vision } => {
            rt.block_on(run_test_onejev(goal, install, vision))
        }
        Commands::TestMic { ms } => {
            println!("{}", buadive_voice::probe_microphone(ms)?);
            Ok(())
        }
        Commands::TestSuite {
            mode,
            provider,
            model,
            effort,
            fast,
        } => run_desktop_task(&rt, run_test_suite(
            mode,
            provider,
            model,
            effort,
            fast,
        )),
        Commands::Arena { trials, live } => {
            let report = run_dive_arena(trials);
            println!("{}", report.to_markdown());
            anyhow::ensure!(report.all_gates_passed, "One or more Dive Arena gates failed");
            if live {
                println!("\n## Dive Arena Live {} Sandbox Fixtures\n", if cfg!(target_os = "linux") { "Desktop" } else { "Win32" });
                let uia = UiaEngine::start()?;
                let apps = AppCatalog::new_indexed();
                let exec = ToolExecutor::new(uia, None, apps);
                let harness = AgentHarness::new(
                    ProviderEngine::new(),
                    exec,
                    TraceStore::new(),
                    SteeringHub::new(),
                );
                let cfg = AppConfig::load();
                let results = rt.block_on(run_sandbox_deterministic_tests(&harness, &cfg));
                let mut all_ok = true;
                for r in &results {
                    println!(
                        "- **[{}]** {} ({}ms) — {}",
                        if r.passed { "PASS" } else { "FAIL" },
                        r.name,
                        r.duration_ms,
                        r.details
                    );
                    if !r.passed {
                        all_ok = false;
                    }
                }
                anyhow::ensure!(
                    all_ok,
                    "One or more live {} sandbox fixture tests failed",
                    if cfg!(target_os = "linux") { "desktop" } else { "Win32" }
                );
            }
            Ok(())
        }
        Commands::NetCheck => rt.block_on(async {
            let mon = NetworkMonitor::new();
            let snap = mon.probe(true).await;
            println!("Network status: {:?}", snap.status);
            if let Some(badge) = snap.notch_badge() {
                println!("Notch badge:    {}", badge);
            }
            if let Some(prompt) = snap.user_prompt() {
                println!("User prompt:    {}", prompt);
            }
            Ok(())
        }),
        Commands::UiaHelper => rt.block_on(buadive_uia::run_uia_helper_stdio()),
        Commands::SandboxWindow { state_file } => run_sandbox_window_process(Path::new(&state_file)),
        Commands::Mcp { http } => match http {
            Some(addr) => rt.block_on(mcp::run_http_server(&addr)),
            None => rt.block_on(mcp::run_stdio_server()),
        },
        Commands::Connect { client, dry_run } => connect::run_connect(&client, dry_run),
        Commands::ReleaseKeygen { out } => {
            let pub_hex = updates::generate_signing_keypair(Path::new(&out))?;
            println!("Saved offline Ed25519 private key to {out}");
            println!("Keep that private key OFF GitHub. Embed this public key in builds:");
            println!("BUADIVE_RELEASE_PUBKEY={pub_hex}");
            Ok(())
        }
        Commands::SignRelease { key, tag, file, out } => {
            let (sig_path, sha) = updates::sign_release_file(
                Path::new(&key),
                &tag,
                Path::new(&file),
                out.as_deref().map(Path::new),
            )?;
            println!("Signed {} (sha256: {}) -> {}", file, sha, sig_path.display());
            Ok(())
        }
        Commands::Snap { out, tab } => {
            if tab == "notch" { return notch::preview(&out); }
            if tab == "annotations" { return buadive_cursor::annotate::preview(&out); }
            if tab == "captions" { return buadive_cursor::preview_caption(&out); }
            let t = match tab.to_ascii_lowercase().as_str() {
                "models" => companion::ActiveTab::Models,
                "tests" => companion::ActiveTab::Tests,
                _ => companion::ActiveTab::Timeline,
            };
            companion::render_headless_snap(&out, t, &tab)?;
            println!("Rendered Rune UI snapshot to {}", out);
            Ok(())
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn run_desktop_task(rt: &tokio::runtime::Runtime, task: impl Future<Output = Result<()>>) -> Result<()> {
    rt.block_on(task)
}

/// The main thread draws the overlays, so it has to run its loop while the task works.
#[cfg(target_os = "macos")]
fn run_desktop_task(
    rt: &tokio::runtime::Runtime,
    task: impl Future<Output = Result<()>> + Send + 'static,
) -> Result<()> {
    use objc2_core_foundation::CFRunLoop;
    anyhow::ensure!(buadive_uia::ax::request_access(), "{}", buadive_uia::ax::ACCESS_HELP);
    if !buadive_cursor::screenshot::request_screen_recording() {
        tracing::warn!("Screen Recording is off, so screenshots will fail. Enable it in System Settings > Privacy & Security.");
    }
    let mtm = objc2::MainThreadMarker::new().expect("called from main");
    objc2_app_kit::NSApplication::sharedApplication(mtm)
        .setActivationPolicy(objc2_app_kit::NSApplicationActivationPolicy::Accessory);
    let task = rt.spawn(task);
    let waiter = rt.spawn(async move {
        let result = task.await;
        buadive_cursor::panel::on_main(|_| {
            if let Some(main) = CFRunLoop::main() { main.stop(); }
        });
        result
    });
    CFRunLoop::run();
    rt.block_on(waiter)??
}

fn run_gui(rt: tokio::runtime::Runtime, start_in_background: bool) -> Result<()> {
    let Some(instance) = instance::claim(&AppConfig::config_path()).map(Arc::new) else {
        return Ok(());
    };
    updates::cleanup_stale();
    // Both calls show the system prompt once. The timeline reports a missing permission.
    #[cfg(target_os = "macos")]
    {
        buadive_uia::ax::request_access();
        buadive_cursor::screenshot::request_screen_recording();
    }
    let cfg = Arc::new(RwLock::new(AppConfig::load()));
    let pointer_config = Arc::clone(&cfg);
    let hub = SteeringHub::new().with_point_reader(move |text| {
        if !buadive_core::steer::pointing_question(text) || !pointer_config.try_read()?.pointer_context {
            return None;
        }
        buadive_cursor::lens::user_pointer()
    });
    let traces = TraceStore::new();
    let uia = UiaEngine::start()?;
    let apps = AppCatalog::new_indexed();
    let cursor = CursorAnimator::start(hub.clone(), cfg.read().human_override_enabled).ok();
    let providers = ProviderEngine::new();
    providers.set_startup_notify(|| notch::wake());
    let watcher = UiaEventWatcher::start(
        uia.clone(),
        hub.clone(),
        cfg.read().dom_debounce_ms,
        rt.handle().clone(),
    )
    .ok();
    let mut executor = ToolExecutor::new(uia.clone(), cursor, apps.clone());
    if let Some(ref w) = watcher {
        executor = executor.with_uia_signal(w.change_signal());
    }
    let voice_hub = hub.clone();
    #[cfg(target_os = "linux")]
    let voice_hub = voice_hub
        .with_short_pause(buadive_agent::controller::short_navigation_request)
        .with_early_navigation(buadive_agent::controller::early_navigation_request);
    let voice = VoiceEngine::start(cfg.read().voice.clone(), voice_hub);
    #[cfg(target_os = "macos")]
    let speaker = tts::Speaker::start(&rt, voice.clone(), cfg.read().voice.always_listening);
    #[cfg(target_os = "macos")]
    {
        let speaker = speaker.clone();
        executor = executor.with_action_speech(move |action| speaker.announce(action));
    }
    let confirm_cfg = Arc::clone(&cfg);
    let confirm_voice = voice.clone();
    let confirm_hub = hub.clone();
    let mut harness = AgentHarness::new(providers.clone(), executor, traces, hub.clone())
        .with_confirm_handler(move |action, target, detail| {
            // Respect live config toggle even if flipped mid-run via "Bypass all"
            let (confirm_enabled, ui_lang) = {
                let c = confirm_cfg.read();
                (c.confirm_dialog_enabled, c.ui_language)
            };
            if !confirm_enabled {
                return true;
            }
            match confirm::request_human_confirmation_live_with_lang(
                &confirm::ConfirmRequest {
                    action: action.to_string(),
                    target: target.to_string(),
                    detail: detail.to_string(),
                },
                Some(confirm_voice.clone()),
                Some(confirm_hub.clone()),
                ui_lang,
            ) {
                confirm::ConfirmOutcome::Approved => true,
                confirm::ConfirmOutcome::BypassAll => {
                    let mut c = confirm_cfg.write();
                    c.confirm_dialog_enabled = false;
                    let _ = c.save();
                    true
                }
                confirm::ConfirmOutcome::Denied => false,
            }
        });
    if let Some(ref w) = watcher {
        harness = harness.with_dom_watch_flag(w.active_flag());
        let _guard = rt.enter();
        harness.observer.spawn_event_refresher(uia.clone(), w.change_signal());
    }
    let installed_names: Vec<String> = apps
        .search(None, 200)
        .into_iter()
        .map(|a| a.name)
        .collect();
    voice.corrector().set_installed_apps(installed_names);
    let speech_corrector = voice.corrector().clone();
    harness = harness.with_context_sync(move |title, labels| {
        speech_corrector.set_visible_labels(title, labels);
    });

    // Pre-warm active ACP provider + standby configured session in background for 0ms first-turn setup!
    let warm_cfg = cfg.read().clone();
    let reflex_warm = harness.local_reflex.clone();
    rt.spawn(async move {
        if let Ok(true) = crate::install::migrate_legacy_vision_pack_if_current().await {
            tracing::info!("Promoted verified Dive-Vision-0.8B v2.5 pack to versioned filenames");
        }
        if warm_cfg.local_reflex_enabled && buadive_providers::discover_local_reflex().is_ready() {
            if let Err(e) = reflex_warm.warm_up().await {
                tracing::debug!("Local Reflex background warm-up skipped: {e:#}");
            } else {
                tracing::info!("Local Reflex (Dive-Vision-0.8B v2.5 / Reflex) warm and KV-pinned");
            }
        }
    });
    let providers_warm = providers
        .for_account(warm_cfg.account_id(&warm_cfg.provider))
        .with_cli_isolation(warm_cfg.cli_isolation_enabled());
    rt.spawn(async move {
        let prompt = buadive_agent::harness::standby_system_prompt(&warm_cfg);
        if let Err(e) = providers_warm
            .warm_up_session(
                warm_cfg.provider.clone(),
                &warm_cfg.model,
                warm_cfg.reasoning_effort,
                &prompt,
            )
            .await
        {
            tracing::warn!("Background warm-up for {:?} skipped: {e:#}", warm_cfg.provider);
        } else {
            tracing::info!(
                "Persistent warm session ready for {:?} ({})",
                warm_cfg.provider,
                warm_cfg.model
            );
        }
    });

    // Quiet background network health probe (every 30s when enabled) so weak/offline internet
    // surfaces proactively in Dynamic Notch and Companion App and clears automatically on recovery.
    let net_harness = harness.clone();
    let net_cfg = Arc::clone(&cfg);
    rt.spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let mut last_badge: Option<String> = None;
        loop {
            let mut interval = 30;
            let snapshot_cfg = net_cfg.read().clone();
            if snapshot_cfg.network_health_monitoring {
                let snap = net_harness.refresh_network_status(&snapshot_cfg, false).await;
                if snap.is_offline() { interval = 5; }
                let badge = snap.notch_badge();
                if badge != last_badge {
                    last_badge = badge;
                    notch::wake();
                }
            }
            tokio::time::sleep(Duration::from_secs(interval)).await;
        }
    });

    // One receiver owns both dispatch and steering. Always stay in ONE single continuous session
    // across mute/unmute, Stop/Cancel, >90s idle gaps, or model switches so context is NEVER lost
    // and Recent never splits one session into multiple chats (unless user clicks "New").
    let mut events = hub.subscribe();
    // Speech Stop must release held keys/buttons even if the task is waiting
    // inside a tool and its event receiver is temporarily busy.
    #[cfg(target_os = "linux")]
    {
        let mut stops = hub.subscribe();
        let stop_hub = hub.clone();
        rt.spawn(async move {
            loop {
                match stops.recv().await {
                    Ok(ev) if ev.signal == SteerSignal::Stop && stop_hub.is_cancelled() => {
                        let _ = buadive_cursor::emergency_release_all_inputs();
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    _ => {}
                }
            }
        });
    }
    let runner = harness.clone();
    let settings = Arc::clone(&cfg);
    let new_session_signal = Arc::new(AtomicBool::new(false));
    let new_session_bg = Arc::clone(&new_session_signal);
    #[cfg(all(windows, target_arch = "x86_64"))]
    let speaker = tts::Speaker::start(&rt, voice.clone());
    rt.spawn(async move {
        let mut active_session: Option<buadive_agent::AgentRunOutcome> = None;
        loop {
            let ev = match events.recv().await {
                #[cfg(target_os = "linux")]
                Ok(ev) if ev.queued_epoch.is_some_and(|epoch| epoch != runner.hub.cancel_epoch()) => continue,
                #[cfg(target_os = "macos")]
                Ok(ev) if ev.signal == SteerSignal::Stop => {
                    speaker.stop();
                    continue;
                }
                Ok(ev) if ev.signal == SteerSignal::PrepareSession => {
                    notch::wake();
                    if !runner.status().running {
                        let prep_runner = runner.clone();
                        let prep_cfg = settings.read().clone();
                        tokio::spawn(async move {
                            prep_runner.prepare_for_activation(&prep_cfg).await;
                        });
                    }
                    continue;
                }
                Ok(ev) if ev.signal == SteerSignal::UtteranceEnd || !ev.text_changed => continue,
                Ok(ev) if ev.is_user_intent() => ev,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                _ => continue,
            };
            if runner.status().running { continue; }
            #[cfg(any(target_os = "macos", all(windows, target_arch = "x86_64")))]
            speaker.stop();
            #[cfg(target_os = "macos")]
            tracing::trace!(target: "buadive_echo_probe", signal = ?ev.signal, text = %ev.text, "app accepted command");
            #[cfg(target_os = "linux")]
            {
                let enabled = settings.read().jev_voice_filter;
                if voice_route::skip(&ev, &runner.hub, enabled, buadive_providers::jev::is_aside(&ev.text)).await {
                    continue;
                }
            }
            if new_session_bg.swap(false, std::sync::atomic::Ordering::SeqCst) {
                active_session = None;
            }
            notch::wake();
            let config = settings.read().clone();
            match runner.run_with_events(ev, config, None, active_session.as_ref(), &mut events).await {
                Ok(outcome) => {
                    #[cfg(any(target_os = "macos", all(windows, target_arch = "x86_64")))]
                    {
                        let live = runner.status();
                        if let Some(published_at) = live.output_updated_at.filter(|_| !live.output_quiet) {
                            #[cfg(target_os = "macos")]
                            tracing::trace!(target: "buadive_echo_probe", published_to_queue_ms = published_at.elapsed().as_millis(), "reply queued for read aloud");
                            #[cfg(windows)]
                            let _ = published_at;
                            speaker.read(&live.output_text);
                        }
                    }
                    active_session = Some(outcome);
                    notch::wake();
                }
                Err(e) => {
                    runner.set_status_text(format!("Error: {e:#}"));
                    notch::wake();
                }
            }
        }
    });

    let open_companion = Arc::new(AtomicBool::new(false));
    let quit = Arc::new(AtomicBool::new(false));
    let notch_shared = Arc::new(notch::NotchShared {
        harness: harness.clone(),
        voice: voice.clone(),
        hub: hub.clone(),
        config: Arc::clone(&cfg),
        open_companion: Arc::clone(&open_companion),
        quit: Arc::clone(&quit),
    });
    app_control::spawn(&rt, &hub, voice.clone(), Arc::clone(&cfg), Arc::clone(&open_companion));
    notch::spawn_dynamic_notch(notch_shared)?;

    let harness_shutdown = harness.clone();
    let deps = Arc::new(companion::AppDeps {
        harness,
        voice: voice.clone(),
        hub,
        config: cfg,
        runtime: rt.handle().clone(),
        open_companion_signal: open_companion,
        quit_signal: quit,
        instance: Arc::clone(&instance),
        new_session_signal,
        start_in_background,
    });

    companion::run_rune_companion(deps);
    tracing::info!("Companion exited cleanly; running shutdown and pending update finish");

    notch::release_shortcut();
    instance.release();
    voice.shutdown();
    let _ = rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            harness_shutdown.shutdown_local_reflex().await;
            buadive_providers::jev::shutdown_local().await;
            providers.shutdown_all().await;
        })
        .await
    });
    rt.shutdown_timeout(Duration::from_secs(1));
    let result = updates::finish();
    if let Err(e) = &result {
        tracing::error!("Update finish failed: {e:#}");
        package::report_error(e);
    }
    result
}

fn enable_codex_fast(cfg: &mut AppConfig) -> Result<()> {
    anyhow::ensure!(cfg.provider == ProviderKind::Codex, "--fast requires the Codex provider");
    cfg.codex_fast = true;
    Ok(())
}

async fn run_test_onejev(goal: String, do_install: bool, vision: bool) -> Result<()> {
    let mut status = buadive_providers::discover_onejev();
    println!("OneJev-0.8B status: {}", status.summary());
    if do_install && !status.is_installed() {
        println!(
            "Downloading pinned OneJev-0.8B pack ({} MB) with SHA-256 verification...",
            crate::install::onejev_download_mb()
        );
        let dir = crate::install::download_onejev(|p| {
            println!("  {} · {}% · {}", p.phase, p.percent, p.details());
        })
        .await?;
        println!("Installed OneJev-0.8B into {}", dir.display());
        status = buadive_providers::discover_onejev();
    }
    anyhow::ensure!(
        status.is_ready(),
        "OneJev-0.8B not ready: {} (run with --install or click Install OneJev-0.8B in Settings -> Model)",
        status.summary()
    );
    let t0 = std::time::Instant::now();
    let aside = buadive_providers::jev::is_aside(&goal).await;
    println!(
        "[Text Aside]  {} ms | \"{goal}\" -> is_aside={aside}",
        t0.elapsed().as_millis()
    );
    let t1 = std::time::Instant::now();
    let nav = buadive_providers::jev::navigation(&goal).await;
    println!(
        "[Text Nav]    {} ms | \"{goal}\" -> nav={nav:?}",
        t1.elapsed().as_millis()
    );
    if vision {
        let shot = buadive_cursor::screenshot::capture_screenshot(
            buadive_cursor::screenshot::ScreenResolution::P360,
            buadive_cursor::screenshot::ScreenshotScope::Window,
            &[],
        )?;
        let res = buadive_providers::onejev::shared_onejev()
            .verify_visual_outcome(&goal, "captured live window", &shot.base64_data)
            .await?;
        println!(
            "[Vision P360] {} ms | done={:.2} loading={:.2} blocker={} (conf={:.2})",
            res.elapsed_ms, res.done_prob, res.loading_prob, res.blocker, res.blocker_confidence
        );
    }
    buadive_providers::jev::shutdown_local().await;
    Ok(())
}

async fn run_test_reflex(goal: String, partial: bool) -> Result<()> {
    let status = buadive_providers::discover_local_reflex();
    println!("Local Reflex status: {}", status.summary());
    anyhow::ensure!(
        status.is_ready(),
        "Local Reflex not ready: {}",
        status.summary()
    );
    let uia = UiaEngine::start()?;
    let snap = uia.snapshot_foreground(60).await?;
    let dom = snap.to_compact_prompt(40);
    let client = buadive_providers::LocalReflexClient::new();
    // Warm call #1 (loads model + populates system KV cache)
    let r1 = client.infer(&goal, !partial, &[], &dom).await?;
    println!("[Cold/Load]  {} ms | {} -> {:?}", r1.elapsed_ms, r1.raw_ril, r1.decision);
    // Warm call #2 (measures true pinned-KV CPU turn latency!)
    let r2 = client.infer(&goal, !partial, &[], &dom).await?;
    println!("[Warm CPU]   {} ms | {} -> {:?}", r2.elapsed_ms, r2.raw_ril, r2.decision);
    client.shutdown().await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_cli_task(
    goal: String,
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    fast: bool,
    realtime: bool,
    local_reflex: bool,
    no_cursor: bool,
    steer_after: Option<String>,
    steer_delay_ms: u64,
    trace_out: Option<String>,
) -> Result<()> {
    let mut cfg = AppConfig::load();
    if let Some(p) = provider.and_then(|s| ProviderKind::from_id(&s)) {
        cfg.provider = p;
    }
    if fast {
        enable_codex_fast(&mut cfg)?;
    }
    if realtime {
        cfg.realtime_mode = true;
        cfg.cursor_glide_ms = 0;
        if effort.is_none() {
            cfg.reasoning_effort = ReasoningEffort::None;
        }
    }
    if local_reflex {
        cfg.local_reflex_enabled = true;
    }
    if let Some(m) = model {
        cfg.model = m;
    }
    if let Some(e) = effort.as_deref().and_then(ReasoningEffort::from_str_loose) {
        cfg.reasoning_effort = e;
    }
    if no_cursor {
        cfg.animate_cursor = false;
    }

    let hub = SteeringHub::new();
    let traces = TraceStore::new();
    let uia = UiaEngine::start()?;
    let apps = AppCatalog::new_indexed();
    let cursor = if cfg.animate_cursor {
        CursorAnimator::start(hub.clone(), cfg.human_override_enabled).ok()
    } else {
        None
    };
    let providers = ProviderEngine::new();
    let mut executor = ToolExecutor::new(uia.clone(), cursor, apps);
    let watcher = UiaEventWatcher::start(
        uia,
        hub.clone(),
        cfg.dom_debounce_ms,
        tokio::runtime::Handle::current(),
    )
    .ok();
    if let Some(ref w) = watcher {
        executor = executor.with_uia_signal(w.change_signal());
        w.set_task_active(true);
    }
    let mut harness = AgentHarness::new(providers.clone(), executor, traces.clone(), hub.clone());
    harness.fixed_effort = effort.as_deref().and_then(ReasoningEffort::from_str_loose).is_some();

    let mut events = hub.subscribe();
    let initial_event = if let Some(extra_steer) = steer_after {
        let hub_s = hub.clone();
        let initial_goal = goal.clone();
        let session = 1u64;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(steer_delay_ms)).await;
            let full = if extra_steer
                .trim()
                .to_ascii_lowercase()
                .starts_with(&initial_goal.trim().to_ascii_lowercase())
            {
                extra_steer.trim().to_string()
            } else {
                format!("{} {}", initial_goal.trim(), extra_steer.trim())
            };
            let words = full.split_whitespace().count();
            println!(">>> [SIMULATED 3-WORD MID-FLIGHT STEER @ {}ms]: \"{}\"", steer_delay_ms, full);
            hub_s.send(SteerEvent::voice_final(full, words).in_session(session).in_utterance(1));
        });
        let wc = goal.split_whitespace().count();
        SteerEvent::voice_partial(&goal, &goal, wc).in_session(1).in_utterance(1)
    } else {
        let wc = goal.split_whitespace().count();
        SteerEvent::text_final(&goal, wc)
    };

    println!(
        "=== BUA Dive Run ===\nProvider: {} | Model: {} ({})\nGoal: {}\n",
        cfg.provider.display_name(),
        cfg.model,
        cfg.reasoning_effort.label(),
        goal
    );

    let outcome = harness
        .run_with_events(initial_event, cfg, None, None, &mut events)
        .await?;
    drop(watcher);

    if let Some(run) = traces.get_run(&outcome.run_id) {
        let md = run.to_markdown();
        println!("{}", md);
        if let Some(path) = trace_out {
            std::fs::write(&path, &md)?;
            println!("Saved trace to {}", path);
        }
    }

    providers.shutdown_all().await;
    anyhow::ensure!(outcome.success, "{}", outcome.summary);
    Ok(())
}

async fn run_uia_dump(max_nodes: usize) -> Result<()> {
    let uia = UiaEngine::start()?;
    let snap = uia.snapshot_foreground(max_nodes).await?;
    let compact = snap.to_compact_prompt(max_nodes);
    let est_tokens = (compact.len() as f32 / 4.0).ceil() as usize;
    println!("{}", compact);
    println!(
        "--- Summary: {} chars (~{} tokens), {} nodes, captured in {}ms ---",
        compact.len(),
        est_tokens,
        snap.nodes.len(),
        snap.captured_ms
    );
    Ok(())
}

async fn run_providers_probe(discover: bool) -> Result<()> {
    println!("Probing BYOS subscription CLIs (live_discover={})...", discover);
    let list = probe_all_providers(discover, &[]).await;
    for p in list {
        println!(
            "- {:22} | installed={:<5} | signed_in={:?} | protocol={:<18} | models={:<2} ({}) | {}",
            p.label,
            p.installed,
            p.signed_in,
            p.protocol,
            p.models.len(),
            p.source,
            p.executable_path.as_deref().unwrap_or(&p.login_command)
        );
        if let Some(old) = p.needs_update() {
            println!("    {}", old.message(p.kind.short_name()));
        }
        if discover && p.installed {
            let preview: Vec<&str> = p.models.iter().take(6).map(|m| m.id.as_str()).collect();
            println!("    sample models: {}", preview.join(", "));
        }
    }
    Ok(())
}

fn run_test_stt(wav_path: Option<String>, model_override: Option<String>) -> Result<()> {
    let mut cfg = AppConfig::load();
    if let Some(m) = model_override {
        cfg.voice.stt_model_path = m;
    }
    println!("Loading transcribe.cpp: {}", cfg.voice.transcribe_dll_path);
    println!("Loading STT model:      {}", cfg.voice.stt_model_path);
    let started = std::time::Instant::now();
    let mut eng = TranscribeEngine::load_for_voice(&cfg.voice)?;
    println!(
        "Loaded {} (transcribe.cpp {}) in {}ms! ABI verified OK.",
        eng.model_label(),
        eng.version(),
        started.elapsed().as_millis()
    );

    if let Some(path) = wav_path {
        let (samples_16k, orig_rate, channels) = load_pcm16_wav_resampled(&path)?;
        println!(
            "Streaming WAV '{}' ({}Hz {}ch -> {} samples @ 16kHz, {:.2}s) in 32ms (512-sample) chunks...",
            path,
            orig_rate,
            channels,
            samples_16k.len(),
            samples_16k.len() as f32 / 16000.0
        );
        let mut steerer = buadive_voice::IncrementalWordSteerer::new(cfg.voice.steer_word_stride);
        let mut vad = buadive_voice::VadEngine::load_or_fallback(
            Path::new(&cfg.voice.vad_model_path),
            cfg.voice.vad_silence_ms,
            32,
        );
        println!("VAD engine: {}", vad.label());
        let mut stream_started = false;
        let mut pre_speech: std::collections::VecDeque<Vec<f32>> = std::collections::VecDeque::new();
        let t0 = std::time::Instant::now();
        let mut last = String::new();
        for (idx, chunk) in samples_16k.chunks(512).enumerate() {
            if chunk.len() < 512 {
                break;
            }
            let (voiced, _rms, prob, ended) = vad.process(chunk);
            if !stream_started {
                if voiced {
                    println!("  [@{:>4}ms audio] Silero VAD onset (prob={:.3})", (idx + 1) * 32, prob);
                    eng.begin_stream()?;
                    stream_started = true;
                    let mut lead = Vec::new();
                    while let Some(f) = pre_speech.pop_front() {
                        lead.extend_from_slice(&f);
                    }
                    if !lead.is_empty() {
                        let _ = eng.feed_voiced(&lead, true);
                    }
                } else {
                    if pre_speech.len() >= 12 {
                        pre_speech.pop_front();
                    }
                    pre_speech.push_back(chunk.to_vec());
                    continue;
                }
            }
            let text = eng.feed_voiced(chunk, voiced)?;
            if !text.is_empty() && text != last {
                let audio_ms = (idx + 1) * 32;
                println!("  [@{:>4}ms audio] partial: \"{}\"", audio_ms, text);
                while let buadive_voice::SteerDecision::EmitPartial {
                    full,
                    delta,
                    word_count,
                    is_initial,
                } = steerer.on_partial(&text, false)
                {
                    println!(
                        "  >>> [3-WORD STEER {} | {} words]: full=\"{}\" | new=\"{}\"",
                        if is_initial { "START" } else { "UPDATE" },
                        word_count,
                        full,
                        delta
                    );
                }
                last = text;
            }
            if ended {
                println!("  [@{:>4}ms audio] Silero VAD end-of-speech!", (idx + 1) * 32);
                break;
            }
        }
        let final_txt = if stream_started {
            eng.finalize()?
        } else {
            String::new()
        };
        let chosen = if final_txt.trim().is_empty() {
            last
        } else {
            final_txt
        };
        let dec = steerer.on_final(&chosen);
        println!(
            "Finalized in {}ms wall-clock | FINAL: \"{}\" | STEER: {:?}",
            t0.elapsed().as_millis(),
            chosen,
            dec
        );
        return Ok(());
    }

    eng.begin_stream()?;
    let silence = vec![0.0f32; 1600]; // 100ms @ 16kHz
    let t1 = std::time::Instant::now();
    let partial = eng.feed(&silence)?;
    let feed_ms = t1.elapsed().as_millis();
    let final_txt = eng.finalize()?;
    println!(
        "Streaming feed(100ms PCM) succeeded in {}ms | partial={:?} | final={:?}",
        feed_ms, partial, final_txt
    );
    Ok(())
}

/// Minimal RIFF/WAVE PCM16 loader piped through our exact `Resampler16k` (simulating 10ms WASAPI callbacks).
fn load_pcm16_wav_resampled(path: &str) -> Result<(Vec<f32>, u32, usize)> {
    let data = std::fs::read(path)?;
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        anyhow::bail!("not a valid RIFF/WAVE file: {}", path);
    }
    let mut pos = 12usize;
    let mut sample_rate = 16000u32;
    let mut channels = 1usize;
    let mut bits_per_sample = 16u16;
    let mut pcm_bytes: &[u8] = &[];
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into()?) as usize;
        pos += 8;
        if pos + size > data.len() {
            break;
        }
        if id == b"fmt " && size >= 16 {
            channels = u16::from_le_bytes(data[pos + 2..pos + 4].try_into()?) as usize;
            sample_rate = u32::from_le_bytes(data[pos + 4..pos + 8].try_into()?);
            bits_per_sample = u16::from_le_bytes(data[pos + 14..pos + 16].try_into()?);
        } else if id == b"data" {
            pcm_bytes = &data[pos..pos + size];
            break;
        }
        pos += size + (size % 2);
    }
    if bits_per_sample != 16 || pcm_bytes.is_empty() {
        anyhow::bail!("expected 16-bit PCM WAV (got {} bits)", bits_per_sample);
    }
    let floats: Vec<f32> = pcm_bytes
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect();
    let mut resampler = buadive_voice::Resampler16k::new(sample_rate, channels);
    let callback_elems = ((sample_rate as usize / 100) * channels).max(channels);
    let mut out = Vec::new();
    for chunk in floats.chunks(callback_elems) {
        out.extend(resampler.push_interleaved(chunk));
    }
    Ok((out, sample_rate, channels))
}

async fn run_test_suite(
    mode: String,
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    fast: bool,
) -> Result<()> {
    let mut cfg = AppConfig::load();
    if let Some(p) = provider.and_then(|s| ProviderKind::from_id(&s)) {
        cfg.provider = p;
    }
    if fast {
        enable_codex_fast(&mut cfg)?;
    }
    if let Some(m) = model {
        cfg.model = m;
    }
    if let Some(e) = effort.and_then(|s| ReasoningEffort::from_str_loose(&s)) {
        cfg.reasoning_effort = e;
    }
    let hub = SteeringHub::new();
    let traces = TraceStore::new();
    let uia = UiaEngine::start()?;
    let apps = AppCatalog::new_indexed();
    let cursor = CursorAnimator::start(hub.clone(), false).ok();
    let providers = ProviderEngine::new();
    let executor = ToolExecutor::new(uia, cursor, apps);
    let harness = AgentHarness::new(providers.clone(), executor, traces, hub);

    let mut results = Vec::new();
    if matches!(mode.as_str(), "native" | "sandbox" | "all") {
        results.extend(run_sandbox_deterministic_tests(&harness, &cfg).await);
    }
    if mode == "sandbox" || mode == "all" {
        results.push(
            run_test_case(
                &harness,
                &cfg,
                "Sandbox Agent End-to-End",
                "In the BUADive Sandbox Target window, type 'BUADive' into the edit box, click Submit Query, toggle Enable Turbo, and click Increment Counter, then call done.",
                TestMode::Sandbox,
            )
            .await,
        );
    }
    if mode == "live" || mode == "all" {
        results.push(
            run_test_case(
                &harness,
                &cfg,
                "Live Calculator 12 + 34",
                "Open Calculator and compute 12 + 34, then report the result.",
                TestMode::Live,
            )
            .await,
        );
    }

    println!("\n=== BUA Dive Test Suite Report ({}) ===", cfg.model);
    let mut all_ok = true;
    for r in &results {
        if !r.passed {
            all_ok = false;
        }
        println!(
            "[{}] {} | {:?} | {} steps | {} ms | {}",
            if r.passed { "PASS" } else { "FAIL" },
            r.name,
            r.mode,
            r.steps,
            r.duration_ms,
            r.details
        );
    }
    providers.shutdown_all().await;
    if !all_ok {
        anyhow::bail!("One or more test suite cases failed");
    }
    Ok(())
}
