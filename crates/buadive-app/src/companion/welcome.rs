use super::*;

pub(super) fn speech_label(model: SpeechModel) -> &'static str {
    model.display_name()
}

pub(super) fn speech_help(model: SpeechModel) -> &'static str {
    match model {
        #[cfg(windows)]
        SpeechModel::CohereNanoVi => "AGUSR · Cohere Transcribe 2 Nano · Tiếng Việt + English",
        #[cfg(windows)]
        SpeechModel::QwenAsrVi => "hynt · Qwen3-ASR Enhanced 0.6B · Tiếng Việt + English",
        SpeechModel::Cohere2Nano => "Recommended main model · 14 languages, runs locally",
        SpeechModel::GigaAm => "Russian + English, runs locally",
        SpeechModel::Qwen3Asr => "Indonesian + English, runs locally",
        SpeechModel::WhisperUrdu => "Urdu (Pakistan), runs locally",
        SpeechModel::ParakeetUltra => "Romanian + 24 European languages, runs locally",
        SpeechModel::Moonshine => "Legacy English model (retired — Cohere 2 Nano recommended)",
    }
}

pub(super) fn speech_options(
    s: &CompanionState, k: &Kit, id: &'static str, compact: bool,
    models: impl IntoIterator<Item = SpeechModel>,
) -> El {
    let mut choices = row().key(id).w_full().flex_wrap().gap(6.);
    if compact || s.setup_page.is_some() {
        choices = choices.justify_center();
    }
    for model in models {
        let skin = if model == s.speech_model { ButtonVariant::Contrast } else { ButtonVariant::Neutral };
        choices = choices.child(Button::new(speech_label(model)).help(speech_help(model))
            .control_size(ControlSize::Regular).variant(skin)
            .on_press(move |s: &mut CompanionState| s.choose_speech_model(model))
            .build(k).key(format!("speech-{}", model.languages())));
    }
    choices
}

pub(super) fn welcome(s: &CompanionState, page: usize, k: &Kit, window: (f32, f32)) -> El {
    let content_width = (window.0 - 40.).max(0.);
    let small = window.0 < 620.;
    let wrap = |label: El| if content_width < 810. {
        label.w(content_width).wrap().align(rune::Align::Center)
    } else { label };
    let mut center = col().w_full().grow(1.).center().gap(if small { 10. } else { 14. });
    let heading = |title: &str| wrap(text(title.to_owned())
        .font(if small { inter_style(24., 600.).lh(29.) } else { inter_style(34., 600.).lh(46.) }).color(text_primary()));
    let note = |line: &str| wrap(text(line.to_owned()).font(inter_style(14., 420.).lh(21.)).color(text_muted()));
    let next = |label: &'static str, id: &'static str, page| Button::new(label)
        .control_size(ControlSize::Large).variant(if page == 2 && !s.voice_ui.ready { ButtonVariant::GhostMuted } else { ButtonVariant::Contrast })
        .on_press(move |s: &mut CompanionState| s.setup_page = Some(page)).build(k).key(id);
    match page {
        0 => {
            let t = s.intro_seconds;
            let light = 1. - (1. - (t / 1.25).clamp(0., 1.)).powi(4);
            let write = ((t - 0.16) / 1.18).clamp(0., 1.);
            let fade = ((t - 0.84) / 0.52).clamp(0., 1.);
            center = center.child(crate::art::light(content_width.min(600.), light))
                .child(crate::art::signature(write))
                .child(text("BUA Dive").font(inter_style(if small { 42. } else { 54. }, 610.).lh(62.)).color(text_primary()).opacity(fade))
                .child(note("Speak or type a task. You can step in at any time.").opacity(fade))
                .child(el().h(16.))
                .child(next("Get started", "intro-go", 1));
        }
        1 => {
            center = center.child(crate::art::light(content_width.min(470.), 1.))
                .child(heading("Set up voice input"))
                .child(note("Choose a language for local transcription. You can also continue with text."))
                .child(note("Your chosen model receives commands and screen context."))
                .child(el().h(6.))
                .child(
                    speech_options(s, k, "welcome-speech-model", small, SpeechModel::PRIMARY),
                )
                .child(el().h(6.))
                .child(voice_setup(s, k))
                .child(el().h(8.))
                .child(next(if s.voice_ui.ready { "Continue" } else { "Continue with text" }, "voice-next", 2));
        }
        _ => {
            let mut choices = if small { col() } else { row() }.gap(10.).items_center();
            for provider in s.providers.iter().filter(|p| matches!(p.kind, ProviderKind::Antigravity | ProviderKind::Codex)) {
                choices = choices.child(providers::provider_button(s, provider, k, "welcome"));
            }
            let selected = s.providers.iter().find(|p| p.kind == s.cfg_snapshot.provider && p.installed);
            center = center.child(logo(84.)).child(heading("You’re in control."))
                .child(note(&format!("{} toggles the microphone. {} ends the task.", s.cfg_snapshot.hotkeys.toggle_notch,
                    if s.cfg_snapshot.hide_notch { "Esc" } else { "Stop on the notch" })))
                .child(note("Try saying “Open YouTube” or type a task."))
                .child(el().h(12.))
                .child(note(&format!("{}  ·  {}", s.cfg_snapshot.model_pill_label(),
                    match selected {
                        Some(p) if p.needs_update().is_some() => "Update needed",
                        Some(_) => "Provider detected",
                        None => "Choose one provider to get started",
                    })))
                .child(choices)
                .child(text(s.connection_note.clone().unwrap_or_else(|| welcome_note(&s.providers)))
                    .w(content_width.min(560.)).wrap().align(rune::Align::Center)
                    .font(inter_style(13., 420.).lh(19.)).color(text_muted()))
                .child(row().w_full().flex_wrap().gap(12.).center()
                    .child(Button::new("Choose model").variant(ButtonVariant::Neutral).control_size(ControlSize::Large)
                        .on_press(|s: &mut CompanionState| s.finish_setup(true)).build(k).key("choose-model"))
                    .child(Button::new("Open BUA Dive").variant(ButtonVariant::Contrast).control_size(ControlSize::Large)
                        .on_press(|s: &mut CompanionState| s.finish_setup(false)).build(k).key("finish")));
        }
    }
    if window.1 < 700. || small {
        center = col().grow(1.).shrink().min_h(0.).w_full()
            .scroll(ScrollSpec::default()).clip_rounded(0.).child(center.py(10.));
    }
    let mut dots = row().w_full().h(if small { 40. } else { 68. }).center().gap(6.);
    for i in 0..3 {
        dots = dots.child(el().size(if page == i { 20. } else { 6. }, 6.).radius(3.)
            .fill(if page == i { text_primary() } else { border_strong() }));
    }
    col().w_full().h_full().fill(bg_void())
        .child(row().w_full().h(if small { 48. } else { 68. }).px(24.).justify_between().items_center()
            .child(Button::new("Back").variant(ButtonVariant::GhostMuted).disabled(page == 0)
                .on_press(move |s: &mut CompanionState| s.setup_page = Some(page.saturating_sub(1)))
                .build(k).key("intro-back").opacity(if page == 0 { 0. } else { 1. }))
            .child(Button::new("Skip setup").variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut CompanionState| s.finish_setup(false)).build(k).key("intro-skip")))
        .child(center).child(dots)
}

/// Explains the provider buttons on the welcome screen.
pub(super) fn welcome_note(providers: &[ProviderStatus]) -> String {
    let offered = || providers.iter().filter(|p| matches!(p.kind, ProviderKind::Antigravity | ProviderKind::Codex));
    let updates: Vec<_> = offered()
        .filter_map(|p| Some(p.needs_update()?.message(p.kind.short_name())))
        .collect();
    if !updates.is_empty() {
        updates.join("\n")
    } else if offered().all(|p| p.installed) {
        "Sign in with your own account.".into()
    } else {
        format!("{} Sign in with your own account.", crate::dependencies::INSTALL_NOTE)
    }
}

pub(super) fn speech_model_banner(s: &CompanionState, k: &Kit) -> Option<El> {
    if s.speech_installed && s.installing.is_none() {
        return None;
    }
    let model = s.speech_model.label();
    let content = if let Some(p) = s.installing {
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(
                text(if s.speech_model.vietnamese_enhanced() { format!("Preparing {model} · download and conversion may take several minutes…") } else { format!("Installing {model} · {p}%") })
                    .font(inter_style(12.0, 500.0).lh(15.0))
                    .color(text_primary()),
            )
            .children((!s.speech_model.vietnamese_enhanced()).then(||
                row()
                    .w(160.0)
                    .h(5.0)
                    .radius(2.5)
                    .fill(bg_hover())
                    .child(el().w(1.6 * p as f32).h(5.0).radius(2.5).fill(text_primary()))
            ))
    } else {
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(format!("{model} voice model not installed"))
                            .font(inter_style(12.5, 600.0).lh(16.0))
                            .color(text_primary()),
                    )
                    .child(
                        text(
                            s.setup_error
                                .clone()
                                .unwrap_or_else(|| if s.speech_model.vietnamese_enhanced() {
                                    "Downloads and converts locally. Allow several GB for the model and conversion tools.".into()
                                } else {
                                    format!("{} speech recognition on this computer ({} MB).",
                                        s.speech_model.language_summary(), crate::install::download_mb(s.speech_model, true))
                                }),
                        )
                        .font(inter_style(11.5, 400.0).lh(15.0))
                        .color(text_muted())
                        .truncate(),
                    ),
            )
            .child(
                Button::new(&format!("Install {model}"))
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut CompanionState| s.install_voice())
                    .build(k)
                    .key("banner-install-speech"),
            )
    };

    Some(
        row()
            .key("speech-model-banner")
            .w_full()
            .px(24.0)
            .pt(12.0)
            .child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .radius(10.0)
                    .fill(bg_surface())
                    .border(1.0, border_strong())
                    .child(content),
            ),
    )
}

pub(super) fn startup_notice(provider: &ProviderKind, (width, height): (f32, f32)) -> El {
    let compact = height < 440. || width < 340.;
    let inset = if compact { 10. } else { 18. };
    let title = format!("Starting {} CLI", provider.short_name());
    let mut copy = col().grow(1.).shrink().min_w(0.).gap(2.)
        .child(text(title.clone()).truncate().font(inter_style(13.5, 560.).lh(18.)).color(text_primary()));
    if !compact {
        copy = copy.child(text("The first launch can take a few seconds.")
            .truncate().font(inter_style(12.5, 430.).lh(17.)).color(text_muted()));
    }
    row().key("cli-startup").role("status").label(title)
        .pin(None, None, Some(inset), Some(inset))
        .w((width - 2. * inset).clamp(0., if compact { 228. } else { 290. }))
        .items_center().gap(12.).px(14.).py(if compact { 9. } else { 13. })
        .fill(bg_elevated()).border(1., border_strong()).radius(13.)
        .shadow(5., 18., bg_void().alpha(0.4))
        .children((height >= 270.).then(|| row().size(30., 30.).radius(8.).center().fill(bg_hover())
            .child(icon(&ICON_TERMINAL, 16.).color(accent()))))
        .child(copy)
}

pub(super) fn voice_setup(s: &CompanionState, k: &Kit) -> El {
    let mut panel = col().w_full().gap(12.).items_center();
    let model = s.speech_model.label();
    if let Some(p) = s.installing {
        if s.speech_model.vietnamese_enhanced() {
            return panel.child(field_label("Downloading and converting Vietnamese speech files…"));
        }
        return panel.child(field_label(&format!("Installing {model}  ·  {p}%")))
            .child(row().w(280.).h(5.).radius(2.5).fill(bg_hover())
                .child(el().w(2.8 * p as f32).h(5.).radius(2.5).fill(text_primary())));
    }
    if s.voice_ui.ready && s.speech_installed {
        panel = panel.child(field_label(&format!("{} is ready on this computer.", s.voice_ui.backend_label)));
        // Give existing Dive 2 users on Moonshine a direct 1-click upgrade button to Cohere Transcribe 2 Nano!
        if s.speech_model == SpeechModel::Moonshine && SpeechModel::Cohere2Nano.installed_path().is_none() {
            let dll_ok = s.cfg_snapshot.voice.transcribe_dll_path.contains("voice-0.6")
                || s.voice_ui.backend_label.contains("0.6.");
            let runtime_ready = std::path::Path::new(&s.cfg_snapshot.voice.transcribe_dll_path).is_file()
                && std::path::Path::new(&s.cfg_snapshot.voice.vad_model_path).is_file()
                && dll_ok;
            let mb = crate::install::download_mb(SpeechModel::Cohere2Nano, runtime_ready);
            panel = panel
                .child(
                    Button::new(&format!("Install Cohere 2 Nano  ·  {mb} MB"))
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut CompanionState| {
                            s.choose_speech_model(SpeechModel::Cohere2Nano);
                            s.install_voice();
                        })
                        .build(k)
                        .key("upgrade-cohere2"),
                )
                .child(field_label("Cohere supports 14 languages and runs locally."));
        }
        return panel;
    }
    if s.voice_ui.last_error.is_none() && (s.voice_ui.backend_label.starts_with("Initializing")
        || s.voice_ui.backend_label.starts_with("Loading")) {
        return panel.child(field_label("Checking speech files…"));
    }
    if let Some(error) = &s.setup_error {
        panel = panel.child(text(error.clone()).w_full().max_w(440.).wrap().color(warning_color()));
    }
    let runtime_ready = std::path::Path::new(&s.cfg_snapshot.voice.transcribe_dll_path).is_file()
        && std::path::Path::new(&s.cfg_snapshot.voice.vad_model_path).is_file();
    let label = if s.setup_error.is_some() {
        format!("Retry {model} download")
    } else if s.speech_model.vietnamese_enhanced() {
        format!("Install {model} · several GB")
    } else {
        format!("Download  ·  {} MB", crate::install::download_mb(s.speech_model, runtime_ready))
    };
    panel.child(Button::new(&label)
        .variant(ButtonVariant::Contrast).control_size(ControlSize::Large)
        .on_press(|s: &mut CompanionState| s.install_voice()).build(k).key("install-voice"))
        .child(field_label(&format!(
            "{model} ({}) with voice detection and speech libraries",
            s.speech_model.quant_label()
        )))
}
