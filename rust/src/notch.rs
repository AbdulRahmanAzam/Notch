//! One notch on one screen: what it holds, how it moves, and how it is painted.
//! The whole notch is painted afresh whenever something changed, and nothing at all happens in between.

use crate::{claude, gfx::*, model::*, pages::*, parse, sys::*};
use std::{ptr::null_mut, sync::atomic::{AtomicBool, Ordering::Relaxed}};

pub const BAR: f32 = 34.0;
pub const OPEN_WIDTH: f32 = 416.0;
pub const PAGE_WIDTH: f32 = 392.0;
const EAR: f32 = 10.0;
/// How thick the line around the notch is, if it has one.
const BORDER: f32 = 1.5;
/// Where a page starts inside the open notch.
const STAGE: (f32, f32) = (12.0, BAR + 4.0);
/// The most waiting tasks on one page.
const PER_PAGE: usize = 7;
const STATS_ROWS: usize = 6;
/// What the settings need besides their lines.
const SETTINGS_REST: f32 = 72.0;
/// The sizes to choose from: name, how it is saved, and how many times as large as Windows' own scaling makes things.
pub const SIZES: [(&str, &str, f32); 4] = [("SMALL", "small", 1.0), ("MEDIUM", "medium", 1.25), ("LARGE", "large", 1.5), ("XL", "extra large", 2.0)];
/// The least that has to fit on a screen, in the notch's own units: the open notch, with its settings close together.
/// It gets no larger than this allows, whatever the choice.
const LEAST: (f32, f32) = (460.0, 452.0);
pub const SWITCHES: [&str; 7] = ["Start with Windows", "Sounds", "Show on every screen", "On one screen, follow the window I'm in", "Hide in full screen", "Hide from screen sharing and screenshots", "Border"];

/// Windows setting: show animations.
pub static MOTION: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, PartialEq)]
pub enum Ease { Out, Spring }

/// A number on its way from one value to another. Times are in milliseconds.
#[derive(Clone, Copy)]
pub struct Anim { from: f32, pub to: f32, start: f64, ms: f32, ease: Ease }

impl Anim {
    pub fn at(v: f32) -> Anim { Anim { from: v, to: v, start: 0.0, ms: 0.0, ease: Ease::Out } }
    pub fn now(&self, t: f64) -> f32 {
        if !self.moving(t) { return self.to }
        let x = 1.0 - ((t - self.start) as f32 / self.ms).clamp(0.0, 1.0);
        let done = match self.ease {
            Ease::Out => 1.0 - x.powi(5),
            Ease::Spring => 1.0 - (x * x * x - x * 0.22 * (x * std::f32::consts::PI).sin()),
        };
        self.from + (self.to - self.from) * done
    }
    pub fn moving(&self, t: f64) -> bool { t < self.start + self.ms as f64 }
    pub fn ease(&mut self, t: f64, to: f32, ms: f32, ease: Ease) {
        *self = Anim { from: self.now(t), to, start: t, ms: if MOTION.load(Relaxed) { ms } else { 0.0 }, ease };
    }
    pub fn go(&mut self, t: f64, to: f32, ms: f32) { self.ease(t, to, ms, Ease::Out) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page { Tasks, Claude, Hacks, Stats, Settings }

/// Everything that can be pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Blank, Add, Row(u128), Words(u128), Ring(u128), Delete(u128), Play(u128), Pause, Link(u128), Turn(i32), Undo, Restore(u128),
    Claude, Hacks, Stats, Sound, Gear, Switch(usize), Size(usize), Color(usize), Shortcut, Folder, Quit,
    NewChat, Copy, Stop, Mic, Allow, Deny, Option(usize), Picked,
    /// Model, effort or permission, and which one.
    Choice(usize, usize), PickFolder, Account,
    Hack(u64), HackTurn(i32), HackBack, HackLink, HackCommunity, HackRead, HackPaste, HackAsk, HackRegistered, HackSubmitted, HackRemove,
    /// Opens or closes the notch. Only screen readers ask for it by name.
    Open,
}

#[derive(Clone, Copy)]
struct Area { l: f32, t: f32, r: f32, b: f32 }
impl Area { fn has(&self, (x, y): (f32, f32)) -> bool { x >= self.l && x < self.r && y >= self.t && y < self.b } }

pub struct Row {
    pub task: Task,
    pub current: bool,
    fade: f32,
    y: Anim,
    opacity: Anim,
    hot: bool,
    hover: Anim,
    slide: Anim,
    strike: Anim,
    pub finishing: bool,
    /// No longer in the list, fading out.
    gone: bool,
}
impl Row { fn height(&self) -> f32 { row_height(&self.task, self.current) } }

fn row_height(t: &Task, current: bool) -> f32 { (if current { 42.0 } else { 32.0 }) + if t.link.is_some() { 10.0 } else { 0.0 } }

pub struct Drag { pub id: u128, pub order: Vec<u128> }

struct Bit { x: f32, y: f32, start: f64 }

pub struct Notch {
    pub hwnd: H,
    pub screen: H,
    area: RECT,
    /// Where the taskbar begins, or else the end of the screen.
    floor: i32,
    /// How many pixels one unit is.
    pub scale: f32,
    /// How many times as large as usual it is meant to be, and when that last changed.
    size: f32,
    pub resized: f64,
    /// Where the black body is on the screen, in pixels.
    pub body: RECT,
    canvas: Option<Canvas>,
    pub dirty: bool,
    pub visible: bool,
    shown: bool,

    pub open: bool,
    pub page: Page,
    /// Opened with the shortcut, and the mouse has not come near yet.
    pub keyboard_open: bool,
    /// Opened by a screen reader, with this window in front. Stays open until another one comes to the front.
    pub held: H,
    pub recording: bool,
    pub away: bool,
    /// Slipping off the top on the way to this screen.
    pub moving_to: Option<H>,
    /// The window that had the keyboard before.
    pub before: H,

    width: Anim,
    height: Anim,
    radius: Anim,
    pub slide: Anim,
    closed: Anim,
    header: Anim,
    stage: Anim,
    pop: Anim,
    switches: [Anim; 7],

    pub mouse: Option<POINT>,
    pub over: bool,
    pub hover_at: Option<f64>,
    pub watch_at: f64,
    pub outside_since: Option<f64>,
    pub pressed: Option<(Act, f32)>,
    /// What the mouse pressed last, where and when.
    last_press: Option<(Option<Act>, POINT, f64)>,
    /// Where the last click was. Until the mouse moves on, the notch may shrink away from under it without closing.
    pub clicked: POINT,
    pub drag: Option<Drag>,
    hits: Vec<(Area, Act)>,

    pub rows: Vec<Row>,
    pub list_page: usize,
    list_height: f32,
    bits: Vec<Bit>,
    /// Finished titles on the stats page that slide while hovered.
    sliding: Option<(u128, Anim)>,
    pub note: String,

    /// The text boxes for a new task, a message to Claude and a new hackathon.
    pub boxes: [H; 3],
    pub(crate) box_places: [RECT; 3],
    box_shown: Option<usize>,
    pub edit: Option<(u128, H)>,
    edit_at: RECT,
    named: Vec<H>,
    pub caret_from: f64,
    pub caret_phase: f64,
    pub was_moving: bool,
    /// When it was painted last.
    pub painted: f64,
    pub clock: String,
}

pub(crate) fn text_box(parent: H, tall: bool) -> H {
    const ES_AUTOHSCROLL: u32 = 0x80;
    const MANY_LINES: u32 = 0x1044; // ES_MULTILINE, ES_AUTOVSCROLL, ES_WANTRETURN
    unsafe {
        let h = CreateWindowExW(0, wide("EDIT").as_ptr(), null_mut(), 0x4000_0000 | if tall { MANY_LINES } else { ES_AUTOHSCROLL }, 0, 0, 10, 10, parent, null_mut(), GetModuleHandleW(null_mut()), null_mut());
        SendMessageW(h, 0xC5, if tall { 30_000 } else { 1000 }, 0); // EM_LIMITTEXT
        h
    }
}

/// How much of a spring's overshoot to leave room for.
const ROOM: f32 = 1.04;

/// As large as it is meant to be, unless the screen is too small for that.
pub fn largest(scale: f32, w: i32, h: i32) -> f32 { scale.min(w as f32 / LEAST.0).min(h as f32 / LEAST.1).max(0.5) }
pub fn size_index(c: &Settings) -> usize { SIZES.iter().position(|s| s.1 == c.size).unwrap_or(1) }
fn settings_lines(x: &Extra) -> f32 { if x.accounts.len() > 1 { 15.0 } else { 14.0 } }

impl Notch {
    pub fn new(class: &[u16], screen: H, size: f32) -> Notch {
        // Layered, topmost, no taskbar button, and never picked by Windows to get the keyboard when another window closes.
        // Shown only after the first picture is in place.
        let hwnd = unsafe { CreateWindowExW(0x808_0088, class.as_ptr(), wide("Notch").as_ptr(), 0x8000_0000, 0, 0, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null_mut()), null_mut()) };
        let mut n = Notch {
            hwnd, screen, area: RECT::default(), floor: 0, scale: 1.0, size, resized: f64::MIN, body: RECT::default(), canvas: None, dirty: true, visible: true, shown: false,
            open: false, page: Page::Tasks, keyboard_open: false, held: null_mut(), recording: false, away: false, moving_to: None, before: null_mut(),
            width: Anim::at(0.0), height: Anim::at(BAR), radius: Anim::at(10.0), slide: Anim::at(0.0), closed: Anim::at(1.0), header: Anim::at(0.0), stage: Anim::at(0.0), pop: Anim::at(1.0), switches: [Anim::at(0.0); 7],
            mouse: None, over: false, hover_at: None, watch_at: 0.0, outside_since: None, pressed: None, last_press: None, clicked: POINT { x: i32::MIN, y: 0 }, drag: None, hits: vec![],
            rows: vec![], list_page: 0, list_height: 0.0, bits: vec![], sliding: None, note: String::new(),
            boxes: [false, true, false].map(|tall| text_box(hwnd, tall)), box_places: [RECT::default(); 3], box_shown: None, edit: None, edit_at: RECT::default(), named: vec![], caret_from: 0.0, caret_phase: 0.0, was_moving: false, painted: 0.0, clock: String::new(),
        };
        n.place(screen);
        n
    }

    pub fn place(&mut self, screen: H) {
        self.screen = screen;
        (self.area, self.floor) = monitor_area(screen);
        self.scale = largest(monitor_scale(screen) * self.size, self.area.r - self.area.l, self.floor - self.area.t);
        self.dirty = true;
        unsafe { SetWindowPos(self.hwnd, -1isize as H, 0, 0, 0, 0, 0x13) }; // on top; no size, no move, no activation
    }

    /// Takes on another size, or another screen, and grows or shrinks into it from what it was.
    pub fn resize(&mut self, screen: H, size: f32, t: f64) {
        let before = self.scale;
        self.size = size;
        self.place(screen);
        if self.scale == before { return }
        for a in [&mut self.width, &mut self.height, &mut self.radius] {
            let to = a.to;
            *a = Anim::at(a.now(t) * before / self.scale);
            a.ease(t, to, 340.0, Ease::Spring);
        }
        self.resized = t;
    }

    /// How high a page can be, in the notch's own units.
    pub fn room(&self) -> f32 { (self.floor - self.area.t) as f32 / self.scale - BAR - 8.0 }
    /// How high a line in the settings is. Where there is little room, they move closer together.
    fn settings_line(&self, x: &Extra) -> f32 { ((self.room() - SETTINGS_REST) / settings_lines(x)).clamp(22.0, 32.0) }
    /// How many waiting tasks go on one page, even if each of them has a link.
    pub fn per_page(&self) -> usize { ((self.room() - 165.0) / 42.0).clamp(3.0, PER_PAGE as f32) as usize }
    /// How many lines of the chat are shown.
    pub fn chat_lines(&self, x: &Extra) -> usize { most_lines(x, self.box_lines(), self.room()) }

    /// Shows or hides the window itself, without taking the keyboard.
    pub fn show(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            unsafe { ShowWindow(self.hwnd, if on { 8 } else { 0 }) };
        }
    }

    pub fn active(&self) -> bool { unsafe { GetForegroundWindow() == self.hwnd } }

    pub fn owns(&self, h: H) -> bool { h == self.hwnd || self.boxes.contains(&h) || self.edit.is_some_and(|e| e.1 == h) }

    pub fn animating(&self, t: f64) -> bool {
        self.visible && ([&self.width, &self.height, &self.radius, &self.slide, &self.closed, &self.header, &self.stage, &self.pop].iter().any(|a| a.moving(t))
            || self.switches.iter().any(|a| a.moving(t)) || !self.bits.is_empty() || self.sliding.is_some_and(|s| s.1.moving(t))
            || self.rows.iter().any(|r| [&r.y, &r.opacity, &r.hover, &r.slide, &r.strike].iter().any(|a| a.moving(t))))
    }

    // ---- opening and closing ----------------------------------------------------------------------------------------

    pub fn show_open(&mut self, t: f64) {
        self.open = true;
        self.outside_since = None;
        self.watch_at = t + 80.0;
        self.closed.go(t, 0.0, 90.0);
        self.header.go(t, 1.0, 200.0);
        self.stage.go(t, 1.0, 260.0);
        self.rows.clear();
    }

    pub fn show_closed(&mut self, t: f64) {
        self.open = false;
        self.keyboard_open = false;
        self.held = null_mut();
        self.recording = false;
        self.pressed = None;
        self.drag = None;
        self.header.go(t, 0.0, 90.0);
        self.stage.go(t, 0.0, 120.0);
        self.closed.go(t, 1.0, 240.0);
        self.radius.go(t, 10.0, 220.0);
        self.height.go(t, BAR, 280.0);
        self.dirty = true;
    }

    /// Lets go of everything that only the open notch needs. True when there was something.
    pub fn tidy(&mut self, t: f64) -> bool {
        if self.open || self.animating(t) || (self.rows.is_empty() && self.canvas.as_ref().is_none_or(|c| c.h as f32 <= BAR * self.scale + 1.0)) { return false }
        self.rows = vec![];
        self.hits = vec![];
        self.canvas = None;
        self.dirty = true;
        true
    }

    /// The text boxes a screen reader has not been told about yet, each with what it is for.
    pub fn unnamed(&mut self) -> Vec<(H, &'static str)> {
        let all = self.boxes.into_iter().zip(["Add a task", "Message to Claude", "Add a hackathon: name and link"]).chain(self.edit.map(|e| (e.1, "Edit task")));
        let new: Vec<_> = all.filter(|b| !self.named.contains(&b.0)).collect();
        self.named.extend(new.iter().map(|b| b.0));
        new
    }

    pub fn turn_to(&mut self, page: Page, t: f64) {
        self.page = page;
        self.recording = false;
        self.sliding = None;
        self.stage = Anim::at(0.0);
        self.stage.go(t, 1.0, 200.0);
        self.dirty = true;
    }

    /// The text box this page has, if any.
    pub fn page_box(&self, x: &Extra) -> Option<H> { self.box_index(x).map(|i| self.boxes[i]) }
    fn box_index(&self, x: &Extra) -> Option<usize> { match self.page { Page::Tasks => Some(0), Page::Claude => Some(1), Page::Hacks if x.hacks.view.is_none() => Some(2), _ => None } }

    pub fn grow(&mut self, e: &Engine, x: &Extra, t: f64) {
        if !self.open { return }
        let h = BAR + 8.0 + match self.page {
            Page::Tasks => self.list_height,
            Page::Claude => claude_height(x, self.box_lines(), self.chat_lines(x)),
            Page::Hacks => hacks_height(x),
            Page::Settings => SETTINGS_REST + settings_lines(x) * self.settings_line(x),
            Page::Stats => {
                let n = e.done_today().count();
                150.0 + 28.0 * n.min(STATS_ROWS) as f32 + if n > STATS_ROWS { 20.0 } else { 0.0 } + 28.0
            }
        };
        if self.width.to != OPEN_WIDTH { self.width.ease(t, OPEN_WIDTH, 340.0, Ease::Spring) }
        if self.height.to != h { self.height.ease(t, h, 340.0, Ease::Spring) }
        if self.radius.to != 20.0 { self.radius.go(t, 20.0, 200.0) }
        self.dirty = true;
    }

    /// Closed, the notch is only as wide as what it says.
    pub fn fit(&mut self, e: &Engine, x: &Extra, kit: &mut Kit, t: f64) {
        self.clock = match e.current() { None => String::new(), Some(_) if e.on_break() => "BREAK".into(), Some(c) => parse::for_task(c) };
        self.dirty = true;
        if self.open { return }
        let title = kit.text_width(bar_title(e, x), 12.5, false, self.scale).ceil().min(230.0);
        let clock = if x.chat.busy { 24.0 } else { 0.0 } + if e.current().is_some() && calling(&x.chat).is_none() { 9.0 + pixel_width(&self.clock, self.scale) } else { 0.0 };
        let w = (14.0 + pixel_width(&e.left().to_string(), self.scale) + title + clock + 14.0 + 34.0).max(170.0).ceil();
        if self.width.to != w {
            let first = self.width.to == 0.0;
            self.width.go(t, w, if first { 0.0 } else { 300.0 });
        }
    }

    pub fn bump(&mut self, t: f64) {
        if !MOTION.load(Relaxed) { return }
        self.pop = Anim::at(1.5);
        self.pop.go(t, 1.0, 380.0);
        self.dirty = true;
    }

    // ---- the list ---------------------------------------------------------------------------------------------------

    pub fn last_page(&self, e: &Engine) -> usize { e.left().saturating_sub(2) / self.per_page() }

    fn queue_top(&self, e: &Engine) -> f32 { e.current().map_or(0.0, |c| row_height(c, true) + 9.0) }

    /// Makes the rows match the tasks: new ones fade in, others glide to their place, finished ones fade out.
    pub fn sync(&mut self, e: &Engine, x: &Extra, t: f64) {
        if self.drag.is_some() || !self.open { return }
        let opening = self.rows.is_empty() && self.stage.now(t) < 0.1;
        let per_page = self.per_page();
        self.list_page = self.list_page.min(self.last_page(e));
        let from = self.list_page * per_page;
        let queue = e.queue();
        let shown = &queue[from.min(queue.len())..(from + per_page).min(queue.len())];
        for r in &mut self.rows {
            if !r.gone && !e.current().into_iter().chain(shown).any(|x| x.id == r.task.id) {
                r.gone = true;
                r.opacity.go(t, 0.0, 140.0);
            }
        }
        let (mut y, top) = (0.0, self.queue_top(e));
        for (i, task) in e.current().into_iter().chain(shown).enumerate() {
            let current = i == 0;
            if i == 1 { y = top }
            let fade = if current { 1.0 } else { (1.0 - (i as f32 - 1.0) * 0.06).max(0.62) };
            match self.rows.iter_mut().find(|r| r.task.id == task.id && !r.gone) {
                Some(r) => {
                    if r.y.to != y { r.y.go(t, y, 260.0) }
                    if r.task.title != task.title { r.slide = Anim::at(0.0) }
                    if r.current != current { r.hot = false; r.hover = Anim::at(0.0) }
                    (r.current, r.fade) = (current, fade);
                    r.task = task.clone();
                }
                None => {
                    let mut opacity = Anim::at(if opening { 1.0 } else { 0.0 });
                    if !opening { opacity.go(t, 1.0, 200.0) }
                    self.rows.push(Row { task: task.clone(), current, fade, y: Anim::at(y), opacity, hot: false, hover: Anim::at(0.0), slide: Anim::at(0.0), strike: Anim::at(0.0), finishing: false, gone: false });
                }
            }
            y += row_height(task, current);
        }
        if self.last_page(e) > 0 { y += 22.0 }
        y += 36.0;
        if e.last_deleted().is_some() || e.done_today().next().is_some() { y += 40.0 }
        self.list_height = y + 6.0;
        self.grow(e, x, t);
    }

    pub fn row(&mut self, id: u128) -> Option<&mut Row> { self.rows.iter_mut().find(|r| r.task.id == id && !r.gone) }

    /// Keeps the row that is being dragged under the mouse and makes room for it.
    pub fn drag_to(&mut self, e: &Engine, y: f32, t: f64) {
        let Some(mut d) = self.drag.take() else { return };
        let start = self.queue_top(e);
        let height = |s: &Self, id: u128| s.rows.iter().find(|r| r.task.id == id && !r.gone).map_or(32.0, Row::height);
        let (all, own) = (d.order.iter().map(|&i| height(self, i)).sum::<f32>(), height(self, d.id));
        let top = y.min(start + all - own + 4.0).max(start - 4.0);
        d.order.retain(|&i| i != d.id);
        let (mut at, mut index) = (start, 0);
        for &i in &d.order {
            let h = height(self, i);
            if top + own / 2.0 < at + h / 2.0 { break }
            at += h;
            index += 1;
        }
        d.order.insert(index, d.id);
        let mut at = start;
        for &i in &d.order {
            let Some(r) = self.row(i) else { continue };
            if i == d.id { r.y = Anim::at(top) } else if r.y.to != at { r.y.go(t, at, 260.0) }
            at += r.height();
        }
        self.drag = Some(d);
        self.dirty = true;
    }

    /// Fills the ring, crosses the title out and sends pixels up to the counter. False if that already started.
    pub fn play_finish(&mut self, id: u128, kit: &mut Kit, t: f64) -> bool {
        let scale = self.scale;
        let Some(r) = self.row(id).filter(|r| !r.finishing) else { return false };
        r.finishing = true;
        if r.slide.to != 0.0 { r.slide.go(t, 0.0, 250.0) }
        r.strike.go(t, kit.text_width(&r.task.title, if r.current { 15.0 } else { 13.0 }, r.current, scale), 240.0);
        let middle = r.y.now(t) + r.height() / 2.0;
        if MOTION.load(Relaxed) {
            self.bits = (0..7).map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 7.0;
                Bit { x: 18.0 + 10.0 * a.cos(), y: middle + 10.0 * a.sin(), start: t + 60.0 + i as f64 * 28.0 }
            }).collect();
        }
        self.dirty = true;
        true
    }

    /// Ends what has run its course. True when the flying pixels reached the counter.
    pub fn settle(&mut self, t: f64) -> bool {
        self.rows.retain(|r| !r.gone || r.opacity.moving(t));
        if self.bits.last().is_some_and(|b| t >= b.start + 330.0) {
            self.bits = vec![];
            return true;
        }
        false
    }

    // ---- editing ----------------------------------------------------------------------------------------------------

    pub fn begin_edit(&mut self, id: u128) {
        let Some(r) = self.row(id) else { return };
        let (text, at) = (parse::edit_text(&r.task), r.task.title.encode_utf16().count());
        let h = text_box(self.hwnd, false);
        self.edit_at = RECT::default();
        self.edit = Some((id, h));
        unsafe {
            SetWindowTextW(h, wide(&text).as_ptr());
            ShowWindow(h, 8);
            SetFocus(h);
            SendMessageW(h, 0xB1, at, at as isize); // EM_SETSEL
        }
        self.dirty = true;
    }

    /// Closes the box and gives back which task it was for and what was typed.
    pub fn end_edit(&mut self) -> Option<(u128, String)> {
        let (id, h) = self.edit.take()?;
        let text = window_text(h);
        unsafe { DestroyWindow(h) };
        self.named.retain(|&n| n != h);
        self.dirty = true;
        Some((id, text))
    }

    pub fn focused_box(&self) -> Option<H> {
        let f = unsafe { GetFocus() };
        (self.boxes.contains(&f) || self.edit.is_some_and(|e| e.1 == f)).then_some(f)
    }

    // ---- mouse ------------------------------------------------------------------------------------------------------

    /// The mouse in the notch's own units, from the top left of the black body.
    pub fn mouse_at(&self) -> Option<(f32, f32)> {
        self.mouse.map(|p| ((p.x - self.body.l) as f32 / self.scale, (p.y - self.body.t) as f32 / self.scale))
    }
    pub fn page_y(&self) -> f32 { self.mouse_at().map_or(0.0, |m| m.1 - STAGE.1) }
    pub fn row_top(&self, id: u128, t: f64) -> f32 { self.rows.iter().find(|r| r.task.id == id && !r.gone).map_or(0.0, |r| r.y.now(t)) }

    pub fn hit(&self) -> Option<Act> {
        let m = self.mouse_at()?;
        self.hits.iter().rev().find(|h| h.0.has(m)).map(|h| h.1)
    }

    /// Whether a press of the mouse at time `t` is meant for what is there. The second half of a double click is not, if
    /// something else has just moved under the mouse, such as the next task or a page at another size. Nor does it leave
    /// the page that the first half opened.
    pub fn meant(&mut self, act: Option<Act>, t: f64) -> bool {
        let Some(at) = self.mouse else { return true };
        if let Some((before, p, then)) = self.last_press {
            let near = (p.x - at.x).abs().max((p.y - at.y).abs()) as f32 <= 10.0 * self.scale;
            let same = match (before, act) {
                (_, Some(Act::Claude | Act::Hacks | Act::Stats | Act::Gear)) => false,
                // The first half began to edit a title, the second puts the caret there.
                (Some(Act::Words(a)), Some(Act::Row(b))) => a == b,
                _ => before == act,
            };
            if near && !same && t - then < double_click() { return false }
        }
        self.last_press = Some((act, at, t));
        true
    }

    // ---- painting ---------------------------------------------------------------------------------------------------

    pub fn paint(&mut self, e: &Engine, x: &Extra, kit: &mut Kit, accent: u32, t: f64) {
        self.dirty = false;
        if !self.visible { return }
        let s = self.scale;
        let px = |v: f32| (v * s).round() as i32;
        let (bw, h, ear) = (px(self.width.now(t)).max(1), px(self.height.now(t)).max(1), px(EAR));
        let w = bw + 2 * ear;
        // Closed, the picture is only as big as the bar. Open, it gets room for the largest size on the way.
        let (nw, nh) = (px(self.width.to.max(self.width.from) * ROOM).max(bw) + 2 * ear, px(self.height.to.max(self.height.from) * ROOM).max(h));
        let small = !self.open && !self.height.moving(t);
        let (nw, nh) = if small && !self.width.moving(t) { (w, h) } else if small { (nw, h) } else { (nw, nh) };
        if self.canvas.as_ref().is_none_or(|c| c.w < w || c.h < h) {
            self.canvas = None; // let go of the old one first
            let c = Canvas::new(nw, nh);
            if c.w < w || c.h < h { self.dirty = true; return } // no memory for it right now
            self.canvas = Some(c);
        }
        let up = px(-self.slide.now(t)).clamp(0, h);
        let left = self.area.l + (self.area.r - self.area.l - w) / 2;
        self.body = RECT { l: left + ear, t: self.area.t - up, r: left + ear + bw, b: self.area.t - up + h };

        let Some(mut canvas) = self.canvas.take() else { return };
        // Giving a window another size is slow. So while the notch grows or shrinks its window keeps the largest one, see-through around it.
        let moving = [&self.width, &self.height, &self.slide].iter().any(|a| a.moving(t));
        let window = if moving { (canvas.w, canvas.h) } else { (w, h - up) };
        let edge = if moving { self.area.l + (self.area.r - self.area.l - window.0) / 2 } else { left };
        canvas.origin = (0, 0);
        wipe(&mut canvas, window.0, window.1);
        canvas.origin = (left - edge, -up);
        let mouse = self.mouse_at().unwrap_or((-1e6, -1e6));
        let mut hits = std::mem::take(&mut self.hits);
        hits.clear();
        let mut p = Painter {
            pen: Pen { c: &mut canvas, kit, scale: s, ox: ear, oy: 0, right: ear + bw, bottom: h, opacity: 1.0 },
            at: (0.0, 0.0), mouse, pressed: self.pressed.map(|x| x.0), hits: &mut hits, accent, t,
        };
        let stage = self.stage.now(t);
        if stage > 0.0 {
            p.at = STAGE;
            p.pen.ox = ear + px(STAGE.0);
            p.pen.oy = px(STAGE.1);
            p.pen.opacity = stage;
            match self.page {
                Page::Tasks => self.paint_tasks(&mut p, e, stage),
                Page::Stats => self.paint_stats(&mut p, e),
                Page::Claude => self.paint_claude(&mut p, &e.state.settings, x),
                Page::Hacks => self.paint_hacks(&mut p, x),
                Page::Settings => self.paint_settings(&mut p, e, x),
            }
            p.at = (0.0, 0.0);
            p.pen.ox = ear;
            p.pen.oy = 0;
        }
        self.paint_bar(&mut p, e, x, bw as f32 / s);
        if !self.open { hits.clear() }
        self.hits = hits;
        cut(&mut canvas, w, h, ear, self.radius.now(t) * s, e.state.settings.border.then(|| (px(BORDER).max(1), accent)));

        if h > up {
            let (pos, size, from) = (POINT { x: edge, y: self.area.t }, POINT { x: window.0, y: window.1 }, POINT::default());
            unsafe {
                UpdateLayeredWindow(self.hwnd, null_mut(), &pos, &size, canvas.dc, &from, 0, &0x01FF_0000, 2);
            }
            self.show(true);
        } else { self.show(false) }
        self.canvas = Some(canvas);
        let now = self.box_index(x).filter(|_| self.open);
        if now != self.box_shown {
            for (i, on) in [(self.box_shown, 0), (now, 8)] { if let Some(i) = i { unsafe { ShowWindow(self.boxes[i], on) }; } }
            self.box_shown = now;
        }
    }

    fn paint_bar(&mut self, p: &mut Painter, e: &Engine, x: &Extra, width: f32) {
        let middle = BAR / 2.0;
        let th = p.pen.pixel_height();
        p.pen.opacity = 1.0;
        let count = if self.open { format!("{} LEFT", e.left()) } else { e.left().to_string() };
        let (size, w) = (self.pop.now(p.t), p.pen.pixel_width(&count));
        p.pen.pixel_text(&count, 14.0 - w * (size - 1.0) / 2.0, middle - th * size / 2.0, size, if e.left() == 0 { FAINT } else { p.accent });

        p.pen.opacity = self.closed.now(p.t);
        if p.pen.opacity > 0.0 {
            // Claude is at work.
            if x.chat.busy { p.pen.icon(icons::CLAUDE, 14.0 + w + 4.0, middle - 11.0, 22.0, p.accent) }
            let (call, title) = (calling(&x.chat), bar_title(e, x));
            let mut x = width - 14.0;
            if let Some(c) = e.current().filter(|_| call.is_none()) {
                x -= p.pen.pixel_width(&self.clock);
                let ink = if e.on_break() { FAINT } else if c.planned.is_some_and(|s| c.elapsed >= s as f64) { OVER } else { p.accent };
                p.pen.pixel_text(&self.clock, x, middle - th / 2.0, 1.0, ink);
                x -= 9.0;
            }
            let tw = p.pen.kit.text_width(title, 12.5, false, self.scale).ceil().min(230.0);
            p.pen.text(title, x - tw, middle - 0.5, tw, 12.5, false, None, if call.is_some() { p.accent } else if e.running() { TEXT } else { DIM });
        }

        p.pen.opacity = self.header.now(p.t);
        if p.pen.opacity > 0.0 {
            use icons::*;
            let on = e.state.settings.sounds;
            let mut tip = "";
            for (i, (art, label, act)) in [
                if self.page == Page::Claude { (TASKS, "Tasks", Act::Claude) } else { (CLAUDE, "Claude", Act::Claude) },
                if self.page == Page::Hacks { (TASKS, "Tasks", Act::Hacks) } else { (FLAG, "Hackathons", Act::Hacks) },
                if self.page == Page::Stats { (TASKS, "Tasks", Act::Stats) } else { (STATS, "Stats", Act::Stats) },
                if on { (SOUND_ON, "Sounds on", Act::Sound) } else { (SOUND_OFF, "Sounds off", Act::Sound) },
                if self.page == Page::Settings { (TASKS, "Tasks", Act::Gear) } else { (GEAR, "Settings", Act::Gear) },
            ].into_iter().enumerate() {
                if p.button(art, width - 10.0 - 26.0 * (5 - i) as f32, middle - 13.0, 26.0, act, DIM, TEXT) { tip = label }
            }
            if self.open { p.pen.pixel_text(tip, width - 152.0 - p.pen.pixel_width(tip), middle - th / 2.0, 1.0, DIM) }
        }
    }

    fn paint_tasks(&mut self, p: &mut Painter, e: &Engine, stage: f32) {
        p.hit(0.0, 0.0, PAGE_WIDTH, self.list_height, Act::Blank);
        let from = (self.list_page * self.per_page()).min(e.queue().len());
        let on_page = (e.queue().len() - from).min(self.per_page());
        let mut y = e.current().map_or(0.0, |c| row_height(c, true));
        if on_page > 0 {
            let top = self.queue_top(e);
            p.pen.rect(8.0, top - 5.0, PAGE_WIDTH - 16.0, 1.0, LINE);
            y = top + e.queue()[from..from + on_page].iter().map(|x| row_height(x, false)).sum::<f32>();
        }

        // The dragged row goes last, on top of the others.
        let dragged = self.drag.as_ref().map(|d| d.id);
        let mut rows = std::mem::take(&mut self.rows);
        for pass in [false, true] {
            for r in rows.iter_mut().filter(|r| (Some(r.task.id) == dragged) == pass) {
                self.paint_row(p, e, r, stage, dragged);
            }
        }
        self.rows = rows;
        p.pen.opacity = stage;

        if self.last_page(e) > 0 {
            let rest = e.queue().len() - from - on_page;
            let mut x = 26.0;
            if self.list_page > 0 { p.button(icons::BACK, x, y, 22.0, Act::Turn(-1), DIM, TEXT); x += 22.0 }
            let label = if rest > 0 { format!("+{rest} MORE") } else { "BACK TO TOP".into() };
            x += p.link(&label, x, y + 11.0, Act::Turn(1), FAINT);
            if rest > 0 { p.button(icons::NEXT, x, y, 22.0, Act::Turn(1), DIM, TEXT); }
            y += 22.0;
        }

        p.hit(0.0, y, PAGE_WIDTH, 36.0, Act::Add);
        p.button(icons::PLUS, 0.0, y + 4.0, 28.0, Act::Add, p.accent, p.accent);
        if unsafe { GetWindowTextLengthW(self.boxes[0]) } == 0 {
            let hint = if e.left() == 0 { "Nothing on. Add the next thing." } else { "Add a task · end with 20m to time it" };
            p.pen.text(hint, 32.0, y + 18.0, PAGE_WIDTH - 44.0, 13.0, false, None, FAINT);
        }
        let caret_on = self.caret_on(p.t);
        p.edit(self.boxes[0], &mut self.box_places[0], 32.0, y + 18.0, PAGE_WIDTH - 44.0, 13.0, 1, caret_on);
        y += 36.0;

        let done = e.done_today().next();
        if e.last_deleted().is_some() || done.is_some() {
            p.pen.blocks(8.0, y + 3.0, PAGE_WIDTH - 16.0, (3.0, 6.0, 1.0), 0.0, LINE, LINE);
            let (top, middle) = (y + 6.0, y + 6.0 + 17.0);
            if let Some(d) = e.last_deleted() {
                p.pen.text(&format!("Deleted “{}”", d.title), 32.0, middle, PAGE_WIDTH - 122.0, 13.0, false, None, FAINT);
                let w = p.pen.pixel_width("UNDO") + 12.0;
                p.link("UNDO", PAGE_WIDTH - w, middle, Act::Undo, p.accent);
            } else if let Some(d) = done {
                p.done_ring(0.0, top + 3.0, d.id);
                p.struck(&d.title, 32.0, middle, PAGE_WIDTH - 122.0, FAINT);
                let time = parse::clock(d.elapsed);
                p.pen.pixel_text(&time, PAGE_WIDTH - 10.0 - p.pen.pixel_width(&time), middle - p.pen.pixel_height() / 2.0, 1.0, FAINT);
            }
        }

        for b in &self.bits {
            let x = ((p.t - b.start) as f32 / 330.0).clamp(0.0, 1.0);
            if x >= 1.0 { continue }
            p.pen.rect(b.x + (10.0 - b.x) * (x * std::f32::consts::FRAC_PI_2).sin(), b.y + (-22.0 - b.y) * x * x * x, 3.0, 3.0, p.accent);
        }
    }

    fn paint_row(&mut self, p: &mut Painter, e: &Engine, r: &mut Row, stage: f32, dragged: Option<u128>) {
        let (y, h, id) = (r.y.now(p.t), r.height(), r.task.id);
        let middle = y + h / 2.0;
        // The clock runs in the engine; the row's copy only changes when the list does.
        let task = e.state.open.iter().find(|x| x.id == id).unwrap_or(&r.task);
        let editing = self.edit.filter(|x| x.0 == id && !r.gone).map(|x| x.1);
        let hot = if let Some(d) = dragged { d == id } else { !r.gone && p.over(0.0, y, PAGE_WIDTH, h) };
        let on_break = e.on_break();
        let strong = r.current && !on_break;

        let (left, size) = (32.0, if r.current { 15.0 } else { 13.0 });
        let opacity = stage * r.opacity.now(p.t);
        p.pen.opacity = opacity * r.hover.now(p.t);
        if p.pen.opacity > 0.0 { p.pen.round_rect(0.0, y, PAGE_WIDTH, h, 8.0, HOVER) }
        p.pen.opacity = opacity;
        if !r.gone { p.hit(0.0, y, PAGE_WIDTH, h, Act::Row(id)) }

        let busy = editing.is_some();
        let tools = hot && !busy && !r.finishing;
        let started = task.elapsed >= 1.0;
        let time = if r.current || started { parse::for_task(task) } else { task.planned.map(parse::planned_text).unwrap_or_default() };
        let over = task.planned.is_some_and(|s| task.elapsed >= s as f64);
        let mut x = PAGE_WIDTH - 4.0;
        if strong && !busy {
            x -= 26.0;
            p.button(icons::PAUSE, x, middle - 13.0, 26.0, Act::Pause, DIM, TEXT);
        }
        if if r.current { on_break && !busy } else { tools } {
            x -= 26.0;
            p.button(icons::PLAY, x, middle - 13.0, 26.0, Act::Play(id), if r.current { p.accent } else { DIM }, p.accent);
        }
        if !busy && (r.current || (!tools && !time.is_empty())) {
            x -= 6.0 + p.pen.pixel_width(&time);
            p.pen.pixel_text(&time, x, middle - p.pen.pixel_height() / 2.0, 1.0, if over { OVER } else if strong { p.accent } else { FAINT });
            x -= 6.0;
        }
        if tools {
            x -= 26.0;
            p.button(icons::CLOSE, x, middle - 13.0, 26.0, Act::Delete(id), DIM, TEXT);
        }
        if task.link.is_some() && !busy {
            x -= 12.0 + p.pen.pixel_width("OPEN");
            p.link("OPEN", x, middle, Act::Link(id), p.accent);
        }

        let track = if strong { DIM } else { FAINT };
        let ring_hot = !r.gone && p.press(0.0, middle - 14.0, 28.0, 28.0, Act::Ring(id));
        let progress = task.planned.filter(|&s| s > 0).map_or(0.0, |s| (task.elapsed / s as f64).clamp(0.0, 1.0));
        p.pen.ring(0.0, middle - 14.0, if r.finishing || ring_hot { 20 } else { (progress * 20.0).round_ties_even() as usize }, r.finishing, track, p.accent);

        let room = x - 6.0 - left;
        if let Some(b) = editing {
            let caret_on = self.caret_on(p.t);
            return p.edit(b, &mut self.edit_at, left, middle, room, size, 1, caret_on);
        }
        let title_height = (size * 1.4f32).ceil();
        let words = title_height + if task.link.is_some() { 14.0 } else { 0.0 };
        let top = (middle - words / 2.0).floor();
        if !r.gone { p.hit(left, top, room, words, Act::Words(id)) }

        if r.hot != hot {
            r.hot = hot;
            r.hover.go(p.t, if hot && !r.current { 1.0 } else { 0.0 }, if hot { 90.0 } else { 160.0 });
            let extra = p.pen.kit.text_width(&task.title, size, r.current, self.scale) + 1.0 - room;
            if hot && extra > 1.0 && !r.finishing && MOTION.load(Relaxed) { r.slide.go(p.t, extra, 600.0 + extra * 18.0) }
            else if r.slide.to > 0.0 { r.slide.go(p.t, 0.0, 250.0) }
        }
        p.pen.opacity = opacity * r.fade;
        let line = top + size * 0.665;
        let slide = r.slide.now(p.t);
        let ink = if strong && !r.finishing { TEXT } else { DIM };
        p.pen.text(&task.title, left, line, room, size, r.current, (slide > 0.0 || r.slide.moving(p.t)).then_some(slide), ink);
        let strike = r.strike.now(p.t).min(room);
        if strike > 0.0 { p.pen.rect(left, top + (size * 0.74f32).round(), strike, 2.0, p.accent) }
        if let Some(l) = &task.link { p.pen.text(parse::site_name(l), left, top + title_height + 7.0, room, 10.5, false, None, FAINT) }
    }

    pub(crate) fn caret_on(&self, t: f64) -> bool {
        let blink = unsafe { GetCaretBlinkTime() };
        self.active() && (blink == u32::MAX || blink == 0 || ((t - self.caret_from) / blink as f64) as i64 % 2 == 0)
    }

    fn paint_stats(&mut self, p: &mut Painter, e: &Engine) {
        let s = e.stats();
        for (i, (label, value)) in [("DONE TODAY", s.done_today.to_string()), ("FOCUS TODAY", parse::total(s.focus_today)), ("DAY STREAK", s.streak.to_string())].iter().enumerate() {
            let x = 10.0 + i as f32 * 130.0;
            p.pen.pixel_text(label, x, 6.0, 1.0, FAINT);
            p.pen.pixel_text(value, x, 24.0, 2.0, p.accent);
        }
        // Seven days as stacks of blocks. A very good day is scaled down to fit.
        const TOP: f32 = 66.0;
        let max = s.week.iter().map(|d| d.1).max().unwrap_or(0).max(8);
        let (top, step) = (p.pen.snap(TOP), p.pen.snap(7.0));
        for (i, (day, done)) in s.week.into_iter().enumerate() {
            let (x, today) = (10.0 + i as f32 * 54.0, i == 6);
            let filled = (done * 8).div_ceil(max);
            for b in 0..8 {
                p.pen.rect(x, top + (7 - b) as f32 * step, 40.0, 5.0, if b >= filled { LINE } else if today { p.accent } else { DIM });
            }
            const NAMES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]; // 1601 began on a Monday
            p.pen.pixel_text(NAMES[day.rem_euclid(7) as usize], x, TOP + 62.0, 1.0, if today { p.accent } else { FAINT });
        }
        let mut y = TOP + 84.0;
        let mut over = None;
        for d in e.done_today().take(STATS_ROWS) {
            p.done_ring(0.0, y, d.id);
            let slide = self.sliding.filter(|s| s.0 == d.id).map(|s| s.1.now(p.t)).filter(|&v| v > 0.0);
            p.pen.text(&d.title, 32.0, y + 5.0 + 13.0 * 0.665, 260.0, 13.0, false, slide, DIM);
            if p.over(32.0, y + 5.0, 260.0, 19.0) { over = Some((d.id, p.pen.kit.text_width(&d.title, 13.0, false, self.scale) + 1.0 - 260.0)) }
            let time = parse::clock(d.elapsed);
            p.pen.pixel_text(&time, PAGE_WIDTH - 10.0 - p.pen.pixel_width(&time), y + 9.0, 1.0, FAINT);
            y += 28.0;
        }
        match (over, &mut self.sliding) {
            (Some((id, extra)), s) if extra > 1.0 && MOTION.load(Relaxed) => if s.is_none_or(|x| x.0 != id || x.1.to == 0.0) {
                let mut a = Anim::at(0.0);
                a.go(p.t, extra, 600.0 + extra * 18.0);
                *s = Some((id, a));
            },
            (_, Some((_, a))) => if a.to > 0.0 { a.go(p.t, 0.0, 250.0) },
            _ => {}
        }
        if s.done_today > STATS_ROWS {
            p.pen.pixel_text(&format!("+{} MORE", s.done_today - STATS_ROWS), 32.0, y + 4.0, 1.0, FAINT);
            y += 20.0;
        }
        p.pen.pixel_text(&format!("ALL TIME: {} DONE, {}", s.total_done, parse::total(s.total_focus)), 10.0, y + 6.0, 1.0, FAINT);
    }

    fn paint_settings(&mut self, p: &mut Painter, e: &Engine, x: &Extra) {
        let c = &e.state.settings;
        let (right, full, line) = (PAGE_WIDTH - 10.0, p.pen.opacity, self.settings_line(x));
        let half = line / 2.0;
        let mut y = 4.0;
        for (i, on) in switch_values(c).into_iter().enumerate() {
            let off = i == 3 && c.all_screens;
            p.pen.opacity = if off { full * 0.4 } else { full };
            p.pen.text(SWITCHES[i], 10.0, y + half, 320.0, 13.0, false, None, TEXT);
            let (x, top) = (right - 32.0, y + half - 8.0);
            // 0 is a switch that was never shown.
            let to = if on { 2.0 } else { 1.0 };
            let knob = &mut self.switches[i];
            if knob.to == 0.0 { *knob = Anim::at(to) } else if knob.to != to { knob.go(p.t, to, 120.0) }
            p.pen.switch(x, top, knob.now(p.t) - 1.0, if on { p.accent } else { FAINT }, if on { p.accent } else { DIM });
            if !off { p.press(x, top, 32.0, 16.0, Act::Switch(i)); }
            y += line;
        }
        p.pen.opacity = full;
        p.pen.text("Size", 10.0, y + half, 90.0, 13.0, false, None, TEXT);
        p.choices(y, line, SIZES.iter().map(|s| s.0), Some(size_index(c)), Act::Size);
        y += line;
        p.pen.text("Color", 10.0, y + half, 200.0, 13.0, false, None, TEXT);
        for (i, (name, color)) in ACCENTS.into_iter().enumerate() {
            let x = right - 26.0 * (6 - i) as f32 + 8.0;
            let (l, t, edge, size) = (p.pen.snap(x), p.pen.snap(y + half - 9.0), p.pen.snap(3.0), p.pen.snap(18.0));
            p.pen.rect(l, t, size, size, if name == c.accent { LINE } else { color });
            p.pen.rect(l + edge, t + edge, size - 2.0 * edge, size - 2.0 * edge, color);
            p.press(x, y + half - 9.0, 18.0, 18.0, Act::Color(i));
        }
        y += line;
        p.pen.text("Open from anywhere", 10.0, y + half, 200.0, 13.0, false, None, TEXT);
        let keys = if self.recording { "PRESS KEYS".into() } else { key_name(c.key_mods, c.key) };
        let w = p.pen.pixel_width(&keys) + 12.0;
        p.link(&keys, right - w, y + half, Act::Shortcut, p.accent);
        y = self.paint_claude_settings(p, c, x, y + line, line);
        p.pen.text(&self.note, 10.0, y + 1.5, PAGE_WIDTH - 20.0, 11.0, false, None, OVER);
        p.link("DATA FOLDER", 4.0, y + 24.0, Act::Folder, FAINT);
        let w = p.pen.pixel_width("QUIT") + 12.0;
        p.link("QUIT", PAGE_WIDTH - 4.0 - w, y + 24.0, Act::Quit, FAINT);
        p.pen.pixel_text("NOTCH 2.5", 170.0, y + 19.0, 1.0, LINE);
    }
}

/// What the closed notch says.
fn bar_title<'a>(e: &'a Engine, x: &Extra) -> &'a str { calling(&x.chat).unwrap_or_else(|| e.current().map_or("Add a task", |c| &c.title)) }

pub fn switch_values(c: &Settings) -> [bool; 7] { [c.start_with_windows, c.sounds, c.all_screens, c.follow, c.hide_full_screen, c.hide_capture, c.border] }

pub fn key_name(mods: u32, vk: u32) -> String {
    let mut s = String::new();
    for (bit, name) in [(2, "CTRL + "), (1, "ALT + "), (4, "SHIFT + "), (8, "WIN + ")] { if mods & bit != 0 { s += name } }
    match vk {
        0x20 => s += "SPACE",
        0x0D => s += "ENTER",
        0x30..=0x39 | 0x41..=0x5A => s.push(vk as u8 as char),
        0x70..=0x87 => s += &format!("F{}", vk - 0x6F),
        _ => unsafe {
            let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5D | 0x6F) as i32;
            let mut b = [0u16; 32];
            let n = GetKeyNameTextW((MapVirtualKeyW(vk, 0) as i32) << 16 | extended << 24, b.as_mut_ptr(), 32).max(0) as usize;
            s += &if n > 0 { String::from_utf16_lossy(&b[..n]).to_uppercase() } else { format!("KEY {vk}") };
        },
    }
    s
}

/// The pen, plus the mouse: what it is over and what can be pressed.
pub(crate) struct Painter<'a> { pub pen: Pen<'a>, at: (f32, f32), mouse: (f32, f32), pressed: Option<Act>, hits: &'a mut Vec<(Area, Act)>, pub accent: u32, pub t: f64 }

impl Painter<'_> {
    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Area { Area { l: x + self.at.0, t: y + self.at.1, r: x + w + self.at.0, b: y + h + self.at.1 } }
    fn over(&self, x: f32, y: f32, w: f32, h: f32) -> bool { self.area(x, y, w, h).has(self.mouse) }
    pub fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, act: Act) { let a = self.area(x, y, w, h); self.hits.push((a, act)) }

    /// Makes a place pressable and says whether to light it up.
    pub fn press(&mut self, x: f32, y: f32, w: f32, h: f32, act: Act) -> bool {
        self.hit(x, y, w, h, act);
        self.over(x, y, w, h) && self.pressed.is_none_or(|p| p == act)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, art: &str, x: f32, y: f32, size: f32, act: Act, normal: u32, hot: u32) -> bool {
        let on = self.press(x, y, size, size, act);
        self.pen.icon(art, x, y, size, if on { hot } else { normal });
        on
    }

    /// Pixel letters you can press. Gives back how wide they are.
    pub fn link(&mut self, s: &str, x: f32, middle: f32, act: Act, ink: u32) -> f32 {
        let (w, h) = (self.pen.pixel_width(s) + 12.0, self.pen.pixel_height());
        let on = self.press(x, middle - h / 2.0 - 7.0, w, h + 14.0, act);
        self.pen.pixel_text(s, x + 6.0, middle - h / 2.0, 1.0, if on { TEXT } else { ink });
        w
    }

    /// Words to choose from at the right end of a line in the settings, with the one that counts lit.
    pub fn choices<'s>(&mut self, y: f32, line: f32, words: impl Iterator<Item = &'s str> + Clone, now: Option<usize>, act: impl Fn(usize) -> Act) {
        let mut left = PAGE_WIDTH - 5.0 - words.clone().map(|s| self.pen.pixel_width(s) + 10.0).sum::<f32>();
        for (i, s) in words.enumerate() {
            let w = self.pen.pixel_width(s) + 10.0;
            let on = self.press(left, y, w, line, act(i));
            self.pen.pixel_text(s, left + 5.0, y + (line - self.pen.pixel_height()) / 2.0, 1.0, if now == Some(i) { self.accent } else if on { TEXT } else { FAINT });
            left += w;
        }
    }

    fn done_ring(&mut self, x: f32, y: f32, id: u128) {
        self.press(x, y, 28.0, 28.0, Act::Restore(id));
        self.pen.ring(x, y, 20, true, FAINT, self.accent);
    }

    fn struck(&mut self, s: &str, x: f32, middle: f32, room: f32, ink: u32) {
        self.pen.text(s, x, middle - 0.5, room, 13.0, false, None, ink);
        let w = self.pen.kit.text_width(s, 13.0, false, self.pen.scale).min(room);
        self.pen.rect(x, middle - 9.5 + 10.0, w, 2.0, self.accent);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn edit(&mut self, h: H, at: &mut RECT, x: f32, middle: f32, w: f32, size: f32, lines: i32, caret_on: bool) {
        let (font, line) = self.pen.kit.edit_font(size, self.pen.scale);
        let height = line * lines;
        let (l, t) = (self.pen.px(x), (middle * self.pen.scale - height as f32 / 2.0).round() as i32);
        turn_box(h);
        let place = RECT { l: l + self.pen.ox, t: t + self.pen.oy, r: self.pen.px(w), b: height };
        if *at != place {
            let resized = at.r != place.r;
            *at = place;
            unsafe {
                SendMessageW(h, 0x30, font as usize, 0); // WM_SETFONT
                SendMessageW(h, 0xD3, 3, 0); // EM_SETMARGINS: none
                SetWindowPos(h, null_mut(), place.l, place.t, place.r, place.b, 0x1C); // no z-order, no redraw, no activation
                if resized {
                    // A box scrolls to its caret when it is narrow and stays that way when it grows. Start over from the left.
                    let sel = SendMessageW(h, 0xB0, 0, 0) as u32;
                    for (a, b) in [(0, 0), (sel & 0xFFFF, sel >> 16)] {
                        SendMessageW(h, 0xB1, a as usize, b as isize);
                        SendMessageW(h, 0xB7, 0, 0); // EM_SCROLLCARET
                    }
                }
            }
        }
        let mut p = POINT::default();
        let caret = caret_on && unsafe { GetFocus() == h && GetCaretPos(&mut p) != 0 };
        self.pen.edit(h, l, t, place.r, place.b, line, caret.then_some(p), self.accent);
    }
}

impl Notch {
    /// The standard Windows pointer that fits what is under the mouse.
    pub fn pointer(&self) -> usize {
        const ARROW: usize = 32512;
        const TEXT: usize = 32513;
        const UP_DOWN: usize = 32645;
        const HAND: usize = 32649;
        if self.drag.is_some() { return UP_DOWN }
        match self.hit() {
            None | Some(Act::Blank | Act::Row(_)) => ARROW,
            Some(Act::Words(_)) => TEXT,
            Some(Act::Add) => if self.mouse_at().is_some_and(|m| m.0 < STAGE.0 + 28.0) { HAND } else { TEXT },
            Some(_) => HAND,
        }
    }
}

/// One thing on the notch, as a screen reader gets it.
pub struct Item { pub name: String, pub role: i32, pub state: i32, pub at: RECT, pub act: Option<Act> }

impl Notch {
    pub fn items(&self, e: &Engine, x: &Extra) -> Vec<Item> {
        const TEXT: i32 = 0x29;
        const BUTTON: i32 = 0x2B;
        const CHECK: i32 = 0x2C;
        const CHOICE: i32 = 0x2D;
        const CHECKED: i32 = 0x10;
        let left = format!("{} left", e.left());
        let time = |x: &Task| if e.on_break() { "on a break".into() } else { parse::for_task(x) };
        if !self.open {
            let now = e.current().map(|c| format!(", {}, {}", c.title, time(c))).unwrap_or_default();
            let call = calling(&x.chat).map(|c| format!("{c}. ")).unwrap_or_default();
            return vec![Item { name: format!("{call}Open Notch: {left}{now}"), role: BUTTON, state: 0, at: self.body, act: Some(Act::Open) }];
        }
        let px = |v: f32| (v * self.scale).round() as i32;
        let place = |a: &Area| RECT { l: self.body.l + px(a.l), t: self.body.t + px(a.t), r: self.body.l + px(a.r), b: self.body.t + px(a.b) };
        let task = |id: u128| e.state.open.iter().chain(&e.state.done).find(|x| x.id == id);
        let title = |id: u128| task(id).map_or("", |x| &x.title).to_string();
        let current = |id: u128| e.current().is_some_and(|c| c.id == id);
        let c = &e.state.settings;

        let mut v = vec![Item { name: left, role: TEXT, state: 0, at: place(&Area { l: 14.0, t: 12.0, r: 90.0, b: 22.0 }), act: None }];
        if self.page == Page::Stats {
            let s = e.stats();
            let name = format!("Done today: {}. Focus today: {}. Day streak: {}. All time: {} done, {}.", s.done_today, parse::total(s.focus_today), s.streak, s.total_done, parse::total(s.total_focus));
            v.push(Item { name, role: TEXT, state: 0, at: place(&Area { l: 22.0, t: 44.0, r: 404.0, b: 180.0 }), act: None });
        }
        if self.page == Page::Claude {
            // What was said last, and what Claude is waiting for.
            let said = x.chat.entries.iter().rev().take(3).collect::<Vec<_>>().into_iter().rev();
            for s in said { v.push(Item { name: format!("{}{}", if s.kind == claude::Kind::You { "You: " } else { "" }, s.text), role: TEXT, state: 0, at: place(&Area { l: 22.0, t: 64.0, r: 404.0, b: 90.0 }), act: None }) }
            if let Some((s, _)) = speaking(x, x.voice.since) { v.push(Item { name: s, role: TEXT, state: 0, at: place(&Area { l: 22.0, t: 64.0, r: 404.0, b: 90.0 }), act: None }) }
            if x.chat.busy { v.push(Item { name: "Claude is working".into(), role: TEXT, state: 0, at: place(&Area { l: 22.0, t: 64.0, r: 404.0, b: 90.0 }), act: None }) }
        }
        if self.page == Page::Hacks {
            let open = x.hacks.open().map(|h| format!("{}: {}. {}", h.text("name"), crate::hacks::countdown(h, now()), x.hacks.facts.iter().map(|f| format!("{}: {}", f.0, f.1.join(" "))).collect::<Vec<_>>().join(". ")));
            for name in open.into_iter().chain([x.hacks.note.clone()]).filter(|s| !s.is_empty()) { v.push(Item { name, role: TEXT, state: 0, at: place(&Area { l: 22.0, t: 64.0, r: 404.0, b: 90.0 }), act: None }) }
        }
        let on = |b: bool| if b { CHECKED } else { 0 };
        for (i, (area, act)) in self.hits.iter().enumerate() {
            let (mut role, mut state) = (BUTTON, 0);
            let name = match *act {
                Act::Blank | Act::Row(_) | Act::Open => continue,
                // The whole line and the plus on it do the same.
                Act::Add if self.hits[i + 1..].iter().any(|h| h.1 == Act::Add) => continue,
                Act::Add => match self.page { Page::Claude => "Message to Claude", Page::Hacks => "Add a hackathon", _ => "Add a task" }.into(),
                Act::Ring(id) => format!("Finish task: {}", title(id)),
                Act::Words(id) => {
                    let spent = task(id).map(|x| if current(id) { time(x) } else if x.elapsed >= 1.0 { parse::for_task(x) } else { x.planned.map(parse::planned_text).unwrap_or_default() }).unwrap_or_default();
                    let name = if spent.is_empty() { format!("Edit: {}", title(id)) } else { format!("Edit: {}, {spent}", title(id)) };
                    // These two are only drawn under the mouse, which a screen reader does not move.
                    for (name, act) in [("Start this task", Act::Play(id)), ("Delete task", Act::Delete(id))] {
                        if !self.hits.iter().any(|h| h.1 == act) && !(current(id) && act == Act::Play(id)) { v.push(Item { name: format!("{name}: {}", title(id)), role, state, at: place(area), act: Some(act) }) }
                    }
                    name
                }
                Act::Delete(id) => format!("Delete task: {}", title(id)),
                Act::Play(id) if current(id) => "Back to work".into(),
                Act::Play(id) => format!("Start this task: {}", title(id)),
                Act::Pause => "Take a break".into(),
                Act::Link(id) => format!("Open {}", task(id).and_then(|x| x.link.as_deref()).map_or("link", parse::site_name)),
                Act::Turn(by) => if by < 0 { "Previous tasks" } else { "More tasks" }.into(),
                Act::Undo => "Undo delete".into(),
                Act::Restore(id) => format!("Not done after all: {}", title(id)),
                Act::Claude => if self.page == Page::Claude { "Tasks" } else { "Claude" }.into(),
                Act::Hacks => if self.page == Page::Hacks { "Tasks" } else { "Hackathons" }.into(),
                Act::NewChat => "New chat".into(),
                Act::Copy => "Copy the last answer".into(),
                Act::Stop => "Stop Claude".into(),
                Act::Mic => if x.voice.on() { "Stop talking" } else { "Talk to Claude" }.into(),
                Act::Allow => "Allow".into(),
                Act::Deny => "Deny".into(),
                Act::Option(n) => { let a = x.chat.ask.as_ref(); state = on(a.is_some_and(|a| a.picked.contains(&n))); a.and_then(|a| a.question()?.options.get(n)).map(|o| format!("{}. {}", o.0, o.1)).unwrap_or_default() }
                Act::Picked => "Done choosing".into(),
                Act::Choice(row, n) => {
                    role = CHOICE;
                    let (name, list, now) = [("Model", &claude::MODELS[..], &c.model), ("Effort", &claude::EFFORTS[..], &c.effort), ("Permission", &claude::MODES[..], &c.mode)][row];
                    state = on(list[n].1 == now);
                    format!("{name} {}", list[n].0.to_lowercase())
                }
                Act::PickFolder => format!("Claude works in: {}", folder_name(c)),
                Act::Account => format!("Claude account: {}", account_name(&c.account).to_lowercase()),
                Act::Hack(k) => x.hacks.events.iter().find(|h| key(h.text("id")) == k).map(|h| format!("{}: {}", h.text("name"), crate::hacks::countdown(h, now()))).unwrap_or_default(),
                Act::HackTurn(by) => if by < 0 { "Previous hackathons" } else { "More hackathons" }.into(),
                Act::HackBack => "All hackathons".into(),
                Act::HackLink => "Open its page".into(),
                Act::HackCommunity => "Open its community".into(),
                Act::HackRead => "Read its page again".into(),
                Act::HackPaste => "Use the page I copied".into(),
                Act::HackAsk => "Ask Claude about it".into(),
                Act::HackRegistered | Act::HackSubmitted => {
                    // The little square and the word do the same.
                    if self.hits[i + 1..].iter().any(|h| h.1 == *act) { continue }
                    let (name, k) = if *act == Act::HackRegistered { ("Registered", "isRegistered") } else { ("Submitted", "isSubmitted") };
                    role = CHECK;
                    state = on(x.hacks.open().is_some_and(|h| h.yes(k)));
                    name.into()
                }
                Act::HackRemove => if x.hacks.removing { "Really remove this hackathon" } else { "Remove this hackathon" }.into(),
                Act::Stats => if self.page == Page::Stats { "Tasks" } else { "Stats" }.into(),
                Act::Gear => if self.page == Page::Settings { "Tasks" } else { "Settings" }.into(),
                Act::Sound => if c.sounds { "Sounds on" } else { "Sounds off" }.into(),
                Act::Switch(n) => { role = CHECK; state = on(switch_values(c)[n]); SWITCHES[n].into() }
                Act::Size(n) => { role = CHOICE; state = on(n == size_index(c)); format!("Size {}", SIZES[n].1) }
                Act::Color(n) => { role = CHOICE; if ACCENTS[n].0 == c.accent { state = CHECKED } format!("Color {}", ACCENTS[n].0) }
                Act::Shortcut => if self.recording { "Press the new keys".into() } else { format!("Open from anywhere: {}", key_name(c.key_mods, c.key)) },
                Act::Folder => "Data folder".into(),
                Act::Quit => "Quit".into(),
            };
            v.push(Item { name, role, state, at: place(area), act: Some(*act) });
        }
        v.push(Item { name: "Close Notch".into(), role: BUTTON, state: 0, at: place(&Area { l: 100.0, t: 4.0, r: 300.0, b: 30.0 }), act: Some(Act::Open) });
        if self.page == Page::Settings && !self.note.is_empty() { v.push(Item { name: self.note.clone(), role: TEXT, state: 0, at: place(&Area { l: 22.0, t: self.height.to - 56.0, r: 404.0, b: self.height.to - 40.0 }), act: None }) }
        v
    }
}

#[cfg(test)]
impl Notch {
    /// Far away from every screen.
    pub fn banish(&mut self) { (self.area, self.floor) = (RECT { l: -30_000, t: -30_000, r: -28_001, b: -29_000 }, -29_000) }
    /// On a screen of this size, far away from the real ones, with a taskbar below.
    pub fn pretend(&mut self, w: i32, h: i32, scale: f32) {
        (self.area, self.floor) = (RECT { l: -30_000, t: -30_000, r: -30_000 + w, b: -30_000 + h }, -30_000 + h - 48);
        self.scale = largest(scale, w, h - 48);
    }
    /// What can be pressed and where, in units from the top left of the black body, and how wide and high that is.
    pub fn places(&self) -> (Vec<(Act, [f32; 4])>, f32, f32) {
        let s = self.scale;
        (self.hits.iter().map(|(a, act)| (*act, [a.l, a.t, a.r, a.b])).collect(), (self.body.r - self.body.l) as f32 / s, (self.body.b - self.body.t) as f32 / s)
    }
    /// What was painted last: width, height, and every pixel with how solid it is.
    pub fn picture(&self) -> (i32, i32, Vec<u8>) {
        let (c, ear) = (self.canvas.as_ref().unwrap(), (EAR * self.scale).round() as i32);
        let (w, h) = (self.body.r - self.body.l + 2 * ear, self.body.b - self.body.t);
        (w, h, (0..w * h).flat_map(|i| c.whole(i % w, i / w).to_le_bytes()).collect())
    }
    /// Where its window is. Panics unless exactly the notch can be seen in it.
    pub fn checked(&self) -> RECT {
        let mut w = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut w) };
        assert_eq!(self.shown, self.body.b > self.area.t);
        if !self.shown { return w }
        let (b, ear, c) = (self.body, (EAR * self.scale).round() as i32, self.canvas.as_ref().unwrap());
        assert!(w.l <= b.l - ear && w.r >= b.r + ear && w.b >= b.b && w.r - w.l <= c.w && w.b - w.t <= c.h, "{w:?} {b:?}");
        for y in w.t..w.b {
            for x in w.l..w.r {
                let a = c.alpha(x - w.l, y - w.t);
                if x < b.l - ear || x >= b.r + ear || y >= b.b { assert_eq!(a, 0, "something is left next to it at {x} {y}: {w:?} {b:?}") }
                if x >= b.l + 21 * ear / 10 && x < b.r - 21 * ear / 10 && y < b.b - 1 { assert_eq!(a, 255, "a hole at {x} {y}: {w:?} {b:?}") }
            }
        }
        w
    }
}
