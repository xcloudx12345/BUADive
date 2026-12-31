use super::super::*;

pub(crate) fn build_tests_pane(s: &CompanionState, k: &Kit) -> El {
    let lang = s.lang();
    let busy = s.test_running;
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            col()
                .gap(2.0)
                .child(
                    text(tr(lang, "Tests"))
                        .font(ui_style(lang, 17.0, 600.0).lh(22.0))
                        .color(text_primary()),
                )
                .child(
                    text(tr(lang, "Sandbox tests use a temporary window. Live tests control your desktop."))
                        .font(ui_style(lang, 12.5, 400.0).lh(17.0))
                        .color(text_muted()),
                ),
        )
        .child(
            Button::new(tr(lang, "Clear results"))
                .variant(ButtonVariant::GhostMuted)
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut CompanionState| s.test_results.clear())
                .build(k)
                .key("btn-clear-tests"),
        );

    let suite_row = row()
        .w_full()
        .flex_wrap()
        .gap(8.0)
        .child(
            Button::new(tr(lang, "Sandbox controls"))
                .disabled(busy)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut CompanionState| s.run_deterministic_sandbox())
                .build(k)
                .key("btn-t1"),
        )
        .child(
            Button::new(tr(lang, "Sandbox agent"))
                .disabled(busy)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut CompanionState| {
                    s.run_single_test(
                        "Sandbox End-to-End (LLM)",
                        "In the BUADive Sandbox Target window, type 'Hello Rune' into the text box, click Submit Query, toggle Enable Turbo, and click Increment Counter, then call done.".into(),
                        TestMode::Sandbox,
                    );
                })
                .build(k)
                .key("btn-t2"),
        )
        .child(
            Button::new(tr(lang, "Live calculator"))
                .disabled(busy)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut CompanionState| {
                    s.run_single_test(
                        "Live Calculator 57*8",
                        "Open Calculator and compute 57 * 8, then report the result.".into(),
                        TestMode::Live,
                    );
                })
                .build(k)
                .key("btn-t3"),
        )
        .child(
            Button::new(tr(lang, "Live YouTube"))
                .disabled(busy)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut CompanionState| {
                    s.run_single_test(
                        "Live YouTube MrBeast",
                        "Open YouTube and go directly to MrBeast's channel videos.".into(),
                        TestMode::Live,
                    );
                })
                .build(k)
                .key("btn-t4"),
        );

    let custom_bar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            el().grow(1.0).shrink().min_w(0.0).child(
                TextInput::new(&s.custom_test_edit)
                    .width(None)
                    .placeholder(tr(lang, "Enter a desktop task"))
                    .on_edit(|s: &mut CompanionState| &mut s.custom_test_edit)
                    .label(tr(lang, "Custom benchmark prompt"))
                    .build(k),
            ),
        )
        .child(
            Button::new(tr(lang, "Run on desktop"))
                .disabled(busy)
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut CompanionState| {
                    let p = s.custom_test_edit.text.trim().to_string();
                    if !p.is_empty() {
                        s.run_single_test("Desktop task", p, TestMode::Live);
                    }
                })
                .build(k)
                .key("btn-custom-test"),
        );

    let mut results_col = col().w_full().gap(8.0);
    if s.test_results.is_empty() {
        results_col = results_col.child(
            text(tr(lang, "Your results will appear here."))
                .font(ui_style(lang, 12.5, 400.0).lh(17.0))
                .color(text_dim())
                .py(10.0),
        );
    } else {
        for (i, r) in s.test_results.iter().rev().enumerate() {
            let accent = if r.passed { success_color() } else { warning_color() };
            let mut row_top = row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(pill_badge(tr(lang, if r.passed { "Passed" } else { "Failed" }), accent))
                .child(
                    text(r.name.clone())
                        .font(ui_style(lang, 13.0, 600.0).lh(17.0))
                        .color(text_primary())
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(
                    text(i18n::test_result_meta(lang, r.mode, r.steps, r.duration_ms))
                        .font(ui_style(lang, 11.0, 400.0).lh(14.0))
                        .color(text_muted()),
                );
            if let Some(ref rid) = r.run_id {
                let rid = rid.clone();
                row_top = row_top.child(
                    Button::new(tr(lang, "Inspect trace"))
                        .variant(ButtonVariant::GhostMuted)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut CompanionState| {
                            s.fresh_session = false;
                            s.selected_run_id = Some(rid.clone());
                            s.tab = ActiveTab::Timeline;
                        })
                        .build(k)
                        .key(format!("btn-tr-{i}")),
                );
            }
            results_col = results_col.child(
                col()
                    .key(format!("res-{i}"))
                    .w_full()
                    .px(14.0)
                    .py(11.0)
                    .gap(5.0)
                    .radius(8.0)
                    .fill(bg_code())
                    .border(1.0, border_subtle())
                    .child(row_top)
                    .child(
                        text(r.details.clone())
                            .font(ui_style(lang, 11.5, 400.0).lh(16.0))
                            .color(text_muted())
                            .wrap(),
                    ),
            );
        }
    }

    col()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .w_full()
        .px(24.0)
        .py(20.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(header)
        .child(section_card(tr(lang, "Choose a test"), col().w_full().gap(10.0).child(suite_row).child(custom_bar)))
        .child(section_card(tr(lang, "Results"), results_col))
}
