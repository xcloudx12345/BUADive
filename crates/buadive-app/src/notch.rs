use crate::i18n::{self, tr};
use anyhow::{anyhow, Result};
use buadive_agent::{AgentHarness, harness::{Activity, LiveStatus}};
use buadive_core::{AppConfig, NotchMode, SteeringHub, UiLanguage};
use buadive_voice::VoiceEngine;
use fontdue::Font;
use buadive_cursor::typography::{inter, char_advance, draw_text};
use keyframe::ease;
use keyframe::functions::{EaseInOutCubic, EaseInOutQuart, EaseInOutQuad, EaseOutCubic};
use parking_lot::RwLock;
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    Stroke, Transform,
};
#[cfg(windows)]
#[path = "notch/windows.rs"]
mod platform;
#[cfg(any(windows, test))]
#[path = "notch/placement.rs"]
mod placement;
#[cfg(windows)]
pub use platform::reset_position;
#[cfg(target_os = "macos")]
#[path = "notch/macos.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "notch/linux.rs"]
mod platform;

#[cfg(unix)]
pub use platform::attach;
#[cfg(target_os = "linux")]
pub use platform::control;
pub use platform::{rebind, registered, release_shortcut, wake};
use platform::{ensure_timer, escape_down, hide, present, run_notch_window, Window};

/// Sleek, compact MacBook-Pro–style Dynamic Notch dimensions (logical px, DPI-scaled cleanly).
const IDLE_W: i32 = 60;
const FLOATING_GAP: f32 = 10.0;
const IDLE_H: i32 = 30;
const COMPACT_W: i32 = 342;
const COMPACT_H: i32 = 36;
const COMPACT_OUT_PAD_TOP: f32 = 8.0;
const COMPACT_OUT_LINE_H: f32 = 16.0;
const COMPACT_OUT_PAD_BOT: f32 = 11.0;
const REPLY_PAGE_LINES: usize = 18;
const REPLY_NAV_H: f32 = 28.;
const EXP_W: i32 = 492;
const EXP_BASE_H: i32 = 114;
const ROW1_Y0: f32 = 6.0;
const ROW1_H: f32 = 28.0;
const ROW_H: f32 = 24.0;
const EXPAND_PAD_TOP: f32 = 4.0;
const EXPAND_LINE_H: f32 = 15.5;
const EXPAND_PAD_BOT: f32 = 10.0;
const MAX_EXPAND_LINES: usize = 7;


static LENS_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
/// Whether the tray icon is up. Without it, a window hidden to the tray could not be reopened.
static TRAY_READY: AtomicBool = AtomicBool::new(false);

pub fn tray_ready() -> bool {
    TRAY_READY.load(Ordering::Acquire)
}

pub struct NotchShared {
    pub harness: AgentHarness,
    pub voice: VoiceEngine,
    pub hub: SteeringHub,
    pub config: Arc<RwLock<AppConfig>>,
    pub open_companion: Arc<AtomicBool>,
    pub quit: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TrayCommand {
    Open,
    Quit,
}

impl TrayCommand {
    /// Menu item identifier. Windows reports 0 when the menu is dismissed.
    fn id(self) -> usize {
        match self {
            TrayCommand::Open => 1,
            TrayCommand::Quit => 2,
        }
    }

    fn from_id(id: usize) -> Option<Self> {
        [TrayCommand::Open, TrayCommand::Quit].into_iter().find(|c| c.id() == id)
    }

    /// Hands the request to the companion, which owns the app window and the exit path.
    fn signal(self, open_companion: &AtomicBool, quit: &AtomicBool) {
        match self {
            TrayCommand::Open => open_companion.store(true, Ordering::SeqCst),
            TrayCommand::Quit => quit.store(true, Ordering::SeqCst),
        }
    }
}

struct NotchRows<'a> {
    lang: UiLanguage,
    flash: Option<(&'a str, f32)>,
    activity: Activity,
    clock: &'a str,
    seconds: f32,
    speech: &'a str,
    partial: &'a str,
    thinking: &'a str,
    tools: &'a str,
    tool_history: &'a [String],
    output: &'a str,
    show_compact_output: bool,
    reading_aloud: bool,
    monitoring: bool,
    output_page: usize,
    reply_lines: &'a [String],
    network_badge: Option<&'a str>,
    cli_startup: Option<&'a str>,
    speaking: bool,
    compact: bool,
    running: bool,
    listening: bool,
    typing_active: bool,
    draft: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NotchHit {
    Idle,
    None,
    Stop,
    Mic,
    TypeBox,
    Send,
    HideOutput,
    ReplyPage(usize),
    ToggleMode,
}

#[derive(Clone, Copy, Default)]
struct RowGeometry {
    row_y: [(f32, f32); 4],
    detail_y: (f32, f32),
    total_h: f32,
}

#[derive(Clone, Copy, Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    // Exact critically damped solution. Retarget without resetting the current velocity.
    fn advance(&mut self, target: f32, dt: f32, reduced: bool) -> bool {
        let rate = std::f32::consts::TAU / 0.31;
        let decay = (-rate * dt).exp();
        let offset = self.value - target;
        let slope = self.velocity + rate * offset;
        self.value = target + (offset + slope * dt) * decay;
        self.velocity = (self.velocity - rate * slope * dt) * decay;
        if reduced || ((self.value - target).abs() < 0.0005 && self.velocity.abs() < 0.01) {
            self.value = target;
            self.velocity = 0.;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, Default)]
struct NotchMotion {
    open: Spring,
    detail: Spring,
    drawer: Spring,
    lift: Spring,
    pressed: bool,
}

impl NotchMotion {
    fn new(floating: bool) -> Self {
        let lift = Spring { value: if floating { 1. } else { 0. }, velocity: 0. };
        Self { lift, ..Self::default() }
    }

    // Idle repaints can run without an animation tick, e.g. after losing focus.
    // Keep the painted silhouette and platform inset on the same saved setting.
    fn sync_idle_lift(&mut self, floating: bool) {
        if self.open.value == 0. && !self.pressed {
            self.lift = Self::new(floating).lift;
        }
    }

    fn advance(&mut self, expanded: bool, compact: bool, extra: f32, dt: f32, reduced: bool) -> bool {
        // A held idle notch grows by about 22 x 3 points, below the content reveal.
        // Release retargets these same springs so even a quick tap carries its velocity.
        let (open_target, detail_target) = match (expanded, compact, self.pressed) {
            (false, _, true) => (0.062, 0.033),
            (false, _, false) => (0., 0.),
            (true, true, true) => (1., 0.06),
            (true, true, false) => (1., 0.),
            (true, false, _) => (1., 1.),
        };
        let open = self.open.advance(open_target, dt, reduced);
        let detail = self.detail.advance(detail_target, dt, reduced);
        let drawer = self.drawer.advance(extra, dt, reduced);
        open && detail && drawer
    }

    // Follow the visible layout on reversals. Both layouts meet at the wave.
    fn shows_compact(self) -> bool {
        self.detail.value < 0.58 * self.open.value
    }

    fn compact_opacity(self) -> f32 {
        reveal(self.open.value, 0.48) * (1. - reveal(self.detail.value / 0.58, 0.12))
    }

    fn header_y(self) -> f32 {
        let idle = IDLE_H as f32 * 0.5;
        let compact = COMPACT_H as f32 * 0.5;
        let detailed = ROW1_Y0 + ROW1_H * 0.5;
        idle + (compact - idle) * self.open.value + (detailed - compact) * self.detail.value
    }

    // Detailed mode extends the compact shell. Both contributions decay on collapse.
    fn width(self) -> f32 {
        IDLE_W as f32 + (COMPACT_W - IDLE_W) as f32 * self.open.value
            + (EXP_W - COMPACT_W) as f32 * self.detail.value
    }

    fn height(self) -> f32 {
        IDLE_H as f32 + (COMPACT_H - IDLE_H) as f32 * self.open.value
            + (EXP_BASE_H - COMPACT_H) as f32 * self.detail.value + self.drawer.value
    }

    #[cfg(any(target_os = "macos", test))]
    fn moving(self) -> bool {
        self.open.velocity != 0. || self.detail.velocity != 0. || self.drawer.velocity != 0.
            || self.lift.velocity != 0.
    }
}

struct NotchWindowState {
    shared: Arc<NotchShared>,
    font_bold: Option<&'static Font>,
    font_reg: Option<&'static Font>,
    expanded: bool,
    motion: NotchMotion,
    press_origin: Option<NotchHit>,
    expanded_row: Option<usize>,
    hovered_row: Option<usize>,
    hovered_stop: bool,
    hovered_hide: bool,
    tracking_mouse: bool,
    last_interaction: Instant,
    was_working: bool,
    output_page: usize,
    page_timestamp: Option<Instant>,
    page_scale: f32,
    reply_lines: Vec<String>,
    dismissed_output_at: Option<Instant>,
    animation_origin: Instant,
    mic_until: Option<Instant>,
    last_tick: Instant,
    scale: f32,
    wave: SoundWave,
    timer_running: bool,
    stop_flash_until: Option<Instant>,
    typing_active: bool,
    draft: String,
    draft_selected: bool,
    pending_surrogate: Option<u16>,
    text_session: u64,
    /// When the reply last written on the screen was published.
    caption: Option<Instant>,
    bubble: Option<Instant>,
    drafted: String,
    draft_at: Option<[u8; 2]>,
}

static NOTCH_STATE: OnceLock<Arc<parking_lot::Mutex<Option<NotchWindowState>>>> = OnceLock::new();

fn state_slot() -> &'static Arc<parking_lot::Mutex<Option<NotchWindowState>>> {
    NOTCH_STATE.get_or_init(|| Arc::new(parking_lot::Mutex::new(None)))
}

fn bua_logo_pixmap() -> &'static Pixmap {
    static LOGO: OnceLock<Pixmap> = OnceLock::new();
    LOGO.get_or_init(|| {
        let raw = include_bytes!(concat!(env!("OUT_DIR"), "/logo.rgba"));
        let mut pix = Pixmap::new(256, 256).expect("256x256 logo pixmap");
        let dst = pix.data_mut();
        // Convert straight RGBA (from build.rs) -> premultiplied RGBA (required by tiny_skia!)
        for (s, d) in raw.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            let a = s[3] as u16;
            d[0] = ((s[0] as u16 * a + 127) / 255) as u8;
            d[1] = ((s[1] as u16 * a + 127) / 255) as u8;
            d[2] = ((s[2] as u16 * a + 127) / 255) as u8;
            d[3] = s[3];
        }
        pix
    })
}

/// Spawns the native MacBook Pro–style Dynamic Notch overlay on a dedicated UI thread.
/// Uses zero idle CPU/GPU when collapsed and idle.
pub fn spawn_dynamic_notch(shared: Arc<NotchShared>) -> Result<()> {
    *state_slot().lock() = Some(NotchWindowState {
        shared: Arc::clone(&shared),
        font_bold: inter(true),
        font_reg: inter(false),
        expanded: false,
        motion: NotchMotion::new({ let cfg = shared.config.read(); cfg.floating_notch || cfg.bottom_notch }),
        press_origin: None,
        expanded_row: None,
        hovered_row: None,
        hovered_stop: false,
        hovered_hide: false,
        tracking_mouse: false,
        last_interaction: Instant::now(),
        was_working: false,
        output_page: 0,
        page_timestamp: None,
        page_scale: 0.,
        reply_lines: Vec::new(),
        dismissed_output_at: None,
        animation_origin: Instant::now(),
        mic_until: None,
        last_tick: Instant::now(),
        scale: 1.0,
        wave: SoundWave::default(),
        timer_running: false,
        stop_flash_until: None,
        typing_active: false,
        draft: String::new(),
        draft_selected: false,
        pending_surrogate: None,
        text_session: buadive_voice::next_session(),
        caption: None,
        bubble: None,
        drafted: String::new(),
        draft_at: None,
    });

    std::thread::Builder::new()
        .name("buadive-dynamic-notch".into())
        .spawn(move || {
            if let Err(e) = run_notch_window(shared) {
                tracing::warn!("Dynamic Notch thread exited: {e:#}");
            }
        })?;
    Ok(())
}

fn start_animation(hwnd: Window, st: &mut NotchWindowState) {
    if !st.timer_running {
        st.last_tick = Instant::now();
        ensure_timer(hwnd, st, true);
    }
}

fn toggle_mic(hwnd: Window) {
    if let Some(st) = state_slot().lock().as_mut() {
        let on = st.shared.voice.toggle_listening();
        st.mic_until = on.then(|| Instant::now() + Duration::from_millis(1400));
        if on {
            // DIVE2 §1: Trigger concurrent UIA, readiness, and network preparation on mic activation!
            st.shared.hub.send(buadive_core::SteerEvent::prepare_session(""));
        } else {
            st.expanded_row = None;
        }
        start_animation(hwnd, st);
    }
}

fn trigger_dive_lens_point(hwnd: Window) {
    let Some((x, y)) = buadive_cursor::cursor_pos() else { return };
    if let Some(st) = state_slot().lock().as_mut() {
        let rev = LENS_REV.fetch_add(1, Ordering::Relaxed);
        let sel = st.shared.harness.lens.append_gesture(
            buadive_cursor::LensGesture::Point { x, y },
            buadive_cursor::LensMode::ShowMe,
            rev,
        );
        let _ = sel.show_preview();
        let lang = st.shared.config.read().ui_language;
        st.shared
            .harness
            .set_status_text(tr(lang, "Dive Lens pinned · ask or act (Esc to clear)"));
        st.shared
            .hub
            .send(buadive_core::SteerEvent::prepare_session(""));
        if !st.shared.voice.is_listening() && st.shared.voice.ui_state().ready {
            st.shared.voice.start_listening();
        }
        start_animation(hwnd, st);
    }
}

fn toggle_notch_mode(hwnd: Window) {
    let mut guard = state_slot().lock();
    let Some(st) = guard.as_mut() else { return };
    let next_mode = {
        let mut cfg = st.shared.config.write();
        cfg.notch_mode = cfg.notch_mode.toggled();
        let _ = cfg.save();
        cfg.notch_mode
    };
    if next_mode == NotchMode::Compact {
        st.expanded_row = None;
    }
    start_animation(hwnd, st);
    drop(guard);
    render_and_present(hwnd);
}

/// Dismiss only this reply. The next reply has a different timestamp.
pub fn dismiss_output() {
    if let Some(st) = state_slot().lock().as_mut() {
        #[cfg(windows)]
        {
            st.dismissed_output_at = st.shared.harness.status().output_updated_at;
            if st.caption.take().is_some() || !st.drafted.is_empty() {
                st.drafted.clear();
                buadive_cursor::clear_caption();
            }
        }
        #[cfg(unix)]
        { st.dismissed_output_at = live_status(st).output_updated_at; }
        st.hovered_hide = false;
        st.expanded_row = None;
    }
}

fn is_effective_compact(st: &NotchWindowState, running: bool, listening: bool, output_fresh: bool, cli_booting: bool) -> bool {
    let pref_compact = st.shared.config.read().notch_mode == NotchMode::Compact;
    // Always use the sleek compact pill for passive background CLI cold-starts when idle!
    // Both modes share the reading drawer after a run. Keep detailed progress during work.
    st.typing_active || !st.draft.is_empty() || pref_compact
        || (!running && (output_fresh || (cli_booting && !listening)))
}

/// The agent's status as the notch shows it. A reply written on the screen doesn't hold the notch open.
fn live_status(st: &NotchWindowState) -> LiveStatus {
    let cfg = st.shared.config.read();
    notch_status(st.shared.harness.status(), cfg.shows_answers_on_screen() || cfg.reply_bubbles)
}

fn notch_status(mut live: LiveStatus, on_screen: bool) -> LiveStatus {
    if on_screen && !waiting_for_reply(&live) {
        live.output_updated_at = None;
        #[cfg(windows)]
        live.output_text.clear();
    }
    live
}

/// Use the same snapshot for the caption and the drawer, including the frame
/// where a streamed draft becomes a completed answer.
fn update_caption(st: &mut NotchWindowState, live: &LiveStatus, on: bool) {
    let draft = live.draft_text.trim();
    if on && !draft.is_empty() {
        if draft != st.drafted || st.draft_at != live.reply_at {
            draft.clone_into(&mut st.drafted);
            st.draft_at = live.reply_at;
            buadive_cursor::stream_caption_at(draft, live.reply_at);
        }
        return;
    }
    let text = live.output_text.trim();
    let latest = live.output_updated_at.filter(|at| {
        on && !text.is_empty() && !live.output_quiet && (!cfg!(windows) || Some(*at) != st.dismissed_output_at)
    });
    if latest == st.caption && st.drafted.is_empty() { return; }
    let new = latest.filter(|_| latest != st.caption);
    st.caption = latest;
    st.drafted.clear();
    match new {
        Some(_) => buadive_cursor::show_caption_at(text, buadive_cursor::reading_time(text), live.reply_at),
        None => buadive_cursor::clear_caption(),
    }
}

/// Returns whether the agent's latest output should be shown in the compact output drawer.
/// Stays visible once emitted until the user clicks Hide (or Stop); any newer output automatically
/// replaces an unhidden one or re-expands the notch height when previously hidden.
/// Never pops open for user-triggered cancel notices (`"Cancelled by user."`).
fn is_compact_output_visible(
    output_text: &str,
    output_updated_at: Option<Instant>,
    dismissed_output_at: Option<Instant>,
) -> bool {
    let trimmed = output_text.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("Cancelled by user.")
        || trimmed.eq_ignore_ascii_case("Stopped by user.")
    {
        return false;
    }
    output_updated_at.is_some_and(|at| dismissed_output_at != Some(at))
}

fn compact_output_lines(output: &str, font: Option<&Font>, scale: f32) -> Vec<String> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let max_w = (COMPACT_W as f32 - 74.0) * scale;
    let px = 11.8 * scale;
    wrap_text_lines(trimmed, font, px, max_w, usize::MAX)
}

fn compact_output_target_h(output: &str, show: bool, font: Option<&Font>, scale: f32) -> f32 {
    if !show {
        return 0.0;
    }
    reply_height(&compact_output_lines(output, font, scale))
}

// Keep navigation stationary and avoid leaving a single orphan line on the last page.
fn reply_page_size(count: usize) -> usize {
    let pages = count.div_ceil(REPLY_PAGE_LINES).max(1);
    count.div_ceil(pages).max(1)
}

fn reply_height(lines: &[String]) -> f32 {
    if lines.is_empty() {
        return 0.0;
    }
    let nav = if lines.len() > REPLY_PAGE_LINES { REPLY_NAV_H } else { 0. };
    let n = reply_page_size(lines.len()) as f32;
    (COMPACT_OUT_PAD_TOP + n * COMPACT_OUT_LINE_H + COMPACT_OUT_PAD_BOT + nav).max(34.0)
}

fn compact_hide_button_bounds(lw: f32) -> (f32, f32, f32, f32) {
    // Clean subtle monochrome "Hide" pill tucked on top-right of the compact output drawer
    let x1 = lw - 10.0;
    let x0 = x1 - 42.0;
    let y0 = COMPACT_H as f32 + 5.0;
    let y1 = y0 + 20.0;
    (x0, y0, x1, y1)
}

fn stop_icon_bounds(motion: NotchMotion, compact: bool) -> (f32, f32, f32, f32) {
    let w = motion.width();
    if compact {
        let cx = w - 20.0;
        let cy = motion.header_y();
        return (cx - 17.0, cy - 17.0, cx + 17.0, cy + 17.0);
    }
    // Compact 24x24 circular stop icon button on top-right (Row 1), with generous click target
    let cx = w - 22.0;
    let cy = ROW1_Y0 + ROW1_H * 0.5;
    (cx - 20.0, cy - 17.0, cx + 20.0, cy + 17.0)
}

fn compute_row_geometry(expanded_row: Option<usize>, extra_h: f32) -> RowGeometry {
    let mut g = RowGeometry::default();
    let mut y = ROW1_Y0;
    for r in 0..4 {
        let rh = if r == 0 { ROW1_H } else { ROW_H };
        g.row_y[r] = (y, y + rh);
        y += rh;
        if expanded_row == Some(r) && extra_h > 1.0 {
            g.detail_y = (y, y + extra_h);
            y += extra_h;
        }
    }
    g.total_h = (EXP_BASE_H as f32) + extra_h;
    g
}

fn hit_test_expanded(st: &NotchWindowState, client_x: i32, client_y: i32) -> NotchHit {
    // The body can reverse a transition before the individual controls appear.
    if st.motion.open.value <= 0.48 {
        return NotchHit::ToggleMode;
    }
    let live = live_status(st);
    let listening = st.shared.voice.is_listening();
    let compact_out = is_compact_output_visible(
        &live.output_text,
        live.output_updated_at,
        st.dismissed_output_at,
    );
    let compact = st.motion.shows_compact();
    let lx = client_x as f32 / st.scale.max(0.5);
    let ly = client_y as f32 / st.scale.max(0.5);
    let reading_aloud = st.shared.voice.speech_guard().is_speaking();
    if live.running || listening || reading_aloud {
        let (sx0, sy0, sx1, sy1) = stop_icon_bounds(st.motion, compact);
        if lx >= sx0 && lx <= sx1 && ly >= sy0 && ly <= sy1 {
            return NotchHit::Stop;
        }
    }
    if compact {
        let lw = st.motion.width();
        let total_h = st.motion.height();
        if compact_out && st.motion.drawer.value > 12.0 {
            let (hx0, hy0, hx1, hy1) = compact_hide_button_bounds(lw);
            if !waiting_for_reply(&live) && lx >= hx0 - 4.0 && lx <= hx1 + 4.0 && ly >= hy0 - 3.0 && ly <= hy1 + 4.0 {
                return NotchHit::HideOutput;
            }
            if ly >= total_h - REPLY_NAV_H && ly <= total_h {
                let count = st.reply_lines.len();
                if count > REPLY_PAGE_LINES {
                    return if lx < 90. && st.output_page > 0 {
                        NotchHit::ReplyPage(st.output_page - 1)
                    } else if lx > lw - 90. && st.output_page + 1 < count.div_ceil(REPLY_PAGE_LINES) {
                        NotchHit::ReplyPage(st.output_page + 1)
                    } else {
                        NotchHit::None
                    };
                }
            }
        }
        if lx >= 0.0 && lx <= lw && ly >= 0.0 && ly <= total_h {
            if ly <= COMPACT_H as f32 {
                let stop_active = live.running || listening || reading_aloud;
                let mic_cx = if stop_active { lw - 46.0 } else { lw - 22.0 };
                if (st.typing_active || !st.draft.is_empty()) && (lx - (mic_cx - 28.)).abs() <= 12. {
                    return NotchHit::Send;
                }
                if (lx - mic_cx).abs() <= 13.0 {
                    return NotchHit::Mic;
                }
                return if cfg!(windows) { NotchHit::TypeBox } else { NotchHit::ToggleMode };
            }
            // Reading or selecting a page must never change the saved notch mode.
        }
        return NotchHit::None;
    }
    if cfg!(windows) && ly <= ROW1_Y0 + ROW1_H && lx >= 32. && lx < EXP_W as f32 - 45. {
        return NotchHit::TypeBox;
    }
    let g = compute_row_geometry(st.expanded_row, st.motion.drawer.value);
    if lx >= 0.0 && lx <= EXP_W as f32 && ly >= 0.0 && ly <= g.total_h {
        return NotchHit::ToggleMode;
    }
    NotchHit::None
}

fn update_hover(st: &mut NotchWindowState, client_x: i32, client_y: i32) {
    if !st.expanded {
        st.hovered_row = None;
        st.hovered_stop = false;
        st.hovered_hide = false;
        return;
    }
    let hit = hit_test_expanded(st, client_x, client_y);
    st.hovered_stop = hit == NotchHit::Stop;
    st.hovered_hide = hit == NotchHit::HideOutput;
    st.hovered_row = (hit == NotchHit::ToggleMode).then_some(0);
}

fn inside_notch(st: &NotchWindowState, x: i32, y: i32) -> bool {
    x >= 0 && y >= 0 && x < (st.motion.width() * st.scale).round() as i32
        && y < (st.motion.height() * st.scale).round() as i32
}

fn drag_preview(hwnd: Window, st: &mut NotchWindowState, inside: bool) {
    if st.press_origin.is_some() && st.motion.pressed != inside {
        st.motion.pressed = inside;
        start_animation(hwnd, st);
    }
}

#[derive(Clone, Copy)]
enum ButtonPhase { Down, Up, Cancel }

// Stop and Hide act immediately. A release can only activate the original target.
fn press_action(origin: &mut Option<NotchHit>, phase: ButtonPhase, hit: NotchHit) -> NotchHit {
    match phase {
        ButtonPhase::Down => {
            *origin = matches!(hit, NotchHit::Idle | NotchHit::ToggleMode).then_some(hit);
            if origin.is_some() { NotchHit::None } else { hit }
        }
        ButtonPhase::Up => origin.take().filter(|old| *old == hit).unwrap_or(NotchHit::None),
        ButtonPhase::Cancel => {
            *origin = None;
            NotchHit::None
        }
    }
}

fn notch_button(hwnd: Window, phase: ButtonPhase, x: i32, y: i32) {
    let mut guard = state_slot().lock();
    let Some(st) = guard.as_mut() else { return };
    let hit = if matches!(phase, ButtonPhase::Cancel) || !inside_notch(st, x, y) {
        NotchHit::None
    } else if st.expanded {
        hit_test_expanded(st, x, y)
    } else {
        NotchHit::Idle
    };
    let action = press_action(&mut st.press_origin, phase, hit);
    if st.motion.pressed != st.press_origin.is_some() {
        st.motion.pressed = st.press_origin.is_some();
        start_animation(hwnd, st);
    }
    match action {
        NotchHit::Idle => {
            if cfg!(windows) {
                st.typing_active = true;
                st.expanded = true;
                start_animation(hwnd, st);
                drop(guard);
                #[cfg(windows)]
                platform::activate_focus(hwnd);
                render_and_present(hwnd);
            } else {
                drop(guard);
                toggle_mic(hwnd);
            }
        }
        NotchHit::Send => {
            st.typing_active = true;
            drop(guard);
            #[cfg(windows)]
            handle_notch_char(hwnd, '\r');
        }
        NotchHit::Mic => {
            drop(guard);
            toggle_mic(hwnd);
        }
        NotchHit::TypeBox => {
            st.typing_active = true;
            st.draft_selected = false;
            st.expanded = true;
            start_animation(hwnd, st);
            drop(guard);
            #[cfg(windows)]
            platform::activate_focus(hwnd);
            render_and_present(hwnd);
        }
        NotchHit::Stop => {
            let live = live_status(st);
            // While reading a completed answer, stop audio only. Keep the answer
            // and the user's listening mode in place.
            if !live.running && st.shared.voice.speech_guard().cancel_on_barge_in() {
                st.hovered_stop = false;
                start_animation(hwnd, st);
                return;
            }
            let _ = buadive_cursor::emergency_release_all_inputs();
            st.shared.hub.request_cancel();
            st.shared.voice.speech_guard().cancel_on_barge_in();
            st.shared.voice.stop_listening();
            st.mic_until = None;
            st.shared.harness.lens.clear();
            st.expanded_row = None;
            st.hovered_stop = false;
            st.dismissed_output_at = live.output_updated_at;
            if live.running {
                let lang = st.shared.config.read().ui_language;
                st.shared.harness.set_status_text(tr(lang, "Stopping…"));
            }
            st.stop_flash_until = Some(Instant::now() + Duration::from_millis(240));
            start_animation(hwnd, st);
            drop(guard);
            render_and_present(hwnd);
        }
        NotchHit::ReplyPage(page) => {
            st.output_page = page;
            drop(guard);
            render_and_present(hwnd);
        }
        NotchHit::HideOutput => {
            let live = live_status(st);
            st.dismissed_output_at = live.output_updated_at;
            st.hovered_hide = false;
            start_animation(hwnd, st);
            drop(guard);
            render_and_present(hwnd);
        }
        NotchHit::ToggleMode => {
            let live = live_status(st);
            let listening = st.shared.voice.is_listening();
            let has_out = is_compact_output_visible(
                &live.output_text,
                live.output_updated_at,
                st.dismissed_output_at,
            );
            // If only passively showing first-time CLI boot while idle, clicking starts mic
            if !live.running && !listening && !has_out {
                drop(guard);
                toggle_mic(hwnd);
                return;
            }
            // Click toggles cleanly between Compact and Full Original Detailed Notch!
            {
                let mut cfg = st.shared.config.write();
                cfg.notch_mode = cfg.notch_mode.toggled();
                let _ = cfg.save();
            }
            st.expanded_row = None;
            st.hovered_hide = false;
            start_animation(hwnd, st);
            drop(guard);
            render_and_present(hwnd);
        }
        NotchHit::None => {}
    }
}

/// WM_CHAR supplies UTF-16 units, including surrogate pairs for pasted/IME text.
#[cfg(any(windows, test))]
fn decode_notch_unit(unit: u16, pending: &mut Option<u16>) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) { *pending = Some(unit); return None; }
    if (0xDC00..=0xDFFF).contains(&unit) {
        return pending.take().and_then(|high| char::from_u32(
            0x10000 + ((u32::from(high) - 0xD800) << 10) + u32::from(unit) - 0xDC00));
    }
    *pending = None;
    char::from_u32(u32::from(unit))
}

#[cfg(windows)]
pub(super) fn handle_notch_utf16(hwnd: Window, unit: u16) {
    let ch = {
        let mut guard = state_slot().lock();
        let Some(st) = guard.as_mut().filter(|st| st.typing_active) else { return };
        decode_notch_unit(unit, &mut st.pending_surrogate)
    };
    if let Some(ch) = ch { handle_notch_char(hwnd, ch); }
}

#[test]
fn notch_input_preserves_vietnamese_and_surrogate_pairs() {
    let mut pending = None;
    let decoded: String = "Mở trình duyệt 👋".encode_utf16().filter_map(|u| decode_notch_unit(u, &mut pending)).collect();
    assert_eq!(decoded, "Mở trình duyệt 👋");
    assert_eq!(decode_notch_unit(0xDC00, &mut pending), None);
}

#[cfg(windows)]
pub(super) fn handle_notch_char(hwnd: Window, ch: char) {
    let mut guard = state_slot().lock();
    let Some(st) = guard.as_mut() else { return };
    if !st.typing_active {
        return;
    }
    match ch {
        '\r' | '\n' => {
            let text = st.draft.trim().to_string();
            st.draft.clear();
            st.draft_selected = false;
            st.pending_surrogate = None;
            st.typing_active = false;
            let hub = st.shared.hub.clone();
            let session = st.text_session;
            st.text_session = buadive_voice::next_session();
            start_animation(hwnd, st);
            drop(guard);
            platform::deactivate_focus(hwnd);
            if !text.is_empty() {
                if let Some(commands) = buadive_core::app_command::parse(&text) {
                    hub.send_app_commands(&commands);
                } else {
                    let words = text.split_whitespace().count();
                    hub.send(buadive_core::SteerEvent::text_final(text, words).in_session(session));
                }
            }
            render_and_present(hwnd);
        }
        '\x01' => {
            st.draft_selected = true;
            drop(guard);
            render_and_present(hwnd);
        }
        '\x03' => {
            if st.draft_selected { let _ = buadive_cursor::clipboard_write_text(&st.draft); }
        }
        '\x16' => {
            if let Ok(buadive_cursor::ClipboardContent::Text(text)) = buadive_cursor::clipboard_read(32_000) {
                if st.draft_selected { st.draft.clear(); }
                st.draft_selected = false;
                // Pasted line breaks never submit a command.
                st.draft.extend(text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()));
            }
            drop(guard);
            render_and_present(hwnd);
        }
        '\x08' => {
            if st.draft_selected { st.draft.clear(); } else { st.draft.pop(); }
            st.draft_selected = false;
            st.last_tick = Instant::now();
            drop(guard);
            render_and_present(hwnd);
        }
        '\x1b' => {
            if !st.draft.is_empty() {
                st.draft.clear();
            } else {
                st.typing_active = false;
                start_animation(hwnd, st);
                drop(guard);
                platform::deactivate_focus(hwnd);
                render_and_present(hwnd);
                return;
            }
            st.last_tick = Instant::now();
            drop(guard);
            render_and_present(hwnd);
        }
        c if !c.is_control() => {
            if st.draft_selected { st.draft.clear(); }
            st.draft_selected = false;
            st.draft.push(c);
            st.last_tick = Instant::now();
            drop(guard);
            render_and_present(hwnd);
        }
        _ => {}
    }
}

#[cfg(windows)]
pub(super) fn handle_notch_kill_focus(hwnd: Window) {
    let mut guard = state_slot().lock();
    let Some(st) = guard.as_mut() else { return };
    if st.typing_active {
        st.typing_active = false;
        start_animation(hwnd, st);
        drop(guard);
        render_and_present(hwnd);
    }
}

#[test]
fn release_requires_a_matching_press_and_controls_fire_once() {
    use ButtonPhase::*;
    use NotchHit::{Idle, ToggleMode, Stop, HideOutput};
    let mut origin = None;
    for target in [Idle, ToggleMode] {
        assert_eq!(press_action(&mut origin, Down, target), NotchHit::None);
        assert_eq!(origin, Some(target));
        assert_eq!(press_action(&mut origin, Up, target), target);
        assert_eq!(press_action(&mut origin, Up, target), NotchHit::None);
        for other in [NotchHit::None, Stop, HideOutput] {
            press_action(&mut origin, Down, target);
            assert_eq!(press_action(&mut origin, Up, other), NotchHit::None);
        }
        press_action(&mut origin, Down, target);
        press_action(&mut origin, Cancel, target);
        assert_eq!(press_action(&mut origin, Up, target), NotchHit::None);
    }
    for control in [Stop, HideOutput] {
        assert_eq!(press_action(&mut origin, Down, control), control);
        assert_eq!(press_action(&mut origin, Up, control), NotchHit::None);
    }
}

fn expanded_detail_lines(
    row_idx: usize,
    rows: &NotchRows<'_>,
    font: Option<&Font>,
    scale: f32,
) -> Vec<String> {
    let max_w = (EXP_W as f32 - 36.0) * scale;
    let font_px = 11.5 * scale;
    let source = match row_idx {
        0 => rows.speech.to_string(),
        1 => rows.thinking.to_string(),
        2 => {
            if rows.tool_history.is_empty() {
                rows.tools.to_string()
            } else {
                rows.tool_history
                    .iter()
                    .rev()
                    .take(MAX_EXPAND_LINES)
                    .rev()
                    .map(|item| format!("· {}", item))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        _ => rows.output.to_string(),
    };
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return vec![tr(rows.lang, "(empty)").to_string()];
    }
    wrap_text_lines(trimmed, font, font_px, max_w, MAX_EXPAND_LINES)
}

fn target_extra_height(
    expanded_row: Option<usize>,
    rows: &NotchRows<'_>,
    font: Option<&Font>,
    scale: f32,
) -> f32 {
    let Some(r) = expanded_row else {
        return 0.0;
    };
    let lines = expanded_detail_lines(r, rows, font, scale);
    let n = lines.len().clamp(1, MAX_EXPAND_LINES) as f32;
    EXPAND_PAD_TOP + n * EXPAND_LINE_H + EXPAND_PAD_BOT
}

fn reveal(progress: f32, start: f32) -> f32 {
    let t = ((progress - start) / (1. - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Windows and Linux have a VAD timestamp. A transcript can outlive the audio.
fn mic_speaking(listening: bool, voice: &buadive_voice::VoiceUiState, _bars: &[f32; 16]) -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let hold = Duration::from_millis(if cfg!(windows) { 260 } else { 250 });
        listening && voice.last_voice_frame.is_some_and(|t| t.elapsed() < hold)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        listening && (!voice.partial_transcript.trim().is_empty()
            || voice.rms_level > 0.014
            || _bars.iter().any(|&v| v > 0.18))
    }
}

#[derive(Default)]
struct SoundWave {
    bars: [f32; 16],
    #[cfg(windows)]
    playback: [f32; 16],
    #[cfg(windows)]
    elapsed: f32,
    #[cfg(windows)]
    reading: bool,
}

#[cfg(windows)]
impl SoundWave {
    fn advance(&mut self, mic: Option<&[f32; 16]>, playback: Option<f32>, dt: f32, reduced: bool) {
        if self.reading != playback.is_some() {
            self.playback.fill(0.);
            self.bars.fill(0.);
            self.elapsed = 0.;
            self.reading = playback.is_some();
        }
        // Match the mic's 512-sample buckets at 16 kHz at any display refresh rate.
        if let Some(level) = playback {
            self.elapsed += dt;
            while self.elapsed >= 0.032 {
                self.elapsed -= 0.032;
                self.playback.rotate_left(1);
                self.playback[15] = 0.;
            }
            self.playback[15] = self.playback[15].max(level);
        }
        for (i, bar) in self.bars.iter_mut().enumerate() {
            let target = if self.reading { self.playback[i] } else { mic.map_or(0., |v| v[i]) };
            let rate = if target > *bar { 46.0_f32 } else { 13. };
            *bar = if reduced {
                if mic.is_some() || self.reading { [0.25, 0.55, 0.35, 0.7][i % 4] } else { 0. }
            } else {
                *bar + (target - *bar) * (1. - (-rate * dt).exp())
            };
        }
    }
}

#[cfg(windows)]
#[test]
fn voice_meter_tracks_audio_and_decays_independently_of_refresh_rate() {
    let mut voice = buadive_voice::VoiceUiState { partial_transcript: "earlier words".into(), ..Default::default() };
    assert!(!mic_speaking(true, &voice, &[0.; 16]));
    voice.last_voice_frame = Some(Instant::now());
    assert!(mic_speaking(true, &voice, &[0.; 16]) && !mic_speaking(false, &voice, &[0.; 16]));
    let mut wave = SoundWave::default();
    wave.advance(Some(&[1.; 16]), None, 0.032, false);
    assert!(wave.bars[15] > 0.7);
    wave.advance(None, None, 0.032, false);
    let mut fast = SoundWave::default();
    for _ in 0..4 { fast.advance(Some(&[1.; 16]), None, 0.008, false); }
    for _ in 0..4 { fast.advance(None, None, 0.008, false); }
    assert!((wave.bars[15] - fast.bars[15]).abs() < 0.001);
    wave.advance(None, Some(0.8), 0.016, false);
    assert!(wave.bars[15] > 0. && wave.bars[14] == 0.);
    wave.advance(None, Some(0.), 0.016, false);
    assert!(wave.bars[14] > 0.);
    wave.advance(None, None, 0.016, false);
    assert_eq!(wave.bars, [0.; 16]);
}

fn waiting_for_reply(live: &LiveStatus) -> bool {
    live.running && live.output_text.starts_with("[ASK] ")
}

fn fold_after_idle(elapsed: Duration, engaged: bool, reading: bool) -> bool {
    !engaged && elapsed >= Duration::from_secs(if reading { 9 } else { 5 })
}

#[test]
fn folded_header_keeps_questions_and_active_edits_open() {
    assert!(fold_after_idle(Duration::from_secs(5), false, false));
    assert!(!fold_after_idle(Duration::from_secs(8), false, true));
    assert!(fold_after_idle(Duration::from_secs(9), false, true));
    assert!(!fold_after_idle(Duration::from_secs(90), true, true));
    let mut live = LiveStatus::default();
    live.running = true;
    live.output_text = "[ASK] Which tab?".into();
    assert!(waiting_for_reply(&notch_status(live, true)));
}

fn reply_surfaces(answers: bool, bubbles: bool, positioned: bool, asking: bool) -> (bool, bool) {
    let caption = !asking && (answers || (bubbles && positioned));
    (caption, !asking && bubbles && !caption)
}

#[test]
fn positioned_replies_use_one_surface_and_questions_stay_in_the_notch() {
    for (answers,bubbles,positioned,asking,want) in [
        (true,true,false,false,(true,false)),
        (false,true,true,false,(true,false)),
        (false,true,false,false,(false,true)),
        (true,true,true,true,(false,false)),
        (false,false,true,false,(false,false)),
    ] { assert_eq!(reply_surfaces(answers,bubbles,positioned,asking),want); }
}

fn tick_notch_animation(hwnd: Window) {
    let snapshot = {
        let mut guard = state_slot().lock();
        let Some(st) = guard.as_mut() else { return };
        let dt = st.last_tick.elapsed().as_secs_f32().min(0.05);
        st.last_tick = Instant::now();
        let voice = st.shared.voice.ui_state();
        let live = st.shared.harness.status();
        let on_screen = st.shared.config.read().shows_answers_on_screen();
        let asking = waiting_for_reply(&live);
        let bubbles = st.shared.config.read().reply_bubbles;
        let (caption, history) = reply_surfaces(on_screen, bubbles, live.reply_at.is_some(), asking);
        update_caption(st, &live, caption);
        if history {
            let status = &live;
            if let Some(at) = status.output_updated_at {
                if st.bubble != Some(at) && !status.output_quiet {
                    st.bubble = Some(at);
                    buadive_cursor::bubbles::show(&status.output_text);
                }
            }
        } else if st.bubble.take().is_some() {
            buadive_cursor::bubbles::clear();
        }
        let live = notch_status(live, on_screen || st.shared.config.read().reply_bubbles);
        if live.running
            && !st.typing_active
            && !buadive_cursor::is_synthetic_escape_active()
            && escape_down()
        {
            let _ = buadive_cursor::emergency_release_all_inputs();
            st.shared.harness.lens.clear();
            st.shared.hub.request_cancel();
        }
        let listening = st.shared.voice.is_listening();
        let (active_provider, lang) = {
            let cfg = st.shared.config.read();
            (cfg.provider.clone(), cfg.ui_language)
        };
        let cli_startup = st
            .shared
            .harness
            .providers
            .startup_status_for(&active_provider);
        let cli_booting = cli_startup.is_some() || live.activity == Activity::StartingCli;
        let compact_output_visible = is_compact_output_visible(
            &live.output_text,
            live.output_updated_at,
            st.dismissed_output_at,
        );
        if live.running != st.was_working || st.page_timestamp != live.output_updated_at {
            st.last_interaction = Instant::now();
            st.was_working = live.running;
        }
        if st.page_timestamp != live.output_updated_at {
            st.output_page = 0;
            st.page_timestamp = live.output_updated_at;
            st.reply_lines.clear();
        }
        if !compact_output_visible {
            st.reply_lines.clear();
        } else if st.reply_lines.is_empty() || st.page_scale != st.scale {
            st.page_scale = st.scale;
            st.reply_lines = compact_output_lines(live.output_text.strip_prefix("[ASK] ").unwrap_or(&live.output_text), st.font_reg, st.scale);
            st.output_page = st.output_page.min(st.reply_lines.len().div_ceil(REPLY_PAGE_LINES).saturating_sub(1));
        }
        let output_active = compact_output_visible;
        let engaged = asking || st.tracking_mouse || st.press_origin.is_some()
            || st.typing_active || !st.draft.is_empty() || st.shared.voice.speech_guard().is_speaking();
        if engaged { st.last_interaction = Instant::now(); }
        let folded = cfg!(windows) && fold_after_idle(st.last_interaction.elapsed(), engaged, output_active);
        if folded { st.expanded_row = None; }
        let compact = asking || folded || is_effective_compact(st, live.running, listening, output_active, cli_booting);
        let speaking = mic_speaking(listening, &voice, &st.wave.bars);
        let reading_aloud = st.shared.voice.speech_guard().is_speaking();
        let mic_feedback = st.mic_until.is_some_and(|end| Instant::now() < end);
        let typing = st.typing_active || !st.draft.is_empty();
        st.expanded = typing || (cfg!(windows) && reading_aloud) || mic_feedback || listening || live.running || output_active || cli_booting || st.expanded_row.is_some();
        let speech_str = resolve_speech_text(&voice, &live, st.stop_flash_until, lang);
        let rows = NotchRows {
            lang,
            speech: &speech_str,
            flash: None,
            activity: live.activity,
            clock: &live.output_clock,
            seconds: st.animation_origin.elapsed().as_secs_f32() % 60.0,
            thinking: &live.thinking_text,
            tools: &live.tool_text,
            tool_history: &live.tool_history,
            output: &live.output_text,
            reply_lines: &st.reply_lines,
            output_page: st.output_page,
            reading_aloud,
            monitoring: voice.monitoring,
            show_compact_output: compact && compact_output_visible,
            partial: voice.partial_transcript.trim(),
            network_badge: live.offline_retry.as_deref().or(live.network_badge.as_deref()),
            cli_startup: cli_startup.as_deref(),
            speaking,
            compact,
            running: live.running,
            listening,
            typing_active: st.typing_active,
            draft: &st.draft,
        };
        let target_extra = if !st.expanded {
            0.0
        } else if compact {
            if folded { 0. } else { reply_height(&st.reply_lines) }
        } else {
            target_extra_height(st.expanded_row, &rows, st.font_reg, st.scale)
        };
        #[cfg(target_os = "macos")]
        let reduced = platform::REDUCE_MOTION.load(Ordering::Relaxed);
        #[cfg(not(target_os = "macos"))]
        let reduced = false;
        let lift_target = {
            let cfg = st.shared.config.read();
            #[cfg(windows)]
            let detached = platform::detached();
            #[cfg(not(windows))]
            let detached = false;
            if cfg.floating_notch || cfg.bottom_notch || detached { 1. } else { 0. }
        };
        let lift_settled = st.motion.lift.advance(lift_target, dt, reduced);
        let settled = st.motion.advance(st.expanded, compact, target_extra, dt, reduced);

        #[cfg(windows)]
        {
            let playback = reading_aloud.then(|| st.shared.voice.speech_guard().take_playback_level());
            st.wave.advance(speaking.then_some(&voice.waveform), playback, dt, reduced);
        }
        #[cfg(unix)]
        for (bar, level) in st.wave.bars.iter_mut().zip(voice.waveform) {
            *bar += (level - *bar) * (1.0 - (-22.0 * dt).exp());
        }

        if settled && lift_settled {
            let keep_ticking = (cfg!(windows) && output_active && !folded && !st.tracking_mouse)
                || st.typing_active || (cfg!(windows) && reading_aloud) || mic_feedback || live.running
                || listening
                || cli_booting
                || st.stop_flash_until.is_some_and(|u| Instant::now() < u);
            if !st.expanded || !keep_ticking {
                ensure_timer(hwnd, st, false);
            }
        }
        (voice, live)
    };
    render_frame(hwnd, Some(snapshot));
}

fn resolve_speech_text(
    voice: &buadive_voice::VoiceUiState,
    live: &buadive_agent::LiveStatus,
    stop_flash_until: Option<Instant>,
    lang: UiLanguage,
) -> String {
    if stop_flash_until.is_some_and(|until| Instant::now() < until) {
        return tr(lang, "Stopped").to_string();
    }
    if !voice.partial_transcript.is_empty() {
        voice.partial_transcript.clone()
    } else if live.running && !live.goal.is_empty() {
        live.goal.clone()
    } else if !voice.last_heard.is_empty() {
        voice.last_heard.clone()
    } else if !live.goal.is_empty() {
        live.goal.clone()
    } else if voice.listening {
        tr(lang, "Listening…").to_string()
    } else {
        String::new()
    }
}

fn flash_strength(since_start: f32, since_last: f32) -> f32 {
    let t = (since_start / 0.18).min((1.95 - since_last) / 0.33).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn notch_hidden(st: &NotchWindowState) -> bool {
    let cfg = st.shared.config.read();
    cfg.hide_notch || (cfg.speech_only_notch && !(st.shared.voice.is_listening()
        && (cfg.hotkeys.hold_to_talk || st.shared.voice.ui_state().last_voice_frame
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(900)))))
}

fn render_and_present(hwnd: Window) {
    render_frame(hwnd, None);
}

fn render_frame(hwnd: Window, snapshot: Option<(buadive_voice::VoiceUiState, LiveStatus)>) {
    let mut guard = state_slot().lock();
    let Some(st) = guard.as_mut() else { return };
    let (voice, live) = snapshot.unwrap_or_else(|| (st.shared.voice.ui_state(), live_status(st)));
    // Presenting would show the window again. The animation tick still runs while hidden,
    // because it is also what watches for Esc during a task.
    #[cfg(windows)]
    {
        let cfg = st.shared.config.read();
        platform::position_preferences(cfg.notch_position, cfg.notch_auto_avoid, live.running);
    }
    let hidden = notch_hidden(st);
    let (floating, bottom) = {
        let cfg = st.shared.config.read();
        #[cfg(windows)]
        let detached = platform::detached();
        #[cfg(not(windows))]
        let detached = false;
        (cfg.floating_notch || cfg.bottom_notch || detached, cfg.bottom_notch)
    };
    if hidden {
        st.press_origin = None;
        st.motion.pressed = false;
        st.tracking_mouse = false;
        st.hovered_row = None;
        st.hovered_stop = false;
        st.hovered_hide = false;
        drop(guard);
        hide(hwnd);
        return;
    }
    if !st.timer_running {
        st.motion.sync_idle_lift(floating);
    }
    let listening = st.shared.voice.is_listening();
    let (active_provider, lang) = {
        let cfg = st.shared.config.read();
        (cfg.provider.clone(), cfg.ui_language)
    };
    let cli_startup = st
        .shared
        .harness
        .providers
        .startup_status_for(&active_provider)
        .or_else(|| voice.reloading.then(|| "Loading speech model…".to_string()));
    let compact_output_visible = is_compact_output_visible(
        &live.output_text,
        live.output_updated_at,
        st.dismissed_output_at,
    );
    let compact = st.motion.shows_compact();
    let speaking = mic_speaking(listening, &voice, &st.wave.bars);
    let speech = resolve_speech_text(&voice, &live, st.stop_flash_until, lang);
    let (activity, tools) = if compact {
        live.compact_tool().unwrap_or((live.activity, ""))
    } else {
        (live.activity, live.tool_text.as_str())
    };
    let rows = NotchRows {
        lang,
        speech: &speech,
        flash: live.action_flash.as_ref().and_then(|(start, last, label)| {
            let strength = flash_strength(start.elapsed().as_secs_f32(), last.elapsed().as_secs_f32());
            (strength > 0. && matches!(live.activity, Activity::Acting | Activity::Idle)
                && !st.tracking_mouse && st.expanded_row.is_none()
                && !st.shared.hub.is_cancelled()).then_some((label.as_str(), strength))
        }),
        activity,
        clock: &live.output_clock,
        seconds: st.animation_origin.elapsed().as_secs_f32() % 60.0,
        thinking: &live.thinking_text,
        tools,
        tool_history: &live.tool_history,
        output: &live.output_text,
        reply_lines: &st.reply_lines,
        output_page: st.output_page,
        reading_aloud: st.shared.voice.speech_guard().is_speaking(),
        monitoring: voice.monitoring,
        show_compact_output: compact && compact_output_visible,
        partial: voice.partial_transcript.trim(),
        network_badge: live.offline_retry.as_deref().or(live.network_badge.as_deref()),
        cli_startup: cli_startup.as_deref(),
        speaking,
        compact,
        running: live.running,
        listening,
        typing_active: st.typing_active,
        draft: &st.draft,
    };
    let flashing = st.stop_flash_until.is_some_and(|until| Instant::now() < until);
    if let Some(frame) = paint_notch(
        st.motion,
        st.scale,
        &st.wave.bars,
        &rows,
        st.expanded_row,
        st.hovered_row,
        st.hovered_stop,
        st.hovered_hide,
        flashing,
        st.font_reg,
        st.font_bold,
    ) {
        present(hwnd, &frame, st.scale, st.motion.lift.value, bottom);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompactPhase {
    StartingCli,
    NetworkAlert,
    Speaking,
    Listening,
    Thinking,
    Verifying,
    Acting,
    Reading,
    Watching,
    Done,
}

fn resolve_compact_phase<'a>(rows: &'a NotchRows<'a>) -> (CompactPhase, Cow<'a, str>, String) {
    let lang = rows.lang;
    // Active execution (Thinking / Acting / Reading / Verifying / Watching) always takes priority
    // over any background warm-up so the user sees live progress immediately.
    if let Some(net) = rows.network_badge.filter(|s| s.starts_with("Offline - retrying")) {
        return (CompactPhase::NetworkAlert, Cow::Borrowed(net), String::new());
    }
    if rows.running && rows.output.starts_with("[ASK] ") {
        return (CompactPhase::Watching, Cow::Borrowed("Cần bạn chọn"), "Gõ hoặc nói".into());
    }
    if rows.running {
        return match rows.activity {
            Activity::StartingCli => {
                let raw = rows.cli_startup.unwrap_or_else(|| {
                    if rows.thinking.contains("agy") {
                        "Starting agy acp…"
                    } else if rows.thinking.contains("Codex") {
                        "Starting Codex CLI…"
                    } else if rows.thinking.contains("Claude") {
                        "Starting Claude CLI…"
                    } else {
                        "Starting CLI…"
                    }
                });
                let lbl = if lang == UiLanguage::English {
                    Cow::Borrowed(raw)
                } else {
                    Cow::Owned(i18n::localize_cli_startup(lang, raw))
                };
                (CompactPhase::StartingCli, lbl, tr(lang, "First start").into())
            }
            Activity::Thinking => {
                // Only the public, user-facing plan is published in LiveStatus.
                let plan = rows.thinking.lines().map(str::trim).find(|s| !s.is_empty())
                    .filter(|s| !s.starts_with("Planning the next step with ") && !s.starts_with("First-time CLI startup"));
                (
                    CompactPhase::Thinking,
                    Cow::Borrowed(plan.unwrap_or(tr(lang, "Planning the next step"))),
                    String::new(),
                )
            }
            Activity::Verifying => (
                CompactPhase::Verifying,
                Cow::Borrowed(tr(lang, "Checking the result")),
                String::new(),
            ),
            Activity::Acting | Activity::Reading | Activity::Watching => {
                let (phase, fallback) = match rows.activity {
                    Activity::Reading => (CompactPhase::Reading, tr(lang, "Reading the screen")),
                    Activity::Watching => (CompactPhase::Watching, tr(lang, "Watching for changes")),
                    _ => (CompactPhase::Acting, tr(lang, "Working")),
                };
                let label = rows.tools.trim().trim_end_matches('…');
                let label = if label.is_empty() { rows.flash.map_or(fallback, |(text, _)| text) } else { label };
                (phase, Cow::Borrowed(label), String::new())
            }
            Activity::Idle => (CompactPhase::Thinking, Cow::Borrowed(tr(lang, "Working")), String::new()),
        };
    }
    if rows.reading_aloud {
        let hint = if rows.listening || rows.monitoring { tr(lang, "Say “quiet” to stop") } else { "" };
        return (CompactPhase::Speaking, Cow::Borrowed(tr(lang, "Reading aloud")), hint.into());
    }
    if rows.speaking {
        #[cfg(target_os = "linux")]
        let sub = rows.partial.to_string();
        #[cfg(not(target_os = "linux"))]
        let sub = {
            let listening_lbl = tr(lang, "Listening…");
            let stopped_lbl = tr(lang, "Stopped");
            if !rows.speech.is_empty()
                && rows.speech != "Listening…"
                && rows.speech != "Stopped"
                && rows.speech != listening_lbl
                && rows.speech != stopped_lbl
            {
                rows.speech.to_string()
            } else {
                String::new()
            }
        };
        return (CompactPhase::Speaking, Cow::Borrowed(tr(lang, "Speaking")), sub);
    }
    if let Some(cli) = rows.cli_startup {
        let lbl = if lang == UiLanguage::English {
            Cow::Borrowed(cli)
        } else {
            Cow::Owned(i18n::localize_cli_startup(lang, cli))
        };
        return (CompactPhase::StartingCli, lbl, tr(lang, "First start").into());
    }
    if let Some(net) = rows.network_badge {
        return (CompactPhase::NetworkAlert, Cow::Borrowed(net), String::new());
    }
    if rows.listening {
        return (CompactPhase::Listening, Cow::Borrowed(tr(lang, "Listening")), String::new());
    }
    if !rows.output.trim().is_empty() {
        if cfg!(windows) && !rows.show_compact_output {
            return (CompactPhase::Done, Cow::Borrowed(tr(lang, "Reply")), rows.output.trim().replace('\n', " "));
        }
        return (
            CompactPhase::Done,
            Cow::Borrowed(tr(lang, "Done")),
            rows.output.trim().replace('\n', " "),
        );
    }
    (
        CompactPhase::Listening,
        Cow::Borrowed(tr(lang, if rows.monitoring { "Standby" } else { "Muted" })),
        String::new(),
    )
}

/// Smooth ping-pong cycle in `[0.0, 1.0]` driven by `keyframe::ease`.
fn kf_ping_pong(t: f32) -> f32 {
    let p = t.rem_euclid(1.0);
    if p < 0.5 {
        p * 2.0
    } else {
        (1.0 - p) * 2.0
    }
}

/// Builds a smooth circular vector arc path centered at `(cx, cy)` with radius `r`.
fn arc_path(cx: f32, cy: f32, r: f32, start_rad: f32, sweep_rad: f32, segments: usize) -> Option<tiny_skia::Path> {
    let n = segments.max(4);
    let mut pb = PathBuilder::new();
    for i in 0..=n {
        let a = start_rad + sweep_rad * (i as f32 / n as f32);
        let x = cx + r * a.cos();
        let y = cy + r * a.sin();
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.finish()
}

fn draw_mic(frame: &mut Pixmap, x: f32, y: f32, scale: f32, alpha: u8, on: bool) {
    let mut paint = Paint::default();
    let shade = if on { 222 } else { 155 };
    paint.set_color(Color::from_rgba8(shade, shade, shade, alpha));
    let tr = Transform::from_scale(scale, scale);
    if let Some(body) = rounded_rect(x - 2.3, y - 7., 4.6, 8.5, 2.3) {
        frame.fill_path(&body, &paint, FillRule::Winding, tr, None);
    }
    let mut path = PathBuilder::new();
    path.move_to(x - 4.7, y - 1.);
    path.cubic_to(x - 4.7, y + 6., x + 4.7, y + 6., x + 4.7, y - 1.);
    path.move_to(x, y + 4.3);
    path.line_to(x, y + 7.);
    if !on {
        path.move_to(x - 6., y - 6.);
        path.line_to(x + 6., y + 6.);
    }
    if let Some(p) = path.finish() {
        let stroke = Stroke { width: 1.45, line_cap: LineCap::Round, ..Stroke::default() };
        frame.stroke_path(&p, &paint, &stroke, tr, None);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_compact_notch(
    motion: NotchMotion,
    scale: f32,
    wave: &[f32; 16],
    rows: &NotchRows<'_>,
    hovered_stop: bool,
    hovered_hide: bool,
    stop_flashing: bool,
    regular: Option<&Font>,
    bold: Option<&Font>,
) -> Option<Pixmap> {
    let extra_h = motion.drawer.value;
    let lw = motion.width();
    let lh = motion.height();
    let mut frame = paint_shell(motion, scale)?;
    let mut paint = Paint::default();
    let transform = Transform::from_scale(scale, scale);
    let cy = motion.header_y();
    let (phase, primary_label, sub_label) = resolve_compact_phase(rows);
    let sec = rows.seconds;

    let alpha_f = motion.compact_opacity();
    paint_wave(&mut frame, motion, scale, wave, rows.listening || (cfg!(windows) && rows.reading_aloud), 1. - alpha_f);
    if alpha_f == 0. {
        return Some(frame);
    }
    let alpha = (alpha_f * 255.0) as u8;

    // Clean modern 100% monotone vector animations driven by the open-source `keyframe` crate!
    let gx0 = 38.0;
    let gcx = 52.0;
    let round_stroke = |width: f32| Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    let talking = cfg!(windows) && (rows.speaking || rows.reading_aloud);
    let composing = rows.typing_active || !rows.draft.is_empty();
    // Keep the action label and live transcript even when speech owns the icon.
    if !composing || talking {
        match if talking { CompactPhase::Speaking } else { phase } {
        CompactPhase::StartingCli => {
            // Skydive sky-blue variable-arc boot ring (`keyframe::EaseInOutCubic`)
            paint.set_color(Color::from_rgba8(42, 52, 68, (190.0 * alpha_f) as u8));
            if let Some(track) = PathBuilder::from_circle(gcx, cy, 6.2) {
                frame.stroke_path(&track, &paint, &round_stroke(1.6), transform, None);
            }
            let cycle = (sec * 0.78).rem_euclid(1.0);
            let rot = sec * 1.15 * std::f32::consts::TAU;
            let sweep = ease(EaseInOutCubic, 0.75, 4.1, kf_ping_pong(cycle));
            paint.set_color(Color::from_rgba8(99, 211, 251, alpha));
            if let Some(arc) = arc_path(gcx, cy, 6.2, rot, sweep, 18) {
                frame.stroke_path(&arc, &paint, &round_stroke(1.8), transform, None);
            }
        }
        #[cfg(unix)]
        CompactPhase::Speaking => {
            // Skydive 4-bar symmetric voice waveform (`Width="1.5"`, `CornerRadius="0.75"`, `Spacing="2.5"`)
            let n = 4usize;
            for i in 0..n {
                let u = i as f32 / (n - 1) as f32;
                let bell = 0.45 + 0.55 * (u * std::f32::consts::PI).sin();
                let sample = wave[(i * 15) / (n - 1)];
                let kf_p = kf_ping_pong(sec * 1.45 + i as f32 * 0.18);
                let organic = ease(EaseInOutQuad, 0.20, 0.62, kf_p);
                let level = (sample * 1.15).max(organic).min(1.0);
                let bh = 3.0 + bell * level * 13.0;
                let bx = gx0 + 7.0 + i as f32 * 4.0;
                let by = cy - bh * 0.5;
                let k = (level * bell).clamp(0.0, 1.0);
                let r = (99.0 + 56.0 * k) as u8;
                let g = (211.0 + 16.0 * k) as u8;
                let b = (251.0) as u8;
                paint.set_color(Color::from_rgba8(r, g, b, alpha));
                if let Some(bar) = rounded_rect(bx, by, 1.5, bh, 0.75) {
                    frame.fill_path(&bar, &paint, FillRule::Winding, transform, None);
                }
            }
        }
        #[cfg(windows)]
        CompactPhase::Speaking => {
            // Newest sample in the center, earlier syllables moving toward the edges.
            for i in 0..9usize {
                let d = i.abs_diff(4);
                let level = wave[15 - d * 2] * (1. - d as f32 * 0.14);
                let h = 3. + 16. * level;
                let x = gcx + (i as f32 - 4.) * 3.6 - 1.1;
                let (r, g, b) = if rows.reading_aloud { (184, 167, 255) } else { (99, 211, 251) };
                paint.set_color(Color::from_rgba8(r, g, b, alpha));
                if let Some(bar) = rounded_rect(x, cy - h * 0.5, 2.2, h, 1.1) {
                    frame.fill_path(&bar, &paint, FillRule::Winding, transform, None);
                }
            }
        }
        CompactPhase::Listening => {
            // Skydive sky-blue breathing aperture
            let p = (sec * 0.65).rem_euclid(1.0);
            let ring_r = ease(EaseOutCubic, 3.0, 8.6, p);
            let ring_a = (ease(EaseOutCubic, 200.0, 0.0, p) * alpha_f) as u8;
            if ring_a > 4 {
                paint.set_color(Color::from_rgba8(99, 211, 251, ring_a));
                if let Some(ring) = PathBuilder::from_circle(gcx, cy, ring_r) {
                    frame.stroke_path(&ring, &paint, &round_stroke(1.2), transform, None);
                }
            }
            let core_r = ease(EaseInOutQuad, 2.3, 3.0, kf_ping_pong(sec * 0.65));
            paint.set_color(Color::from_rgba8(155, 227, 251, alpha));
            if let Some(core) = PathBuilder::from_circle(gcx, cy, core_r) {
                frame.fill_path(&core, &paint, FillRule::Winding, transform, None);
            }
        }
        CompactPhase::Thinking => {
            // Skydive ice-blue staggered 3-dot breathing wave
            for i in 0..3 {
                let p = kf_ping_pong(sec * 0.95 - i as f32 * 0.16);
                let r = ease(EaseInOutQuart, 1.45, 2.55, p);
                let dy = ease(EaseInOutQuart, 1.2, -1.6, p);
                let red = ease(EaseInOutQuart, 90.0, 155.0, p) as u8;
                let green = ease(EaseInOutQuart, 155.0, 227.0, p) as u8;
                let ox = gcx - 7.5 + i as f32 * 7.5;
                paint.set_color(Color::from_rgba8(red, green, 251, alpha));
                if let Some(dot) = PathBuilder::from_circle(ox, cy + dy, r) {
                    frame.fill_path(&dot, &paint, FillRule::Winding, transform, None);
                }
            }
        }
        CompactPhase::Verifying => {
            // Skydive energy-blue dual-arc opposing verification ring
            let base = sec * 0.95 * std::f32::consts::TAU;
            let sweep = ease(EaseInOutCubic, 1.1, 2.2, kf_ping_pong(sec * 0.6));
            paint.set_color(Color::from_rgba8(99, 211, 251, alpha));
            if let Some(a1) = arc_path(gcx, cy, 5.8, base, sweep, 14) {
                frame.stroke_path(&a1, &paint, &round_stroke(1.6), transform, None);
            }
            paint.set_color(Color::from_rgba8(122, 150, 194, alpha));
            if let Some(a2) = arc_path(gcx, cy, 5.8, base + std::f32::consts::PI, sweep, 14) {
                frame.stroke_path(&a2, &paint, &round_stroke(1.5), transform, None);
            }
        }
        CompactPhase::Acting => {
            // Skydive energy-blue 3-chevron kinetic glide
            for i in 0..3 {
                let p = kf_ping_pong(sec * 1.35 - i as f32 * 0.18);
                let red = ease(EaseInOutCubic, 55.0, 155.0, p) as u8;
                let green = ease(EaseInOutCubic, 130.0, 227.0, p) as u8;
                let shift = ease(EaseInOutCubic, -0.8, 1.2, p);
                let cx = gx0 + 5.5 + i as f32 * 6.8 + shift;
                paint.set_color(Color::from_rgba8(red, green, 251, alpha));
                let mut pb = PathBuilder::new();
                pb.move_to(cx - 2.2, cy - 3.8);
                pb.line_to(cx + 1.8, cy);
                pb.line_to(cx - 2.2, cy + 3.8);
                if let Some(chev) = pb.finish() {
                    frame.stroke_path(&chev, &paint, &round_stroke(1.55), transform, None);
                }
            }
        }
        CompactPhase::Reading | CompactPhase::Watching => {
            // Skydive viewport outline + energy-blue scanner bar
            paint.set_color(Color::from_rgba8(63, 99, 139, (210.0 * alpha_f) as u8));
            if let Some(vp) = rounded_rect(gx0 + 3.0, cy - 5.5, 22.0, 11.0, 3.0) {
                frame.stroke_path(&vp, &paint, &round_stroke(1.15), transform, None);
            }
            let scan_x = ease(EaseInOutCubic, gx0 + 5.6, gx0 + 20.6, kf_ping_pong(sec * 0.72));
            paint.set_color(Color::from_rgba8(99, 211, 251, alpha));
            if let Some(beam) = rounded_rect(scan_x, cy - 3.8, 1.8, 7.6, 0.9) {
                frame.fill_path(&beam, &paint, FillRule::Winding, transform, None);
            }
        }
        CompactPhase::NetworkAlert => {
            // Skydive caution signal pulse
            for i in 0..3 {
                let bh = 4.2 + i as f32 * 3.0;
                let p = kf_ping_pong(sec * 0.9 - i as f32 * 0.18);
                let green = ease(EaseInOutQuad, 110.0, 180.0, p) as u8;
                paint.set_color(Color::from_rgba8(255, green, 135, alpha));
                if let Some(bar) = rounded_rect(gx0 + 6.5 + i as f32 * 4.8, cy + 5.2 - bh, 2.6, bh, 1.1) {
                    frame.fill_path(&bar, &paint, FillRule::Winding, transform, None);
                }
            }
        }
        CompactPhase::Done => {
            // Skydive checkmark inside slate-blue circle
            paint.set_color(Color::from_rgba8(63, 99, 139, alpha));
            if let Some(c) = PathBuilder::from_circle(gcx, cy, 7.0) {
                frame.fill_path(&c, &paint, FillRule::Winding, transform, None);
            }
            paint.set_color(Color::from_rgba8(227, 252, 255, alpha));
            let mut pb = PathBuilder::new();
            pb.move_to(gcx - 3.1, cy + 0.1);
            pb.line_to(gcx - 0.8, cy + 2.5);
            pb.line_to(gcx + 3.4, cy - 2.3);
            if let Some(chk) = pb.finish() {
                frame.stroke_path(&chk, &paint, &round_stroke(1.55), transform, None);
            }
        }
    }
    }

    // Skydive ComposerStopFill (#ECECEE) circular Stop button with ComposerStopGlyph (#202022)!
    let stop_active = rows.running || rows.listening || rows.speaking || rows.reading_aloud;
    let text_right = if stop_active {
        let stop_cx = lw - 20.0;
        let stop_cy = cy;
        if let Some(circle) = PathBuilder::from_circle(stop_cx, stop_cy, 10.0) {
            let circle_color = if stop_flashing {
                Color::from_rgba8(146, 199, 249, alpha)
            } else if hovered_stop {
                Color::from_rgba8(212, 212, 216, alpha)
            } else {
                Color::from_rgba8(236, 236, 238, alpha)
            };
            paint.set_color(circle_color);
            frame.fill_path(&circle, &paint, FillRule::Winding, transform, None);
        }
        let sq_color = Color::from_rgba8(32, 32, 34, alpha);
        paint.set_color(sq_color);
        if let Some(sq) = rounded_rect(stop_cx - 3.0, stop_cy - 3.0, 6.0, 6.0, 1.333) {
            frame.fill_path(&sq, &paint, FillRule::Winding, transform, None);
        }
        lw - 38.0
    } else {
        lw - 14.0
    };

    // Primary bold monochrome label + subtle inline context (or Skydive inline composer when typing!)
    draw_mic(&mut frame, text_right - 8., cy, scale, alpha, rows.listening || rows.monitoring);
    let text_right = text_right - 22.;
    let text_right = if rows.typing_active || !rows.draft.is_empty() {
        let cx = text_right - 14.;
        paint.set_color(Color::from_rgba8(146, 199, 249, alpha));
        let mut arrow = PathBuilder::new();
        arrow.move_to(cx - 4., cy + 2.);
        arrow.line_to(cx, cy - 2.);
        arrow.line_to(cx + 4., cy + 2.);
        arrow.move_to(cx, cy - 2.);
        arrow.line_to(cx, cy + 5.);
        if let Some(path) = arrow.finish() { frame.stroke_path(&path, &paint, &round_stroke(1.5), transform, None); }
        text_right - 28.
    } else { text_right };
    // A visible leading grip gives dragging its own target, separate from the text and mic.
    paint.set_color(Color::from_rgba8(130, 145, 165, alpha));
    for x in [14., 20.] { for y in [cy - 3., cy + 3.] {
        if let Some(dot) = PathBuilder::from_circle(x, y, 1.) { frame.fill_path(&dot, &paint, FillRule::Winding, transform, None); }
    }}
    let text_x = if composing && !talking { 40.0 } else { 74.0 };
    let max_text_w = (text_right - text_x).max(40.0) * scale;
    let face_bold = bold.or(regular);
    let face_reg = regular.or(bold);
    let primary_px = 13.0 * scale;
    let sub_px = 11.2 * scale;
    let baseline = ((cy + 4.3) * scale) as i32;

    if rows.typing_active || !rows.draft.is_empty() {
        if let Some(fr) = face_reg {
            let (shown, col) = if rows.draft.is_empty() {
                (if rows.output.starts_with("[ASK] ") { "Nhập câu trả lời…" } else { "Type a command…" }.to_string(), scale_rgb((179, 199, 221), alpha_f))
            } else {
                (truncate_tail(rows.draft, fr, primary_px, max_text_w - 4.0 * scale), scale_rgb((244, 246, 250), alpha_f))
            };
            draw_text(&mut frame, fr, &shown, primary_px, (text_x * scale) as i32, baseline, col);
            if rows.typing_active && ((rows.seconds * 2.0) as u32).is_multiple_of(2) {
                let caret_offset = if rows.draft.is_empty() {
                    0.0
                } else {
                    buadive_cursor::typography::measure_text(&shown, primary_px, Some(fr)) / scale
                };
                paint.set_color(Color::from_rgba8(146, 199, 249, alpha));
                if let Some(caret) = rounded_rect(text_x + caret_offset + 1.5, cy - 7.0, 1.5, 14.0, 0.75) {
                    frame.fill_path(&caret, &paint, FillRule::Winding, transform, None);
                }
            }
        }
    } else if let Some(fb) = face_bold {
        // Leave room for a live correction, even when the current plan is long.
        let transcribing = rows.listening && !rows.partial.is_empty();
        let limit = if transcribing { max_text_w * 0.45 } else { max_text_w };
        let shown_primary = truncate_head(&primary_label, fb, primary_px, limit);
        draw_text(
            &mut frame,
            fb,
            &shown_primary,
            primary_px,
            (text_x * scale) as i32,
            baseline,
            scale_rgb((248, 248, 252), alpha_f),
        );

        let primary_w = buadive_cursor::typography::measure_text(&shown_primary, primary_px, Some(fb));
        let rem_w = max_text_w - primary_w - 8.0 * scale;
        let inline_sub = if transcribing {
            rows.partial
        } else if phase == CompactPhase::Done && rows.show_compact_output && extra_h > 10. {
            rows.clock
        } else {
            sub_label.trim()
        };
        if !inline_sub.is_empty() && rem_w > 34.0 * scale {
            if let Some(fr) = face_reg {
                let dot_prefix = "· ";
                let dot_w = buadive_cursor::typography::measure_text(dot_prefix, sub_px, Some(fr));
                let body_max = (rem_w - dot_w).max(20.0 * scale);
                let shown_body = if transcribing || phase == CompactPhase::Speaking {
                    truncate_tail(inline_sub, fr, sub_px, body_max)
                } else {
                    truncate_head(inline_sub, fr, sub_px, body_max)
                };
                let shown_sub = format!("{dot_prefix}{shown_body}");
                draw_text(
                    &mut frame,
                    fr,
                    &shown_sub,
                    sub_px,
                    (text_x * scale + primary_w + 6.0 * scale) as i32,
                    baseline,
                    scale_rgb(if transcribing { (195,195,201) } else { (156,156,164) }, alpha_f),
                );
            }
        }
    }

    // Expandable & Hideable Agent Output Drawer right below the compact bar!
    if extra_h > 10.0 && rows.show_compact_output && !rows.output.trim().is_empty() {
        let out_alpha = ((extra_h - 10.0) / 18.0).clamp(0.0, 1.0) * alpha_f;
        let out_a_u8 = (out_alpha * 255.0) as u8;
        let top_y = COMPACT_H as f32;

        // Subtle monochrome hairline separating header bar and output drawer
        paint.set_color(Color::from_rgba8(255, 255, 255, (24.0 * out_alpha) as u8));
        if let Some(sep) = rounded_rect(14.0, top_y, lw - 28.0, 1.0, 0.5) {
            frame.fill_path(&sep, &paint, FillRule::Winding, transform, None);
        }

        if !rows.output.starts_with("[ASK] ") {
            let (hx0, hy0, hx1, hy1) = compact_hide_button_bounds(lw);
            paint.set_color(Color::from_rgba8(
                if hovered_hide { 58 } else { 30 },
                if hovered_hide { 58 } else { 30 },
                if hovered_hide { 64 } else { 34 },
                out_a_u8,
            ));
            if let Some(pill) = rounded_rect(hx0, hy0, hx1 - hx0, hy1 - hy0, 6.0) {
                frame.fill_path(&pill, &paint, FillRule::Winding, transform, None);
            }
            if let Some(fb) = face_bold {
                let hide_px = 10.2 * scale;
                let hw = buadive_cursor::typography::measure_text("Hide", hide_px, Some(fb));
                let hx = ((hx0 + hx1) * 0.5 * scale - hw * 0.5) as i32;
                let hy = (((hy0 + hy1) * 0.5 + 3.4) * scale) as i32;
                let col = if hovered_hide {
                    scale_rgb((250, 250, 252), out_alpha)
                } else {
                    scale_rgb((186, 186, 194), out_alpha)
                };
                draw_text(&mut frame, fb, "Hide", hide_px, hx, hy, col);
            }
        }
        // Wrapped monochrome agent reply text
        if let Some(fr) = face_reg {
            let fallback;
            let lines = if rows.reply_lines.is_empty() {
                fallback = compact_output_lines(rows.output, Some(fr), scale);
                &fallback[..]
            } else { rows.reply_lines };
            let px = 11.8 * scale;
            let pages = lines.len().div_ceil(REPLY_PAGE_LINES);
            let page = rows.output_page.min(pages.saturating_sub(1));
            let page_size = reply_page_size(lines.len());
            if pages > 1 && extra_h >= page_size as f32 * COMPACT_OUT_LINE_H + 35. {
                let baseline = ((lh - 11.) * scale) as i32;
                let number = format!("{} / {pages}", page + 1);
                let prev_label = tr(rows.lang, "Previous");
                let next_label = tr(rows.lang, "Next");
                let next_x = if rows.lang == UiLanguage::English {
                    lw - 45.
                } else {
                    lw - 16. - buadive_cursor::typography::measure_text(next_label, px, Some(fr)) / scale
                };
                for (label, x, enabled) in [
                    (prev_label, 16., page > 0),
                    (number.as_str(), lw / 2. - 14., false),
                    (next_label, next_x, page + 1 < pages),
                ] {
                    let color = if enabled { (239, 239, 241) } else { (133, 133, 142) };
                    draw_text(&mut frame, fr, label, px, (x * scale) as i32, baseline, scale_rgb(color, out_alpha));
                }
            }
            let visible = lines.chunks(page_size).nth(page).unwrap_or_default();
            for (i, line) in visible.iter().enumerate() {
                let ly = top_y + COMPACT_OUT_PAD_TOP + 11.5 + (i as f32) * COMPACT_OUT_LINE_H;
                if ly + 4.0 > lh {
                    break;
                }
                draw_text(
                    &mut frame,
                    fr,
                    line,
                    px,
                    (16.0 * scale) as i32,
                    (ly * scale) as i32,
                    scale_rgb((236, 236, 240), out_alpha),
                );
            }
        }
    }

    Some(frame)
}

#[test]
fn idle_redraw_after_collapse_preserves_the_floating_preference() {
    for compact in [true, false] {
        for floating in [true, false] {
            let mut motion = NotchMotion::new(!floating);
            motion.advance(true, compact, 0., 0., true);
            motion.advance(false, compact, 0., 0., true);
            motion.sync_idle_lift(floating);
            let frame = paint_shell(motion, 2.).unwrap();
            assert_eq!(motion.lift.value, if floating { 1. } else { 0. });
            assert_eq!(frame.pixel(10, 0).unwrap().alpha(), if floating { 0 } else { 255 });
            assert_eq!(frame.pixel(frame.width() / 2, 0).unwrap().alpha(), 255);
        }
    }
}

#[test]
fn idle_drop_has_a_transparent_silhouette_and_blue_mark() {
    let frame = paint_shell(NotchMotion::default(), 2.0).unwrap();
    assert_eq!((frame.width(), frame.height()), (IDLE_W as u32 * 2, IDLE_H as u32 * 2));
    assert_eq!(frame.pixel(0, 59).unwrap().alpha(), 0);
    assert_eq!(frame.pixel(60, 0).unwrap(), Color::BLACK.to_color_u8().premultiply());
    assert!(frame.pixels().iter().any(|p| p.blue() > 200 && p.red() < 120));
}

#[test]
fn floating_mark_stays_centered_after_collapse_and_during_press() {
    for scale in [1., 2., 3.] {
        let mut motion = NotchMotion::new(true);
        motion.advance(true, false, 0., 0., true);
        for _ in 0..60 {
            if motion.advance(false, false, 0., 1. / 60., false) { break; }
        }
        assert!(!motion.moving());
        motion.sync_idle_lift(true);
        for pressed in [false, true] {
            motion.pressed = pressed;
            motion.advance(false, true, 0., 0., true);
            let frame = paint_shell(motion, scale).unwrap();
            let (w, h) = (frame.width(), frame.height());
            let (mut top, mut bottom) = (h, 0);
            let (mut weight, mut moment) = (0., 0.);
            for (i, pixel) in frame.pixels().iter().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let brightness = 0.21 * pixel.red() as f32 + 0.72 * pixel.green() as f32
                    + 0.07 * pixel.blue() as f32;
                weight += brightness;
                moment += brightness * (x as f32 + 0.5);
                if pixel.blue() > 32 {
                    top = top.min(y);
                    bottom = bottom.max(y + 1);
                }
            }
            assert!(weight > 0. && top < bottom);
            assert!((moment / weight - w as f32 * 0.5).abs() < 0.5);
            assert!(top.abs_diff(h - bottom) <= 1);
        }
    }
}

// The same silhouette and mark follow the springs through press, release and reversal.
fn paint_shell(motion: NotchMotion, scale: f32) -> Option<Pixmap> {
    let w = (motion.width() * scale).round();
    let h = (motion.height() * scale).round();
    let mut frame = Pixmap::new(w as u32, h as u32)?;
    let t = motion.open.value;
    let detail = motion.detail.value;
    let radius = 15. + 3. * t + 4. * detail
        + 3. * (motion.drawer.value / 40.).min(1.) * (1. - detail);
    let body = notch_path(w, h, radius * scale, motion.lift.value, t)?;
    let mut paint = Paint::default();
    // Layered windows use premultiplied alpha. Keep the idle logo on its
    // original black silhouette and progressively tint the working surface.
    let open = ((t - 0.2) / 0.8).clamp(0., 1.);
    paint.set_color(Color::from_rgba8((16. * open) as u8, (26. * open) as u8,
        (43. * open) as u8, (255. - 25. * open) as u8));
    paint.anti_alias = true;
    frame.fill_path(&body, &paint, FillRule::Winding, Transform::identity(), None);

    if open > 0. {
        paint.set_color(Color::from_rgba8(198, 226, 255, (92. * open) as u8));
        frame.stroke_path(&body, &paint, &Stroke { width: 1.6 * scale, ..Default::default() },
            Transform::identity(), None);
    }
    // Keep the mark centered during the press preview, then lead the content in.
    let progress = reveal(t / 0.48, 0.13);
    let size = (17. + t) * scale;
    // The arrow is heavier on the right. Align its brightness centroid (x ≈ 46.6)
    // horizontally and its visible bounds (y = 42) vertically in the 96×96 asset.
    let lift = motion.lift.value;
    let idle_x = w * 0.5 - scale * (1. - lift) + size * (1.4 / 96.) * lift;
    let idle_y = (motion.header_y() - 1.5) * scale * (1. - lift)
        + (h * 0.5 + size * (6. / 96.)) * lift;
    let cx = idle_x * (1. - progress) + (22. + 2. * detail) * scale * progress;
    let cy = idle_y * (1. - progress) + motion.header_y() * scale * progress;
    let mut stamp = |logo: &Pixmap, opacity: f32| {
        let ratio = size / logo.height() as f32;
        let x = cx - logo.width() as f32 * ratio * 0.5;
        frame.draw_pixmap(0, 0, logo.as_ref(), &PixmapPaint {
            quality: FilterQuality::Bicubic, opacity, ..Default::default()
        }, Transform::from_row(ratio, 0., 0., ratio, x, cy - size * 0.5), None);
    };
    if progress < 1. {
        static LOGO: OnceLock<Option<Pixmap>> = OnceLock::new();
        let logo = LOGO.get_or_init(|| Pixmap::decode_png(include_bytes!("../../../assets/cursor.png")).ok());
        stamp(logo.as_ref()?, 1. - progress);
    }
    if progress > 0. {
        stamp(bua_logo_pixmap(), progress);
    }
    Some(frame)
}

fn paint_wave(
    frame: &mut Pixmap,
    motion: NotchMotion,
    scale: f32,
    wave: &[f32; 16],
    listening: bool,
    opacity: f32,
) {
    let t = motion.open.value;
    let alpha = (245. * reveal(t / 0.65, 0.55) * opacity) as u8;
    if alpha == 0 {
        return;
    }
    let mut paint = Paint::default();
    let transform = Transform::from_scale(scale, scale);
    for (i, &sample) in wave.iter().enumerate() {
        let u = i as f32 / (wave.len() - 1) as f32;
        let amp = if listening { sample } else if cfg!(windows) { 0. } else { sample * 0.25 };
        let height = 2.2 + t * (2.2 + amp * 13.5) * (u * std::f32::consts::PI).sin();
        let x = 40. + i as f32 * (2.8 + t * 0.35);
        let y = motion.header_y() - height * 0.5;
        let level = (101. + t * (67. + 72. * amp.min(1.))) as u8;
        paint.set_color(Color::from_rgba8(level, level, level, alpha));
        if let Some(bar) = rounded_rect(x, y, 1.5, height, 0.75) {
            frame.fill_path(&bar, &paint, FillRule::Winding, transform, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_notch(
    motion: NotchMotion,
    scale: f32,
    wave: &[f32; 16],
    rows: &NotchRows<'_>,
    expanded_row: Option<usize>,
    hovered_row: Option<usize>,
    hovered_stop: bool,
    hovered_hide: bool,
    stop_flashing: bool,
    regular: Option<&Font>,
    bold: Option<&Font>,
) -> Option<Pixmap> {
    if rows.compact {
        return paint_compact_notch(
            motion,
            scale,
            wave,
            rows,
            hovered_stop,
            hovered_hide,
            stop_flashing,
            regular,
            bold,
        );
    }
    let extra_h = motion.drawer.value;
    let lw = motion.width();
    let mut frame = paint_shell(motion, scale)?;
    let w = frame.width() as f32;
    let mut paint = Paint::default();
    let transform = Transform::from_scale(scale, scale);

    paint_wave(&mut frame, motion, scale, wave, rows.listening || (cfg!(windows) && rows.reading_aloud), 1.);
    if motion.detail.value <= 0.58 {
        return Some(frame);
    }

    let alpha_f = reveal(motion.detail.value, 0.58);
    let alpha = (alpha_f * 255.0) as u8;
    let g = compute_row_geometry(expanded_row, extra_h);

    // Subtle hover/expanded row pill background (NO hard borders or divider lines!)
    for r in 0..4 {
        let is_exp = expanded_row == Some(r);
        let is_hov = hovered_row == Some(r);
        if is_exp || is_hov {
            let (y0, y1) = g.row_y[r];
            let rx0 = if r == 0 { 92.0 } else { 10.0 };
            let rx1 = if r == 0 { lw - 42.0 } else { lw - 10.0 };
            let bg_a = ((if is_exp { 36.0 } else { 22.0 }) * alpha_f) as u8;
            paint.set_color(Color::from_rgba8(255, 255, 255, bg_a));
            if let Some(bg) = rounded_rect(rx0, y0 + 1.0, (rx1 - rx0).max(20.0), (y1 - y0 - 2.0).max(12.0), 7.0) {
                frame.fill_path(&bg, &paint, FillRule::Winding, transform, None);
            }
        }
    }

    // Always show monochrome Stop kill-switch button whenever active (running, listening, or speaking)!
    let stop_active = rows.running || rows.listening || rows.speaking || rows.reading_aloud;
    if stop_active {
        let stop_cx = lw - 22.0;
        let stop_cy = ROW1_Y0 + ROW1_H * 0.5;
        let stop_r = 10.5;
        if let Some(circle) = PathBuilder::from_circle(stop_cx, stop_cy, stop_r) {
            let circle_color = if stop_flashing {
                Color::from_rgba8(240, 240, 244, alpha)
            } else if hovered_stop {
                Color::from_rgba8(62, 62, 68, alpha)
            } else {
                Color::from_rgba8(32, 32, 36, alpha)
            };
            paint.set_color(circle_color);
            frame.fill_path(&circle, &paint, FillRule::Winding, transform, None);
        }
        let sq_color = if stop_flashing {
            Color::from_rgba8(16, 16, 18, alpha)
        } else {
            Color::from_rgba8(250, 250, 252, alpha)
        };
        paint.set_color(sq_color);
        if let Some(sq) = rounded_rect(stop_cx - 3.6, stop_cy - 3.6, 7.2, 7.2, 1.8) {
            frame.fill_path(&sq, &paint, FillRule::Winding, transform, None);
        }
    }

    // A steady monochrome label and motion signature remain visible even before the first token.
    // Surface first-time CLI cold-start status and degraded/offline internet distinctly!
    let lang = rows.lang;
    let (phase_owned, active_row) = if let Some(net) = rows.network_badge.filter(|s| s.starts_with("Offline - retrying")) {
        (net.to_string(), 1usize)
    } else if rows.running {
        match rows.activity {
            Activity::StartingCli => (
                i18n::localize_cli_startup(lang, rows.cli_startup.unwrap_or("Starting CLI…")),
                1usize,
            ),
            Activity::Thinking => (tr(lang, "Thinking").to_string(), 1),
            Activity::Verifying => (tr(lang, "Verifying").to_string(), 1),
            Activity::Reading => (tr(lang, "Reading").to_string(), 2),
            Activity::Acting => (tr(lang, "Acting").to_string(), 2),
            Activity::Watching => (tr(lang, "Watching").to_string(), 2),
            Activity::Idle => (tr(lang, "Working").to_string(), 1),
        }
    } else if rows.speaking {
        (tr(lang, "Speaking").to_string(), 0)
    } else if let Some(cli) = rows.cli_startup {
        (i18n::localize_cli_startup(lang, cli), 1usize)
    } else if let Some(net_badge) = rows.network_badge {
        (net_badge.to_string(), 1usize)
    } else if rows.listening {
        (tr(lang, "Listening").to_string(), 0)
    } else {
        (String::new(), 0)
    };
    let phase = phase_owned.as_str();
    let face = bold.or(regular);
    let badge_w = 34. + buadive_cursor::typography::measure_text(phase, 11. * scale, face) / scale;
    let badge_x = if stop_active { lw - 43. - badge_w } else { lw - 14. - badge_w };
    if !phase.is_empty() {
        paint.set_color(Color::from_rgba8(239, 239, 241, alpha));
        let badge = rounded_rect(badge_x, 9.5, badge_w, 21., 7.)?;
        frame.fill_path(&badge, &paint, FillRule::Winding, transform, None);
        // One restrained progress glyph, with a different cadence for action and thought.
        let turns = if rows.activity == Activity::Acting { 1.5 } else { 1. };
        let angle = rows.seconds * turns * std::f32::consts::TAU;
        for i in 0..10 {
            let a = angle + i as f32 * std::f32::consts::TAU / 10.;
            let x = badge_x + 12.5 + 4.2 * a.cos();
            let y = 20. + 4.2 * a.sin();
            let tick = PathBuilder::from_circle(x, y, 0.96)?;
            paint.set_color(Color::from_rgba8(19, 19, 21, ((50 + 22 * i) as f32 * alpha_f) as u8));
            frame.fill_path(&tick, &paint, FillRule::Winding, transform, None);
        }
        if let Some(f) = face {
            draw_text(&mut frame, f, phase, 11. * scale, ((badge_x + 23.) * scale) as i32,
                (24. * scale) as i32, scale_rgb((18, 18, 20), alpha_f));
        }
    }

    // Row 1: User spoken transcript / active goal (tail-truncated so newest spoken words stay in view)
    if let Some(f) = regular {
        draw_mic(&mut frame, 103., g.row_y[0].0 + 14., scale, alpha, rows.listening || rows.monitoring);
        let text_x = 116.0;
        let right = if phase.is_empty() { lw - 46. } else { badge_x - 10. };
        let max_w = (right - text_x - 14.).max(30.) * scale;
        let size = 13.0 * scale;
        let shown = if !rows.listening && !rows.running {
            tr(lang, if rows.monitoring { "Standby" } else { "Muted" }).to_string()
        } else if rows.speech.is_empty() {
            tr(lang, "Listening…").to_string()
        } else {
            truncate_tail(rows.speech, f, size, max_w)
        };
        let col = if rows.listening && !rows.partial.is_empty() {
            scale_rgb((195,195,201), alpha_f)
        } else if rows.speech.is_empty() {
            scale_rgb((138, 138, 146), alpha_f)
        } else {
            scale_rgb((246, 246, 249), alpha_f)
        };
        let baseline = (g.row_y[0].0 + 18.5) * scale;
        draw_text(&mut frame, f, &shown, size, (text_x * scale) as i32, baseline as i32, col);
    }

    let row_specs = [
        (1, tr(lang, "Plan"), rows.thinking, (215, 215, 220)),
        (2, tr(lang, "Tools"), rows.tools, (184, 184, 192)),
        (3, tr(lang, "Reply"), rows.output, (238, 238, 244)),
    ];
    for (r_idx, label, content, text_rgb) in row_specs {
        let (y0, y1) = g.row_y[r_idx];
        let cy = (y0 + y1) * 0.5;
        let active = r_idx == active_row;
        if active {
            let rail = rounded_rect(9., cy - 5., 2., 10., 1.)?;
            paint.set_color(Color::from_rgba8(222, 222, 226, alpha));
            frame.fill_path(&rail, &paint, FillRule::Winding, transform, None);
        }

        // Subtle micro tag ("Think", "Tools", "Reply")
        if let Some(fb) = bold.or(regular) {
            let tag_size = 10.2 * scale;
            draw_text(
                &mut frame,
                fb,
                label,
                tag_size,
                (17.0 * scale) as i32,
                ((cy + 3.6) * scale) as i32,
                scale_rgb(if active { (239, 239, 241) } else { (148, 148, 154) }, alpha_f),
            );
        }

        // Single-line compact content (head-truncated cleanly so replies & thoughts read left-to-right!)
        if let Some(f) = regular {
            let content_x = 59.0;
            let has_time = r_idx == 3 && !content.is_empty() && !rows.clock.is_empty();
            let inset = if has_time { 78. } else { 18. };
            if has_time {
                draw_text(&mut frame, f, rows.clock, 10.8 * scale, ((lw - 62.) * scale) as i32,
                    ((cy + 3.8) * scale) as i32, scale_rgb((155, 165, 173), alpha_f));
            }
            let max_w = (lw - inset - content_x).max(60.0) * scale;
            let size = if r_idx == 3 { 12.2 * scale } else { 11.6 * scale };
            let flat = content.trim().replace('\n', "  ");
            let display = if flat.is_empty() {
                if active {
                    if phase.ends_with('…') {
                        phase.to_string()
                    } else {
                        format!("{phase}…")
                    }
                } else {
                    "—".into()
                }
            } else {
                truncate_head(&flat, f, size, max_w)
            };
            let col = if active {
                scale_rgb((233, 237, 245), alpha_f)
            } else if flat.is_empty() {
                scale_rgb((90, 90, 98), alpha_f)
            } else {
                scale_rgb(text_rgb, alpha_f)
            };
            draw_text(
                &mut frame,
                f,
                &display,
                size,
                (content_x * scale) as i32,
                ((cy + 4.0) * scale) as i32,
                col,
            );
        }
    }

    // Individually expanded row drawer (rendered softly inline right beneath the clicked row!)
    if let Some(er) = expanded_row {
        if extra_h > 6.0 {
            let (dy0, dy1) = g.detail_y;
            let drawer_h = (dy1 - dy0 - 4.0).max(8.0);
            paint.set_color(Color::from_rgba8(255, 255, 255, (14.0 * alpha_f) as u8));
            if let Some(box_p) = rounded_rect(12.0, dy0 + 1.0, lw - 24.0, drawer_h, 8.0) {
                frame.fill_path(&box_p, &paint, FillRule::Winding, transform, None);
            }
            if let Some(f) = regular {
                let lines = expanded_detail_lines(er, rows, Some(f), scale);
                let px = 11.5 * scale;
                let col = match er {
                    1 => scale_rgb((186, 186, 196), alpha_f),
                    2 => scale_rgb((196, 224, 220), alpha_f),
                    _ => scale_rgb((240, 240, 246), alpha_f),
                };
                for (i, line) in lines.iter().enumerate() {
                    let ly = dy0 + EXPAND_PAD_TOP + 12.0 + (i as f32) * EXPAND_LINE_H;
                    if ly + 3.0 > dy1 {
                        break;
                    }
                    draw_text(
                        &mut frame,
                        f,
                        line,
                        px,
                        (18.0 * scale) as i32,
                        (ly * scale) as i32,
                        col,
                    );
                }
            }
        }
    }

    // Keep the transcript, Stop and the timestamped reply available throughout the transition.
    let strength = rows.flash.map_or(0., |(_, a)| a) * alpha_f;
    if let Some((text, _)) = rows.flash {
        if let Some(f) = bold.or(regular) {
            let top = g.row_y[1].0;
            let bottom = if rows.output.is_empty() { g.row_y[3].1 } else { g.row_y[2].1 };
            let cover = rounded_rect(6., top, lw - 12., bottom - top, 10.)?;
            paint.set_color(Color::from_rgba8(0, 0, 0, (strength * 255.) as u8));
            frame.fill_path(&cover, &paint, FillRule::Winding, transform, None);
            let size = 19. * scale;
            let title = truncate_head(text, f, size, (lw - 50.) * scale);
            let width: f32 = buadive_cursor::typography::measure_text(&title, size, Some(f));
            let mut layer = Pixmap::new(w as u32, (36. * scale).ceil() as u32)?;
            draw_text(&mut layer, f, &title, size, ((w - width) * 0.5) as i32,
                (24. * scale) as i32, (246, 246, 248));
            let y = ((top + bottom) * 0.5 - 18. + (1. - strength) * 4.) * scale;
            let blur = (1. - strength) * 4. * scale;
            // A small, separable blur on the title only, never on the live controls.
            if blur >= 0.6 {
                for horizontal in [true, false] {
                    let src = layer.clone();
                    layer.fill(Color::TRANSPARENT);
                    for (k, weight) in [0.06, 0.24, 0.40, 0.24, 0.06].into_iter().enumerate() {
                        let delta = ((k as f32 - 2.) * blur * 0.65).round() as i32;
                        let (dx, dy) = if horizontal { (delta, 0) } else { (0, delta) };
                        layer.draw_pixmap(dx, dy, src.as_ref(), &PixmapPaint {
                            opacity: weight, blend_mode: tiny_skia::BlendMode::Plus, ..Default::default()
                        }, Transform::identity(), None);
                    }
                }
            }
            frame.draw_pixmap(0, y.round() as i32, layer.as_ref(), &PixmapPaint {
                opacity: strength, ..Default::default()
            }, Transform::identity(), None);
        }
    }
    Some(frame)
}

#[test]
fn notch_press_previews_then_continues_or_cancels() {
    for compact in [false, true] {
        let mut motion = NotchMotion::new(false);
        motion.pressed = true;
        for _ in 0..4 {
            motion.advance(false, compact, 0., 1. / 60., false);
        }
        let mut quick_tap = motion;
        quick_tap.pressed = false;
        quick_tap.advance(true, compact, 0., 1. / 60., false);
        assert!(quick_tap.width() > motion.width() && quick_tap.height() > motion.height());

        for _ in 0..60 {
            motion.advance(false, compact, 0., 1. / 60., false);
        }
        assert!(!motion.moving());
        assert_eq!(motion.width().round(), IDLE_W as f32 + 22.);
        assert_eq!(motion.height().round(), IDLE_H as f32 + 3.);
        assert_eq!(reveal(motion.open.value, 0.48), 0.);

        motion.pressed = false;
        let mut canceled = motion;
        for _ in 0..60 {
            motion.advance(true, compact, 0., 1. / 60., false);
            canceled.advance(false, compact, 0., 1. / 60., false);
        }
        assert_eq!(motion.width(), if compact { COMPACT_W } else { EXP_W } as f32);
        assert_eq!(canceled.width(), IDLE_W as f32);
        assert_eq!(canceled.height(), IDLE_H as f32);
    }
}

#[test]
fn notch_reverses_from_live_velocity_and_settles_at_idle() {
    let mut motion = NotchMotion::default();
    motion.advance(true, false, 60., 0.05, false);
    let before = motion.width();
    motion.advance(false, false, 0., 0.001, false);
    assert!(motion.width() > before && motion.width() - before < 5.);
    for _ in 0..90 {
        motion.advance(false, false, 0., 1. / 120., false);
        assert!(motion.width() >= IDLE_W as f32 && motion.height() >= IDLE_H as f32);
    }
    assert!(!motion.moving());
    assert_eq!((motion.width(), motion.height()), (IDLE_W as f32, IDLE_H as f32));
}

#[test]
fn notch_mode_changes_are_continuous_and_frame_rate_independent() {
    let sample = |hz| {
        let mut motion = NotchMotion::default();
        motion.advance(true, true, 0., 0., true);
        for _ in 0..hz / 10 {
            motion.advance(true, false, 0., 1. / hz as f32, false);
        }
        assert!((COMPACT_W as f32..EXP_W as f32).contains(&motion.width()));
        assert!((COMPACT_H as f32..EXP_BASE_H as f32).contains(&motion.height()));
        motion
    };
    let mut motion = sample(60);
    let fast = sample(120);
    assert!((motion.width() - fast.width()).abs() < 0.001);
    assert!(!motion.shows_compact());
    assert_eq!(motion.compact_opacity(), 0.);
    assert!((motion.height() - fast.height()).abs() < 0.001);
    assert!(motion.advance(true, true, 35., 0., true));
    assert!(motion.shows_compact());
    assert_eq!(motion.compact_opacity(), 1.);
    assert_eq!((motion.width(), motion.height()), (COMPACT_W as f32, COMPACT_H as f32 + 35.));
    assert!(!motion.moving());
}

#[test]
fn action_flash_holds_through_a_burst_and_fades_out() {
    assert_eq!(flash_strength(0., 0.), 0.);
    assert_eq!(flash_strength(0.5, 0.5), 1.);
    assert_eq!(flash_strength(4., 0.01), 1.);
    assert_eq!(flash_strength(4., 2.), 0.);
}

#[test]
fn compact_notch_prioritizes_cli_startup_speaking_and_active_phases() {
    let base = NotchRows {
        lang: UiLanguage::English,
        flash: None,
        activity: Activity::Idle,
        clock: "",
        seconds: 0.25,
        speech: "",
        thinking: "",
        tools: "",
        tool_history: &[],
        output: "",
        reply_lines: &[],
        output_page: 0,
        reading_aloud: false,
        monitoring: false,
        show_compact_output: false,
        partial: "",
        network_badge: None,
        cli_startup: None,
        speaking: false,
        compact: true,
        running: false,
        listening: true,
        typing_active: false,
        draft: "",
    };
    let (p, lbl, _) = resolve_compact_phase(&base);
    assert!(p == CompactPhase::Listening && lbl == "Listening");

    assert_eq!(resolve_compact_phase(&NotchRows { listening: false, ..base }).1, "Muted");
    assert_eq!(resolve_compact_phase(&NotchRows { listening: false, monitoring: true, ..base }).1, "Standby");
    assert_eq!(resolve_compact_phase(&NotchRows { reading_aloud: true, ..base }).1, "Reading aloud");
    let retry = NotchRows {
        running: true,
        activity: Activity::Thinking,
        network_badge: Some("Offline - retrying 1/3"),
        ..base
    };
    assert_eq!(resolve_compact_phase(&retry).1, "Offline - retrying 1/3");

    let speaking = NotchRows {
        speaking: true,
        #[cfg(not(target_os = "linux"))]
        speech: "open youtube",
        #[cfg(target_os = "linux")]
        speech: "earlier request",
        #[cfg(target_os = "linux")]
        partial: "open youtube",
        ..base
    };
    let (p, lbl, sub) = resolve_compact_phase(&speaking);
    assert!(p == CompactPhase::Speaking && lbl == "Speaking" && sub == "open youtube");
    #[cfg(target_os = "linux")]
    assert!(resolve_compact_phase(&NotchRows { partial: "", ..speaking }).2.is_empty());

    let cli_boot = NotchRows {
        cli_startup: Some("Starting agy acp…"),
        activity: Activity::StartingCli,
        ..base
    };
    let (p, lbl, sub) = resolve_compact_phase(&cli_boot);
    assert!(p == CompactPhase::StartingCli && lbl == "Starting agy acp…" && sub == "First start");

    let acting = NotchRows {
        running: true,
        activity: Activity::Acting,
        flash: Some(("Clicking Search", 1.0)),
        ..base
    };
    #[cfg(windows)]
    {
        // Speaking during a tool or while typing still paints the meter in the
        // icon slot, without changing the status label or drawing over the text.
        let mut motion = NotchMotion::default();
        motion.advance(true, true, 0., 0., true);
        for editing in [false, true] {
            let talking = NotchRows { speaking: true, typing_active: editing, ..acting };
            let render = |level: f32| paint_compact_notch(
                motion, 1., &[level; 16], &talking, false, false, false, None, None,
            ).unwrap();
            let (low, high) = (render(0.), render(1.));
            let mut changed = 0;
            for (i, (a, b)) in low.pixels().iter().zip(high.pixels()).enumerate() {
                if a != b {
                    assert!((35..70).contains(&(i % high.width() as usize)));
                    changed += 1;
                }
            }
            assert!(changed > 40);
            assert_eq!(resolve_compact_phase(&talking).1, "Clicking Search");
        }
    }
    let (p, lbl, sub) = resolve_compact_phase(&acting);
    assert!(p == CompactPhase::Acting && lbl == "Clicking Search" && sub.is_empty());
    let reading = NotchRows { running: true, activity: Activity::Reading, tools: "Capturing screen", ..base };
    assert_eq!(resolve_compact_phase(&reading).1, "Capturing screen");
    let planning = NotchRows { activity: Activity::Thinking, thinking: "Find the controls tab.\nNext.", ..reading };
    assert_eq!(resolve_compact_phase(&planning).1, "Find the controls tab.");

    let zh_base = NotchRows { lang: UiLanguage::ChineseSimplified, ..base };
    assert_eq!(resolve_compact_phase(&zh_base).1, "聆听中");
    assert_eq!(resolve_compact_phase(&NotchRows { listening: false, ..zh_base }).1, "已静音");
    assert_eq!(resolve_compact_phase(&NotchRows { listening: false, monitoring: true, ..zh_base }).1, "待命中");
    let zh_cli = NotchRows {
        cli_startup: Some("Starting agy acp…"),
        activity: Activity::StartingCli,
        ..zh_base
    };
    let (p, lbl, sub) = resolve_compact_phase(&zh_cli);
    assert!(p == CompactPhase::StartingCli && lbl == "正在启动 agy acp…" && sub == "首次启动");
}

#[test]
fn reading_drawer_preserves_every_page_and_long_words() {
    let long = format!("{}{}", "A new line.\n".repeat(47), "end".repeat(70));
    let lines = compact_output_lines(&long, None, 1.);
    assert!(lines.len() > 47);
    assert_eq!(lines.concat(), long.replace('\n', ""));
    assert_eq!(reply_page_size(19), 10);
    for count in 1..512 {
        let size = reply_page_size(count);
        assert!(size <= REPLY_PAGE_LINES);
        assert_eq!(count.div_ceil(size), count.div_ceil(REPLY_PAGE_LINES));
    }
    assert!(compact_output_target_h(&long, true, None, 1.) < 350.);
}

#[test]
fn compact_output_drawer_expands_hides_and_reappears_on_new_output() {
    let t1 = Instant::now();
    // 1. Agent publishes first reply -> drawer expands
    assert!(is_compact_output_visible("Calculator shows 100.", Some(t1), None));
    assert!(compact_output_target_h("Calculator shows 100.", true, None, 1.0) >= 34.0);

    // 2. User reads and clicks Hide -> that output stays hidden
    assert!(!is_compact_output_visible("Calculator shows 100.", Some(t1), Some(t1)));
    assert_eq!(compact_output_target_h("Calculator shows 100.", false, None, 1.0), 0.0);

    // 3. Agent publishes a brand-new output -> drawer automatically re-expands with new output!
    let t2 = t1 + Duration::from_millis(50);
    assert!(is_compact_output_visible("Opened YouTube and navigated to MrBeast.", Some(t2), Some(t1)));
    // 4. Replacing an unhidden output stays visible immediately
    assert!(is_compact_output_visible("New replacement output.", Some(t2), None));
    // 5. Cancellation notices never pop open a sticky output drawer
    assert!(!is_compact_output_visible("Cancelled by user.", Some(t2), None));
}

fn scale_rgb(rgb: (u8, u8, u8), a: f32) -> (u8, u8, u8) {
    (
        (rgb.0 as f32 * a) as u8,
        (rgb.1 as f32 * a) as u8,
        (rgb.2 as f32 * a) as u8,
    )
}

fn truncate_tail(text: &str, f: &Font, size: f32, max_w: f32) -> String {
    let mut width = 0.0;
    let mut start = 0usize;
    for (idx, ch) in text.char_indices().rev() {
        width += char_advance(f, ch, size);
        if width > max_w {
            start = idx + ch.len_utf8();
            if let Some(boundary) = text[start..].find(char::is_whitespace) {
                if boundary < 16 {
                    start += boundary + 1;
                }
            }
            break;
        }
    }
    if start == 0 {
        text.to_string()
    } else {
        format!("…{}", text[start..].trim_start())
    }
}

fn truncate_head(text: &str, f: &Font, size: f32, max_w: f32) -> String {
    buadive_cursor::typography::fit(text, size, Some(f), max_w)
}

fn wrap_text_lines(
    text: &str,
    font: Option<&Font>,
    size: f32,
    max_w: f32,
    max_lines: usize,
) -> Vec<String> {
    let measure = |s: &str| buadive_cursor::typography::measure_text(s, size, font);
    let mut out: Vec<String> = Vec::new();
    let push_capped = |out: &mut Vec<String>, s: String| -> bool {
        out.push(s);
        if out.len() >= max_lines {
            if let Some(last) = out.last_mut() {
                if !last.ends_with('…') {
                    last.push('…');
                }
            }
            return true;
        }
        false
    };
    for para in text.lines() {
        let words: Vec<&str> = para.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let mut line = String::new();
        for word in words {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", line, word)
            };
            if measure(&candidate) <= max_w {
                line = candidate;
            } else {
                if !line.is_empty() {
                    if push_capped(&mut out, std::mem::take(&mut line)) {
                        return out;
                    }
                }
                if measure(word) <= max_w {
                    line = word.to_string();
                } else {
                    for ch in word.chars() {
                        let mut next = line.clone();
                        next.push(ch);
                        if !line.is_empty() && measure(&next) > max_w {
                            if push_capped(&mut out, std::mem::take(&mut line)) {
                                return out;
                            }
                        }
                        line.push(ch);
                    }
                }
            }
        }
        if !line.is_empty() {
            out.push(line);
            if out.len() >= max_lines {
                return out;
            }
        }
    }
    out
}

#[test]
fn floating_transition_reverses_without_resizing_the_notch() {
    let mut motion = NotchMotion::new(false);
    motion.advance(true, true, 35., 0., true);
    let size = (motion.width(), motion.height());
    assert!(!motion.lift.advance(1., 0.05, false));
    let halfway = motion.lift.value;
    assert!(halfway > 0. && halfway < 1. && motion.moving());
    motion.lift.advance(0., 0.001, false);
    assert!(motion.lift.value > halfway);
    for _ in 0..60 {
        motion.lift.advance(0., 1. / 60., false);
        assert!((0. ..=1.).contains(&motion.lift.value));
        assert_eq!(size, (motion.width(), motion.height()));
    }
    assert_eq!(motion.lift.value, 0.);
    assert!(!motion.moving());
    assert!(motion.lift.advance(1., 0., true));
    assert_eq!(motion.lift.value, 1.);
}

#[test]
fn floating_notch_rounds_the_top_without_changing_the_default() {
    for floating in [false, true] {
        for (w, h, r) in [(166, 26, 13.), (720, 240, 44.)] {
            let mut frame = Pixmap::new(w, h).unwrap();
            let path = notch_path(w as f32, h as f32, r, NotchMotion::new(floating).lift.value, 1.).unwrap();
            frame.fill_path(&path, &Paint::default(), FillRule::Winding, Transform::identity(), None);
            for x in [0, w - 1] {
                assert_eq!(frame.pixel(x, 0).unwrap().alpha(), if floating { 0 } else { 255 });
                assert_eq!(frame.pixel(x, h - 1).unwrap().alpha(), 0);
            }
            assert_eq!(frame.pixel(w / 2, 0).unwrap().alpha(), 255);
        }
    }
}

fn notch_path(w: f32, h: f32, bottom_r: f32, lift: f32, open: f32) -> Option<tiny_skia::Path> {
    // Blend the docked drop's concave shoulders into the panel's corners.
    // A floating panel stays rounded even at rest.
    let drop = (1. - lift) * (1. - reveal(open / 0.35, 0.));
    let top = bottom_r.min(w * 0.5).min(h * 0.5) * lift;
    let r = bottom_r.min(w * 0.45).min(h * 0.85).min(h - top);
    // Scale the original 60 × 30 drop control points by its remaining weight.
    let inset = h * drop / IDLE_H as f32;
    let shoulder = top + 9. * inset;
    let side = (h - r) * (1. - drop) + 9. * inset;
    let chin = r * (1. - drop) + w * 0.5 * drop;
    let mut pb = PathBuilder::new();
    pb.move_to(top, 0.);
    pb.line_to(w - top, 0.);
    pb.cubic_to(w - 0.448 * top - 6. * inset, 0., w - 7. * inset, 0.448 * top + 3. * inset, w - 8. * inset, shoulder);
    pb.line_to(w - 8. * inset, side);
    let x = 0.448 * r * (1. - drop) + 16. * inset;
    let y = h - 0.448 * r * (1. - drop) - 7. * inset;
    pb.cubic_to(w - 10. * inset, y, w - x, h, w - chin, h);
    pb.line_to(chin, h);
    pb.cubic_to(x, h, 10. * inset, y, 8. * inset, side);
    pb.line_to(8. * inset, shoulder);
    pb.cubic_to(7. * inset, 0.448 * top + 3. * inset, 0.448 * top + 6. * inset, 0., top, 0.);
    pb.close();
    pb.finish()
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

#[test]
fn tray_menu_opens_or_quits_and_ignores_dismissal() {
    let run = |id| {
        let (open, quit) = (AtomicBool::new(false), AtomicBool::new(false));
        if let Some(command) = TrayCommand::from_id(id) {
            command.signal(&open, &quit);
        }
        (open.into_inner(), quit.into_inner())
    };
    assert_eq!(run(TrayCommand::Open.id()), (true, false));
    assert_eq!(run(TrayCommand::Quit.id()), (false, true));
    assert_eq!(run(0), (false, false), "0 means the menu was dismissed");
}

pub fn preview(path: &str) -> Result<()> {
    let regular = inter(false);
    let bold = inter(true);
    let levels = [
        0.1, 0.2, 0.45, 0.32, 0.9, 0.62, 0.25, 0.15, 0.72, 0.9, 0.52, 0.2, 0.16, 0.36, 0.21, 0.1,
    ];
    let history = vec![
        "Opening Paint".to_string(),
        "Drawing the roof and windows".to_string(),
    ];
    let rows = NotchRows {
        lang: UiLanguage::English,
        flash: None,
        activity: Activity::Idle,
        clock: "14:08:37",
        seconds: 0.35,
        speech: "Draw a house with a red roof",
        thinking: "Checking the roof and windows against the canvas.",
        tools: "Drawing the roof and windows",
        tool_history: &history,
        output: "Drew the house in Paint with a red roof and two windows.",
        reply_lines: &[],
        output_page: 0,
        reading_aloud: false,
        monitoring: false,
        show_compact_output: false,
        partial: "",
        network_badge: None,
        cli_startup: None,
        speaking: false,
        compact: false,
        running: false,
        listening: true,
        typing_active: false,
        draft: "",
    };
    let floating = AppConfig::load().floating_notch;
    let preview_motion = |compact, extra| {
        let mut motion = NotchMotion::new(floating);
        motion.advance(true, compact, extra, 0., true);
        motion
    };
    // Render detailed 4-row preview
    paint_notch(
        preview_motion(false, 0.0),
        1.5,
        &levels,
        &rows,
        None,
        None,
        false,
        false,
        false,
        regular,
        bold,
    )
    .ok_or_else(|| anyhow!("Could not paint notch"))?
    .save_png(path)?;

    for (activity, name) in [(Activity::Thinking, "thinking"), (Activity::Acting, "acting"),
        (Activity::Verifying, "verifying"), (Activity::Watching, "watching")] {
        let sample = NotchRows {
            flash: (activity == Activity::Acting).then_some(("Drawing the house", 1.)),
            activity, running: true, output: "", clock: "", thinking: "",
            tools: if activity == Activity::Watching { "Watching for changes…" } else { "Drawing the house…" },
            ..rows
        };
        paint_notch(preview_motion(false, 0.), 1.5, &levels, &sample, None, None, false, false, false,
            regular, bold).ok_or_else(|| anyhow!("Could not paint activity"))?
            .save_png(format!("{}-{name}.png", path.trim_end_matches(".png")))?;
    }

    // Render sleek monotone Compact Notch previews (including expandable/hideable output drawer!)
    let stem = path.trim_end_matches(".png");
    paint_shell(NotchMotion::new(floating), 3.0).ok_or_else(|| anyhow!("Idle droplet render failed"))?
        .save_png(format!("{stem}-idle.png"))?;
    let answer = concat!(
        "The small arrow means this is a shortcut. It points to a file or app stored somewhere else.\n",
        "Opening it starts the original app or opens the original file. Deleting the shortcut only removes the link.\n",
        "To check its destination, right-click the shortcut, choose Properties and look at Target. The folder shown under Start in is where the app begins working.\n",
        "If the target moved, Windows may offer to find it. Check the suggested path before accepting it.\n",
        "For a shortcut to a website, the Web Document tab shows the address instead.\n",
        "If you want the original file, choose Open file location. That opens the folder containing it and selects the file for you.\n",
        "You can rename a shortcut without changing the name of the original file.\n",
        "To make another shortcut, right-click the file and choose Show more options, then Send to and Desktop (create shortcut).\n",
        "That gives you another link to the same file. Changes made through either shortcut appear in both places."

    );
    debug_assert!(compact_output_lines(answer, regular, 1.5).len() > REPLY_PAGE_LINES);
    let compact_samples = [
        ("reading", NotchRows {
            compact: true, listening: false, running: false, speaking: false,
            reading_aloud: true, monitoring: true, output: answer, show_compact_output: true, ..rows
        }, compact_output_target_h(answer, true, regular, 1.5)),
        ("reply", NotchRows {
            compact: true, listening: false, running: false, speaking: false,
            output: answer, show_compact_output: true, ..rows
        }, compact_output_target_h(answer, true, regular, 1.5)),
        ("reply-next", NotchRows {
            compact: true, listening: false, running: false, speaking: false, output_page: 1,
            output: answer, show_compact_output: true, ..rows
        }, compact_output_target_h(answer, true, regular, 1.5)),
        ("typing", NotchRows {
            compact: true, typing_active: true, listening: false,
            speech: "", output: "", draft: "Open my calendar", ..rows
        }, 0.0),
        (
            "compact-speaking",
            NotchRows {
                compact: true,
                speaking: true,
                listening: true,
                running: false,
                speech: "open youtube and go to mrbeast",
                output: "",
                ..rows
            },
            0.0,
        ),
        (
            "compact-listening",
            NotchRows {
                compact: true,
                speaking: false,
                listening: true,
                running: false,
                speech: "Listening…",
                output: "",
                ..rows
            },
            0.0,
        ),
        (
            "compact-starting-cli",
            NotchRows {
                compact: true,
                activity: Activity::StartingCli,
                cli_startup: Some("Starting agy acp…"),
                listening: false,
                running: false,
                output: "",
                ..rows
            },
            0.0,
        ),
        (
            "compact-offline",
            NotchRows {
                compact: true,
                running: true,
                listening: false,
                network_badge: Some("Offline - retrying 2/3"),
                ..rows
            },
            0.0,
        ),
        (
            "compact-thinking",
            NotchRows {
                listening: false,
                thinking: "Find the cursor controls",
                compact: true,
                activity: Activity::Thinking,
                running: true,
                output: "",
                ..rows
            },
            0.0,
        ),
        (
            "compact-acting",
            NotchRows {
                compact: true,
                activity: Activity::Acting,
                running: true,
                flash: Some(("Clicking Search", 1.0)),
                tools: "Clicking Search…",
                output: "",
                ..rows
            },
            0.0,
        ),
        (
            "compact-watching",
            NotchRows {
                compact: true,
                activity: Activity::Watching,
                running: true,
                tools: "Watching for changes…",
                output: "",
                ..rows
            },
            0.0,
        ),
        (
            "compact-output",
            NotchRows {
                compact: true,
                activity: Activity::Idle,
                running: false,
                listening: false,
                show_compact_output: true,
                output: "Calculator shows 25 × 4 = 100. Ready for your next command whenever you want.",
                ..rows
            },
            compact_output_target_h(
                "Calculator shows 25 × 4 = 100. Ready for your next command whenever you want.",
                true,
                regular,
                1.5,
            ),
        ),
    ];
    for (suffix, sample, eh) in compact_samples {
        paint_notch(preview_motion(true, eh), 1.5, &levels, &sample, None, None, false, false, false, regular, bold)
            .ok_or_else(|| anyhow!("Could not paint {suffix}"))?
            .save_png(format!("{stem}-{suffix}.png"))?;
    }

    // Also render expanded Row 4 (Output) preview alongside for visual verification!
    let extra = target_extra_height(Some(3), &rows, regular, 1.5);
    let exp_path = if let Some(stem) = path.strip_suffix(".png") {
        format!("{}-expanded.png", stem)
    } else {
        format!("{}-expanded.png", path)
    };
    paint_notch(
        preview_motion(false, extra),
        1.5,
        &levels,
        &rows,
        Some(3),
        Some(3),
        false,
        false,
        false,
        regular,
        bold,
    )
    .ok_or_else(|| anyhow!("Could not paint expanded notch"))?
    .save_png(&exp_path)?;
    Ok(())
}

/// Win32 uses physical pixels in a virtual desktop with a top-left origin.
#[cfg(any(windows, test))]
fn panel_origin(bounds: (i32, i32, i32, i32), width: i32, inset: i32) -> (i32, i32) {
    let (left, top, right, _) = bounds;
    (left + (right - left - width) / 2, top + inset)
}

#[test]
fn panel_tracks_equal_sized_displays_and_preserves_top_inset() {
    assert_eq!(panel_origin((0, 0, 1920, 1080), 166, 0), (877, 0));
    assert_eq!(panel_origin((-1920, 0, 0, 1080), 166, 0), (-1043, 0));
    assert_eq!(panel_origin((0, -1080, 1920, 0), 332, 20), (794, -1060));
    assert_eq!(panel_origin((1920, 120, 4480, 1560), 738, 15), (2831, 135));
}

#[cfg(test)]
#[path = "notch/walkthrough.rs"]
mod walkthrough;
