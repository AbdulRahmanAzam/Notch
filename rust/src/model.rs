//! One task at a time, a queue behind it, and the clock. No UI in here.

use crate::parse;
use std::collections::BTreeMap;

/// A moment in 100 ns steps since 1601, in UTC: what Windows itself counts in.
pub type Time = i64;
pub const SECOND: i64 = 10_000_000;
pub const DAY: i64 = 86_400 * SECOND;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: u128,
    pub title: String,
    pub link: Option<String>,
    pub planned: Option<i32>,
    pub elapsed: f64,
    pub created: Time,
    pub done: Option<Time>,
    /// Set once the time ran out, so it is announced only once.
    pub announced: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub accent: String,
    /// How large the notch is: one of `notch::SIZES`.
    pub size: String,
    /// A line around the notch, in the chosen color.
    pub border: bool,
    pub sounds: bool,
    pub hide_full_screen: bool,
    pub hide_capture: bool,
    pub all_screens: bool,
    /// With one notch only: move it to the screen being worked on.
    pub follow: bool,
    pub start_with_windows: bool,
    /// Win32 MOD_ flags: 1 Alt, 2 Ctrl, 4 Shift, 8 Win.
    pub key_mods: u32,
    pub key: u32,
    /// What Claude Code is started with. Empty means its own default.
    pub model: String,
    pub effort: String,
    pub mode: String,
    /// Where Claude works. Empty is the home folder.
    pub folder: String,
    /// The Claude Code settings folder that is signed in, such as .claude-work. Empty is the usual one.
    pub account: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { accent: "mint".into(), size: "medium".into(), border: true, sounds: true, hide_full_screen: true, hide_capture: true, all_screens: true, follow: true, start_with_windows: true, key_mods: 1, key: 0x20, model: String::new(), effort: String::new(), mode: "manual".into(), folder: String::new(), account: String::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Open tasks. The first is the one being worked on, the rest are the queue.
    pub open: Vec<Task>,
    /// Finished tasks, newest first.
    pub done: Vec<Task>,
    /// Seconds of focus per local day, keyed yyyy-MM-dd.
    pub focus: BTreeMap<String, f64>,
    pub paused: bool,
    pub settings: Settings,
}

pub struct Stats {
    pub done_today: usize,
    pub focus_today: f64,
    pub total_done: usize,
    pub total_focus: f64,
    pub streak: usize,
    /// The last seven days, today last: day number and tasks done.
    pub week: [(i64, usize); 7],
}

/// Where the engine gets the time from, so tests can turn the clock by hand.
pub struct Clock {
    pub now: Box<dyn Fn() -> Time>,
    /// What to add to a UTC moment to get local time.
    pub offset: fn(Time) -> i64,
}

/// A longer silence between ticks means the PC slept or hung, and that is not work.
const MAX_TICK: i64 = 10 * SECOND;

pub struct Engine {
    pub state: State,
    clock: Clock,
    last: Time,
    away: bool,
    deleted: Option<(Task, usize)>,
    /// Tasks, their order or the pause state changed. Plain clock ticks do not set it. The owner clears it.
    pub changed: bool,
    pub time_up: bool,
}

impl Engine {
    pub fn new(state: State, clock: Clock) -> Self {
        let last = (clock.now)();
        Engine { state, clock, last, away: false, deleted: None, changed: false, time_up: false }
    }

    pub fn current(&self) -> Option<&Task> { self.state.open.first() }
    pub fn queue(&self) -> &[Task] { self.state.open.get(1..).unwrap_or(&[]) }
    pub fn left(&self) -> usize { self.state.open.len() }
    pub fn on_break(&self) -> bool { self.state.paused || self.away }
    pub fn running(&self) -> bool { !self.state.open.is_empty() && !self.on_break() }
    pub fn last_deleted(&self) -> Option<&Task> { self.deleted.as_ref().map(|d| &d.0) }
    fn index(&self, id: u128) -> Option<usize> { self.state.open.iter().position(|t| t.id == id) }

    pub fn add(&mut self, text: &str) -> Option<u128> {
        let p = parse::parse(text)?;
        self.tick();
        // The first task of an empty list starts right away, even if the last one ended on a break.
        if self.state.open.is_empty() {
            self.state.paused = false;
        }
        let id = crate::store::new_id();
        self.state.open.push(Task { id, title: p.title, link: p.link, planned: p.planned, created: self.last, ..Default::default() });
        self.changed = true;
        Some(id)
    }

    pub fn finish(&mut self, id: u128) -> bool {
        self.tick();
        let Some(i) = self.index(id) else { return false };
        let mut t = self.state.open.remove(i);
        t.done = Some(self.last);
        self.state.done.insert(0, t);
        self.changed = true;
        true
    }

    /// Puts a finished task back at the front of the queue without interrupting the current one.
    pub fn restore(&mut self, id: u128) {
        self.tick();
        let Some(i) = self.state.done.iter().position(|t| t.id == id) else { return };
        let mut t = self.state.done.remove(i);
        t.done = None;
        self.state.open.insert(1.min(self.state.open.len()), t);
        self.changed = true;
    }

    /// Makes a queued task the current one. The old one waits at the front of the queue with its time kept.
    pub fn start(&mut self, id: u128) {
        self.tick();
        let Some(i) = self.index(id) else { return };
        self.state.open[..=i].rotate_right(1);
        self.state.paused = false;
        self.changed = true;
    }

    /// Re-reads the whole line, so the time and link can be changed too. An empty line deletes the task.
    pub fn edit(&mut self, id: u128, text: &str) {
        let Some(i) = self.index(id) else { return };
        let Some(p) = parse::parse(text) else { return self.delete(id) };
        self.tick();
        let t = &mut self.state.open[i];
        if t.planned != p.planned {
            t.announced = false;
        }
        (t.title, t.link, t.planned) = (p.title, p.link, p.planned);
        self.changed = true;
    }

    pub fn delete(&mut self, id: u128) {
        self.tick();
        let Some(i) = self.index(id) else { return };
        self.deleted = Some((self.state.open.remove(i), i));
        self.changed = true;
    }

    pub fn undo_delete(&mut self) {
        self.tick();
        let Some((t, i)) = self.deleted.take() else { return };
        self.state.open.insert(i.min(self.state.open.len()), t);
        self.changed = true;
    }

    pub fn forget_deleted(&mut self) {
        self.changed |= self.deleted.take().is_some();
    }

    /// Moves a queued task. Positions count from the first queued task, not the current one.
    pub fn move_in_queue(&mut self, id: u128, position: usize) {
        let Some(from) = self.index(id).filter(|&i| i > 0) else { return };
        let to = (position + 1).min(self.state.open.len() - 1);
        if from != to {
            let t = self.state.open.remove(from);
            self.state.open.insert(to, t);
            self.changed = true;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.state.paused != paused {
            self.tick();
            self.state.paused = paused;
            self.changed = true;
        }
    }

    /// The PC was locked (true), or the person is back (false). A pause made by hand stays.
    pub fn set_away(&mut self, away: bool) {
        if self.away != away {
            self.tick();
            self.away = away;
            self.changed = true;
        }
    }

    pub fn tick(&mut self) {
        let now = (self.clock.now)();
        let delta = now - self.last;
        self.last = now;
        if !self.running() || delta <= 0 || delta > MAX_TICK {
            return;
        }
        let seconds = delta as f64 / SECOND as f64;
        let key = day_key(self.day(now));
        *self.state.focus.entry(key).or_default() += seconds;
        let t = &mut self.state.open[0];
        t.elapsed += seconds;
        if t.planned.is_some_and(|p| t.elapsed >= p as f64) && !t.announced {
            t.announced = true;
            self.time_up = true;
        }
    }

    /// Whole local days since 1601-01-01.
    fn day(&self, t: Time) -> i64 { (t + (self.clock.offset)(t)).div_euclid(DAY) }
    fn done_day(&self, t: &Task) -> i64 { self.day(t.done.unwrap_or(t.created)) }
    pub fn today(&self) -> i64 { self.day((self.clock.now)()) }

    /// Finished today, newest first. The list is newest first, so this can stop early.
    pub fn done_today(&self) -> impl Iterator<Item = &Task> {
        let today = self.today();
        self.state.done.iter().take_while(move |t| self.done_day(t) >= today).filter(move |t| self.done_day(t) == today)
    }

    pub fn stats(&self) -> Stats {
        let today = self.today();
        let mut per_day: BTreeMap<i64, usize> = BTreeMap::new();
        for t in &self.state.done {
            *per_day.entry(self.done_day(t)).or_default() += 1;
        }
        let on = |d: i64| per_day.get(&d).copied().unwrap_or(0);
        // Today does not break a streak until it is over.
        let mut day = if on(today) > 0 { today } else { today - 1 };
        let mut streak = 0;
        while on(day) > 0 {
            streak += 1;
            day -= 1;
        }
        Stats {
            done_today: on(today),
            focus_today: self.state.focus.get(&day_key(today)).copied().unwrap_or(0.0),
            total_done: self.state.done.len(),
            total_focus: self.state.focus.values().sum(),
            streak,
            week: std::array::from_fn(|i| (today - 6 + i as i64, on(today - 6 + i as i64))),
        }
    }
}

/// Year, month and day of a day number counted from 1601-01-01.
pub fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 584_694; // days from 0000-03-01 to 1601-01-01
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// The reverse of `civil`.
pub fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 584_694
}

fn day_key(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}
