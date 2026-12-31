//! Responsive companion layout in logical points.
use super::*;

pub(super) const SIDEBAR: f32 = 240.;
const BAR: f32 = 46.;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub compact: bool,
    pub stack: bool,
    width: f32,
    height: f32,
}

impl Layout {
    pub fn new((width, height): (f32, f32)) -> Self {
        let compact = width < 800. || height < 400.;
        let width = (width - if compact { 0. } else { SIDEBAR }).max(0.);
        Self {
            compact,
            stack: width < 500.,
            width,
            height: (height - 34. - if compact { BAR } else { 0. }).max(0.),
        }
    }

    pub fn home(self, s: &CompanionState, k: &Kit, motion: bool, composer: El) -> El {
        let lang = s.lang();
        let mut pane = col()
            .key("home")
            .grow(1.)
            .shrink()
            .min_h(0.)
            .min_w(0.)
            .w_full()
            .center()
            .gap(12.)
            .clip_rounded(0.);
        let small = self.width < 430.;
        // Leave the lower edge clear for provider notices, including during resize.
        if self.height < 232. {
            pane = pane.pb(36.);
        } else {
            pane = pane.child(
                text(tr(lang, if s.voice_ui.listening { "Listening…" } else { "What can I do for you?" }))
                    .key("home-heading")
                    .font(ui_style(lang, if small { 23. } else { 31. }, 560.))
                    .color(text_primary())
                    .truncate(),
            );
            if self.height > 275. {
                let shortcut = &s.cfg_snapshot.hotkeys.toggle_notch;
                let tip = if s.voice_ui.listening {
                    tr(lang, "Speak naturally or type below").to_owned()
                } else if s.voice_ui.monitoring && s.cfg_snapshot.voice.wake_on_hey_dive {
                    i18n::home_wake_tip(lang, shortcut)
                } else if small {
                    i18n::home_small_tip(lang, shortcut)
                } else {
                    i18n::home_default_tip(lang, &shortcut.replace('+', " + "))
                };
                let mut hint = row().key("home-hint").h(19.).gap(7.).items_center();
                if s.voice_ui.listening {
                    let mut meter = row().key("voice-level").h_full().items_center().gap(2.);
                    for (i, sample) in s
                        .voice_ui
                        .waveform
                        .iter()
                        .rev()
                        .step_by(3)
                        .take(5)
                        .enumerate()
                    {
                        let amplitude = if motion {
                            (sample - 0.12).clamp(0., 0.88)
                        } else {
                            0.
                        };
                        meter = meter.child(
                            el().size(4., 4.)
                                .radius(2.)
                                .fill(Color::srgb(
                                    [0xAE91EF, 0xD39DDC, 0xFFC391, 0xAFD5C7, 0x7FE3D4][i],
                                ))
                                .scale(0.65 + 0.65 * amplitude)
                                .scale_motion(rune::Spring::new(0.16, 0.)),
                        );
                    }
                    hint = hint.child(meter);
                }
                pane = pane.child(hint.child(text(tip).font(ui_style(lang, 14., 430.).lh(19.)).color(text_muted()).truncate()));
            }
        }
        let mut pane = pane.child(composer.max_w(736.));
        if self.compact && self.height > 420. {
            pane = pane.child(super::shell::ultra_shortcut(s, k, "home-ultra-fast").w(164.));
        }
        pane
    }
}

// Quantization suppresses background noise and unnecessary visual updates.
#[cfg(target_os = "linux")]
pub fn level(voice: &VoiceUiState) -> f32 {
    let peak = voice
        .waveform
        .iter()
        .rev()
        .take(4)
        .copied()
        .fold(0., f32::max);
    ((peak - 0.12).max(0.) * 12.).round().min(10.) / 10.
}

pub fn navigation(s: &CompanionState) -> El {
    let lang = s.lang();
    let item = |key: &'static str, en_label: &'static str, active: bool| {
        let label = tr(lang, en_label);
        row()
            .key(key)
            .role("button")
            .label(label)
            .px(10.)
            .h(30.)
            .center()
            .radius(7.)
            .fill(if active {
                bg_hover()
            } else {
                Color::TRANSPARENT
            })
            .hover(bg_elevated())
            .press_scale(0.96)
            .child(text(label).font(ui_style(lang, 12., 550.)).color(if active {
                text_primary()
            } else {
                text_muted()
            }))
    };
    row()
        .key("compact-navigation")
        .w_full()
        .h(BAR)
        .px(10.)
        .gap(2.)
        .items_center()
        .fill(bg_sidebar())
        .border_sides([0., 0., 1., 0.], border_subtle())
        .child(
            item(
                "mobile-timeline",
                "Timeline",
                !s.menu_open && s.tab == ActiveTab::Timeline,
            )
            .on_press(|s: &mut CompanionState| {
                s.menu_open = false;
                s.fresh_session = false;
                s.tab = ActiveTab::Timeline;
            }),
        )
        .child(
            item(
                "mobile-settings",
                "Settings",
                !s.menu_open && s.tab == ActiveTab::Models,
            )
            .on_press(|s: &mut CompanionState| {
                s.menu_open = false;
                s.tab = ActiveTab::Models;
            }),
        )
        .child(
            item("mobile-recent", "Recent", s.menu_open)
                .on_press(|s: &mut CompanionState| s.menu_open = !s.menu_open),
        )
        .child(
            text(i18n::model_effort_label(lang, &s.cfg_snapshot))
                .pl(6.)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
                .font(ui_style(lang, 11., 450.))
                .color(text_dim()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_and_fields_adapt_to_window_size() {
        assert!(Layout::new((799., 720.)).compact);
        assert!(!Layout::new((800., 720.)).compact);
        assert!(Layout::new((900., 399.)).compact);
        assert!(Layout::new((499., 720.)).stack);
        assert!(!Layout::new((500., 720.)).stack);
    }
}
