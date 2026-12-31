use super::*;

pub(super) fn speech_label(lang: UiLanguage, model: SpeechModel) -> &'static str {
    i18n::speech_display_name(lang, model)
}

pub(super) fn speech_help(lang: UiLanguage, model: SpeechModel) -> &'static str {
    i18n::speech_help(lang, model)
}

pub(super) fn speech_options(
    s: &CompanionState, k: &Kit, id: &'static str, compact: bool,
    models: impl IntoIterator<Item = SpeechModel>,
) -> El {
    let lang = s.lang();
    let mut choices = row().key(id).w_full().flex_wrap().gap(6.);
    if compact || s.setup_page.is_some() {
        choices = choices.justify_center();
    }
    for model in models {
        let skin = if model == s.speech_model { ButtonVariant::Contrast } else { ButtonVariant::Neutral };
        choices = choices.child(Button::new(speech_label(lang, model)).help(speech_help(lang, model))
            .control_size(ControlSize::Regular).variant(skin)
            .on_press(move |s: &mut CompanionState| s.choose_speech_model(model))
            .build(k).key(format!("speech-{}", model.file_name())));
    }
    choices
}

pub(super) fn language_toggle(s: &CompanionState, k: &Kit, key: &'static str) -> El {
    let labels: Vec<&'static str> = UiLanguage::ALL.iter().map(|l| l.native_name()).collect();
    let selected = UiLanguage::ALL
        .iter()
        .position(|l| *l == s.lang())
        .unwrap_or(0);
    SegmentedControl::new(&labels, Some(selected))
        .key(key)
        .fit()
        .on_pick(|s: &mut CompanionState, idx: usize, _| {
            if let Some(&lang) = UiLanguage::ALL.get(idx) {
                s.set_ui_language(lang);
            }
        })
        .build(k)
}

pub(super) fn welcome(s: &CompanionState, page: usize, k: &Kit, window: (f32, f32)) -> El {
    let lang = s.lang();
    let content_width = (window.0 - 40.).max(0.);
    let small = window.0 < 620.;
    let wrap = |label: El| if content_width < 810. {
        label.w(content_width).wrap().align(rune::Align::Center)
    } else { label };
    let mut center = col().w_full().grow(1.).center().gap(if small { 10. } else { 14. });
    let heading = |title: &str| wrap(text(title.to_owned())
        .font(if small { ui_style(lang, 24., 600.).lh(29.) } else { ui_style(lang, 34., 600.).lh(46.) }).color(text_primary()));
    let note = |line: &str| wrap(text(line.to_owned()).font(ui_style(lang, 14., 420.).lh(21.)).color(text_muted()));
    let next = |label: &'static str, id: &'static str, page| Button::new(tr(lang, label))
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
                .child(note(tr(lang, "Speak or type a task. You can step in at any time.")).opacity(fade))
                .child(el().h(16.))
                .child(next("Get started", "intro-go", 1));
        }
        1 => {
            center = center.child(crate::art::light(content_width.min(470.), 1.))
                .child(heading(tr(lang, "Set up voice input")))
                .child(note(tr(lang, "Choose a language for local transcription. You can also continue with text.")))
                .child(note(tr(lang, "Your chosen model receives commands and screen context.")))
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
            center = center.child(logo(84.)).child(heading(tr(lang, "You’re in control.")))
                .child(note(&i18n::welcome_hotkey_note(lang, &s.cfg_snapshot.hotkeys.toggle_notch, s.cfg_snapshot.hide_notch)))
                .child(note(tr(lang, "Try saying “Open YouTube” or type a task.")))
                .child(el().h(12.))
                .child(note(&format!("{}  ·  {}", i18n::model_pill_label(lang, &s.cfg_snapshot),
                    match selected {
                        Some(p) if p.needs_update().is_some() => tr(lang, "Update needed"),
                        Some(_) => tr(lang, "Provider detected"),
                        None => tr(lang, "Choose one provider to get started"),
                    })))
                .child(choices)
                .child(text(s.connection_note.clone().unwrap_or_else(|| welcome_note(lang, &s.providers)))
                    .w(content_width.min(560.)).wrap().align(rune::Align::Center)
                    .font(ui_style(lang, 13., 420.).lh(19.)).color(text_muted()))
                .child(row().w_full().flex_wrap().gap(12.).center()
                    .child(Button::new(tr(lang, "Choose model")).variant(ButtonVariant::Neutral).control_size(ControlSize::Large)
                        .on_press(|s: &mut CompanionState| s.finish_setup(true)).build(k).key("choose-model"))
                    .child(Button::new(tr(lang, "Open BUA Dive")).variant(ButtonVariant::Contrast).control_size(ControlSize::Large)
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
            .child(Button::new(tr(lang, "Back")).variant(ButtonVariant::GhostMuted).disabled(page == 0)
                .on_press(move |s: &mut CompanionState| s.setup_page = Some(page.saturating_sub(1)))
                .build(k).key("intro-back").opacity(if page == 0 { 0. } else { 1. }))
            .child(row().items_center().gap(10.)
                .child(language_toggle(s, k, "welcome-ui-lang"))
                .child(Button::new(tr(lang, "Skip setup")).variant(ButtonVariant::GhostMuted)
                    .on_press(|s: &mut CompanionState| s.finish_setup(false)).build(k).key("intro-skip"))))
        .child(center).child(dots)
}

/// Explains the provider buttons on the welcome screen.
pub(super) fn welcome_note(lang: UiLanguage, providers: &[ProviderStatus]) -> String {
    let offered = || providers.iter().filter(|p| matches!(p.kind, ProviderKind::Antigravity | ProviderKind::Codex));
    let updates: Vec<_> = offered()
        .filter_map(|p| Some(p.needs_update()?.message(p.kind.short_name())))
        .collect();
    if !updates.is_empty() {
        updates.join("\n")
    } else if offered().all(|p| p.installed) {
        tr(lang, "Sign in with your own account.").into()
    } else {
        i18n::welcome_note_with_install(lang)
    }
}

pub(super) fn speech_model_banner(s: &CompanionState, k: &Kit) -> Option<El> {
    if s.speech_installed && s.installing.is_none() {
        return None;
    }
    let lang = s.lang();
    let model = s.speech_model.label();
    let content = if let Some(p) = s.installing {
        crate::companion::transfer_status(p)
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
                        text(i18n::voice_model_not_installed(lang, model))
                            .font(ui_style(lang, 12.5, 600.0).lh(16.0))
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
                        .color(if s.setup_error.is_some() { warning_color() } else { text_muted() })
                        .wrap(),
                    ),
            )
            .child(
                Button::new(&i18n::install_model_btn(lang, model))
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

pub(super) fn vision_model_update_banner(s: &CompanionState, k: &Kit) -> Option<El> {
    if s.vision_update_dismissed && s.ultra_fast_installing.is_none() {
        return None;
    }
    let needs_update = if s.deps.is_some() {
        buadive_providers::discover_dive_vision().needs_update
    } else {
        s.preview_vision_update
    };
    if !needs_update && s.ultra_fast_installing.is_none() {
        return None;
    }
    let lang = s.lang();
    let content = if let Some(p) = s.ultra_fast_installing {
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(
                text(i18n::installing_progress(lang, "Dive-Vision 0.8B v2.5", p.percent))
                    .font(ui_style(lang, 12.0, 500.0).lh(15.0))
                    .color(text_primary()),
            )
            .child(
                row()
                    .w(160.0)
                    .h(5.0)
                    .radius(2.5)
                    .fill(bg_hover())
                    .child(el().w(1.6 * p.percent as f32).h(5.0).radius(2.5).fill(text_primary())),
            )
    } else {
        let dl_mb = crate::install::vision_download_mb();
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
                        text(tr(lang, "New Dive-Vision 0.8B v2.5 model available"))
                            .font(ui_style(lang, 12.5, 600.0).lh(16.0))
                            .color(text_primary()),
                    )
                    .child(
                        text(
                            s.ultra_fast_error
                                .clone()
                                .unwrap_or_else(|| i18n::vision_v25_banner_desc(lang, dl_mb)),
                        )
                        .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                        .color(if s.ultra_fast_error.is_some() { warning_color() } else { text_muted() })
                        .truncate(),
                    ),
            )
            .child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(
                        Button::new(tr(lang, "Later"))
                            .variant(ButtonVariant::GhostMuted)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut CompanionState| s.vision_update_dismissed = true)
                            .build(k)
                            .key("banner-dismiss-vision"),
                    )
                    .child(
                        Button::new(&i18n::update_to_v25_btn(lang, dl_mb))
                            .variant(ButtonVariant::Contrast)
                            .control_size(ControlSize::Small)
                            .disabled(s.reflex_installing.is_some() || s.onejev_installing.is_some())
                            .on_press(|s: &mut CompanionState| s.install_ultra_fast_packs(true))
                            .build(k)
                            .key("banner-update-vision"),
                    ),
            )
    };

    Some(
        row()
            .key("vision-update-banner")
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

pub(super) fn startup_notice(lang: UiLanguage, provider: &ProviderKind, (width, height): (f32, f32)) -> El {
    let compact = height < 440. || width < 340.;
    let inset = if compact { 10. } else { 18. };
    let title = i18n::starting_provider_cli(lang, provider.short_name());
    let mut copy = col().grow(1.).shrink().min_w(0.).gap(2.)
        .child(text(title.clone()).truncate().font(ui_style(lang, 13.5, 560.).lh(18.)).color(text_primary()));
    if !compact {
        copy = copy.child(text(tr(lang, "The first launch can take a few seconds."))
            .truncate().font(ui_style(lang, 12.5, 430.).lh(17.)).color(text_muted()));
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
    let lang = s.lang();
    let mut panel = col().w_full().gap(12.).items_center();
    let model = s.speech_model.label();
    if let Some(p) = s.installing {
        return panel.child(crate::companion::transfer_status(p));
    }
    if s.voice_ui.ready && s.speech_installed {
        panel = panel.child(field_label(&i18n::backend_ready_on_computer(lang, &s.voice_ui.backend_label)));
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
                    Button::new(&i18n::install_cohere_btn(lang, mb))
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut CompanionState| {
                            s.choose_speech_model(SpeechModel::Cohere2Nano);
                            s.install_voice();
                        })
                        .build(k)
                        .key("upgrade-cohere2"),
                )
                .child(field_label(tr(lang, "Cohere supports 14 languages and runs locally.")));
        }
        return panel;
    }
    if s.voice_ui.last_error.is_none() && (s.voice_ui.backend_label.starts_with("Initializing")
        || s.voice_ui.backend_label.starts_with("Loading")
        || s.voice_ui.backend_label.starts_with("正在加载")) {
        return panel.child(field_label(tr(lang, "Checking speech files…")));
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
        i18n::download_mb_btn(lang, crate::install::download_mb(s.speech_model, runtime_ready))
    };
    panel.child(Button::new(&label)
        .variant(ButtonVariant::Contrast).control_size(ControlSize::Large)
        .on_press(|s: &mut CompanionState| s.install_voice()).build(k).key("install-voice"))
        .child(field_label(&i18n::voice_model_pack_desc(
            lang,
            model,
            s.speech_model.quant_label(),
        )))
}
