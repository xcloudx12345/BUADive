//! Gemini BYOK provider card, including the free-key request saver.

use super::super::*;
use super::ByokUi;

fn key_edit(s: &CompanionState) -> &TextEdit {
    &s.gemini_key_edit
}

fn key_edit_mut(s: &mut CompanionState) -> &mut TextEdit {
    &mut s.gemini_key_edit
}

fn url_edit(s: &CompanionState) -> &TextEdit {
    &s.gemini_url_edit
}

fn url_edit_mut(s: &mut CompanionState) -> &mut TextEdit {
    &mut s.gemini_url_edit
}

fn extras(s: &CompanionState, k: &Kit) -> El {
    let lang = s.lang();
    toggle_row(
        tr(lang, "Free Gemini key"),
        tr(lang, "Sends fewer requests by waiting for the end of your sentence, and asks another free model when one is at its limit. With Flash-Lite selected, Helium draws and plans complex tasks."),
        s.cfg_snapshot.api().gemini_free_key,
        "sw-gemini-free-key",
        |s: &mut CompanionState| {
            let api = s.cfg_snapshot.api_mut();
            api.gemini_free_key = !api.gemini_free_key;
            s.commit_config(true);
        },
        k,
    )
}

pub(super) const UI: ByokUi = ByokUi {
    key_label: "Gemini access key",
    key_placeholder: "AIza...",
    key_edit,
    key_edit_mut,
    endpoint_label: "Custom endpoint (optional)",
    url_placeholder: "https://generativelanguage.googleapis.com",
    url_edit: Some(url_edit),
    url_edit_mut: Some(url_edit_mut),
    url_note: None,
    presets: &[],
    extras,
};
