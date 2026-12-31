use super::super::*;

pub(super) fn control_settings(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let line = || if stack { col().w_full().gap(8.) } else { row().w_full().items_center().justify_between().gap(12.) };
    let label_column = || if stack { col().w_full() } else { col().grow(1.).shrink().min_w(0.) };
    let notch_mode_idx = match s.cfg_snapshot.notch_mode {
        NotchMode::Compact => 0,
        NotchMode::Detailed => 1,
    };
    let appearance = section_card(
        tr(lang, "Window and startup"),
        col()
            .w_full()
            .gap(10.0)
            .child(
                line()
                    .child(
                        label_column()
                            .gap(2.0)
                            .child(
                                text(tr(lang, "Language"))
                                    .font(ui_style(lang, 13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(tr(lang, "Choose the interface language. Changes apply immediately."))
                                    .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                    .color(text_dim())
                                    .wrap(),
                            ),
                    )
                    .child(super::super::welcome::language_toggle(s, k, "seg-ui-language")),
            )
            .child(
                line()
                    .child(
                        label_column()
                            .gap(2.0)
                            .child(
                                text(tr(lang, "Notch style"))
                                    .font(ui_style(lang, 13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(tr(lang, "Choose how much detail to show. On Windows, click the text area to type; right-click to switch views."))
                                    .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                    .color(text_dim())
                                    .wrap(),
                            ),
                    )
                    .child(
                        SegmentedControl::new(i18n::notch_mode_labels(lang), Some(notch_mode_idx))
                            .key("seg-notch-mode")
                            .fit()
                            .on_pick(|s: &mut CompanionState, idx: usize, _| {
                                s.cfg_snapshot.notch_mode = if idx == 0 {
                                    NotchMode::Compact
                                } else {
                                    NotchMode::Detailed
                                };
                                s.commit_config(true);
                                crate::notch::wake();
                            })
                            .build(k),
                    ),
            )
            .child(toggle_row(
                tr(lang, "Show notch at bottom"),
                tr(lang, "Keep browser tabs clear. The panel floats above the bottom edge and expands upward."),
                s.cfg_snapshot.bottom_notch,
                "sw-bottom-notch",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.bottom_notch = !s.cfg_snapshot.bottom_notch;
                    #[cfg(windows)]
                    if let Some(deps) = &s.deps { deps.config.write().notch_position = None; }
                    s.cfg_snapshot.notch_position = None;
                    #[cfg(windows)]
                    crate::notch::reset_position();
                    s.commit_config(true);
                    crate::notch::wake();
                },
                k,
            ))
            .children((!s.cfg_snapshot.bottom_notch).then(|| toggle_row(
                tr(lang, "Floating notch"),
                tr(lang, "Show a rounded panel with a gap at the top of the screen."),
                s.cfg_snapshot.floating_notch,
                "sw-floating-notch",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.floating_notch = !s.cfg_snapshot.floating_notch;
                    s.commit_config(true);
                    crate::notch::wake();
                },
                k,
            )))
            .children(cfg!(windows).then(|| toggle_row(
                "Move notch out of the way",
                "Move clear before agent clicks and drags. Drag the leading grip to place it yourself.",
                s.cfg_snapshot.notch_auto_avoid,
                "sw-notch-auto-avoid",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.notch_auto_avoid = !s.cfg_snapshot.notch_auto_avoid;
                    s.commit_config(true);
                    crate::notch::wake();
                },
                k,
            )))
            .children(cfg!(windows).then(|| {
                Button::new("Reset notch position")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(|s: &mut CompanionState| {
                        s.cfg_snapshot.notch_position = None;
                        if let Some(deps) = &s.deps { deps.config.write().notch_position = None; }
                        s.commit_config(true);
                        #[cfg(windows)]
                        crate::notch::reset_position();
                    }).build(k).key("btn-reset-notch-position")
            }))
            .child(toggle_row(
                tr(lang, "Hide notch"),
                &i18n::hide_notch_subtitle(lang),
                s.cfg_snapshot.hide_notch,
                "sw-hide-notch",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.hide_notch = !s.cfg_snapshot.hide_notch;
                    s.cfg_snapshot.speech_only_notch = false;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Show notch only during speech"),
                tr(lang, "Show while speaking or using hold-to-talk. Esc still stops a task."),
                s.cfg_snapshot.speech_only_notch,
                "sw-speech-notch",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.speech_only_notch = !s.cfg_snapshot.speech_only_notch;
                    s.cfg_snapshot.hide_notch = false;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Desktop reply bubbles"),
                tr(lang, "Show up to four recent replies outside the notch. Esc dismisses them. Full text stays in the timeline."),
                s.cfg_snapshot.reply_bubbles,
                "sw-reply-bubbles",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.reply_bubbles = !s.cfg_snapshot.reply_bubbles;
                    s.cfg_snapshot.answers_on_screen = false;
                    s.commit_config(true);
                    crate::notch::wake();
                }, k,
            ))
            .child(toggle_row(
                "Answers on screen",
                if cfg!(windows) {
                    "Ask for a corner or a position like “reply at 75%, 25%”. Otherwise the model or app picks a spot on the display with your pointer. Esc hides the reply."
                } else {
                    "Show replies on the display with your pointer instead of in the notch. Replies follow the pointer between displays. Skip confirmations of visible actions. Esc hides the reply."
                },
                s.cfg_snapshot.answers_on_screen,
                "sw-answers-on-screen",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.answers_on_screen = !s.cfg_snapshot.answers_on_screen;
                    s.cfg_snapshot.reply_bubbles = false;
                    s.commit_config(true);
                    crate::notch::wake();
                },
                k,
            ))
            .child(toggle_row(
                &i18n::close_to_tray_title(lang),
                &i18n::close_to_tray_subtitle(lang),
                s.cfg_snapshot.close_to_tray,
                "sw-close-tray",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.close_to_tray = !s.cfg_snapshot.close_to_tray;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, if cfg!(target_os = "linux") { "Start at login" } else { "Start with Windows" }),
                tr(lang, if cfg!(target_os = "linux") { "Launch quietly in the background (notch + tray) when you sign in." } else { "Launch quietly in the background (notch + tray) when you sign in to Windows." }),
                s.cfg_snapshot.launch_at_startup,
                "sw-launch-startup",
                |s: &mut CompanionState| {
                    let lang = s.lang();
                    let next = !s.cfg_snapshot.launch_at_startup;
                    match crate::startup::set_launch_at_startup(next) {
                        Ok(()) => {
                            s.cfg_snapshot.launch_at_startup = next;
                            s.commit_config(true);
                            s.toast = Some(tr(lang, if next {
                                if cfg!(target_os = "linux") { "Will launch quietly in the background at login" } else { "Will launch quietly in the background when Windows starts" }
                            } else {
                                if cfg!(target_os = "linux") { "Removed from startup" } else { "Removed from Windows startup" }
                            }).into());
                        }
                        Err(e) => {
                            s.toast = Some(i18n::startup_setting_failed(lang, format_args!("{e:#}")));
                        }
                    }
                },
                k,
            )),
    );
    let tasks = section_card(tr(lang, "Task execution"), col().w_full().gap(10.)
            .child(toggle_row(tr(lang, "Live typing"), tr(lang, "Start after three words while typing"), s.cfg_snapshot.live_word_steer,
                "sw-3word", |s| {
                    s.cfg_snapshot.live_word_steer = !s.cfg_snapshot.live_word_steer;
                    s.commit_config(true);
                }, k))
            .child(toggle_row(
                tr(lang, "Show agent cursor"),
                tr(lang, "Follow clicks and gestures on screen. The notch shows what BUA is doing."),
                s.cfg_snapshot.animate_cursor,
                "sw-cursor",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.animate_cursor = !s.cfg_snapshot.animate_cursor;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Follow screen changes"),
                tr(lang, "Watch for changes during a task."),
                s.cfg_snapshot.dom_event_steering,
                "sw-dom",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.dom_event_steering = !s.cfg_snapshot.dom_event_steering;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Mouse override"),
                tr(lang, "Cancel when you move the mouse quickly during a glide."),
                s.cfg_snapshot.human_override_enabled,
                "sw-override",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.human_override_enabled = !s.cfg_snapshot.human_override_enabled;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Stream actions incrementally"),
                tr(lang, "Dispatch validated actions as tokens arrive instead of waiting for full replies."),
                s.cfg_snapshot.streaming_execution,
                "sw-stream-exec",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.streaming_execution = !s.cfg_snapshot.streaming_execution;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Keep my mouse free"),
                tr(lang, if cfg!(target_os = "linux") { "Use accessible controls or independent touch taps on Hyprland. Block gestures that need your mouse." } else { "Use accessible controls and skip mouse gestures. Apps can still take keyboard focus." }),
                s.cfg_snapshot.pointer_independent_mode,
                "sw-ptr-indep",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.pointer_independent_mode = !s.cfg_snapshot.pointer_independent_mode;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Number controls in screenshots"),
                tr(lang, "Label up to 48 targets to help the model click the right control."),
                s.cfg_snapshot.set_of_mark_enabled,
                "sw-som",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.set_of_mark_enabled = !s.cfg_snapshot.set_of_mark_enabled;
                    s.commit_config(true);
                },
                k,
            )),
    );
    let safety = section_card(tr(lang, "Permissions and network"), col().w_full().gap(10.)
            .child(toggle_row(
                tr(lang, "Bypass action permissions"),
                tr(lang, "Allow sending, posting, commenting and deleting without asking first."),
                !s.cfg_snapshot.confirm_dialog_enabled,
                "sw-confirm-dlg",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.confirm_dialog_enabled = !s.cfg_snapshot.confirm_dialog_enabled;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Track network health"),
                tr(lang, "Detect weak or offline internet and distinguish it from slow AI providers."),
                s.cfg_snapshot.network_health_monitoring,
                "sw-net-health",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.network_health_monitoring = !s.cfg_snapshot.network_health_monitoring;
                    s.commit_config(true);
                },
                k,
            ))
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(12.0)
                    .child(
                        text(
                            s.network_summary
                                .clone()
                                .or_else(|| s.live_status.network_badge.clone())
                                .unwrap_or_else(|| tr(lang, "Internet health · ready to check").into()),
                        )
                        .font(ui_style(lang, 11.5, 450.0).lh(15.0))
                        .color(if s.live_status.network_badge.is_some() {
                            Color::srgb(0xFBBF24)
                        } else {
                            text_muted()
                        }),
                    )
                    .child(
                        Button::new(tr(lang, if s.network_checking { "Checking…" } else { "Check network" }))
                            .disabled(s.network_checking)
                            .variant(ButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut CompanionState| s.check_network_now())
                            .build(k)
                            .key("btn-check-network"),
                    ),
            ),
    );
    let other = section_card(tr(lang, "Voice and memory"), col().w_full().gap(10.)
            .children(cfg!(any(windows, target_os = "macos")).then(|| toggle_row(
                tr(lang, "Hold to talk"),
                tr(lang, "Hold the microphone shortcut to speak. Release to finish without stopping the task."),
                s.cfg_snapshot.hotkeys.hold_to_talk,
                "sw-hold-to-talk",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.hotkeys.hold_to_talk = !s.cfg_snapshot.hotkeys.hold_to_talk;
                    s.commit_config(true);
                },
                k,
            )))
            .children(cfg!(windows).then(|| toggle_row(
                tr(lang, "Unfiltered microphone"),
                tr(lang, "Skips the noise removal of the audio driver, which can cut the first sounds of words."),
                s.cfg_snapshot.voice.raw_microphone,
                "sw-raw-mic",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.voice.raw_microphone = !s.cfg_snapshot.voice.raw_microphone;
                    s.commit_config(true);
                    if let Some(ref deps) = s.deps {
                        deps.voice.reload(s.cfg_snapshot.voice.clone());
                    }
                },
                k,
            )))
            .child(line().gap(8.)
                .child(Button::new(tr(lang, "Record my voice"))
                    .disabled(s.voice_ui.listening || !s.voice_ui.ready || s.live_status.running)
                    .on_press(|s: &mut CompanionState| {
                        if let Some(deps) = &s.deps { deps.voice.enroll_speaker(); }
                    }).build(k))
                .child(Button::new(tr(lang, "Forget voice"))
                    .disabled(s.voice_ui.enrollment_started.is_some())
                    .on_press(|s: &mut CompanionState| {
                        use buadive_voice::SpeakerProfile;
                        if let Err(err) = SpeakerProfile::delete(&SpeakerProfile::default_path()) {
                            s.toast = Some(err.to_string());
                            return;
                        }
                        s.cfg_snapshot.voice.speaker_filter_enabled = false;
                        s.commit_config(true);
                        if let Some(deps) = &s.deps { deps.voice.reload(s.cfg_snapshot.voice.clone()); }
                        s.toast = Some(tr(s.lang(), "Voice profile removed.").into());
                    }).build(k)))
            .child(text(if s.voice_ui.enrollment_started.is_some() {
                tr(lang, "Speak alone for a few seconds, then pause.").to_owned()
            } else {
                s.voice_ui.enrollment_result.clone().unwrap_or_else(||
                    tr(lang, "Record a short phrase in a quiet room. Only a local voice profile is saved.").into())
            }).font(ui_style(lang, 11.5, 400.).lh(15.)).color(text_dim()).wrap())
            .child(toggle_row(
                tr(lang, "Filter other voices"),
                tr(lang, "Experimental. Waits for complete phrases to compare with your voice. Stop always works."),
                s.cfg_snapshot.voice.speaker_filter_enabled,
                "sw-speaker-filter",
                |s: &mut CompanionState| {
                    use buadive_voice::SpeakerProfile;
                    let enabled = !s.cfg_snapshot.voice.speaker_filter_enabled;
                    if enabled && SpeakerProfile::load(&SpeakerProfile::default_path()).is_none() {
                        s.toast = Some(tr(s.lang(), "Record your voice first.").into());
                        return;
                    }
                    s.cfg_snapshot.voice.speaker_filter_enabled = enabled;
                    s.commit_config(true);
                    if let Some(deps) = &s.deps { deps.voice.reload(s.cfg_snapshot.voice.clone()); }
                }, k,
            ))
            .child(toggle_row(
                tr(lang, "Context speech correction"),
                tr(lang, "Normalize app & channel names from screen context without changing dictated text."),
                s.cfg_snapshot.voice.contextual_correction,
                "sw-ctx-corr",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.voice.contextual_correction =
                        !s.cfg_snapshot.voice.contextual_correction;
                    s.commit_config(true);
                },
                k,
            ))
            .child(
                line().pt(8.)
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(tr(lang, "Saved memory & history"))
                                    .font(ui_style(lang, 13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(tr(lang, "Wipe local scratchpad, long-term memory, recent tabs, and session logs, and start a fresh context."))
                                    .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                    .color(text_dim())
                                    .wrap(),
                            ),
                    )
                    .child(
                        Button::new(tr(lang, "Clear memory"))
                            .variant(ButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut CompanionState| s.clear_memory())
                            .build(k)
                            .key("btn-clear-memory"),
                    ),
            )
            .child(
                line().pt(8.)
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(tr(lang, "Microphone shortcut"))
                                    .font(ui_style(lang, 13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(
                                    s.hotkey_error
                                        .clone()
                                        .unwrap_or_else(|| {
                                            if s.recording_hotkey {
                                                tr(lang, if cfg!(target_os = "macos") {
                                                    "Press a combination with Cmd, Ctrl, Option or Shift. Esc cancels."
                                                } else {
                                                    "Press Ctrl/Alt/Shift + key now (Esc to cancel)"
                                                }).into()
                                            } else if s.deps.is_some() && !crate::notch::registered() {
                                                tr(lang, "Current shortcut unavailable — record a new one").into()
                                            } else {
                                                tr(lang, "You can also change this from the sidebar.").into()
                                            }
                                        }),
                                )
                                .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                .color(text_dim()),
                            ),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .items_center()
                            .flex_wrap()
                            .child(pill_badge(
                                if s.recording_hotkey {
                                    tr(lang, "Listening for keys…")
                                } else {
                                    &s.cfg_snapshot.hotkeys.toggle_notch
                                },
                                text_primary(),
                            ))
                            .child(if cfg!(target_os = "macos") && !s.recording_hotkey {
                                // A logical key event can already contain a composed character
                                // when Option is down. Register the physical chord instead.
                                rune_kit::ShortcutRecorder::new("btn-record-hotkey", &s.mic_recorder,
                                    |s: &mut CompanionState| &mut s.mic_recorder)
                                    .label(tr(lang, "Record microphone shortcut"))
                                    .width(190.)
                                    .on_change(|s, next, _| {
                                        let key = next.ok_or_else(|| rune::ShortcutError::InvalidAccelerator(
                                            tr(s.lang(), "Choose a microphone shortcut").into()))?;
                                        s.apply_recorded_hotkey(key.to_string().replace("super+", "Cmd+"));
                                        if let Some(message) = &s.hotkey_error {
                                            return Err(rune::ShortcutError::Backend(message.clone()));
                                        }
                                        Ok(())
                                    })
                                    .build(k)
                            } else {
                                Button::new(tr(lang, if s.recording_hotkey { "Cancel" } else { "Record shortcut" }))
                                    .variant(if s.recording_hotkey {
                                        ButtonVariant::Contrast
                                    } else {
                                        ButtonVariant::Neutral
                                    })
                                    .control_size(ControlSize::Regular)
                                    .on_press(|s: &mut CompanionState| s.start_recording_hotkey())
                                    .build(k)
                                    .key("btn-record-hotkey")
                            }),
                    ),
            )
            .child(if cfg!(target_os = "macos") && !s.recording_hotkey {
                line()
                    .child(col().grow(1.).shrink().min_w(0.).child(
                        TextInput::new(&s.hotkey_edit)
                            .width(None)
                            .on_edit(|s: &mut CompanionState| &mut s.hotkey_edit)
                            .on_submit(|s: &mut CompanionState, _| s.apply_typed_hotkey())
                            .label(tr(lang, "Type a shortcut, e.g. Cmd+Shift+K"))
                            .build(k)
                            .key("manual-mic-shortcut"),
                    ))
                    .child(Button::new(tr(lang, "Apply shortcut"))
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut CompanionState| s.apply_typed_hotkey())
                        .build(k)
                        .key("apply-mic-shortcut"))
            } else { col() }),
    );

    col().w_full().gap(16.).child(appearance).child(tasks).child(safety).child(other)
}
