//! Provider UI: the provider roster and the BYOK credentials card.
//!
//! Each BYOK provider owns one small module (`openai`, `anthropic`, `gemini`,
//! `freebuff`) describing its labels, text fields and provider-only extras. The
//! shared card layout, presets row and connection test stay here.

use super::*;

mod anthropic;
mod freebuff;
mod gemini;
pub(super) mod openai;
pub(super) mod trace_engine;

/// Everything that differs between BYOK provider cards.
struct ByokUi {
    key_label: &'static str,
    key_placeholder: &'static str,
    key_edit: fn(&CompanionState) -> &TextEdit,
    key_edit_mut: fn(&mut CompanionState) -> &mut TextEdit,
    endpoint_label: &'static str,
    url_placeholder: &'static str,
    url_edit: Option<fn(&CompanionState) -> &TextEdit>,
    url_edit_mut: Option<fn(&mut CompanionState) -> &mut TextEdit>,
    url_note: Option<&'static str>,
    presets: &'static [(&'static str, &'static str)],
    extras: fn(&CompanionState, &Kit) -> El,
}

fn provider_ui(kind: &ProviderKind) -> Option<&'static ByokUi> {
    let ui = match kind {
        ProviderKind::OpenAiByok => &openai::UI,
        ProviderKind::AnthropicByok => &anthropic::UI,
        ProviderKind::GeminiByok => &gemini::UI,
        ProviderKind::FreebuffByok => &freebuff::UI,
        _ => return None,
    };
    Some(ui)
}

fn no_extras(_: &CompanionState, _: &Kit) -> El {
    row()
}

/// 1-click endpoint chips for the OpenAI-compatible provider card.
fn presets_row(spec: &'static ByokUi, s: &CompanionState) -> El {
    let lang = s.lang();
    let url_edit = (spec.url_edit.expect("provider with presets has an endpoint field"))(s);
    let mut presets = row().w_full().flex_wrap().gap(6.0).items_center();
    presets = presets.child(field_label(tr(lang, "Presets")));
    for &(label, url) in spec.presets {
        let active = url_edit.text.trim().eq_ignore_ascii_case(url);
        let target_url = url.to_string();
        let url_edit_mut = spec.url_edit_mut.expect("provider with presets has an endpoint field");
        presets = presets.child(
            row()
                .key(format!("byok-preset-{label}"))
                .px(8.0)
                .py(4.0)
                .radius(5.0)
                .fill(if active { bg_hover() } else { bg_elevated() })
                .border(1.0, if active { text_primary().alpha(0.55) } else { border_subtle() })
                .hover(bg_hover())
                .on_press(move |s: &mut CompanionState| {
                    *url_edit_mut(s) = TextEdit::new(&target_url);
                    s.commit_config(true);
                })
                .child(
                    text(label)
                        .font(inter_style(11.0, if active { 600.0 } else { 400.0 }).lh(14.0))
                        .color(if active { text_primary() } else { text_muted() }),
                ),
        );
    }
    presets
}

/// Inline BYOK API Key + Custom endpoint + live "Test API" card rendered right inside
/// the provider area in Settings → Model.
pub(super) fn build_byok_config_section(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let spec = provider_ui(&s.cfg_snapshot.provider).unwrap_or(&gemini::UI);

    let key_edit = (spec.key_edit)(s);
    let key_edit_mut = spec.key_edit_mut;
    let key_label = tr(lang, spec.key_label);
    let key_input = TextInput::new(key_edit)
        .secure()
        .width(None)
        .placeholder(spec.key_placeholder)
        .on_edit(move |s: &mut CompanionState| key_edit_mut(s))
        .on_blur(|s: &mut CompanionState, _| s.commit_config(true))
        .label(key_label)
        .build(k);

    let url_input = if let Some(note) = spec.url_note {
        field_label(tr(lang, note))
    } else {
        let url_edit = (spec.url_edit.expect("BYOK provider needs an endpoint field"))(s);
        let url_edit_mut = spec.url_edit_mut.expect("BYOK provider needs an endpoint field");
        TextInput::new(url_edit)
            .width(None)
            .placeholder(spec.url_placeholder)
            .on_edit(move |s: &mut CompanionState| url_edit_mut(s))
            .on_blur(|s: &mut CompanionState, _| s.commit_config(true))
            .label(tr(lang, "Custom endpoint"))
            .build(k)
    };

    let status_el = if let Some((ok, ref msg)) = s.byok_test_status {
        text(msg.clone())
            .font(ui_style(lang, 12.5, 500.).lh(17.))
            .color(if ok { success_color() } else { warning_color() })
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    } else {
        field_label(tr(lang, "Changes save when you leave a field or click Save."))
    };

    col().w_full().pt(14.).gap(12.)
        .border_sides([1., 0., 0., 0.], border_subtle())
        .child(
            (if stack { col() } else { row() }).w_full().gap(12.)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(4.0)
                        .child(field_label(key_label))
                        .child(key_input),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(4.0)
                        .child(field_label(tr(lang, spec.endpoint_label)))
                        .child(url_input),
                ),
        )
        .child((spec.extras)(s, k))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    Button::new(tr(lang, if s.byok_testing { "Testing…" } else { "Test connection" }))
                        .disabled(s.byok_testing)
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Small)
                        .on_press(|s: &mut CompanionState| s.test_current_byok())
                        .build(k)
                        .key("btn-test-byok"),
                )
                .child(status_el.shrink().min_w(0.).grow(1.)),
        )
}

pub(super) fn provider_button(s: &CompanionState, p: &ProviderStatus, k: &Kit, prefix: &str) -> El {
    let lang = s.lang();
    let kind = p.kind.clone();
    if kind.is_byok() {
        let pk = kind.clone();
        return Button::new(tr(lang, "Configure API"))
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut CompanionState| {
                let id = s.cfg_snapshot.account_id(&pk);
                s.choose_account(pk.clone(), id);
                s.settings_page = 0;
            })
            .build(k)
            .key(format!("{prefix}-{}", p.id));
    }
    if let Some(old) = p.needs_update() {
        let label = if prefix == "welcome" {
            i18n::copy_provider_update_cmd(lang, kind.short_name())
        } else {
            tr(lang, "Copy update command").to_string()
        };
        let command = old.update_command.clone();
        return Button::new(label)
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut CompanionState| {
                let lang = s.lang();
                s.copy_text(&command, tr(lang, "update command"));
                // The welcome screen has no toast.
                s.connection_note = s.toast.as_ref().map(|t| i18n::run_in_terminal_note(lang, t, &command));
            })
            .build(k)
            .key(format!("{prefix}-update-{}", p.id));
    }
    let installed = p.installed;
    let is_signed_in = p.signed_in == Some(true);
    let verb = tr(lang, if s.connecting.as_ref() == Some(&kind) {
        if s.logging_out { "Signing out…" } else if installed { "Signing in…" } else { "Installing…" }
    } else if is_signed_in {
        "Signed in"
    } else if installed {
        "Sign in"
    } else if crate::dependencies::package(&kind).is_some() {
        "Install"
    } else {
        "Setup guide"
    });
    let label = if prefix == "welcome" {
        format!("{verb}  ·  {}", kind.short_name())
    } else {
        verb.to_string()
    };
    Button::new(label)
        .variant(if is_signed_in { ButtonVariant::GhostMuted } else { ButtonVariant::Neutral })
        .disabled(is_signed_in || s.connecting.is_some() || s.discovering_providers || s.live_status.running)
        .on_press(move |s: &mut CompanionState| s.connect_provider(kind.clone(), installed, false))
        .build(k)
        .key(format!("{prefix}-{}", p.id))
}

pub(super) fn provider_settings(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let mut roster = col().w_full();
    for p in &s.providers {
        let (status_en, color) = if p.kind.is_byok() {
            ("Built in", text_muted())
        } else if p.needs_update().is_some() {
            ("Outdated", warning_color())
        } else if p.signed_in == Some(true) {
            ("Signed in", success_color())
        } else if p.installed {
            ("Installed", text_muted())
        } else {
            ("Optional", text_dim())
        };
        let status = tr(lang, status_en);
        let name = s.cfg_snapshot.account(&p.kind)
            .map(|a| format!("{} · {}", p.short_label, a.name)).unwrap_or_else(|| p.label.clone());
        let detail = i18n::provider_models_detail(lang, &p.protocol, p.models.len());
        let summary = col().gap(4.)
            .child(text(name.clone()).truncate().help(name).font(ui_style(lang, 14., 520.)).color(text_primary()))
            .child(text(detail).truncate().font(ui_style(lang, 12.5, 420.)).color(text_dim()));
        let summary = if stack { summary.w_full() } else { summary.grow(1.).shrink().min_w(0.) };
        let actions = row().items_center().gap(12.).flex_wrap()
            .child(pill_badge(status, color)).child(accounts::controls(s, p, k, "roster"));
        let line = if stack { col().child(summary).child(actions.w_full()) }
            else { row().items_center().child(summary).child(actions) };
        roster = roster.child(line.key(format!("roster-{}", p.id))
            .w_full().py(13.).gap(10.).border_sides([1., 0., 0., 0.], border_subtle()));
    }
    let roster_card = col().w_full().gap(14.).child(accounts::panel(s, k));
    #[cfg(target_os = "linux")]
    let roster_card = roster_card.child(super::jev::panel(s, k, stack));
    roster_card
        .child(section_card(tr(lang, "Provider availability"), col().w_full().gap(10.)
            .child(field_label(s.connection_note.as_deref().unwrap_or_else(|| tr(lang, "Each provider uses its selected account."))))
            .child(roster)))
}
