use super::*;
use buadive_providers::jev;

/// Only holds a new draft. The editor never receives a saved key or environment value.
pub(super) struct KeyForm {
    pub(super) edit: TextEdit,
    notice: Option<&'static str>,
    confirming: bool,
}

impl KeyForm {
    pub(super) fn new() -> Self {
        Self {
            edit: TextEdit::new("").secure(),
            notice: None,
            confirming: false,
        }
    }

    fn save(&mut self) {
        let key = self.edit.text.trim();
        if key.is_empty() || self.confirming {
            return;
        }
        if key.contains(char::is_whitespace) {
            self.notice = Some("Enter a single API key without spaces.");
        } else if jev::save_key(key).is_ok() {
            *self = Self::new();
            self.notice = Some("Key saved on this device.");
        } else {
            self.notice =
                Some("Could not save the key. Check the key and your config folder permissions.");
        }
    }

    fn remove(&mut self) {
        if !self.confirming {
            self.confirming = true;
            self.notice = Some("Remove the saved Jev key from this device?");
        } else if jev::remove_key().is_ok() {
            *self = Self::new();
            self.notice = Some("Saved key removed.");
        } else {
            self.confirming = false;
            self.notice = Some("Could not remove the key. Check your config folder permissions.");
        }
    }
}

pub(super) fn panel(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let form = &s.jev_key;
    let saved = s.deps.is_some() && jev::has_saved_key();
    let configured = s.deps.is_some() && jev::is_configured();
    let status = tr(lang, match (saved, configured) {
        (true, true) => "Using the saved key. Removing it restores TYPESAFE_API_KEY if set.",
        (true, false) => "The saved key is unavailable. Replace or remove it to continue.",
        (false, true) => "Using TYPESAFE_API_KEY. A saved key takes priority.",
        (false, false) => {
            "Jev is unavailable until you save an API key here or set TYPESAFE_API_KEY."
        }
    });
    let editor = TextInput::new(&form.edit)
        .secure()
        .label(tr(lang, "TypeSafe Jev API key"))
        .width(None)
        .placeholder(tr(lang, if saved {
            "Paste a replacement key"
        } else {
            "Type or paste an API key"
        }))
        .on_edit(|s: &mut CompanionState| &mut s.jev_key.edit)
        .on_change(|s: &mut CompanionState, _| {
            s.jev_key.notice = None;
            s.jev_key.confirming = false;
        })
        .on_submit(|s: &mut CompanionState, _| s.jev_key.save())
        .on_key_preview(|s: &mut CompanionState, event, _| {
            if event.key != Key::Escape {
                return false;
            }
            s.jev_key = KeyForm::new();
            true
        })
        .build(k)
        .key("jev-key");
    let mut buttons = row().gap(6.).items_center().flex_wrap();
    if form.confirming {
        buttons = buttons.child(
            Button::new(tr(lang, "Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut CompanionState| {
                    s.jev_key.confirming = false;
                    s.jev_key.notice = None;
                })
                .build(k)
                .key("jev-keep"),
        );
    } else {
        buttons = buttons.child(
            Button::new(tr(lang, if saved { "Replace key" } else { "Save key" }))
                .variant(ButtonVariant::Contrast)
                .disabled(form.edit.text.trim().is_empty())
                .on_press(|s: &mut CompanionState| s.jev_key.save())
                .build(k)
                .key("jev-save"),
        );
    }
    if saved {
        buttons = buttons.child(
            Button::new(tr(lang, if form.confirming {
                "Confirm removal"
            } else {
                "Remove key"
            }))
            .variant(ButtonVariant::Neutral)
            .on_press(|s: &mut CompanionState| s.jev_key.remove())
            .build(k)
            .key("jev-remove"),
        );
    }
    let entry = if stack {
        col().w_full().gap(8.).child(editor).child(buttons)
    } else {
        row()
            .w_full()
            .items_center()
            .gap(8.)
            .child(col().grow(1.).shrink().min_w(0.).child(editor))
            .child(buttons)
    };
    let mut body = col()
        .w_full()
        .gap(8.)
        .child(field_label(status).w_full().wrap())
        .child(entry);
    if let Some(notice) = form.notice {
        body = body.child(field_label(tr(lang, notice)).w_full().wrap().color(text_primary()));
    }
    section_card("TypeSafe Jev", body.child(toggle_row(
        tr(lang, "Faster desktop navigation"),
        tr(lang, "If local matching fails, send only short navigation commands to TypeSafe Jev. Jev receives no screenshots. API charges may apply."),
        s.cfg_snapshot.jev_navigation,
        "sw-jev-navigation",
        |s: &mut CompanionState| {
            s.cfg_snapshot.jev_navigation = !s.cfg_snapshot.jev_navigation;
            s.commit_config(true);
        },
        k,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_editor_accepts_typing_and_paste_without_copying_or_revealing_the_draft() {
        let mut form = KeyForm::new();
        assert!(form.edit.text.is_empty());
        form.edit
            .key(&KeyEvent::from(Key::Text("demo-".into())), None);
        form.edit.paste("clipboard");
        assert_eq!(form.edit.text, "demo-clipboard");
        assert!(form.edit.is_masked());
        form.edit.key(&KeyEvent::from(Key::Command('a')), None);
        for key in ['c', 'x'] {
            assert!(
                form.edit
                    .key(&KeyEvent::from(Key::Command(key)), None)
                    .copy
                    .is_none()
            );
        }
        assert_eq!(form.edit.text, "demo-clipboard");
    }
}
