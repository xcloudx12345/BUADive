use super::super::*;

pub(crate) fn build_models_pane(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let inset = if stack { 16. } else { 32. };
    let mut actions = row().gap(8.).items_center();
    if matches!(s.settings_page, 0 | 3) {
        actions = actions.child(Button::new(tr(lang, if s.discovering_providers { "Refreshing…" } else { "Refresh models" }))
            .disabled(s.discovering_providers).variant(ButtonVariant::GhostMuted)
            .on_press(|s: &mut CompanionState| s.trigger_provider_discovery(true))
            .build(k).key("btn-discover"));
    }
    actions = actions.child(Button::new(tr(lang, "Save")).variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .on_press(|s: &mut CompanionState| {
            if cfg!(target_os = "macos") && s.settings_page == 2 && !s.recording_hotkey
                && s.hotkey_edit.text != s.cfg_snapshot.hotkeys.toggle_notch
            {
                s.apply_typed_hotkey();
                return;
            }
            s.commit_config(true);
            if s.toast.is_none() {
                s.toast = Some(tr(s.lang(), "Saved settings").into());
            }
        })
        .build(k).key("btn-save"));
    let header = row().w_full().items_center().justify_between().flex_wrap().gap(8.)
        .child(text(tr(lang, "Settings")).font(ui_style(lang, 25., 590.).lh(32.)).color(text_primary()))
        .child(actions);

    let mut tabs = row().key("settings-section").w_full().flex_wrap().gap(if stack { 2. } else { 10. })
        .border_sides([0., 0., 1., 0.], border_subtle());
    for (idx, en_label) in ["Model", "Voice", "Controls", "Providers", "Updates"].into_iter()
        .chain(cfg!(target_os = "macos").then_some("Permissions")).enumerate()
    {
        let label = tr(lang, en_label);
        let active = s.settings_page == idx;
        tabs = tabs.child(row().key(format!("settings-page-{idx}")).role("button").label(label)
            .px(if stack { 7. } else { 10. }).h(39.).center()
            .hover(text_primary().alpha(0.045))
            .border_sides([0., 0., 2., 0.], if active { accent() } else { Color::TRANSPARENT })
            .on_press(move |s: &mut CompanionState| {
                s.settings_page = idx;
                #[cfg(target_os = "macos")]
                if idx == 5 && s.deps.is_some() { s.permissions = super::permissions::Permissions::check(); }
            })
            .child(text(label).font(ui_style(lang, if stack { 12.5 } else { 14. }, if active { 560. } else { 450. }))
                .color(if active { accent() } else { text_muted() })));
    }
    let mut overlays = Vec::new();
    let page = match s.settings_page {
            1 => col().w_full().gap(16.).child(super::voice::voice_settings(s, k, stack, &mut overlays)).child(super::super::welcome::voice_setup(s,k))
                .child(Button::new(tr(lang, "Review setup")).variant(ButtonVariant::GhostMuted)
                    .on_press(|s: &mut CompanionState| {s.intro_seconds = 3.; s.setup_page = Some(0);})
                    .build(k).key("review-setup")),
            2 => super::controls::control_settings(s, k, stack),
            3 => super::super::providers::provider_settings(s, k, stack),
            4 => {
                let ready = crate::updates::ready();
                let busy = s.live_status.running || s.voice_ui.listening || s.test_running || s.connecting.is_some() || s.installing.is_some() || s.onejev_installing.is_some() || s.reflex_installing.is_some() || s.ultra_fast_installing.is_some();
                let status_line = if s.checking {
                    tr(lang, "Checking GitHub…").to_string()
                } else {
                    i18n::localize_update_status(lang, &s.update_status)
                };
                section_card(tr(lang, "App updates"), col().w_full().gap(16.)
                    .child(row().w_full().items_center().gap(12.)
                        .child(crate::art::sidebar_mark(30.))
                        .child(text("BUA Dive").font(inter_style(16., 560.)).color(text_primary()))
                        .child(pill_badge(&i18n::version_badge(lang, env!("CARGO_PKG_VERSION")), text_muted())))
                    .child(field_label(&status_line))
                    .child(field_label(tr(lang, if ready && busy { "Finish your task and turn off the microphone to restart." }
                        else { "BUA Dive checks every six hours and installs updates when you quit." })))
                    .child(row().child(Button::new(tr(lang, if ready { "Install and restart" } else { "Check now" }))
                        .disabled(s.checking || (ready && busy)).variant(ButtonVariant::Contrast)
                        .on_press(|s: &mut CompanionState| if crate::updates::ready() {s.restart_for_update()} else {s.check_updates()})
                        .build(k).key("check-updates"))))
            }
            #[cfg(target_os = "macos")]
            5 => super::permissions::permission_settings(s, k, stack),
            _ => model_settings(s, k, stack, &mut overlays),
        };
    let body = col().key(format!("settings-content-{}", s.settings_page)).w_full()
        .grow(1.).shrink().min_h(0.).scroll(ScrollSpec::default()).clip_rounded(0.).px(inset).py(20.)
        .items_center().child(page.w_full().max_w(960.));
    col().grow(1.).shrink().min_h(0.).w_full()
        .child(col().px(inset).pt(12.).gap(12.).w_full().child(header).child(tabs))
        .child(body)
        .children(overlays)
}

pub(super) fn model_settings(s: &CompanionState, k: &Kit, stack: bool, overlays: &mut Vec<El>) -> El {
    let lang = s.lang();
    let label_column = || if stack { col().w_full() } else { col().grow(1.).shrink().min_w(0.) };
    let active_provider = s.providers.iter().find(|p| p.kind == s.cfg_snapshot.provider);
    let provider_models: Vec<ModelInfo> = active_provider
        .map(|p| p.models.clone())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| fallback_models(&s.cfg_snapshot.provider));
    let mut supported_efforts: Vec<ReasoningEffort> = if matches!(
        s.cfg_snapshot.provider,
        ProviderKind::AnthropicByok | ProviderKind::FreebuffByok
    ) {
        Vec::new()
    } else {
        let model_efforts = provider_models
            .iter()
            .find(|m| m.id == s.cfg_snapshot.model)
            .map(|m| {
                m.supported_efforts
                    .iter()
                    .filter_map(|e| ReasoningEffort::from_str_loose(e))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if !model_efforts.is_empty() {
            model_efforts
        } else if s.cfg_snapshot.provider.is_byok() {
            active_provider
                .map(|p| {
                    p.effort_levels
                        .iter()
                        .filter_map(|e| ReasoningEffort::from_str_loose(e))
                        .collect()
                })
                .unwrap_or_else(|| {
                    vec![
                        ReasoningEffort::None,
                        ReasoningEffort::Low,
                        ReasoningEffort::Medium,
                        ReasoningEffort::High,
                        ReasoningEffort::XHigh,
                    ]
                })
        } else if provider_models.iter().any(|m| m.id == s.cfg_snapshot.model) {
            Vec::new()
        } else {
            active_provider
                .map(|p| {
                    p.effort_levels
                        .iter()
                        .filter_map(|e| ReasoningEffort::from_str_loose(e))
                        .collect()
                })
                .unwrap_or_else(|| {
                    vec![
                        ReasoningEffort::None,
                        ReasoningEffort::Low,
                        ReasoningEffort::Medium,
                        ReasoningEffort::High,
                        ReasoningEffort::XHigh,
                    ]
                })
        }
    };
    if !supported_efforts.is_empty() && !supported_efforts.contains(&ReasoningEffort::None) {
        supported_efforts.insert(0, ReasoningEffort::None);
    }
    let effort_labels: Vec<&'static str> = supported_efforts.iter().map(|e| i18n::effort_label(lang, *e)).collect();
    let effort_idx = supported_efforts
        .iter()
        .position(|e| *e == s.cfg_snapshot.reasoning_effort)
        .unwrap_or(0);

    let providers = Select::options("provider-picker", ProviderKind::all().iter()
        .map(|p| SelectOption::new(p.id(), p.short_name())))
        .label(tr(lang, "Provider")).current(Some(s.cfg_snapshot.provider.id()))
        .appearance(SelectAppearance::Field).fill().match_trigger_width().control_size(ControlSize::Large)
        .open_state(&s.provider_picker, |s: &mut CompanionState| &mut s.provider_picker)
        .on_choose(|s: &mut CompanionState, value, _| {
            if let Some(kind) = ProviderKind::all().iter().find(|p| p.id() == value) {
                s.choose_account(kind.clone(), s.cfg_snapshot.account_id(kind));
            }
        })
        .build(k, overlays);

    let models = Select::options("model-picker", provider_models.iter()
        .map(|m| SelectOption::new(m.id.clone(), m.name.clone())))
        .label(tr(lang, "Model")).placeholder(tr(lang, "Custom model")).current(Some(&s.cfg_snapshot.model))
        .appearance(SelectAppearance::Field).fill().match_trigger_width().control_size(ControlSize::Large)
        .open_state(&s.model_picker, |s: &mut CompanionState| &mut s.model_picker)
        .on_choose(move |s: &mut CompanionState, value, _| {
            let Some(model) = provider_models.iter().find(|m| m.id == value) else { return };
            s.cfg_snapshot.model = model.id.clone();
            s.model_edit = TextEdit::new(&model.id);
            let effort = s.cfg_snapshot.reasoning_effort;
            if effort != ReasoningEffort::None
                && !model.supported_efforts.iter().any(|e| e.eq_ignore_ascii_case(effort.as_str()))
            {
                if let Some(first) = model.supported_efforts.iter().find_map(|e| ReasoningEffort::from_str_loose(e)) {
                    s.cfg_snapshot.reasoning_effort = first;
                }
            }
            s.commit_config(true);
            s.prewarm_selected_provider();
        }).build(k, overlays);

    let reflex_status = buadive_providers::discover_local_reflex();
    let onejev_status = buadive_providers::discover_onejev();
    let speed = ultra_fast_card(s, k, stack, &reflex_status, &onejev_status);

    let (execution, local_models) = {
        let mut options = col().w_full().gap(12.0);
        if s.cfg_snapshot.provider == ProviderKind::Codex {
            options = options.child(toggle_row(
                tr(lang, "Codex Fast mode"),
                tr(lang, "Request priority processing for supported models. This uses more credits. Turn off to follow your terminal settings."),
                s.cfg_snapshot.codex_fast,
                "sw-codex-fast",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.codex_fast = !s.cfg_snapshot.codex_fast;
                    s.commit_config(true);
                },
                k,
            ));
        }
        if s.cfg_snapshot.provider.supports_cli_isolation() {
            options = options.child(toggle_row(
                tr(lang, "Skip personal extensions"),
                tr(lang, "Skip skills, connected tools and hooks in Codex or use Claude Code safe mode. Terminal settings stay unchanged."),
                s.cfg_snapshot.cli_isolation,
                "sw-cli-isolation",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.cli_isolation = !s.cfg_snapshot.cli_isolation;
                    s.commit_config(true);
                    s.reset_session();
                },
                k,
            ));
        }
        let reflex_row = if let Some(p) = s.reflex_installing {
            crate::companion::transfer_status(p)
        } else if reflex_status.model_path.is_none() {
            let sub = s.reflex_error.clone().unwrap_or_else(|| {
                i18n::reflex_install_desc(lang, crate::install::reflex_download_mb())
            });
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
                            text("Dive Reflex 0.6B")
                                .font(inter_style(12.5, 500.0).lh(16.0))
                                .color(text_primary()),
                        )
                        .child(
                            text(sub)
                                .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                .color(text_muted())
                                .wrap(),
                        ),
                )
                .child(
                    Button::new(tr(lang, "Install Reflex"))
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut CompanionState| s.install_reflex())
                        .build(k)
                        .key("btn-install-reflex"),
                )
        } else {
            let summary = reflex_status.summary();
            toggle_row(
                "Dive Reflex 0.6B",
                &summary,
                s.cfg_snapshot.local_reflex_enabled,
                "sw-local-reflex",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.local_reflex_enabled = !s.cfg_snapshot.local_reflex_enabled;
                    s.commit_config(true);
                },
                k,
            )
        };
        let onejev_row = if let Some(p) = s.onejev_installing {
            crate::companion::transfer_status(p)
        } else if !onejev_status.is_installed() {
            let sub = s.onejev_error.clone().unwrap_or_else(|| {
                i18n::onejev_install_desc(lang, crate::install::onejev_download_mb())
            });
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
                            text("OneJev 0.8B")
                                .font(inter_style(12.5, 500.0).lh(16.0))
                                .color(text_primary()),
                        )
                        .child(
                            text(sub)
                                .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                .color(text_muted())
                                .wrap(),
                        ),
                )
                .child(
                    Button::new(tr(lang, "Install OneJev"))
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut CompanionState| s.install_onejev())
                        .build(k)
                        .key("btn-install-onejev"),
                )
        } else {
            let summary = onejev_status.summary();
            toggle_row(
                "OneJev 0.8B",
                &summary,
                s.cfg_snapshot.onejev_enabled,
                "sw-onejev-enabled",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.onejev_enabled = !s.cfg_snapshot.onejev_enabled;
                    s.commit_config(true);
                },
                k,
            )
        };
        let vision_needs_update = onejev_status.needs_update || (s.deps.is_none() && s.preview_vision_update);
        let unified = onejev_status.is_unified_vision && onejev_status.is_installed();
        let mut local_models = if unified {
            let summary = onejev_status.summary();
            let enabled = s.cfg_snapshot.local_reflex_enabled || s.cfg_snapshot.onejev_enabled;
            let title = tr(lang, if vision_needs_update {
                "Dive-Vision 0.8B (v1 — update available)"
            } else {
                "Dive-Vision 0.8B v2.5 (Unified)"
            });
            let mut block = col().w_full().gap(12.).child(toggle_row(
                title,
                &summary,
                enabled,
                "sw-dive-vision",
                |s: &mut CompanionState| {
                    let next = !(s.cfg_snapshot.local_reflex_enabled || s.cfg_snapshot.onejev_enabled);
                    s.cfg_snapshot.local_reflex_enabled = next;
                    s.cfg_snapshot.onejev_enabled = next;
                    s.commit_config(true);
                },
                k,
            ));
            if vision_needs_update {
                let dl_mb = crate::install::vision_download_mb();
                let upgrade_row = if let Some(p) = s.ultra_fast_installing {
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(12.0)
                        .child(
                            text(i18n::installing_progress(lang, "Dive-Vision 0.8B v2.5", p.percent))
                                .font(ui_style(lang, 12.5, 500.0).lh(16.0))
                                .color(text_primary()),
                        )
                        .child(
                            row()
                                .w(140.0)
                                .h(5.0)
                                .radius(2.5)
                                .fill(bg_hover())
                                .child(el().w(1.4 * p.percent as f32).h(5.0).radius(2.5).fill(text_primary())),
                        )
                } else {
                    let sub = s.ultra_fast_error.clone().unwrap_or_else(|| {
                        i18n::vision_v25_upgrade_desc(lang, dl_mb)
                    });
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(12.0)
                        .pt(10.0)
                        .border_sides([1., 0., 0., 0.], border_subtle())
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text(tr(lang, "Dive-Vision 0.8B v2.5 Upgrade"))
                                        .font(ui_style(lang, 12.5, 600.0).lh(16.0))
                                        .color(text_primary()),
                                )
                                .child(
                                    text(sub)
                                        .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                        .color(if s.ultra_fast_error.is_some() { warning_color() } else { text_muted() })
                                        .wrap(),
                                ),
                        )
                        .child(
                            Button::new(&i18n::update_to_v25_btn(lang, dl_mb))
                                .variant(ButtonVariant::Contrast)
                                .control_size(ControlSize::Small)
                                .disabled(s.reflex_installing.is_some() || s.onejev_installing.is_some())
                                .on_press(|s: &mut CompanionState| s.install_ultra_fast_packs(true))
                                .build(k)
                                .key("btn-upgrade-dive-vision"),
                        )
                };
                block = block.child(upgrade_row);
            }
            block
        } else if reflex_status.model_path.is_none() && !onejev_status.is_installed() {
            let vision_row = if let Some(p) = s.ultra_fast_installing {
                crate::companion::transfer_status(p)
            } else {
                let sub = s.ultra_fast_error.clone().unwrap_or_else(|| {
                    i18n::vision_v25_install_desc(lang, crate::install::vision_download_mb())
                });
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
                                text(tr(lang, "Dive-Vision 0.8B v2.5 (Unified)"))
                                    .font(ui_style(lang, 12.5, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(sub)
                                    .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                    .color(text_muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        Button::new(tr(lang, "Install v2.5"))
                            .variant(ButtonVariant::Contrast)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut CompanionState| s.install_ultra_fast_packs(true))
                            .build(k)
                            .key("btn-install-dive-vision"),
                    )
            };
            col().w_full().gap(12.).child(vision_row)
        } else {
            col().w_full().gap(12.)
                .child(reflex_row)
                .child(onejev_row)
        };
        options = options.child(toggle_row(
                tr(lang, "Real-time mode"),
                tr(lang, "Skip cursor glide and start actions as the model replies."),
                s.cfg_snapshot.realtime_mode,
                "sw-realtime-mode",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.realtime_mode = !s.cfg_snapshot.realtime_mode;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Early navigation"),
                tr(lang, "Allow the model to open links or switch tabs before it finishes its reply."),
                s.cfg_snapshot.speculative_thought_nav,
                "sw-spec-thought-nav",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.speculative_thought_nav = !s.cfg_snapshot.speculative_thought_nav;
                    s.commit_config(true);
                },
                k,
            ));
        if unified || reflex_status.model_path.is_some() || onejev_status.is_installed() {
            if let Some(p) = s.ultra_fast_installing {
                local_models = local_models.child(crate::companion::transfer_status(p));
            } else {
                if let Some(error) = &s.ultra_fast_error {
                    local_models = local_models.child(field_label(error).w_full().color(warning_color()));
                }
                let label = if unified { "Check and update" } else { "Install Dive Vision" };
                local_models = local_models.child(row().w_full().gap(12.).items_center()
                    .child(field_label("Dive Vision v2.5 · GGUF Q4_K_M · Only changed files download.").grow(1.).shrink().min_w(0.))
                    .child(Button::new(label).variant(ButtonVariant::Neutral).control_size(ControlSize::Small)
                        .disabled(s.live_status.running || s.reflex_installing.is_some() || s.onejev_installing.is_some())
                        .on_press(|s: &mut CompanionState| s.install_ultra_fast_packs(false))
                        .build(k).key("btn-update-dive-vision")));
            }
        }
        (options, local_models)
    };

    let active_card = section_card(
        tr(lang, "Connection"),
        col()
            .w_full()
            .gap(12.0)
            .child((if stack { col() } else { row() }).w_full().gap(14.)
                .child(label_column().gap(6.).child(field_label(tr(lang, "Provider"))).child(providers))
                .child(label_column().gap(6.).child(field_label(tr(lang, "Model"))).child(models)))
            .children(s.cfg_snapshot.accounts.iter().any(|a| a.kind == s.cfg_snapshot.provider)
                .then(|| accounts::picker(s, k, &s.cfg_snapshot.provider, "model")))
            .child(
                (if stack { col().w_full().gap(8.) } else { row().w_full().gap(12.).items_center() })
                    .child(
                        label_column()
                            .gap(4.0)
                            .child(field_label(tr(lang, "Model identifier")))
                            .child(
                                TextInput::new(&s.model_edit)
                                    .width(None)
                                    .on_edit(|s: &mut CompanionState| &mut s.model_edit)
                                    .on_blur(|s: &mut CompanionState, _| {
                                        s.commit_config(true);
                                        s.prewarm_selected_provider();
                                    })
                                    .label(tr(lang, "Model ID"))
                                    .build(k),
                            ),
                    )
                    .child(if !effort_labels.is_empty() {
                        let choices = supported_efforts.clone();
                        col()
                            .gap(4.0)
                            .child(field_label(tr(lang, "Reasoning effort")))
                            .child(if stack {
                                let mut buttons = row().key("seg-effort").w_full().gap(5.).flex_wrap();
                                for (idx, &effort) in choices.iter().enumerate() {
                                    buttons = buttons.child(Button::new(i18n::effort_label(lang, effort))
                                        .variant(if idx == effort_idx { ButtonVariant::Contrast } else { ButtonVariant::Neutral })
                                        .on_press(move |s: &mut CompanionState| s.select_effort(effort))
                                        .build(k).key(format!("effort-{idx}")));
                                }
                                buttons
                            } else {
                                SegmentedControl::new(&effort_labels, Some(effort_idx))
                                    .key("seg-effort").fit()
                                    .on_pick(move |s: &mut CompanionState, idx: usize, _| {
                                        if let Some(&effort) = choices.get(idx) { s.select_effort(effort); }
                                    }).build(k)
                            })
                    } else {
                        el()
                    }),
            )
            .child(if s.cfg_snapshot.provider.is_byok() {
                super::super::providers::build_byok_config_section(s, k, stack)
            } else if let Some(p) = active_provider {
                let update = p.needs_update().map(|old| old.message(p.kind.short_name()));
                let note = s.connection_note.as_deref().or(update.as_deref()).unwrap_or_else(|| {
                    if p.signed_in == Some(true) { p.account_email.as_deref().unwrap_or_else(|| tr(lang, "Signed in on this computer")) }
                    else if p.signed_in == Some(false) { tr(lang, "Sign in to connect your account.") }
                    else if p.installed { tr(lang, "Manage access in the provider window.") }
                    else if crate::dependencies::package(&p.kind).is_some() { i18n::install_note(lang) }
                    else { tr(lang, "Follow the setup guide, then refresh models.") }
                });
                let info = row().items_center().gap(8.)
                    .children((p.signed_in == Some(true)).then(|| el().size(6., 6.).radius(3.).fill(success_color())))
                    .child(field_label(note).grow(1.).shrink().min_w(0.));
                let actions = accounts::controls(s, p, k, "selected");
                if stack {
                    col().w_full().gap(10.).child(info.w_full()).child(actions)
                } else {
                    row().w_full().items_center().gap(16.).child(info.grow(1.).shrink().min_w(0.)).child(actions)
                }
            } else {el()}),
    );
    col().gap(16.)
        .child(speed)
        .child(active_card)
        .child(section_card(tr(lang, "Execution"), execution))
        .child(section_card(tr(lang, "Local models"), local_models))
}

pub(super) fn ultra_fast_card(
    s: &CompanionState,
    k: &Kit,
    stack: bool,
    reflex_status: &buadive_providers::LocalReflexStatus,
    onejev_status: &buadive_providers::OneJevStatus,
) -> El {
    let lang = s.lang();
    let active = s.cfg_snapshot.ultra_fast_mode;
    let vision_needs_update = onejev_status.needs_update || (s.deps.is_none() && s.preview_vision_update);
    let runtime_ready = reflex_status.server_exe.is_some() && onejev_status.server_exe.is_some();
    let all_ready = reflex_status.is_ready() && onejev_status.has_vision() && !vision_needs_update;

    let description = tr(lang, if s.cfg_snapshot.provider == ProviderKind::Codex {
        "Reduces reasoning and skips cursor glide. Codex Fast can use more credits."
    } else {
        "Reduces reasoning, skips cursor glide and starts navigation early."
    });
    let heading = col().grow(1.).shrink().min_w(0.).gap(5.)
        .child(text(tr(lang, "Ultra-fast mode")).font(ui_style(lang, 16., 570.).lh(22.)).color(text_primary()))
        .child(text(description).w_full().wrap().font(ui_style(lang, 13., 430.).lh(18.)).color(text_muted()));
    let mut card = col().key("ultra-fast-settings").w_full().gap(14.)
        .px(19.).py(18.).radius(14.).fill(bg_surface()).border(1., border_subtle())
        .child(row().w_full().gap(18.).items_center()
            .child(heading)
            .child(super::super::shell::ultra_fast_switch(s, k, "sw-ultra-fast")));

    if let Some(p) = s.ultra_fast_installing {
        card = card.child(crate::companion::transfer_status(p));
    } else if active && !all_ready {
        let missing_mb = if vision_needs_update {
            crate::install::vision_download_mb()
        } else {
            crate::install::ultra_fast_missing_mb()
        };
        let needs_pack = missing_mb > 0;
        let mut info = col().gap(4.).min_w(0.);
        if let Some(error) = &s.ultra_fast_error {
            info = info.child(field_label(error).color(warning_color()).w_full());
        } else if vision_needs_update {
            info = info.child(field_label(tr(lang, "New Dive-Vision 0.8B v2.5 available (90.7% ScreenSpot & Live Eyes). Upgrade from v1 for sharper local vision.")).w_full());
        } else if needs_pack && !runtime_ready {
            info = info.child(field_label(tr(lang, "Install Dive-Vision 0.8B v2.5 and llama.cpp for local processing.")).w_full());
        } else if needs_pack {
            info = info.child(field_label(tr(lang, "Download Dive-Vision 0.8B v2.5 for local processing.")).w_full());
        } else if !runtime_ready {
            info = info.child(field_label(tr(lang, "Install llama.cpp runtime to run local models.")).w_full());
        }
        let mut setup = if stack {
            col().child(info.w_full())
        } else {
            row().items_center().child(info.grow(1.).shrink())
        };
        if needs_pack || !runtime_ready {
            let label = if s.ultra_fast_error.is_some() {
                if needs_pack { i18n::ultra_fast_retry_btn(lang, missing_mb) } else { tr(lang, "Retry install").into() }
            } else if vision_needs_update {
                i18n::update_to_v25_btn(lang, missing_mb)
            } else if needs_pack && !runtime_ready {
                i18n::ultra_fast_install_btn(lang, missing_mb)
            } else if needs_pack {
                i18n::ultra_fast_download_btn(lang, missing_mb)
            } else {
                tr(lang, "Install runtime").into()
            };
            setup = setup.child(Button::new(&label)
                .variant(ButtonVariant::Neutral)
                .disabled(s.reflex_installing.is_some() || s.onejev_installing.is_some())
                .on_press(|s: &mut CompanionState| s.install_ultra_fast_packs(false))
                .build(k).key("btn-install-ultra-fast"));
        }
        card = card.child(setup.key("ultra-fast-setup").w_full().pt(13.).gap(12.)
            .border_sides([1., 0., 0., 0.], border_subtle()));
    }
    card
}
