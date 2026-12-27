//! Everything there is one of, however many screens there are: the clock, saving, the shortcut, sounds, the tray icon
//! and the list of notches.

use crate::{claude::{self, Chat, Config, News}, gfx::*, hacks::{self, Hacks}, model::*, notch::*, pages::*, parse, sounds::Sounds, store::Store, sys::*, voice::{self, Voice}};
use std::{cell::RefCell, io::Read, os::windows::io::AsRawHandle, path::PathBuf, process::{Command, Stdio}, ptr::null_mut, sync::{atomic::Ordering::Relaxed, mpsc::*}, time::Instant};

pub const APP_FOLLOW: u32 = 0x8001;
pub const APP_TRAY: u32 = 0x8002;
pub const APP_DEACTIVATED: u32 = 0x8003;
pub const APP_SCREENS: u32 = 0x8004;
pub const APP_LEFT_BOX: u32 = 0x8005;
pub const APP_PRESS: u32 = 0x8006;
pub const APP_WAKE: u32 = 0x8007;
pub const APP_PICK: u32 = 0x8008;
/// Nothing is painted, and no answer cut into lines, more often than this, in milliseconds.
const PAINT_PAUSE: f64 = 15.0;
const LAY_PAUSE: f64 = 40.0;
/// The same while something moves: every picture of a screen with up to 120 a second, every other one of a faster screen.
const MOVE_PAUSE: f64 = 7.5;
/// The number Windows gives back for Ctrl+Alt+Space. The other shortcut uses 1 and 2.
pub const HIDE_KEY: i32 = 3;

thread_local! { pub static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

/// Runs with the app, or gives None when a message arrives while the app is in the middle of something.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

pub struct App {
    pub engine: Engine,
    pub extra: Extra,
    store: Store,
    /// Only the installed copy may register itself to start with Windows.
    installed_as: Option<PathBuf>,
    pub ear: H,
    icon: H,
    class: Vec<u16>,
    pub notches: Vec<Notch>,
    kit: Kit,
    sounds: Sounds,
    started: Instant,
    full_screen: Vec<H>,
    hotkey: Option<(u32, u32)>,
    /// Taken off every screen with Ctrl+Alt+Space, until it is pressed again.
    pub hidden: bool,
    /// Whether Windows gave us Ctrl+Alt+Space, and when we last asked for a key.
    hide_key: bool,
    keys_asked_at: f64,
    /// The PC is locked.
    away: bool,
    slot: i32,
    note: String,
    saved_at: f64,
    save_failed: bool,
    undo_until: Option<f64>,
    /// Tasks whose finishing flourish is still playing.
    finishing: Vec<(f64, u128)>,
    quitting: bool,
    /// What a screen reader wants pressed, and on which notch.
    pub asked: Option<(H, Act)>,
    /// What is left of a turn of the wheel that was too small for a whole line.
    wheel: i32,
    /// The key being dealt with is only repeating.
    key_held: bool,
    /// This press of Space has started talking. Its repeats type nothing.
    space_used: bool,
    /// When the chat was last cut into lines, and what the closed notch says about it.
    laid_at: f64,
    chat_says: (bool, Option<&'static str>),
    /// What stands in the message box was begun before Claude asked something, so it is no answer to that.
    begun: bool,
    /// The message box that was last sent from.
    sent_from: H,
    /// When to give unused memory back.
    trim_at: Option<f64>,
    /// The window that asks for a folder: which one it is, what ends it, and how its answer comes back.
    picking: (u32, Option<Job>),
    picked: (Sender<(u32, String)>, Receiver<(u32, String)>),
}

impl App {
    pub fn new(engine: Engine, store: Store, home: PathBuf, installed_as: Option<PathBuf>, ear: H, class: Vec<u16>) -> App {
        let icon = unsafe { LoadImageW(GetModuleHandleW(null_mut()), 1, 1, GetSystemMetrics(49), GetSystemMetrics(50), 0) };
        let voice = Voice::new(store.folder.join("voice"));
        let page = store.folder.join("page");
        let _ = std::fs::remove_dir_all(&page); // from a time when we were ended while a page was read
        App { engine, extra: Extra { chat: Chat::new(), voice, hacks: Hacks::new(home, page), accounts: vec![] }, store, installed_as, ear, icon, class, notches: vec![], kit: Kit::new(), sounds: Sounds::default(), started: Instant::now(), full_screen: vec![], hotkey: None, hidden: false, hide_key: false, keys_asked_at: 0.0, away: false, slot: 1, note: String::new(), saved_at: 0.0, save_failed: false, undo_until: None, finishing: vec![], quitting: false, asked: None, wheel: 0, key_held: false, space_used: false, laid_at: 0.0, chat_says: (false, None), begun: false, sent_from: null_mut(), trim_at: Some(5_000.0), picking: (0, None), picked: channel() }
    }

    fn t(&self) -> f64 { self.started.elapsed().as_secs_f64() * 1000.0 }
    fn accent(&self) -> u32 { ACCENTS.iter().find(|a| a.0 == self.engine.state.settings.accent).unwrap_or(&ACCENTS[0]).1 }
    fn settings(&self) -> &Settings { &self.engine.state.settings }
    pub fn find(&self, h: H) -> Option<usize> { self.notches.iter().position(|n| n.owns(h)) }

    pub fn start(&mut self) {
        self.read_motion();
        self.tray(0);
        self.apply_startup();
        let (mods, key) = (self.settings().key_mods, self.settings().key);
        self.ask_for_keys(false);
        if !self.set_hotkey(mods, key) {
            let name = key_name(mods, key);
            self.note = format!("{name} is used by another app. Click it to pick another.");
            self.notice(&format!("{name} is already used by another app. Pick another shortcut in Settings."));
        }
        self.screens();
        self.on_clock();
    }

    pub fn read_motion(&self) {
        let mut on = 1i32;
        unsafe { SystemParametersInfoW(0x1042, 0, &mut on as *mut i32 as *mut _, 0) };
        MOTION.store(on != 0, Relaxed);
    }

    // ---- screens ----------------------------------------------------------------------------------------------------

    /// The screen being worked on, or null when that is unclear, such as with the desktop in front.
    fn active_screen(&self) -> H {
        let h = unsafe { GetForegroundWindow() };
        if h.is_null() || h == self.ear || self.find(h).is_some() || is_desktop(h) { null_mut() } else { unsafe { MonitorFromWindow(h, 1) } }
    }

    /// Makes the notches match the screens that are plugged in and the choice in settings.
    pub fn screens(&mut self) {
        if self.quitting { return }
        let mut wanted = monitors();
        if wanted.is_empty() { return } // happens for a moment while screens are switching; another message follows
        if !self.settings().all_screens {
            let active = if self.settings().follow { self.active_screen() } else { null_mut() };
            wanted = vec![if active.is_null() { primary_monitor() } else { active }];
        }
        while self.notches.len() > wanted.len() {
            self.commit(self.notches.len() - 1);
            let n = self.notches.pop().unwrap();
            // What was being written there goes on in another one.
            for (k, &b) in n.boxes.iter().enumerate() {
                let s = window_text(b);
                if !s.trim().is_empty() { add_text(self.notches[0].boxes[k], &s, k == 1) }
            }
            unsafe { DestroyWindow(n.hwnd) };
        }
        let (t, size) = (self.t(), SIZES[size_index(self.settings())].2);
        for (i, &screen) in wanted.iter().enumerate() {
            if let Some(n) = self.notches.get_mut(i) { n.moving_to = None; n.resize(screen, size, t) }
            else {
                self.notches.push(Notch::new(&self.class, screen, size));
                self.apply_capture(i);
            }
        }
        self.refresh();
        self.follow();
    }

    fn apply_capture(&self, i: usize) {
        unsafe { SetWindowDisplayAffinity(self.notches[i].hwnd, if self.settings().hide_capture { 0x11 } else { 0 }) };
    }

    /// Moves out of the way of full-screen apps and, with one notch, after the window being worked in.
    pub fn follow(&mut self) {
        if self.quitting || self.notches.is_empty() { return }
        let t = self.t();
        let mut active = unsafe { GetForegroundWindow() };
        // When a window closes, Windows may hand the keyboard to a closed notch, where typing would go nowhere. Pass it on.
        if self.notches.iter().any(|n| n.hwnd == active && !n.open) {
            active = window_behind(active);
            unsafe { SetForegroundWindow(active) };
        }
        self.full_screen.retain(|&h| unsafe { IsWindow(h) } != 0 && is_full_screen(h));
        if self.find(active).is_none() && active != self.ear && is_full_screen(active) && !self.full_screen.contains(&active) { self.full_screen.push(active) }

        if !self.settings().all_screens && self.settings().follow && !self.notches[0].open {
            let screen = self.active_screen();
            let n = &mut self.notches[0];
            if !screen.is_null() && screen != n.screen && n.moving_to.is_none() {
                if n.away { n.place(screen) } else {
                    // Slip off the top of one screen and come down on the other.
                    n.moving_to = Some(screen);
                    n.slide.go(t, -BAR - 4.0, 130.0);
                }
            }
        }
        for i in 0..self.notches.len() {
            let screen = self.notches[i].screen;
            let away = self.settings().hide_full_screen && self.full_screen.iter().any(|&h| unsafe { MonitorFromWindow(h, 2) } == screen);
            self.tuck(i, away || self.hidden);
        }
    }

    /// Slides out of the way of a full-screen app, and back.
    fn tuck(&mut self, i: usize, away: bool) {
        let t = self.t();
        let n = &self.notches[i];
        // The shortcut works over full screen too: the notch stays while you type, then hides again.
        let away = away && !(n.open && n.active());
        if n.away == away || n.moving_to.is_some() { return }
        if away { self.close(i, false) }
        let n = &mut self.notches[i];
        n.away = away;
        if away { n.slide.go(t, -BAR - 4.0, 160.0) } else {
            n.visible = true;
            let screen = n.screen;
            n.place(screen);
            n.slide.go(t, 0.0, 260.0);
        }
        n.dirty = true;
    }

    // ---- opening and closing ----------------------------------------------------------------------------------------

    /// Opens the notch on the screen being worked on, ready to type.
    pub fn open_here(&mut self) -> usize {
        let mut screen = self.active_screen();
        if let Some(p) = cursor().filter(|_| screen.is_null()) { screen = unsafe { MonitorFromPoint(p, 2) } }
        let i = self.notches.iter().position(|n| n.open).or_else(|| self.notches.iter().position(|n| n.screen == screen)).unwrap_or(0);
        if i < self.notches.len() { self.open(i, true) }
        i
    }

    pub fn on_shortcut(&mut self) {
        match self.notches.iter().position(|n| n.open) { Some(i) => self.close(i, true), None => { self.open_here(); } }
    }

    /// Takes the notch off every screen, or brings it back.
    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        if self.hidden { for i in 0..self.notches.len() { self.close(i, true) } }
        self.follow();
    }

    /// Another program may hold a key now and let go of it later.
    fn ask_for_keys(&mut self, both: bool) {
        self.keys_asked_at = self.t();
        if !self.hide_key { self.hide_key = unsafe { RegisterHotKey(self.ear, HIDE_KEY, 0x4003, 0x20) } != 0 }
        let (mods, key) = (self.settings().key_mods, self.settings().key);
        if both && self.hotkey.is_none() && self.set_hotkey(mods, key) { for n in &mut self.notches { n.note.clear(); n.dirty = true } }
    }

    pub fn open(&mut self, i: usize, keyboard: bool) {
        let t = self.t();
        self.hidden = false; // asking for it brings it back
        if keyboard { self.notches[i].keyboard_open = true }
        if !self.notches[i].open {
            // Only one notch is open at a time.
            for other in 0..self.notches.len() { if other != i { self.close(other, false) } }
            let n = &mut self.notches[i];
            let c = &self.extra.chat;
            n.page = if c.busy || c.unread || c.ask.is_some() { Page::Claude } else { Page::Tasks };
            n.show_open(t);
            self.tuck(i, false);
            self.lay(i);
            self.refresh();
        }
        if keyboard {
            if matches!(self.notches[i].page, Page::Stats | Page::Settings) { self.go(i, Page::Tasks) }
            self.focus_box(i);
        }
    }

    pub fn close(&mut self, i: usize, give_back: bool) {
        if !self.notches[i].open { return }
        self.commit(i);
        let t = self.t();
        let n = &mut self.notches[i];
        n.show_closed(t);
        n.fit(&self.engine, &self.extra, &mut self.kit, t);
        unsafe {
            if n.active() {
                SetFocus(n.hwnd);
                if give_back && n.before != self.ear && IsWindow(n.before) != 0 { SetForegroundWindow(n.before); }
            }
        }
    }

    pub fn go(&mut self, i: usize, page: Page) {
        if self.notches[i].page == page { return }
        self.commit(i);
        let (t, note) = (self.t(), self.note.clone());
        match page {
            Page::Settings => self.extra.accounts = claude::accounts(&user_folder()),
            Page::Hacks => { self.extra.hacks.close(); self.extra.hacks.look(); }
            _ => {}
        }
        let n = &mut self.notches[i];
        n.note = note;
        n.turn_to(page, t);
        self.lay(i);
        self.refocus(i);
    }

    /// Fits what a page says into lines, and the notch around it.
    fn lay(&mut self, i: usize) {
        let (t, n) = (self.t(), &mut self.notches[i]);
        match n.page {
            Page::Claude => self.extra.chat.lay(&mut self.kit, n.scale, CHAT_WIDTH),
            Page::Hacks => lay_hacks(&mut self.extra, &mut self.kit, n.scale, n.room()),
            _ => {}
        }
        n.grow(&self.engine, &self.extra, t);
    }

    /// Puts the keyboard where this page wants it, if the notch has it at all.
    fn refocus(&self, i: usize) {
        let n = &self.notches[i];
        if n.active() { unsafe { SetFocus(n.page_box(&self.extra).unwrap_or(n.hwnd)) }; }
    }

    fn take_keyboard(&mut self, i: usize) {
        let n = &mut self.notches[i];
        if n.active() { return }
        unsafe {
            n.before = GetForegroundWindow();
            SetForegroundWindow(n.hwnd);
        }
    }

    fn focus_box(&mut self, i: usize) {
        self.take_keyboard(i);
        self.commit(i);
        let t = self.t();
        let n = &mut self.notches[i];
        unsafe { SetFocus(n.page_box(&self.extra).unwrap_or(n.hwnd)) };
        n.caret_from = t;
        n.dirty = true;
    }

    // ---- after something changed ------------------------------------------------------------------------------------

    fn refresh(&mut self) {
        let t = self.t();
        for n in &mut self.notches {
            n.sync(&self.engine, &self.extra, t);
            n.grow(&self.engine, &self.extra, t);
            n.fit(&self.engine, &self.extra, &mut self.kit, t);
        }
    }

    /// Passes on what the engine says has happened. Called after anything that may change tasks.
    fn settle(&mut self) {
        let t = self.t();
        if std::mem::take(&mut self.engine.time_up) {
            self.sounds.time_up(self.settings().sounds);
            self.notches.iter_mut().for_each(|n| n.bump(t));
            self.refresh();
        }
        if std::mem::take(&mut self.engine.changed) {
            self.refresh();
            self.save();
        }
    }

    pub fn save(&mut self) {
        self.saved_at = self.t();
        match self.store.save(&self.engine.state) {
            Ok(()) => self.save_failed = false,
            Err(e) => {
                if !std::mem::replace(&mut self.save_failed, true) { self.notice(&format!("Your tasks could not be saved. Notch will keep trying. {e}")) }
            }
        }
    }

    /// Runs a few times a second, timed so that the seconds on the notch change evenly.
    pub fn on_clock(&mut self) {
        self.engine.tick();
        self.settle();
        let t = self.t();
        let text = match self.engine.current() { None => String::new(), Some(_) if self.engine.on_break() => "BREAK".into(), Some(c) => parse::for_task(c) };
        for n in self.notches.iter_mut().filter(|n| n.clock != text) { n.fit(&self.engine, &self.extra, &mut self.kit, t) }
        self.follow();
        let looking = self.notches.iter().any(|n| n.open && n.page == Page::Claude);
        self.extra.chat.tick(t, looking);
        for i in 0..self.notches.len() {
            // Seconds and countdowns go on.
            match self.notches[i].page { _ if !self.notches[i].open => {} Page::Claude if self.extra.chat.busy || self.extra.voice.on() => self.notches[i].dirty = true, Page::Hacks => { self.extra.hacks.look(); self.notches[i].dirty = true } _ => {} }
        }
        if (!self.hide_key || self.hotkey.is_none()) && t - self.keys_asked_at > 5_000.0 { self.ask_for_keys(true) }
        // Time spent is saved now and then, so a crash or power cut loses a minute, not hours.
        let since = t - self.saved_at;
        if (self.engine.running() && since > 60_000.0) || (self.save_failed && since > 5_000.0) { self.save() }
        let to_next = self.engine.current().filter(|_| self.engine.running()).map_or(500.0, |c| (1.0 - c.elapsed.fract()) * 1000.0 + 4.0);
        // Nobody sees anything while the PC is locked, and nothing counts then.
        unsafe { SetTimer(self.ear, 1, if self.away { 5_000 } else if to_next < 750.0 { to_next as u32 } else { 500 }, null_mut()) };
    }

    // ---- settings ---------------------------------------------------------------------------------------------------

    fn settings_changed(&mut self) {
        self.apply_startup();
        for i in 0..self.notches.len() { self.apply_capture(i); self.notches[i].dirty = true }
        self.save();
        // Later, because it may close the very notch this was clicked in.
        unsafe { PostMessageW(self.ear, APP_SCREENS, 0, 0) };
    }

    fn apply_startup(&self) {
        if let Some(exe) = &self.installed_as {
            run_at_sign_in(self.settings().start_with_windows.then(|| format!("\"{}\"", exe.display())).as_deref());
        }
    }

    fn set_hotkey(&mut self, mods: u32, key: u32) -> bool {
        if self.hotkey == Some((mods, key)) { return true }
        // Take the new one before letting go of the old one, so a refusal costs nothing.
        let slot = 3 - self.slot;
        if unsafe { RegisterHotKey(self.ear, slot, mods | 0x4000, key) } == 0 { return false }
        if self.hotkey.is_some() { unsafe { UnregisterHotKey(self.ear, self.slot) }; }
        (self.hotkey, self.slot, self.note) = (Some((mods, key)), slot, String::new());
        true
    }

    fn record(&mut self, i: usize, vk: u32) {
        let down = |k| unsafe { GetKeyState(k) } < 0;
        self.notches[i].dirty = true;
        if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) { return } // still only holding Shift, Ctrl, Alt or Win
        if vk == 0x1B { self.notches[i].recording = false; return }
        let mods = down(0x12) as u32 | (down(0x11) as u32) << 1 | (down(0x10) as u32) << 2 | ((down(0x5B) || down(0x5C)) as u32) << 3;
        if mods & !4 == 0 { self.notches[i].note = "Use Ctrl, Alt or Win together with another key.".into(); return }
        self.notches[i].recording = false;
        if self.set_hotkey(mods, vk) {
            (self.engine.state.settings.key_mods, self.engine.state.settings.key) = (mods, vk);
            self.notches[i].note.clear();
            self.settings_changed();
        } else { self.notches[i].note = format!("{} is used by another app. The old shortcut still works.", key_name(mods, vk)) }
    }

    // ---- pressing things --------------------------------------------------------------------------------------------

    /// Ends editing and keeps what was typed.
    pub fn commit(&mut self, i: usize) { self.end_edit(i, true) }

    fn end_edit(&mut self, i: usize, keep: bool) {
        let Some((id, text)) = self.notches[i].end_edit() else { return };
        if self.notches[i].active() { unsafe { SetFocus(self.notches[i].boxes[0]) }; }
        let same = self.engine.state.open.iter().find(|x| x.id == id).is_none_or(|x| parse::edit_text(x) == text);
        if keep && !same {
            self.engine.edit(id, &text);
            if self.engine.last_deleted().is_some() { self.undo_until = Some(self.t() + 6000.0) }
        }
        self.settle();
    }

    fn submit(&mut self, i: usize) {
        if self.engine.add(&window_text(self.notches[i].boxes[0])).is_none() { return }
        unsafe { SetWindowTextW(self.notches[i].boxes[0], wide("").as_ptr()) };
        self.sounds.add(self.settings().sounds);
        // Show the page the new task landed on.
        self.notches[i].list_page = self.notches[i].last_page(&self.engine);
        self.settle();
    }

    fn finish(&mut self, i: usize, id: u128) {
        let t = self.t();
        if self.notches[i].edit.is_some_and(|e| e.0 == id) { self.commit(i) }
        if self.finishing.iter().any(|f| f.1 == id) || !self.notches[i].play_finish(id, &mut self.kit, t) { return }
        self.sounds.done(self.settings().sounds);
        self.finishing.push((if MOTION.load(Relaxed) { t + 520.0 } else { t }, id));
    }

    pub fn mouse_down(&mut self, i: usize) {
        let t = self.t();
        let n = &mut self.notches[i];
        let act = n.hit().filter(|_| n.open);
        if !n.meant(act, t - message_age()) { return }
        let Some(act) = act else { return };
        match act {
            Act::Blank | Act::Add => {
                self.focus_box(i);
                let n = &self.notches[i];
                if let Some(b) = n.page_box(&self.extra).filter(|_| act == Act::Add) { forward(b) }
            }
            // The box being edited takes the click itself.
            Act::Row(id) if n.edit.is_some_and(|e| e.0 == id) => forward(n.edit.unwrap().1),
            Act::Row(id) | Act::Words(id) if n.row(id).is_none_or(|r| r.finishing) => {}
            _ => {
                let from = match act { Act::Row(id) | Act::Words(id) => n.page_y() - n.row_top(id, t), _ => 0.0 };
                n.pressed = Some((act, from));
                unsafe { SetCapture(n.hwnd) };
                n.dirty = true;
            }
        }
    }

    pub fn press_asked(&mut self) {
        let Some((h, act)) = self.asked.take() else { return };
        if let Some(i) = self.find(h) {
            self.press(i, act);
            // Windows may refuse us the keyboard here, which would look as if you had moved on.
            if self.notches[i].open { self.notches[i].held = unsafe { GetForegroundWindow() } }
        }
    }

    /// `before`: what the mouse was over until now.
    pub fn mouse_moved(&mut self, i: usize, before: Option<Act>) {
        let t = self.t();
        let per_page: Vec<u128>;
        let n = &mut self.notches[i];
        // Long titles on the stats page notice the mouse too, without being something to press.
        n.dirty |= n.open && (n.page == Page::Stats || n.hit() != before);
        let Some((Act::Row(id) | Act::Words(id), from)) = n.pressed else { return };
        let y = n.page_y() - from;
        if n.drag.is_none() {
            if self.engine.current().is_some_and(|c| c.id == id) || (y - n.row_top(id, t)).abs() < 5.0 { return }
            per_page = self.engine.queue().iter().skip(n.list_page * n.per_page()).take(n.per_page()).map(|x| x.id).collect();
            if !per_page.contains(&id) { return }
            n.drag = Some(Drag { id, order: per_page });
        }
        n.drag_to(&self.engine, y, t);
    }

    pub fn mouse_up(&mut self, i: usize) {
        let n = &mut self.notches[i];
        if !n.open {
            if n.over { self.open(i, false) }
            return;
        }
        let Some((act, _)) = n.pressed.take() else { return };
        if let Some(p) = cursor() { n.clicked = p }
        unsafe { ReleaseCapture() };
        n.dirty = true;
        if n.drag.is_some() { self.drop_row(i) } else if n.hit() == Some(act) { self.press(i, act) }
    }

    /// The end of a drag, on purpose or because Windows took the mouse away.
    pub fn drop_row(&mut self, i: usize) {
        let n = &mut self.notches[i];
        n.pressed = None;
        let Some(d) = n.drag.take() else { return };
        let to = n.list_page * n.per_page() + d.order.iter().position(|&x| x == d.id).unwrap_or(0);
        self.engine.move_in_queue(d.id, to);
        self.settle();
        self.refresh();
    }

    fn press(&mut self, i: usize, act: Act) {
        let on = self.settings().sounds;
        let page = self.notches[i].page;
        match act {
            Act::Blank | Act::Row(_) => {}
            Act::Add => self.focus_box(i),
            Act::Open => if self.notches[i].open { self.close(i, true) } else { self.open(i, true) },
            Act::Words(id) => {
                self.take_keyboard(i);
                self.commit(i);
                self.notches[i].begin_edit(id);
                self.notches[i].caret_from = self.t();
            }
            Act::Ring(id) => self.finish(i, id),
            Act::Delete(id) => {
                self.engine.delete(id);
                self.undo_until = Some(self.t() + 6000.0);
            }
            Act::Play(id) => {
                self.sounds.resume(on);
                if self.engine.current().is_some_and(|c| c.id == id) { self.engine.set_paused(false) } else { self.engine.start(id) }
            }
            Act::Pause => {
                self.sounds.pause(on);
                self.engine.set_paused(true);
            }
            Act::Link(id) => if let Some(l) = self.engine.state.open.iter().find(|x| x.id == id).and_then(|x| parse::normalize_link(x.link.as_deref()?)) { shell_open(&l, "") },
            Act::Turn(by) => {
                // The label walks forward and wraps, so one spot is enough to flip through everything.
                let n = &mut self.notches[i];
                let last = n.last_page(&self.engine) as i32;
                let to = n.list_page as i32 + by;
                n.list_page = if to > last { 0 } else { to.max(0) as usize };
                self.refresh();
            }
            Act::Undo => {
                self.undo_until = None;
                self.engine.undo_delete();
            }
            Act::Restore(id) => self.engine.restore(id),
            Act::Claude if page == Page::Claude => self.go(i, Page::Tasks),
            Act::Claude => { self.go(i, Page::Claude); self.focus_box(i) }
            Act::Hacks => self.go(i, if page == Page::Hacks { Page::Tasks } else { Page::Hacks }),
            Act::NewChat => { self.extra.chat.new_chat(); self.focus_box(i) }
            Act::Copy => if self.extra.chat.last_answer().is_some_and(|s| copy(self.ear, s)) { self.sounds.add(on) },
            Act::Stop => { let t = self.t(); self.extra.chat.stop(t) }
            Act::Mic => self.talk(i, false),
            Act::Allow | Act::Deny | Act::Option(_) | Act::Picked => {
                let c = &mut self.extra.chat;
                if c.ask.as_ref().is_none_or(|a| a.fresh()) { return }
                match act { Act::Allow => c.allow(), Act::Deny => c.deny(""), Act::Option(n) => c.pick(n), _ => c.picked_all() }
            }
            Act::Choice(row, n) => {
                let s = &mut self.engine.state.settings;
                match row { 0 => s.model = claude::MODELS[n].1.into(), 1 => s.effort = claude::EFFORTS[n].1.into(), _ => s.mode = claude::MODES[n].1.into() }
                if row == 0 { self.extra.chat.model.clear() }
                self.settings_changed();
            }
            Act::Account => {
                let (all, s) = (&self.extra.accounts, &mut self.engine.state.settings);
                let at = all.iter().position(|a| *a == s.account).map_or(0, |at| at + 1);
                s.account = all.get(at).cloned().unwrap_or_default();
                self.settings_changed();
            }
            Act::PickFolder => self.pick_folder(),
            Act::Hack(k) => {
                let h = &mut self.extra.hacks;
                h.view = h.events.iter().map(|e| e.text("id")).find(|id| key(id) == k).map(Into::into);
                self.hacks_changed(i);
            }
            Act::HackBack => { self.extra.hacks.close(); self.hacks_changed(i) }
            Act::HackTurn(by) => {
                let last = last_hack_page(&self.extra) as i32;
                let to = self.extra.hacks.page as i32 + by;
                self.extra.hacks.page = if to > last { 0 } else { to.max(0) as usize };
                self.hacks_changed(i);
            }
            Act::HackLink | Act::HackCommunity => {
                let l = self.extra.hacks.open().and_then(|e| if act == Act::HackLink { hacks::link(e, now()) } else { hacks::community(e) });
                if let Some(l) = l { shell_open(&l, "") }
            }
            Act::HackRead | Act::HackPaste => {
                let (c, ear) = (self.config(), self.ear);
                if let Some(id) = self.extra.hacks.view.clone() { self.extra.hacks.fetch(&id, act == Act::HackPaste, &c.account, ear) }
                self.hacks_changed(i);
            }
            Act::HackAsk => if let Some(s) = self.extra.hacks.about() {
                self.go(i, Page::Claude);
                self.focus_box(i);
                add_text(self.notches[i].boxes[1], &s, true);
                self.begun = true;
            },
            Act::HackRegistered => { self.extra.hacks.toggle("isRegistered"); self.hacks_changed(i) }
            Act::HackSubmitted => { self.extra.hacks.toggle("isSubmitted"); self.hacks_changed(i) }
            Act::HackRemove => { self.extra.hacks.remove(); self.hacks_changed(i) }
            Act::Stats => self.go(i, if page == Page::Stats { Page::Tasks } else { Page::Stats }),
            Act::Gear => self.go(i, if page == Page::Settings { Page::Tasks } else { Page::Settings }),
            Act::Sound => {
                self.engine.state.settings.sounds = !on;
                self.settings_changed();
                self.sounds.add(!on);
            }
            Act::Switch(n) => {
                let s = &mut self.engine.state.settings;
                let v = [&mut s.start_with_windows, &mut s.sounds, &mut s.all_screens, &mut s.follow, &mut s.hide_full_screen, &mut s.hide_capture, &mut s.border];
                *v[n] = !*v[n];
                self.settings_changed();
            }
            Act::Size(n) => {
                self.engine.state.settings.size = SIZES[n].1.into();
                self.settings_changed();
            }
            Act::Color(n) => {
                self.engine.state.settings.accent = ACCENTS[n].0.into();
                self.settings_changed();
            }
            Act::Shortcut => {
                self.take_keyboard(i);
                let n = &mut self.notches[i];
                unsafe { SetFocus(n.hwnd) };
                n.recording = true;
            }
            Act::Folder => shell_open("explorer.exe", &format!("\"{}\"", self.store.folder.display())),
            Act::Quit => self.quit(),
        }
        self.settle();
    }

    // ---- Claude and hackathons --------------------------------------------------------------------------------------

    fn config(&self) -> Config {
        let (s, home) = (self.settings(), user_folder());
        Config {
            model: s.model.clone(), effort: s.effort.clone(), mode: s.mode.clone(),
            folder: if s.folder.is_empty() { home.clone() } else { (&s.folder).into() },
            account: if s.account.is_empty() { PathBuf::new() } else { home.join(&s.account) },
        }
    }

    /// Starts or ends talking. The words go where the caret is, and wait there to be sent. `held`: for as long as Space is.
    fn talk(&mut self, i: usize, held: bool) {
        if self.key_held && !held { return }
        let (t, config) = (self.t(), self.config());
        match self.extra.voice.state {
            voice::State::Off => {}
            voice::State::Finishing => return,
            // The second half of a double click.
            voice::State::Opening if t - self.extra.voice.since < 400.0 => return,
            _ => return self.extra.voice.finish(),
        }
        self.focus_box(i);
        let b = self.notches[i].boxes[1];
        let s: Vec<u16> = window_text(b).encode_utf16().collect();
        let (from, to) = selection(b);
        let (from, to) = (from.min(s.len()), to.min(s.len()));
        let v = &mut self.extra.voice;
        (v.into, v.around) = (b, (String::from_utf16_lossy(&s[..from]), String::from_utf16_lossy(&s[from..to]), String::from_utf16_lossy(&s[to..])));
        v.start(&config, &user_folder(), self.ear, t);
        v.held = held && v.on();
        self.notches[i].dirty = true;
    }

    /// Puts the words so far into the message, in the place of what was selected. Without any, that comes back.
    fn spoken(&mut self, words: &str) {
        let v = &self.extra.voice;
        let (before, picked, after) = &v.around;
        let gap = |s: &str, c: Option<char>| if !s.is_empty() && c.is_some_and(|c| !c.is_whitespace()) { " " } else { "" };
        let none = words.is_empty();
        let start = if none { before.clone() } else { format!("{before}{}{words}", gap(before, before.chars().last())) };
        let all = if none { format!("{before}{picked}{after}") } else { format!("{start}{}{after}", gap(after, after.chars().next())) };
        let from = start.encode_utf16().count();
        let to = if none { from + picked.encode_utf16().count() } else { from };
        unsafe {
            SetWindowTextW(v.into, wide(&all).as_ptr());
            SendMessageW(v.into, 0xB1, from, to as isize); // EM_SETSEL
            SendMessageW(v.into, 0xB7, 0, 0); // EM_SCROLLCARET
        }
    }

    /// News from the microphone. True when something changed.
    fn hear_voice(&mut self, t: f64) -> bool {
        let v = &mut self.extra.voice;
        if v.on() {
            // The microphone is only on where it can be seen, and with Space only while that is held.
            match self.notches.iter().find(|n| n.boxes[1] == v.into) {
                Some(n) if n.open && n.page == Page::Claude => if v.held && (unsafe { GetKeyState(0x20) } >= 0 || !n.active()) { v.finish() },
                Some(_) if v.state != voice::State::Opening => v.finish(),
                _ => v.let_go(),
            }
        }
        let mut news = false;
        while let Some(e) = self.extra.voice.hear() {
            news = true;
            match e {
                voice::Heard::Listening => { self.extra.voice.since = t; self.sounds.resume(self.settings().sounds) }
                voice::Heard::Words(s) | voice::Heard::Done(s) => self.spoken(&s),
                _ => {}
            }
        }
        // You may have gone on in another window meanwhile. Then the words stay in sight until you leave that one.
        if news && !self.extra.voice.on() {
            if let Some(n) = self.notches.iter_mut().find(|n| n.boxes[1] == self.extra.voice.into && n.open && !n.active()) { n.held = unsafe { GetForegroundWindow() } }
        }
        news
    }

    /// Sends what was typed to Claude, or gives it as the answer to what Claude asked.
    fn send(&mut self, i: usize) {
        let b = self.notches[i].boxes[1];
        let text = window_text(b).replace("\r\n", "\n");
        let (text, t, config) = (text.trim(), self.t(), self.config());
        if text.is_empty() { return }
        #[cfg(debug_assertions)]
        assert!(text != "/crash", "asked to, for trying out what happens then");
        if text == "/voice" {
            // As in the terminal.
            unsafe { SetWindowTextW(b, wide("").as_ptr()) };
            return self.talk(i, false);
        }
        let c = &mut self.extra.chat;
        if c.ask.as_ref().is_some_and(|a| a.fresh()) { return }
        self.extra.voice.note.clear();
        match &c.ask { Some(_) if self.begun => c.send(text, config, self.ear, t), Some(a) if a.question().is_some() => c.answer(text), Some(_) => c.deny(text), None => c.send(text, config, self.ear, t) }
        (self.begun, self.sent_from) = (false, b);
        unsafe { SetWindowTextW(b, wide("").as_ptr()) };
        self.sounds.add(self.settings().sounds);
    }

    fn add_hack(&mut self, i: usize) {
        let (b, account) = (self.notches[i].boxes[2], self.config().account);
        let text = window_text(b);
        if text.trim().is_empty() { return }
        if self.extra.hacks.add(&text, &account, self.ear) {
            unsafe { SetWindowTextW(b, wide("").as_ptr()) };
            self.sounds.add(self.settings().sounds);
        }
        self.hacks_changed(i);
    }

    fn hacks_changed(&mut self, i: usize) {
        self.extra.hacks.page = self.extra.hacks.page.min(last_hack_page(&self.extra));
        self.lay(i);
        self.refocus(i);
    }

    /// Another Notch shows the window. Pressed again, a new one takes the place of the last, which may be out of sight.
    fn pick_folder(&mut self) {
        let n = self.picking.0 + 1;
        self.picking = (n, None);
        let started = std::env::current_exe().and_then(|e| Command::new(e).arg(PICK_FOLDER).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn());
        let Ok(mut child) = started else { return };
        unsafe { AllowSetForegroundWindow(child.id()) };
        self.picking.1 = Some(Job::with(child.as_raw_handle()));
        let (tx, ear, out) = (self.picked.0.clone(), self.ear as usize, child.stdout.take());
        let _ = std::thread::Builder::new().spawn(move || {
            let mut s = String::new();
            if let Some(mut o) = out { let _ = o.read_to_string(&mut s); }
            let _ = child.wait();
            let _ = tx.send((n, s));
            unsafe { PostMessageW(ear as H, APP_PICK, 0, 0) };
        });
    }

    pub fn folder_picked(&mut self) {
        while let Ok((n, folder)) = self.picked.1.try_recv() {
            if n != self.picking.0 { continue }
            self.picking.1 = None;
            if !folder.is_empty() {
                self.engine.state.settings.folder = folder;
                self.settings_changed();
            }
            self.open_settings();
        }
    }

    /// The mouse wheel. True when it did something here.
    pub fn wheel(&mut self, i: usize, by: i32) -> bool {
        let n = &self.notches[i];
        if !n.open || n.page != Page::Claude { return false }
        self.wheel += by * 3;
        let lines = self.wheel / 120;
        self.wheel %= 120;
        self.scroll(i, lines);
        true
    }

    fn scroll(&mut self, i: usize, lines: i32) {
        let most = self.notches[i].chat_lines(&self.extra);
        let c = &mut self.extra.chat;
        c.scroll = (c.scroll as i32 + lines).clamp(0, c.total.saturating_sub(most) as i32) as usize;
        self.notches[i].dirty = true;
    }

    /// Takes in what came from other threads, and shows it. Gives back when to look again.
    fn hear(&mut self, t: f64) -> f64 {
        let spoken = self.hear_voice(t);
        let news = self.extra.chat.hear(t);
        let looking = self.notches.iter().any(|n| n.open && n.page == Page::Claude);
        let on = self.settings().sounds;
        let c = &mut self.extra.chat;
        if looking { c.changed |= std::mem::take(&mut c.unread) } else {
            match news {
                News::Answer => { c.unread = true; self.sounds.resume(on) }
                News::Ask => self.sounds.time_up(on),
                News::None => {}
            }
        }
        let writing = self.extra.voice.on() || self.notches.iter().any(|n| unsafe { GetWindowTextLengthW(n.boxes[1]) } > 0);
        self.begun = writing && (self.begun || news == News::Ask);
        if !self.extra.voice.on() {
            if let Some(s) = self.extra.chat.back.take() { self.give_back(&s) }
        }
        let c = &mut self.extra.chat;
        // An answer comes in many small pieces, far more than anybody can see.
        let changed = c.changed && t >= self.laid_at + LAY_PAUSE;
        if changed { (c.changed, self.laid_at) = (false, t) }
        let next = if c.changed { self.laid_at + LAY_PAUSE } else { f64::MAX };
        let says = (c.busy, calling(c));
        let said = std::mem::replace(&mut self.chat_says, says) != says;
        let read = self.extra.hacks.hear();
        if read { (0..self.notches.len()).filter(|&i| self.notches[i].page == Page::Hacks).for_each(|i| self.refocus(i)) }
        for i in 0..self.notches.len() {
            let n = &mut self.notches[i];
            if said { n.fit(&self.engine, &self.extra, &mut self.kit, t) }
            // Also as the text box grows with what is typed.
            if n.open && (n.page == Page::Claude && (changed || spoken || n.dirty) || n.page == Page::Hacks && (read || n.dirty)) { self.lay(i) }
        }
        next
    }

    /// Puts words that Claude never read back into the message box, before what was typed since.
    fn give_back(&mut self, s: &str) {
        let i = self.find(self.sent_from).unwrap_or(0);
        let Some(n) = self.notches.get_mut(i) else { return };
        let since = window_text(n.boxes[1]);
        unsafe { SetWindowTextW(n.boxes[1], wide("").as_ptr()) };
        for s in [s, &since] { if !s.trim().is_empty() { add_text(n.boxes[1], s, true) } }
        n.dirty = true;
    }

    /// Keys, before Windows hands them to a text box. True when the key has been dealt with.
    pub fn key(&mut self, i: usize, vk: u32, held: bool) -> bool {
        self.key_held = held;
        let done = self.key_down(i, vk);
        self.key_held = false;
        done
    }

    fn key_down(&mut self, i: usize, vk: u32) -> bool {
        let t = self.t();
        let ctrl = unsafe { GetKeyState(0x11) } < 0 && unsafe { GetKeyState(0x12) } >= 0;
        let n = &mut self.notches[i];
        (n.caret_from, n.dirty) = (t, true);
        if n.recording {
            self.record(i, vk);
            return true;
        }
        let (box_, editing, page) = (n.focused_box(), n.edit.is_some(), n.page);
        let (shift, alt) = (unsafe { GetKeyState(0x10) } < 0, unsafe { GetKeyState(0x12) } < 0);
        if !self.key_held { self.space_used = false }
        if page == Page::Claude { self.extra.chat.typing(t) }
        if page == Page::Claude && self.extra.voice.on() {
            // The message is being spoken: keys only end that.
            match vk {
                0x1B => { self.extra.voice.let_go(); self.spoken("") }
                0x0D => self.extra.voice.finish(),
                0x20 if ctrl => self.talk(i, false),
                0x10..=0x12 => return false,
                _ => {}
            }
            return true;
        }
        match (vk, box_) {
            (0x20, _) if ctrl && page == Page::Claude => self.talk(i, false),
            // Held down, it means talking, as in the terminal. The blank that its first press typed goes again.
            (0x20, Some(b)) if page == Page::Claude && self.key_held && !shift && !alt => if !std::mem::replace(&mut self.space_used, true) { take_back(b); self.talk(i, true) },
            (0x0D, Some(_)) if editing => self.commit(i),
            (0x0D, Some(_)) if page == Page::Claude => if shift { return false } else { self.send(i) },
            (0x0D, Some(_)) if page == Page::Hacks => self.add_hack(i),
            (0x0D, Some(_)) if ctrl => if let Some(id) = self.engine.current().map(|c| c.id) { self.finish(i, id) },
            (0x0D, Some(_)) => self.submit(i),
            (0x1B, _) if editing => self.end_edit(i, false),
            (0x1B, _) if page == Page::Hacks && self.extra.hacks.view.is_some() => { self.extra.hacks.close(); self.hacks_changed(i) }
            (0x1B, _) if page != Page::Tasks => self.go(i, Page::Tasks),
            (0x1B, _) => self.close(i, true),
            (0x09, _) if !editing => self.go(i, match page { Page::Tasks => Page::Claude, Page::Claude => Page::Hacks, _ => Page::Tasks }),
            (0x09, _) => {} // it would only beep
            (0x21 | 0x22, _) if page == Page::Claude => {
                let most = self.notches[i].chat_lines(&self.extra) as i32 - 2;
                self.scroll(i, if vk == 0x21 { most } else { -most });
            }
            (0x41, Some(b)) if ctrl => { unsafe { SendMessageW(b, 0xB1, 0, -1) }; }
            (0x08, Some(b)) if ctrl => delete_word(b),
            _ => return false,
        }
        true
    }

    /// A click landed on a text box: it needs the keyboard first.
    pub fn box_clicked(&mut self, i: usize, h: H) {
        self.take_keyboard(i);
        if self.notches[i].boxes.contains(&h) { self.focus_box(i) }
    }

    pub fn touched(&mut self, i: usize) {
        let t = self.t();
        (self.notches[i].caret_from, self.notches[i].dirty) = (t, true);
    }

    pub fn left_box(&mut self, h: H) {
        if let Some(i) = self.notches.iter().position(|n| n.edit.is_some_and(|e| e.1 == h)) {
            if unsafe { GetFocus() } != h { self.commit(i) }
        }
        self.notches.iter_mut().for_each(|n| n.dirty = true);
    }

    pub fn deactivated(&mut self, h: H) {
        if let Some(i) = self.find(h).filter(|&i| !self.notches[i].active()) {
            self.notches[i].keyboard_open = false;
            self.notches[i].recording = false;
            self.commit(i);
            self.notches[i].dirty = true;
        }
    }

    // ---- time passing -----------------------------------------------------------------------------------------------

    /// Does what is due and paints what changed. Gives back how long nothing will need doing, in milliseconds.
    pub fn step(&mut self) -> f64 {
        let t = self.t();
        let mut next = f64::MAX;
        for f in std::mem::take(&mut self.finishing) {
            if t >= f.0 { self.engine.finish(f.1); } else { next = next.min(f.0); self.finishing.push(f) }
        }
        if let Some(at) = self.undo_until {
            if t >= at { self.undo_until = None; self.engine.forget_deleted() } else { next = next.min(at) }
        }
        self.settle();
        next = next.min(self.hear(t));
        if let Some(at) = self.trim_at {
            if t < at { next = next.min(at) } else { self.trim_at = None; if !self.notches.iter().any(|n| n.open) { trim_memory() } }
        }

        for i in 0..self.notches.len() {
            let n = &mut self.notches[i];
            if n.settle(t) { n.bump(t) }
            if n.away && n.visible && !n.slide.moving(t) {
                n.visible = false;
                n.show(false);
            }
            if let Some(screen) = n.moving_to.filter(|_| !n.slide.moving(t)) {
                n.moving_to = None;
                n.place(screen);
                n.slide.go(t, 0.0, 260.0);
                n.fit(&self.engine, &self.extra, &mut self.kit, t);
            }
            if n.tidy(t) { self.kit.rest(); self.trim_at = Some(t + 2_000.0) }

            let b = n.body;
            let over = n.mouse.is_some_and(|p| p.x >= b.l && p.x < b.r && p.y >= b.t && p.y < b.b);
            if over && !n.over && !n.open { n.hover_at = Some(t + 110.0) }
            n.over = over;
            if let Some(at) = n.hover_at {
                if t >= at {
                    n.hover_at = None;
                    // Not while you talk into the one on another screen: only one is open at a time.
                    if over && !n.open && !self.extra.voice.on() { self.open(i, false) }
                } else { next = next.min(at) }
            }
            if self.notches[i].open {
                if t >= self.notches[i].watch_at { self.watch(i, t) }
                next = next.min(self.notches[i].watch_at);
            }
            let n = &mut self.notches[i];
            if n.open && n.active() && n.focused_box().is_some() {
                let blink = unsafe { GetCaretBlinkTime() } as f64;
                if blink > 0.0 && blink < 60_000.0 {
                    let phase = ((t - n.caret_from) / blink).floor();
                    if phase != n.caret_phase { n.caret_phase = phase; n.dirty = true }
                    next = next.min(n.caret_from + (phase + 1.0) * blink + 1.0);
                }
            }
        }

        let accent = self.accent();
        let mut moving = false;
        for n in &mut self.notches {
            let anim = n.animating(t);
            if n.dirty || anim || n.was_moving {
                // The mouse and the keyboard can be faster than any screen.
                if !anim && t < n.painted + PAINT_PAUSE { next = next.min(n.painted + PAINT_PAUSE); continue }
                if anim && n.was_moving && t < n.painted + MOVE_PAUSE { moving = true; continue }
                n.paint(&self.engine, &self.extra, &mut self.kit, accent, t);
                n.painted = t;
            }
            n.was_moving = anim;
            moving |= anim || n.animating(t);
        }
        if moving { 0.0 } else { (next - self.t()).max(1.0) }
    }

    /// Moving the mouse away closes the notch, unless you are in the middle of something.
    fn watch(&mut self, i: usize, t: f64) {
        let v = &self.extra.voice;
        let n = &mut self.notches[i];
        let talking = v.on() && v.into == n.boxes[1];
        n.watch_at = t + 80.0;
        // Another size takes it out from under the mouse. Time to come back and try the next one.
        if t < n.resized + 2_500.0 { (n.outside_since, n.watch_at) = (None, n.resized + 2_500.0); return }
        let Some(p) = cursor() else { n.watch_at = t + 2_000.0; return };
        let (b, edge) = (n.body, (14.0 * n.scale) as i32);
        if p == n.clicked || p.x >= b.l - edge && p.x < b.r + edge && p.y >= b.t - edge && p.y < b.b + edge {
            n.outside_since = None;
            n.keyboard_open = false;
            n.held = null_mut();
            return;
        }
        let typing = n.keyboard_open || n.recording || n.edit.is_some() || n.page == Page::Claude || n.page_box(&self.extra).is_some_and(|b| unsafe { GetWindowTextLengthW(b) } > 0);
        let held = !n.held.is_null() && n.held == unsafe { GetForegroundWindow() };
        if n.drag.is_some() || held || talking || (n.active() && typing) { n.outside_since = None; return }
        match n.outside_since {
            None => n.outside_since = Some(t),
            Some(since) if t - since > 320.0 => self.close(i, true),
            _ => {}
        }
    }

    // ---- tray icon --------------------------------------------------------------------------------------------------

    fn tray_data(&self) -> NOTIFYICONDATA {
        let mut tip = [0; 128];
        tip[..5].copy_from_slice(&wide("Notch")[..5]);
        NOTIFYICONDATA { size: std::mem::size_of::<NOTIFYICONDATA>() as u32, hwnd: self.ear, id: 1, flags: 7, callback: APP_TRAY, icon: self.icon, tip, state: 0, mask: 0, info: [0; 256], version: 0, title: [0; 64], info_flags: 0, guid: [0; 4], balloon: null_mut() }
    }

    /// 0 adds the icon, 2 takes it away.
    pub fn tray(&self, what: u32) { unsafe { Shell_NotifyIconW(what, &self.tray_data()) }; }

    /// Something the person should hear about even with the notch closed.
    fn notice(&self, text: &str) {
        let mut d = self.tray_data();
        d.flags = 0x10;
        d.title[..5].copy_from_slice(&wide("Notch")[..5]);
        for (to, from) in d.info[..255].iter_mut().zip(text.encode_utf16()) { *to = from }
        unsafe { Shell_NotifyIconW(1, &d) };
    }

    pub fn toggle_break(&mut self) {
        let p = self.engine.state.paused;
        self.engine.set_paused(!p);
        self.settle();
    }

    pub fn open_settings(&mut self) {
        let i = self.open_here();
        if i < self.notches.len() { self.go(i, Page::Settings) }
    }

    pub fn set_away(&mut self, away: bool) {
        if away { self.extra.voice.finish() } // the microphone never stays on behind a locked screen
        self.away = away;
        self.engine.set_away(away);
        self.settle();
        self.on_clock();
    }

    /// Takes in what is still half done, and saves everything.
    pub fn wind_up(&mut self) {
        for i in 0..self.notches.len() { self.commit(i) }
        for (_, id) in std::mem::take(&mut self.finishing) { self.engine.finish(id); }
        self.engine.tick();
        self.save();
    }

    pub fn quit(&mut self) {
        if self.quitting { return }
        self.wind_up();
        self.quitting = true;
        // Another program, such as a virus scanner, may hold on to the file for a moment.
        for _ in 0..8 {
            if !self.save_failed { break }
            std::thread::sleep(std::time::Duration::from_millis(250));
            self.save();
        }
        self.tray(2);
        unsafe { PostQuitMessage(0) };
    }

    /// Out of sight at once, and the shortcuts are free for the next one.
    pub fn vanish(&mut self) {
        self.notches.iter_mut().for_each(|n| n.show(false));
        for id in 1..=HIDE_KEY { unsafe { UnregisterHotKey(self.ear, id) }; }
    }

    /// The last thing: nothing that we started stays behind.
    pub fn leave(&mut self) {
        self.extra.voice.let_go();
        self.extra.chat.quit();
        self.extra.hacks.quit();
        self.extra.voice.quit();
    }
}

/// Where Claude works unless told otherwise, and where the accounts are.
fn user_folder() -> PathBuf { std::env::var_os("USERPROFILE").unwrap_or_default().into() }

/// Sends the mouse press at the current position on to a text box, which then follows the drag by itself.
fn forward(h: H) {
    let (p, mut r) = (cursor().unwrap_or_default(), RECT::default());
    unsafe {
        GetWindowRect(h, &mut r);
        PostMessageW(h, 0x201, 1, ((p.y - r.t) as u16 as isize) << 16 | (p.x - r.l) as u16 as isize);
    }
}

/// Adds to what already stands in a text box, on a line of its own if the box has `lines`. The caret goes behind it.
fn add_text(h: H, s: &str, lines: bool) {
    let have = window_text(h);
    let gap = match have.trim().is_empty() { true => "", false if lines => "\r\n", _ => " " };
    let all = format!("{}{gap}{}", have.trim_end(), s.replace("\r\n", "\n").replace('\n', "\r\n"));
    let end = all.encode_utf16().count();
    unsafe {
        SetWindowTextW(h, wide(&all).as_ptr());
        SendMessageW(h, 0xB1, end, end as isize); // EM_SETSEL
        SendMessageW(h, 0xB7, 0, 0); // EM_SCROLLCARET
    }
}

/// Where the selection in a text box starts and ends. The same when there is only a caret.
fn selection(h: H) -> (usize, usize) {
    let (mut from, mut to) = (0u32, 0u32);
    unsafe { SendMessageW(h, 0xB0, &mut from as *mut u32 as usize, &mut to as *mut u32 as isize) }; // EM_GETSEL
    (from as usize, to as usize)
}

/// Takes back the blank before the caret, typed by a key that turned out to be held.
fn take_back(h: H) {
    unsafe {
        let (from, to) = selection(h);
        if from != to || from == 0 || window_text(h).encode_utf16().nth(from - 1) != Some(32) { return }
        SendMessageW(h, 0xB1, from - 1, to as isize); // EM_SETSEL
        SendMessageW(h, 0xC2, 0, wide("").as_ptr() as isize); // EM_REPLACESEL
    }
}

/// Ctrl+Backspace, which plain Windows text boxes do not know.
fn delete_word(h: H) {
    unsafe {
        let (from, to) = selection(h);
        if from == to {
            let s: Vec<u16> = window_text(h).encode_utf16().collect();
            let mut i = from.min(s.len());
            while i > 0 && s[i - 1] == 32 { i -= 1 }
            while i > 0 && s[i - 1] != 32 { i -= 1 }
            SendMessageW(h, 0xB1, i, to as isize);
        }
        SendMessageW(h, 0xC2, 1, wide("").as_ptr() as isize); // EM_REPLACESEL, can be undone
    }
}
