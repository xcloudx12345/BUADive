//! macOS access that BUA Dive needs, with ways to fix what is missing.
use super::super::*;
use std::process::Command;

/// Matches `CFBundleIdentifier` in `scripts/Info.plist`.
const BUNDLE_ID: &str = "com.buadive.app";

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Allowed,
    NotAsked,
    Off,
}

#[derive(Clone, Copy)]
pub(crate) struct Permissions {
    screen: Access,
    accessibility: Access,
    microphone: Access,
    /// Access belongs to the terminal when the bare binary runs, so only the app can reset its own.
    bundled: bool,
}

impl Permissions {
    /// Reads the current state without showing a system prompt.
    pub(crate) fn check() -> Self {
        let on = |allowed| if allowed { Access::Allowed } else { Access::Off };
        Self {
            screen: on(buadive_cursor::screenshot::can_record_screen()),
            accessibility: on(buadive_uia::ax::trusted()),
            microphone: buadive_voice::microphone_access().map_or(Access::NotAsked, on),
            bundled: crate::package::installed_path().is_ok(),
        }
    }

    pub(crate) fn preview(screen: bool) -> Self {
        Self {
            screen: if screen { Access::Allowed } else { Access::Off },
            accessibility: Access::Allowed,
            microphone: Access::Allowed,
            bundled: true,
        }
    }

    /// The microphone is left out because typed tasks work without it.
    fn missing(&self) -> usize {
        [self.screen, self.accessibility].iter().filter(|a| **a != Access::Allowed).count()
    }
}

struct Item {
    title: &'static str,
    purpose: &'static str,
    /// Service name for `tccutil`.
    service: &'static str,
    /// Section of Privacy & Security in System Settings.
    pane: &'static str,
}

const SCREEN: Item = Item {
    title: "Screen Recording",
    purpose: "Required to see the screen and take screenshots.",
    service: "ScreenCapture",
    pane: "Privacy_ScreenCapture",
};
const ACCESSIBILITY: Item = Item {
    title: "Accessibility",
    purpose: "Required to read apps, click and type.",
    service: "Accessibility",
    pane: "Privacy_Accessibility",
};
const MICROPHONE: Item = Item {
    title: "Microphone",
    purpose: "Only needed for spoken commands.",
    service: "Microphone",
    pane: "Privacy_Microphone",
};

fn run(command: &mut Command) -> Result<(), String> {
    match command.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()),
        Err(e) => Err(e.to_string()),
    }
}

fn open_settings(s: &mut CompanionState, item: &Item) {
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{}", item.pane);
    if let Err(e) = run(Command::new("/usr/bin/open").arg(url)) {
        s.toast = Some(i18n::system_settings_failed(s.lang(), &e));
    }
}

/// Forgets the saved choice, which macOS keeps for an older build even when the switch looks on.
fn reset(s: &mut CompanionState, item: &Item) {
    let lang = s.lang();
    let title = tr(lang, item.title);
    s.toast = Some(match run(Command::new("/usr/bin/tccutil").args(["reset", item.service, BUNDLE_ID])) {
        Ok(()) => i18n::permission_reset_ok(lang, title),
        Err(e) => i18n::permission_reset_err(lang, title, &e),
    });
    s.permissions = Permissions::check();
}

fn permission_row(lang: UiLanguage, item: &'static Item, access: Access, bundled: bool, k: &Kit, stack: bool) -> El {
    let (label_en, color) = match access {
        Access::Allowed => ("Allowed", success_color()),
        Access::NotAsked => ("Not asked yet", text_muted()),
        Access::Off => ("Not allowed", warning_color()),
    };
    let details = col().gap(4.)
        .child(row().gap(10.).items_center()
            .child(text(tr(lang, item.title)).font(ui_style(lang, 14., 510.).lh(19.)).color(text_primary()))
            .child(pill_badge(tr(lang, label_en), color).key(format!("permission-{}", item.service))))
        .child(text(tr(lang, item.purpose)).w_full().wrap().font(ui_style(lang, 12.5, 420.).lh(18.)).color(text_dim()));
    let mut actions = row().gap(8.).items_center();
    if access == Access::Off {
        if bundled {
            actions = actions.child(Button::new(tr(lang, "Reset")).variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut CompanionState| reset(s, item))
                .build(k).key(format!("permission-reset-{}", item.service)));
        }
        actions = actions.child(Button::new(tr(lang, "Open System Settings"))
            .on_press(|s: &mut CompanionState| open_settings(s, item))
            .build(k).key(format!("permission-open-{}", item.service)));
    }
    if stack {
        col().w_full().py(6.).gap(8.).child(details.w_full()).child(actions)
    } else {
        row().w_full().py(6.).gap(18.).items_center().justify_between()
            .child(details.grow(1.).shrink().min_w(0.)).child(actions)
    }
}

pub(super) fn permission_settings(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let p = s.permissions;
    let summary = tr(lang, match p.missing() {
        0 => "BUA Dive has the access it needs to control this Mac.",
        1 => "One required permission is missing.",
        _ => "Two required permissions are missing.",
    });
    let any_off = [p.screen, p.accessibility, p.microphone].contains(&Access::Off);
    let help = tr(lang, if p.bundled {
        "Turn on BUA Dive in System Settings, then quit and reopen it. If it is already on there, that access may belong to an older build. Press Reset, reopen BUA Dive and allow access again."
    } else {
        "Turn on the terminal that runs BUA Dive in System Settings, then restart that terminal."
    });
    section_card(tr(lang, "Permissions"), col().w_full().gap(10.)
        .child(field_label(summary))
        .child(permission_row(lang, &SCREEN, p.screen, p.bundled, k, stack))
        .child(permission_row(lang, &ACCESSIBILITY, p.accessibility, p.bundled, k, stack))
        .child(permission_row(lang, &MICROPHONE, p.microphone, p.bundled, k, stack))
        .children(any_off.then(|| field_label(help)))
        .child(row().child(Button::new(tr(lang, "Check again")).variant(ButtonVariant::GhostMuted)
            .on_press(|s: &mut CompanionState| s.permissions = Permissions::check())
            .build(k).key("permissions-check"))))
}
