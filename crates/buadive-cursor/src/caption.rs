//! Readable click-through answers, constrained to the current display work area.
use crate::placement::{CELL, NOTCH, ScreenMap};
use crate::panel::{caption_screen_at, escape_down, Panel};
use crate::screenshot::capture_without;
use crate::typography::{draw_text, inter, measure_text};
use fontdue::Font;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const TITLE: &str = "BUA Dive Answer";
const SIZE: f32 = 18.;
const LINE: f32 = 27.;
/// Column widths to try. Narrow ones fit beside a page.
const WIDTHS: [f32; 3] = [400., 320., 250.];
const MAX_LINES: usize = 20;
/// Lines set aside while the length of an answer is still unknown, if there is space for them.
const ROOMS: [usize; 2] = [4, 2];
const EDGE: f32 = 14.;
const FADE: f32 = 0.25;
/// Pause between words.
const PACE: Duration = Duration::from_millis(40);

enum Message {
    /// An answer so far. More may follow.
    Part(String, Position),
    /// A whole answer, and how long it stays once written out.
    Whole(String, Duration, Position),
    Clear,
}

/// Long enough to read, including the time to notice it.
pub fn reading_time(text: &str) -> Duration {
    Duration::from_millis((5000 + 380 * text.split_whitespace().count() as u64).clamp(8000, 45_000))
}

/// Writes click-through text word by word on the display containing the pointer.
/// Follows the pointer between displays. Finishes an answer started with `stream_caption`. Esc hides it.
pub fn show_caption(text: &str, duration: Duration) {
    show_caption_at(text, duration, None);
}

pub fn show_caption_at(text: &str, duration: Duration, at: Option<[u8; 2]>) {
    send(Message::Whole(text.to_owned(), duration, at));
}

/// Shows an answer that is still arriving. Pass all of the text so far each time.
pub fn stream_caption(text: &str) {
    stream_caption_at(text, None);
}

pub fn stream_caption_at(text: &str, at: Option<[u8; 2]>) {
    send(Message::Part(text.to_owned(), at));
}

pub fn clear_caption() {
    send(Message::Clear);
}

fn send(message: Message) {
    static CAPTION: OnceLock<mpsc::Sender<Message>> = OnceLock::new();
    let tx = CAPTION.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("buadive-caption".into()).spawn(move || run(rx));
        if let Err(e) = spawned {
            tracing::warn!("Answer text could not start: {e}");
        }
        tx
    });
    let _ = tx.send(message);
}

/// How often the place is checked while text is showing.
const RECHECK: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    x: i32,
    y: i32,
    width: f32,
    light: bool,
    /// Nowhere is blank enough, so the words need shading behind them.
    busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Screen {
    /// Global left, top, right and bottom in desktop coordinates.
    pub bounds: (i32, i32, i32, i32),
    pub scale: f32,
}

impl Screen {
    // Win32 reports physical bounds. AppKit already reports logical points.
    // Preserve the desktop origin, even for a monitor left of the primary one.
    fn units(self) -> f32 { if cfg!(windows) { self.scale } else { 1. } }

    fn layout(self) -> Screen {
        let (x, y, r, b) = self.bounds;
        let w = ((r - x) as f32 / self.units()).floor() as i32;
        let h = ((b - y) as f32 / self.units()).floor() as i32;
        Screen { bounds: (x, y, x + w, y + h), ..self }
    }

    fn origin(self, spot: Spot) -> (i32, i32) {
        let (x, y, _, _) = self.bounds;
        (x + ((spot.x - x) as f32 * self.units()).round() as i32,
         y + ((spot.y - y) as f32 * self.units()).round() as i32)
    }
}

type Position = Option<[u8; 2]>;

/// A requested position stays put when the underlying window scrolls. Use a
/// contrasting backing here, so a pinned reply requires no screen capture.
fn pinned(screen: Screen, text: &str, [px, py]: [u8; 2]) -> Option<(Spot, usize)> {
    let (left, top, right, bottom) = screen.layout().bounds;
    let (w, h) = (right - left, bottom - top);
    let margin = 16.min(w.min(h) / 12).max(0);
    let limit = WIDTHS[0].min((w - margin * 2) as f32 - 2. * EDGE);
    if limit <= 0. { return None; }
    let font = inter(false);
    let lines = wrap(text, font, limit);
    let capacity = (((h - margin * 2) as f32 - EDGE * 2.) / LINE).floor() as usize;
    let room = lines.len().min(capacity).min(MAX_LINES);
    if room == 0 { return None; }
    let width = lines.iter().map(|l| measure_text(l, SIZE, font)).fold(1.0_f32, f32::max).ceil().min(limit);
    let (pw, ph) = size(width, room);
    let offset = |p: u8, space: i32| (space.max(0) as f32 * f32::from(p.min(100)) / 100.).round() as i32;
    let x = left + margin + offset(px, w - 2 * margin - pw.ceil() as i32);
    let y = top + margin + offset(py, h - 2 * margin - ph.ceil() as i32);
    Some((Spot { x, y, width, light: false, busy: true }, room))
}

fn displayed_lines(text: &str, spot: Spot, room: usize) -> Vec<String> {
    let mut lines = wrap(text, inter(false), spot.width);
    if lines.len() > room {
        lines.truncate(room);
        if let Some(last) = lines.last_mut() {
            *last = format!("{}…", crate::typography::fit(last, SIZE, inter(false), spot.width - SIZE).trim_end_matches('…'));
        }
    }
    lines
}

/// Keep the entire card inside the visible work area, including during stream growth.
fn constrain(screen: Screen, mut spot: Spot, room: usize) -> Option<(Spot, usize)> {
    let (left, top, right, bottom) = screen.bounds;
    let margin = 16.min((right - left).min(bottom - top) / 12).max(0);
    let available = (right - left - 2 * margin) as f32 - 2. * EDGE;
    let capacity = (((bottom - top - 2 * margin) as f32 - 2. * EDGE) / LINE).floor().max(0.) as usize;
    if available <= 0. || capacity == 0 || room == 0 { return None; }
    spot.width = spot.width.min(available);
    let room = room.min(capacity).min(MAX_LINES);
    let (w, h) = size(spot.width, room);
    spot.x = spot.x.clamp(left + margin, (right - margin - w.ceil() as i32).max(left + margin));
    spot.y = spot.y.clamp(top + margin, (bottom - margin - h.ceil() as i32).max(top + margin));
    Some((spot, room))
}

fn locate_reply(screen: Screen, text: &str, arriving: bool, at: Position, locate: Locator) -> Option<(Spot, usize)> {
    let (spot, room) = match at {
        Some(pos) => pinned(screen, text, pos),
        None => locate(screen, text, arriving, None),
    }?;
    constrain(screen.layout(), spot, room)
}

#[cfg(windows)]
#[test]
fn pinned_replies_respect_corners_scale_and_negative_origins() {
    let screen = Screen { bounds: (-1200, -800, 0, 0), scale: 2. };
    for pos in [[0, 0], [50, 50], [83, 17], [100, 100]] {
        let (spot, room) = pinned(screen, "Xin chào", pos).unwrap();
        let (x, y) = screen.origin(spot);
        let (w, h) = size(spot.width, room);
        assert!(x >= -1200 && y >= -800);
        assert!(x + (w * screen.units()).ceil() as i32 <= 0);
        assert!(y + (h * screen.units()).ceil() as i32 <= 0);
        if pos == [100, 100] { assert!(x > -400 && y > -160); }
    }
    let small = Screen { bounds: (0, 0, 320, 160), scale: 1. };
    let long = "several words that need wrapping ".repeat(80);
    let (spot, room) = pinned(small, &long, [50, 100]).unwrap();
    assert!(spot.y + size(spot.width, room).1 as i32 <= 160);
    assert!(displayed_lines(&long, spot, room).last().unwrap().ends_with('…'));
    let mut shown = Shown::on_screen("One".into(), None, screen, Some([100, 100]), place).unwrap();
    let y = shown.spot.y;
    shown.update("One\nTwo".into(), Some(Duration::from_secs(8)));
    assert!(shown.spot.y < y);
    assert!(shown.follow(Screen { bounds: (0, 0, 1440, 900), scale: 1. }, place));
    assert!(shown.spot.x > 1000 && shown.spot.y > 800);
}

// Check the pointer more often than the background. A move within a display
// needs no new screenshot. Ignore temporary warps during automated clicks.
const FOLLOW: Duration = Duration::from_millis(80);

fn pointer_screen() -> Option<Screen> {
    if crate::input::is_synthetic_pointer_active() { return None; }
    let (x, y) = crate::cursor_pos()?;
    caption_screen_at(x, y)
}

type Locator = fn(Screen, &str, bool, Option<(Spot, usize)>) -> Option<(Spot, usize)>;

struct Shown {
    at: Position,
    screen: Screen,
    followed: Instant,
    text: String,
    lines: Vec<String>,
    /// How long it stays once written out. `None` while more text may arrive.
    stay: Option<Duration>,
    /// Words written so far.
    words: usize,
    wrote: Instant,
    pixmap: Pixmap,
    /// Lines the pixmap has room for.
    room: usize,
    spot: Spot,
    /// A better place seen by the last check. Moving waits for a second one, so a passing change is ignored.
    unsettled: bool,
    checked: Instant,
    since: Instant,
    end: Option<Instant>,
}

impl Shown {
    fn new(text: String, stay: Option<Duration>, at: Position) -> Option<Self> {
        let screen = pointer_screen().or_else(|| caption_screen_at(0, 0))?;
        Self::on_screen(text, stay, screen, at, place)
    }

    fn on_screen(text: String, stay: Option<Duration>, screen: Screen, at: Position, locate: Locator) -> Option<Self> {
        let (spot, room) = locate_reply(screen, &text, stay.is_none(), at, locate)?;
        let now = Instant::now();
        Some(Self {
            lines: displayed_lines(&text, spot, room),
            pixmap: blank(spot.width, room, screen.scale)?,
            at, screen, followed: now,
            text, spot, stay, room, words: 0, wrote: now, unsettled: false, checked: now, since: now, end: None,
        })
    }

    // Move the one panel, preserving stream progress and the original expiry.
    fn follow(&mut self, screen: Screen, locate: Locator) -> bool {
        if screen == self.screen { return false; }
        let Some((spot, room)) = locate_reply(screen, &self.text, self.stay.is_none(), self.at, locate) else { return false };
        let Some(mut pixmap) = blank(spot.width, room, screen.scale) else { return false };
        let lines = displayed_lines(&self.text, spot, room);
        draw(&mut pixmap, &lines, 0..self.words, spot);
        self.screen = screen;
        self.spot = spot;
        self.room = room;
        self.pixmap = pixmap;
        self.lines = lines;
        self.unsettled = false;
        self.checked = Instant::now();
        true
    }

    fn update(&mut self, text: String, stay: Option<Duration>) {
        if let Some(pos) = self.at {
            let Some((spot, room)) = pinned(self.screen, &text, pos) else { return };
            let lines = displayed_lines(&text, spot, room);
            let repaint = spot.width != self.spot.width || room != self.room || !continues(&self.lines, &lines);
            self.lines = lines;
            (self.text, self.spot, self.room, self.stay, self.end) = (text, spot, room, stay, None);
            self.words = self.words.min(self.total());
            if repaint { self.redraw(); }
            return;
        }
        let wanted = wrap(&text, inter(false), self.spot.width).len() + usize::from(stay.is_none()) * 2;
        let Some((spot, room)) = constrain(self.screen.layout(), self.spot, wanted) else { return };
        let lines = displayed_lines(&text, spot, room);
        let changed = !continues(&self.lines, &lines) || spot != self.spot || room != self.room;
        (self.text, self.lines, self.stay, self.end) = (text, lines, stay, None);
        (self.spot, self.room) = (spot, room);
        self.words = self.words.min(self.total());
        if changed { self.redraw(); }
    }

    /// Looks for a better place. Returns true if the text moved.
    fn check(&mut self) -> bool {
        self.checked = Instant::now();
        // Once the answer is complete, only the lines it uses matter.
        let room = if self.stay.is_some() { self.lines.len() } else { self.room };
        let Some((spot, room)) = place(self.screen, &self.text, self.stay.is_none(), Some((self.spot, room)))
            .and_then(|(s, r)| constrain(self.screen.layout(), s, r)) else { return false };
        let better = spot != self.spot;
        let moves = better && self.unsettled;
        if moves {
            (self.spot, self.room, self.since) = (spot, room, Instant::now());
            self.lines = displayed_lines(&self.text, spot, room);
            self.redraw();
        }
        self.unsettled = better && !moves;
        moves
    }

    fn total(&self) -> usize {
        self.lines.iter().map(|l| l.split(' ').count()).sum()
    }

    fn redraw(&mut self) {
        if let Some(pixmap) = blank(self.spot.width, self.room, self.screen.scale) {
            self.pixmap = pixmap;
            draw(&mut self.pixmap, &self.lines, 0..self.words, self.spot);
        }
    }

    /// Writes the next words, faster when many are waiting. Returns whether any were added.
    fn write(&mut self) -> bool {
        let waiting = self.total().saturating_sub(self.words);
        if waiting == 0 {
            if self.end.is_none() && let Some(stay) = self.stay {
                self.end = Some(Instant::now() + stay);
            }
            return false;
        }
        if self.wrote.elapsed() < PACE {
            return false;
        }
        let next = self.words + 1 + waiting / 12;
        draw(&mut self.pixmap, &self.lines, self.words..next, self.spot);
        (self.words, self.wrote) = (next.min(self.total()), Instant::now());
        true
    }
}

/// True if `new` only adds words after `old`, so what is already written can stay.
fn continues(old: &[String], new: &[String]) -> bool {
    let Some((last, before)) = old.split_last() else { return true };
    new.len() >= old.len() && new[..before.len()] == *before
        && new[before.len()].strip_prefix(last.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

fn run(rx: mpsc::Receiver<Message>) {
    let class = if cfg!(windows) { "BUADiveAnswerOverlay" } else { "" };
    let Ok(panel) = Panel::new(class, TITLE) else { return };
    let mut visible = false;
    let hide = |visible: &mut bool| {
        panel.set_visible(false);
        *visible = false;
    };
    let mut shown: Option<Shown> = None;
    // Esc was pressed while the answer was arriving, so the rest of it stays hidden.
    let mut dismissed = false;
    let mut opacity = 0.;
    loop {
        #[cfg(windows)]
        crate::panel::pump_messages();
        let busy = shown.as_ref().is_some_and(|s| {
            opacity < 1. || s.words < s.total() || s.end.is_none_or(|end| Instant::now() + Duration::from_millis(300) > end)
        });
        let wait = if busy { 16 } else if shown.is_some() { 50 } else { 150 };
        let (text, stay, at) = match rx.recv_timeout(Duration::from_millis(wait)) {
            // The last word may be cut in half.
            Ok(Message::Part(text, at)) => (text.rfind(char::is_whitespace).map(|end| text[..end].to_owned()), None, at),
            Ok(Message::Whole(text, stay, at)) => (Some(text), Some(stay), at),
            Ok(Message::Clear) => {
                if shown.take().is_some() { hide(&mut visible); }
                dismissed = false;
                (None, None, None)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (None, None, None),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let mut updated = false;
        if let Some(text) = text {
            if dismissed {
                dismissed = stay.is_none();
            } else {
                match &mut shown {
                    Some(s) if s.stay.is_none() && s.at == at => {
                        if stay.is_some() || s.text != text {
                            s.update(text, stay);
                            updated = true;
                        }
                    }
                    _ => {
                        hide(&mut visible);
                        shown = Shown::new(text, stay, at);
                        opacity = 0.;
                    }
                }
            }
        }
        let Some(s) = &mut shown else { continue };
        let left = s.end.map_or(f32::MAX, |end| end.saturating_duration_since(Instant::now()).as_secs_f32());
        if left == 0. || (!crate::input::is_synthetic_escape_active() && escape_down()) {
            dismissed = left != 0. && s.stay.is_none();
            hide(&mut visible);
            shown = None;
            continue;
        }
        let moved = if s.followed.elapsed() >= FOLLOW {
            s.followed = Instant::now();
            pointer_screen().is_some_and(|screen| s.follow(screen, place))
        } else {
            false
        };
        // The user may switch windows or scroll while reading.
        if s.at.is_none() && !crate::input::is_synthetic_pointer_active()
            && s.words >= s.total() && (opacity == 1. || s.unsettled)
            && s.checked.elapsed() >= RECHECK
        {
            if s.check() {
                hide(&mut visible);
                opacity = 0.;
            }
        }
        let wrote = s.write();
        let next = (s.since.elapsed().as_secs_f32() / FADE).min(left / FADE).clamp(0.02, 1.);
        if (cfg!(windows) && updated) || moved || next != opacity || wrote {
            opacity = next;
            let (x, y) = s.screen.origin(s.spot);
            panel.present_scaled(x, y, &s.pixmap, s.screen.scale, opacity);
            if !visible {
                panel.set_visible(true);
                visible = true;
            }
        }
    }
}

/// Where the text goes and how many lines there is room for: a blank area, or the least busy one.
/// Text already at `current` stays there unless it covers something and another place is clearly better.
fn place(screen: Screen, text: &str, arriving: bool, current: Option<(Spot, usize)>) -> Option<(Spot, usize)> {
    let (left, top, right, bottom) = screen.bounds;
    let screen = screen.layout();
    let (cols, rows) = ((screen.bounds.2 - left) / CELL, (screen.bounds.3 - top) / CELL);
    if cols <= 0 || rows <= 0 { return None; }
    let map = capture_without(Some(TITLE), (left, top, right - left, bottom - top), cols, rows)
        .ok()
        .and_then(|bgra| ScreenMap::new(&bgra, cols as usize, rows as usize));
    place_on(screen, map.as_ref(), text, arriving, current)
}

fn place_on(
    screen: Screen, map: Option<&ScreenMap>, text: &str, arriving: bool, current: Option<(Spot, usize)>,
) -> Option<(Spot, usize)> {
    let (left, top, right, bottom) = screen.bounds;
    let local = current.map(|(s, room)| (Spot { x: s.x - left, y: s.y - top, ..s }, room));
    if let Some((s, room)) = map.and_then(|m| pick(m, text, arriving, local)) {
        return Some((Spot { x: s.x + left, y: s.y + top, ..s }, room));
    }
    // A display outside a screen-sharing grant can still show shaded text.
    current.and_then(|(s, r)| constrain(screen, s, r)).or_else(|| {
        let width = WIDTHS[0].min((right - left) as f32 - 2. * EDGE - 32.);
        if width <= 0. { return None; }
        let room = wrap(text, inter(false), width).len();
        let (w, h) = size(width, room);
        let spare = (bottom - top - h as i32).max(0);
        let x = left + (right - left - w as i32) / 2;
        let y = top + (spare / 3).max(NOTCH).min(spare);
        constrain(screen, Spot { x, y, width, light: false, busy: true }, room)
    })
}

fn pick(map: &ScreenMap, text: &str, arriving: bool, current: Option<(Spot, usize)>) -> Option<(Spot, usize)> {
    let cells = |width, room| {
        let (w, h) = size(width, room);
        ((w as i32 / CELL + 1) as usize, (h as i32 / CELL + 1) as usize)
    };
    let now = current.and_then(|(s, room)| {
        let (w, h) = cells(s.width, room);
        Some((s, room, map.at((s.x / CELL) as usize, (s.y / CELL) as usize, w, h)?))
    });
    let light = |area, (w, h)| {
        // Near the limit the colour stays as it was, so it doesn't flicker.
        let limit = match current { Some((s, _)) if s.light => 120, Some(_) => 160, None => 140 };
        map.brightness(area, w, h) > limit
    };
    if let Some((s, room, area)) = now.filter(|n| n.2.is_blank()) {
        return Some((Spot { light: light(area, cells(s.width, room)), busy: false, ..s }, room));
    }
    // Wide and roomy first; a later shape is used only if it covers clearly less.
    let mut best: Option<(f32, usize, crate::placement::Area)> = None;
    for spare in if arriving { &ROOMS[..] } else { &[0][..] } {
        for width in WIDTHS {
            let lines = wrap(text, inter(false), width).len();
            if lines == 0 { return None; }
            // An answer still arriving keeps some space for its next lines.
            let room = if lines > *spare { lines + if arriving { 2 } else { 0 } } else { *spare };
            let (w, h) = cells(width, room);
            if let Some(area) = map.best(w, h) && best.as_ref().is_none_or(|b| area.beats(&b.2)) {
                best = Some((width, room, area));
            }
        }
    }
    match (best, now) {
        (Some((width, room, area)), now) if now.as_ref().is_none_or(|n| area.beats(&n.2)) => {
            let (x, y) = (area.x as i32 * CELL, area.y as i32 * CELL);
            Some((Spot { x, y, width, light: light(area, cells(width, room)), busy: !area.is_blank() }, room))
        }
        (_, Some((s, room, area))) => Some((Spot { light: light(area, cells(s.width, room)), busy: true, ..s }, room)),
        (_, None) => current,
    }
}

#[test]
fn one_answer_follows_the_pointer_during_streaming_and_after_completion() {
    let main = Screen { bounds: (0, 0, 1440, 900), scale: 2. };
    let left = Screen { bounds: (-1280, 0, 0, 720), scale: 1. };
    let above = Screen { bounds: (0, -900, 1600, 0), scale: 1. };
    let locate: Locator = |screen, text, arriving, current| place_on(screen, None, text, arriving, current);
    let mut answer = Shown::on_screen("One two three".into(), None, main, None, locate).unwrap();
    let width = answer.pixmap.width();
    assert!(!answer.follow(main, |_, _, _, _| panic!("same display needs no capture")));
    answer.wrote -= PACE;
    assert!(answer.write());
    assert!(answer.follow(left, locate));
    assert_eq!(answer.words, 1);
    assert_eq!(width, 2 * answer.pixmap.width());
    assert!(answer.spot.x < 0);
    assert!(answer.pixmap.pixels().iter().any(|p| p.alpha() > 0));
    answer.update("One two three four".into(), Some(Duration::from_secs(8)));
    for _ in 0..4 {
        answer.wrote -= PACE;
        answer.write();
    }
    let end = answer.end.unwrap();
    assert!(answer.follow(above, locate));
    assert!(answer.spot.y < 0);
    assert!(answer.follow(main, locate));
    assert_eq!(answer.words, 4);
    assert_eq!(answer.end, Some(end));
    assert_eq!(answer.pixmap.width(), width);
}

#[test]
fn each_display_uses_its_own_background_and_global_origin() {
    let text = "The answer is 42.";
    for (x, y, level) in [(-800, 0, 250), (0, -600, 12)] {
        let screen = Screen { bounds: (x, y, x + 800, y + 600), scale: 1. };
        let map = ScreenMap::new(&vec![level; 400 * 300 * 4], 400, 300).unwrap();
        let position = place_on(screen, Some(&map), text, false, None).unwrap();
        let (spot, _) = position;
        assert_eq!(spot.light, level == 250);
        assert!(!spot.busy && spot.x >= x && spot.y >= y + NOTCH);
        assert_eq!(place_on(screen, Some(&map), text, false, Some(position)), Some(position));
    }
}

#[test]
fn a_narrower_column_is_used_when_only_a_margin_is_blank() {
    let (cols, rows) = (750, 490);
    // Text covers the page except for 320 points on the right.
    let mut bgra = vec![250u8; cols * rows * 4];
    for y in 0..rows {
        for x in (0..cols - 160).step_by(3) {
            if y % 9 < 5 { bgra[(y * cols + x) * 4..][..3].fill(30); }
        }
    }
    let map = ScreenMap::new(&bgra, cols, rows).unwrap();
    let text = "Air molecules scatter short blue wavelengths of sunlight far more than red.";
    for arriving in [false, true] {
        let (spot, room) = pick(&map, text, arriving, None).unwrap();
        assert!(!spot.busy && spot.light && spot.width == 250. && spot.x >= 1180, "{spot:?}");
        assert!(room >= wrap(text, inter(false), spot.width).len());
        assert_eq!(pick(&map, text, arriving, Some((spot, room))), Some((spot, room)), "it stays there");
        // From on top of the page it moves into the margin.
        let over = Spot { x: 300, y: 300, width: 400., light: true, busy: true };
        assert!(!pick(&map, text, arriving, Some((over, 4))).unwrap().0.busy);
    }
    assert!(pick(&map, "  ", false, None).is_none());
}

#[test]
fn reply_cards_keep_rounded_transparent_corners() {
    let mut image = blank(250., 1, 1.).unwrap();
    draw(&mut image, &["Xin chào".into()], 0..2, Spot { x: 0, y: 0, width: 250., light: false, busy: true });
    assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
    assert!(image.pixel(140, 10).unwrap().alpha() >= 240);
}

fn size(width: f32, lines: usize) -> (f32, f32) {
    (width + EDGE * 2., lines as f32 * LINE + EDGE * 2.)
}

fn blank(width: f32, lines: usize, scale: f32) -> Option<Pixmap> {
    let (w, h) = size(width, lines);
    Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32)
}

/// The backing is almost opaque so contrast does not depend on the desktop beneath it.
fn palette(light: bool) -> ((u8, u8, u8), (u8, u8, u8)) {
    if light { ((248, 250, 252), (23, 32, 48)) } else { ((20, 27, 40), (243, 246, 252)) }
}

/// Paint the backing once, then rasterize only newly revealed words.
fn draw(pixmap: &mut Pixmap, lines: &[String], range: std::ops::Range<usize>, spot: Spot) {
    let Some(font) = inter(false) else { return };
    let scale = pixmap.width() as f32 / size(spot.width, 1).0;
    let (back, face) = palette(spot.light);
    if range.start == 0 {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(back.0, back.1, back.2, 250);
        paint.anti_alias = true;
        if let Some(path) = crate::annotate::rounded_rect(0.5, 0.5,
            pixmap.width() as f32 - 1., pixmap.height() as f32 - 1., 10. * scale) {
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
    }
    let space = measure_text(" ", SIZE, Some(font));
    let mut index = 0;
    for (i, line) in lines.iter().enumerate() {
        let mut x = EDGE;
        for word in line.split(' ') {
            if range.contains(&index) {
                draw_text(pixmap, font, word, SIZE * scale, (x * scale).round() as i32,
                    ((EDGE + i as f32 * LINE + SIZE) * scale).round() as i32, face);
            }
            x += measure_text(word, SIZE, Some(font)) + space;
            index += 1;
        }
    }
}

#[test]
fn an_arriving_answer_adds_words_without_moving_written_ones() {
    let text = "Red, green and blue make white light, which is why screens use tiny dots of each.\nPrinters use cyan, magenta and yellow.";
    let ends: Vec<_> = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i).collect();
    for pair in ends.windows(2) {
        let [old, new] = [pair[0], pair[1]].map(|end| wrap(&text[..end], inter(false), WIDTHS[0]));
        assert!(continues(&old, &new), "{old:?} -> {new:?}");
    }
    let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(!continues(&lines(&["Opened Maps"]), &lines(&["Opened Mapsy"])));
    assert!(!continues(&lines(&["One", "two"]), &lines(&["One"])));
}

fn wrap(text: &str, font: Option<&Font>, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.replace("**", "").replace('`', "").lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let word = crate::typography::fit(word, SIZE, font, width);
            let longer = if line.is_empty() { word.clone() } else { format!("{line} {word}") };
            if measure_text(&longer, SIZE, font) <= width {
                line = longer;
            } else {
                lines.push(std::mem::replace(&mut line, word));
            }
        }
        if !line.is_empty() { lines.push(line); }
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        if let Some(last) = lines.last_mut() {
            *last = format!("{}…", crate::typography::fit(last, SIZE, font, width - SIZE).trim_end_matches('…'));
        }
    }
    lines
}

#[test]
fn answers_wrap_within_the_width_and_long_ones_end_with_an_ellipsis() {
    let font = inter(false);
    let lines = wrap("The **total** is 42.\n\nIt adds `6` sevens.", font, 400.);
    assert_eq!(lines, ["The total is 42.", "It adds 6 sevens."]);
    let long = wrap(&"several words that need wrapping ".repeat(80), font, 400.);
    assert_eq!(long.len(), MAX_LINES);
    assert!(long.last().unwrap().ends_with('…'));
    assert!(long.iter().all(|l| measure_text(l, SIZE, font) <= 400.));
    assert!(wrap("  ", font, 400.).is_empty());
    assert!(reading_time("42") >= Duration::from_secs(8));
}

#[test]
fn long_automatic_replies_and_stream_growth_stay_in_the_work_area() {
    let screen = Screen { bounds: (-320, -180, 0, -20), scale: 1. };
    let locate: Locator = |s, t, a, c| place_on(s, None, t, a, c);
    let long = "Tiếng Việt dễ đọc, không che mất nội dung. ".repeat(80);
    let mut reply = Shown::on_screen("Xin chào".into(), None, screen, None, locate).unwrap();
    reply.update(long.clone(), Some(Duration::from_secs(8)));
    let (x, y) = screen.origin(reply.spot);
    assert!(x >= -320 && y >= -180);
    assert!(x + reply.pixmap.width() as i32 <= 0);
    assert!(y + reply.pixmap.height() as i32 <= -20);
    assert!(reply.lines.last().unwrap().ends_with('…'));
    assert_eq!(reply.text, long, "full text remains available to the answer state");
}

#[test]
fn reply_text_has_a_continuous_readable_backing_on_any_background() {
    for light in [false, true] {
        let mut image = blank(250., 2, 1.).unwrap();
        draw(&mut image, &["Xin chào".into(), "Đây là câu trả lời.".into()], 0..20,
            Spot { x: 0, y: 0, width: 250., light, busy: false });
        assert!(image.pixel(200, 10).unwrap().alpha() >= 240,
            "contrast must hold even when the desktop changes behind the text");
    }
}

#[test]
fn pinned_stream_updates_keep_the_line_limit() {
    let screen = Screen { bounds: (0, 0, 1600, 2000), scale: 1. };
    let mut shown = Shown::on_screen("Xin chào".into(), None, screen, Some([100,100]), place).unwrap();
    shown.update("Một câu trả lời dài\n".repeat(80), Some(Duration::from_secs(8)));
    assert!(shown.lines.len() <= 20);
    assert!(shown.lines.last().unwrap().ends_with('…'));
    assert!(shown.spot.y + shown.pixmap.height() as i32 <= 2000);
}

/// Render the production text/card renderer for Windows CI visual inspection.
pub fn preview(path: &str) -> anyhow::Result<()> {
    let mut canvas = Pixmap::new(960, 380).ok_or_else(|| anyhow::anyhow!("caption preview allocation"))?;
    canvas.fill(tiny_skia::Color::from_rgba8(96, 110, 128, 255));
    let text = "Đã tìm thấy Cài đặt.\nBạn có thể thay đổi vị trí câu trả lời theo ý muốn. Tiếng Việt hiển thị đầy đủ dấu.";
    for (x, light) in [(32, true), (504, false)] {
        let spot = Spot { x:0, y:0, width: 396., light, busy:true };
        let lines = displayed_lines(text, spot, 8);
        let mut card = blank(spot.width, lines.len(), 1.).ok_or_else(|| anyhow::anyhow!("caption preview layout"))?;
        draw(&mut card, &lines, 0..usize::MAX, spot);
        canvas.draw_pixmap(x, 48, card.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    }
    canvas.save_png(path)?;
    Ok(())
}

#[test]
fn vietnamese_reply_glyphs_and_contrast_are_readable() {
    let font = inter(false).unwrap();
    for ch in "ĐđĂăÂâÊêÔôƠơƯưẮằễỗựỵ".chars() { assert_ne!(font.lookup_glyph_index(ch), 0, "{ch}"); }
    let luminance = |rgb: (u8,u8,u8)| {
        let channel = |v: u8| { let c = f64::from(v)/255.; if c <= 0.04045 { c/12.92 } else { ((c+0.055)/1.055).powf(2.4) } };
        0.2126*channel(rgb.0) + 0.7152*channel(rgb.1) + 0.0722*channel(rgb.2)
    };
    for light in [false,true] {
        let (back,face) = palette(light);
        for desktop in [0.,255.] {
            let blend = |c: u8| ((f64::from(c)*250. + desktop*5.)/255.).round() as u8;
            let a = luminance((blend(back.0),blend(back.1),blend(back.2)));
            let b = luminance(face);
            assert!((a.max(b)+0.05)/(a.min(b)+0.05) >= 7.);
        }
    }
}
