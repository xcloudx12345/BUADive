use super::super::*;

pub(super) fn control_settings(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let line = || if stack { col().w_full().gap(8.) } else { row().w_full().items_center().justify_between().gap(12.) };
    let label_column = || if stack { col().w_full() } else { col().grow(1.).shrink().min_w(0.) };
    let notch_mode_idx = match s.cfg_snapshot.notch_mode {
        NotchMode::Compact => 0,
        NotchMode::Detailed => 1,
    };
    let appearance = section_card(
        "Window and startup",
        col()
            .w_full()
            .gap(10.0)
            .child(
                line()
                    .child(
                        label_column()
                            .gap(2.0)
                            .child(
                                text("Notch style")
                                    .font(inter_style(13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text("Choose how much detail to show. On Windows, click the text area to type; right-click to switch views.")
                                    .font(inter_style(11.5, 400.0).lh(15.0))
                                    .color(text_dim())
                                    .wrap(),
                            ),
                    )
                    .child(
                        SegmentedControl::new(&["Compact", "Detailed"], Some(notch_mode_idx))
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
                "Show notch at bottom",
                "Keep browser tabs clear. The panel floats above the bottom edge and expands upward.",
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
                "Floating notch",
                "Show a rounded panel with a gap at the top of the screen.",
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
                "Hide notch",
                &format!("Keep the notch off screen. Shortcuts, the {TRAY} icon and Esc to stop still work."),
                s.cfg_snapshot.hide_notch,
                "sw-hide-notch",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.hide_notch = !s.cfg_snapshot.hide_notch;
                    s.commit_config(true);
                },
                k,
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
                    s.commit_config(true);
                    crate::notch::wake();
                },
                k,
            ))
            .child(toggle_row(
                &format!("Close to {TRAY}"),
                &format!("Closing the window hides it to the {TRAY} while keeping the Dynamic Notch and shortcuts active."),
                s.cfg_snapshot.close_to_tray,
                "sw-close-tray",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.close_to_tray = !s.cfg_snapshot.close_to_tray;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                if cfg!(target_os = "linux") { "Start at login" } else { "Start with Windows" },
                if cfg!(target_os = "linux") { "Launch quietly in the background (notch + tray) when you sign in." } else { "Launch quietly in the background (notch + tray) when you sign in to Windows." },
                s.cfg_snapshot.launch_at_startup,
                "sw-launch-startup",
                |s: &mut CompanionState| {
                    let next = !s.cfg_snapshot.launch_at_startup;
                    match crate::startup::set_launch_at_startup(next) {
                        Ok(()) => {
                            s.cfg_snapshot.launch_at_startup = next;
                            s.commit_config(true);
                            s.toast = Some(if next {
                                (if cfg!(target_os = "linux") { "Will launch quietly in the background at login" } else { "Will launch quietly in the background when Windows starts" }).into()
                            } else {
                                (if cfg!(target_os = "linux") { "Removed from startup" } else { "Removed from Windows startup" }).into()
                            });
                        }
                        Err(e) => {
                            s.toast = Some(format!("Startup setting failed: {e:#}"));
                        }
                    }
                },
                k,
            )),
    );
    let tasks = section_card("Task execution", col().w_full().gap(10.)
            .child(toggle_row("Live typing", "Start after three words while typing", s.live_word_steer,
                "sw-3word", |s| s.live_word_steer = !s.live_word_steer, k))
            .child(toggle_row(
                "Show agent cursor",
                "Follow clicks and gestures on screen. The notch shows what BUA is doing.",
                s.cfg_snapshot.animate_cursor,
                "sw-cursor",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.animate_cursor = !s.cfg_snapshot.animate_cursor;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                "Follow screen changes",
                "Watch for changes during a task.",
                s.cfg_snapshot.dom_event_steering,
                "sw-dom",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.dom_event_steering = !s.cfg_snapshot.dom_event_steering;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                "Mouse override",
                "Cancel when you move the mouse quickly during a glide.",
                s.cfg_snapshot.human_override_enabled,
                "sw-override",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.human_override_enabled = !s.cfg_snapshot.human_override_enabled;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                "Stream actions incrementally",
                "Dispatch validated actions as tokens arrive instead of waiting for full replies.",
                s.cfg_snapshot.streaming_execution,
                "sw-stream-exec",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.streaming_execution = !s.cfg_snapshot.streaming_execution;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                "Keep my mouse free",
                if cfg!(target_os = "linux") { "Use accessible controls or independent touch taps on Hyprland. Block gestures that need your mouse." } else { "Use accessible controls and skip mouse gestures. Apps can still take keyboard focus." },
                s.cfg_snapshot.pointer_independent_mode,
                "sw-ptr-indep",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.pointer_independent_mode = !s.cfg_snapshot.pointer_independent_mode;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                "Number controls in screenshots",
                "Label up to 48 targets to help the model click the right control.",
                s.cfg_snapshot.set_of_mark_enabled,
                "sw-som",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.set_of_mark_enabled = !s.cfg_snapshot.set_of_mark_enabled;
                    s.commit_config(true);
                },
                k,
            )),
    );
    let safety = section_card("Permissions and network", col().w_full().gap(10.)
            .child(toggle_row(
                "Bypass action permissions",
                "Allow sending, posting, commenting and deleting without asking first.",
                !s.cfg_snapshot.confirm_dialog_enabled,
                "sw-confirm-dlg",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.confirm_dialog_enabled = !s.cfg_snapshot.confirm_dialog_enabled;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                "Track network health",
                "Detect weak or offline internet and distinguish it from slow AI providers.",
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
                                .unwrap_or_else(|| "Internet health · ready to check".into()),
                        )
                        .font(inter_style(11.5, 450.0).lh(15.0))
                        .color(if s.live_status.network_badge.is_some() {
                            Color::srgb(0xFBBF24)
                        } else {
                            text_muted()
                        }),
                    )
                    .child(
                        Button::new(if s.network_checking { "Checking…" } else { "Check network" })
                            .disabled(s.network_checking)
                            .variant(ButtonVariant::Neutral)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut CompanionState| s.check_network_now())
                            .build(k)
                            .key("btn-check-network"),
                    ),
            ),
    );
    let other = section_card("Voice and memory", col().w_full().gap(10.)
            .children(cfg!(windows).then(|| toggle_row(
                "Hold to talk",
                "Hold the microphone shortcut to speak. Release to finish without stopping the task.",
                s.cfg_snapshot.hotkeys.hold_to_talk,
                "sw-hold-to-talk",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.hotkeys.hold_to_talk = !s.cfg_snapshot.hotkeys.hold_to_talk;
                    s.commit_config(true);
                },
                k,
            )))
            .children(cfg!(windows).then(|| toggle_row(
                "Unfiltered microphone",
                "Skips the noise removal of the audio driver, which can cut the first sounds of words.",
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
            .child(toggle_row(
                "Context speech correction",
                "Normalize app & channel names from screen context without changing dictated text.",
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
                                text("Saved memory & history")
                                    .font(inter_style(13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text("Wipe local scratchpad, long-term memory, recent tabs, and session logs, and start a fresh context.")
                                    .font(inter_style(11.5, 400.0).lh(15.0))
                                    .color(text_dim())
                                    .wrap(),
                            ),
                    )
                    .child(
                        Button::new("Clear memory")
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
                                text("Microphone shortcut")
                                    .font(inter_style(13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(
                                    s.hotkey_error
                                        .clone()
                                        .unwrap_or_else(|| {
                                            if s.recording_hotkey {
                                                if cfg!(target_os = "macos") {
                                                    "Press a combination with Cmd, Ctrl, Option or Shift. Esc cancels.".into()
                                                } else {
                                                    "Press Ctrl/Alt/Shift + key now (Esc to cancel)".into()
                                                }
                                            } else if s.deps.is_some() && !crate::notch::registered() {
                                                "Current shortcut unavailable — record a new one".into()
                                            } else {
                                                "You can also change this from the sidebar.".into()
                                            }
                                        }),
                                )
                                .font(inter_style(11.5, 400.0).lh(15.0))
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
                                    "Listening for keys…"
                                } else {
                                    &s.cfg_snapshot.hotkeys.toggle_notch
                                },
                                text_primary(),
                            ))
                            .child(
                                Button::new(if s.recording_hotkey { "Cancel" } else { "Record shortcut" })
                                    .variant(if s.recording_hotkey {
                                        ButtonVariant::Contrast
                                    } else {
                                        ButtonVariant::Neutral
                                    })
                                    .control_size(ControlSize::Regular)
                                    .on_press(|s: &mut CompanionState| s.start_recording_hotkey())
                                    .build(k)
                                    .key("btn-record-hotkey"),
                            ),
                    ),
            )
            .child(if cfg!(target_os = "macos") && !s.recording_hotkey {
                line()
                    .child(col().grow(1.).shrink().min_w(0.).child(
                        TextInput::new(&s.hotkey_edit)
                            .width(None)
                            .on_edit(|s: &mut CompanionState| &mut s.hotkey_edit)
                            .on_submit(|s: &mut CompanionState, _| s.apply_typed_hotkey())
                            .label("Type a shortcut, e.g. Cmd+Shift+K")
                            .build(k)
                            .key("manual-mic-shortcut"),
                    ))
                    .child(Button::new("Apply shortcut")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut CompanionState| s.apply_typed_hotkey())
                        .build(k)
                        .key("apply-mic-shortcut"))
            } else { col() }),
    );

    col().w_full().gap(16.).child(appearance).child(tasks).child(safety).child(other)
}
