#[path = "control.rs"]
mod control;
use super::*;
use crate::companion::CompanionState;
use buadive_cursor::panel::Panel;
pub use control::control;
use parking_lot::Mutex;
use rune::{AppHandle, Shortcut, ShortcutId, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
static PANEL: OnceLock<Panel> = OnceLock::new();
pub(super) use buadive_cursor::panel::escape_down;

const FRAME: Duration = Duration::from_millis(16);
/// Re-centers the notch after a display change.
const IDLE_CHECK: Duration = Duration::from_millis(1500);

/// The panel lives on the main thread, so there is nothing to carry around here.
#[derive(Clone, Copy)]
pub(super) struct Window;

enum Input {
    Wake,
    Toggle,
    Lens,
    ToggleMode,
    Stop,
    Hover(f64, f64),
    Leave,
    Button(ButtonPhase, f64, f64),
}

static INPUT: OnceLock<Sender<Input>> = OnceLock::new();
static HOTKEY: Mutex<Option<(AppHandle<CompanionState>, Option<ShortcutId>)>> = Mutex::new(None);

fn send(input: Input) {
    if let Some(tx) = INPUT.get() {
        let _ = tx.send(input);
    }
}

pub fn wake() {
    send(Input::Wake);
}

pub(super) fn run_notch_window(shared: Arc<NotchShared>) -> Result<()> {
    let (tx, rx) = channel();
    INPUT
        .set(tx)
        .map_err(|_| anyhow!("The notch is already running"))?;
    if let Err(e) = control::listen() {
        tracing::warn!("Compositor controls unavailable: {e}");
    }
    let (open_companion, quit) = (Arc::clone(&shared.open_companion), Arc::clone(&shared.quit));
    let logo = include_bytes!(concat!(env!("OUT_DIR"), "/logo.rgba")).to_vec();
    let spec = TraySpec::new("buadive", "BUA Dive", TrayIcon::rgba(256, 256, logo))
        .tooltip("BUA Dive · Click to toggle the mic · Right-click to open or quit")
        .menu(vec![
            TrayItem::action(TrayCommand::Open.id().to_string(), "Open BUA Dive"),
            TrayItem::action(TrayCommand::Quit.id().to_string(), "Quit BUA Dive"),
        ]);
    let tray = Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => send(Input::Toggle),
        TrayEvent::Menu(id) => {
            if let Some(command) = id.parse().ok().and_then(TrayCommand::from_id) {
                command.signal(&open_companion, &quit);
            }
        }
        _ => {}
    });
    if let Err(e) = &tray {
        tracing::warn!("Tray icon unavailable: {e}");
    }
    TRAY_READY.store(tray.is_ok(), Ordering::Release);

    let panel = Panel::spawn("BUADive Dynamic Notch", true, |line| {
        let mut words = line.split_whitespace();
        let kind = words.next().unwrap_or_default();
        let mut num = || {
            words
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or_default()
        };
        match kind {
            "hover" => send(Input::Hover(num(), num())),
            "down" => send(Input::Button(ButtonPhase::Down, num(), num())),
            "up" => send(Input::Button(ButtonPhase::Up, num(), num())),
            "cancel" => send(Input::Button(ButtonPhase::Cancel, 0., 0.)),
            "mode" => send(Input::ToggleMode),
            "leave" => send(Input::Leave),
            _ => {}
        }
    })?;
    let _ = PANEL.set(panel);
    wake();

    let mut next_frame = Instant::now();
    let mut next_check = Instant::now();
    loop {
        let animating = state_slot()
            .lock()
            .as_ref()
            .is_some_and(|st| st.timer_running);
        let deadline = if animating { next_frame } else { next_check };
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(input) => handle(input),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(st) = state_slot().lock().as_mut() {
                    st.scale = 1.0;
                }
                next_check = Instant::now() + IDLE_CHECK;
                if animating {
                    next_frame = Instant::now() + FRAME;
                    tick_notch_animation(Window);
                } else {
                    render_and_present(Window);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn handle(input: Input) {
    match input {
        Input::Stop => {
            if let Some(st) = state_slot().lock().as_mut() {
                st.shared.hub.request_cancel();
                st.shared.harness.lens.clear();
                buadive_cursor::emergency_release_all_inputs();
                buadive_cursor::clear_caption();
            }
        }
        Input::Toggle => toggle_mic(Window),
        Input::Lens => trigger_dive_lens_point(Window),
        Input::ToggleMode => toggle_notch_mode(Window),
        Input::Wake => {
            if let Some(st) = state_slot().lock().as_mut() {
                st.last_tick = Instant::now();
                ensure_timer(Window, st, true);
            }
        }
        Input::Button(phase, x, y) => {
            let (x, y) = pixels(x, y);
            notch_button(Window, phase, x, y);
        }
        Input::Hover(x, y) => {
            let (x, y) = pixels(x, y);
            hover(|st| {
                st.tracking_mouse = true;
                let inside = inside_notch(st, x, y);
                drag_preview(Window, st, inside);
                update_hover(st, x, y);
            });
        }
        Input::Leave => hover(|st| {
            drag_preview(Window, st, false);
            st.tracking_mouse = false;
            st.hovered_row = None;
            st.hovered_stop = false;
            st.hovered_hide = false;
        }),
    }
}

/// Mouse events arrive in points. The shared hit test expects painted pixels.
fn pixels(x: f64, y: f64) -> (i32, i32) {
    let scale = state_slot().lock().as_ref().map_or(1.0, |st| st.scale) as f64;
    ((x * scale) as i32, (y * scale) as i32)
}

fn hover(change: impl FnOnce(&mut NotchWindowState)) {
    let changed = state_slot().lock().as_mut().is_some_and(|st| {
        let before = (st.hovered_row, st.hovered_stop, st.hovered_hide);
        change(st);
        before != (st.hovered_row, st.hovered_stop, st.hovered_hide)
    });
    if changed {
        render_and_present(Window);
    }
}

pub(super) fn ensure_timer(_: Window, st: &mut NotchWindowState, run: bool) {
    st.timer_running = run;
}

pub(super) fn hide(_: Window) {
    if let Some(p) = PANEL.get() {
        p.set_visible(false)
    }
}
pub(super) fn present(_: Window, frame: &Pixmap, scale: f32, lift: f32, bottom: bool) {
    if let Some(p) = PANEL.get() {
        let gap = (FLOATING_GAP * scale * lift).round() as i32;
        // Horizontal placement is always centered. The first field selects the edge.
        p.present(i32::from(bottom), gap, frame, 1.0)
    }
}
fn parse_hotkey(spec: &str) -> Result<Shortcut> {
    anyhow::ensure!(spec.contains('+'), "Include Super, Ctrl, Alt or Shift");
    spec.parse().map_err(|_| {
        anyhow!("Use Super, Ctrl, Shift or Alt with Space, a letter, number or function key")
    })
}

/// Global shortcuts need Rune's running event loop, so the companion hands over its handle.
pub fn attach(handle: AppHandle<CompanionState>) {
    let hotkeys = state_slot()
        .lock()
        .as_ref()
        .map(|st| st.shared.config.read().hotkeys.clone());
    let hotkeys = hotkeys.unwrap_or_default();
    let (chord, lens) = (hotkeys.toggle_notch, hotkeys.dive_lens);
    if !parse_hotkey(&lens).is_ok_and(|key| {
        handle
            .register_shortcut(key, |_, _| send(Input::Lens))
            .is_ok()
    }) {
        tracing::debug!("Dive Lens shortcut {lens} unavailable.");
    }
    *HOTKEY.lock() = Some((handle, None));
    if let Err(e) = rebind("", &chord) {
        tracing::warn!(
            "Shortcut {chord} unavailable ({e}). Click the notch or change it in Controls."
        );
    }
}

pub fn registered() -> bool {
    HOTKEY.lock().as_ref().is_some_and(|(_, id)| id.is_some())
}

pub fn rebind(previous: &str, requested: &str) -> Result<()> {
    let chord = parse_hotkey(requested)?;
    let mut slot = HOTKEY.lock();
    let (handle, id) = slot
        .as_mut()
        .ok_or_else(|| anyhow!("The notch is still starting"))?;
    if id.is_some() && parse_hotkey(previous).ok().as_ref() == Some(&chord) {
        return Ok(());
    }
    let new = handle
        .register_shortcut(chord, |_, _| send(Input::Toggle))
        .map_err(|_| anyhow!("Shortcut unavailable. Try a different combination."))?;
    if let Some(old) = id.replace(new) {
        let _ = handle.unregister_shortcut(old);
    }
    Ok(())
}

/// Rune drops its registrations when its loop ends. This removes the menu bar icon.
pub fn release_shortcut() {
    TRAY_READY.store(false, Ordering::Release);
    HOTKEY.lock().take();
}
