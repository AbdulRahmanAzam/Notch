//! Keeps everything in one JSON file, the same one the first version of Notch used.
//! Saves are atomic, and an unreadable file is set aside, never overwritten.

use crate::{json::{quote, Json}, model::*, parse, sys};
use std::{fmt::Write as _, fs, io, io::Write as _, path::{Path, PathBuf}};

pub struct Store {
    pub folder: PathBuf,
}

impl Store {
    pub fn file(&self) -> PathBuf { self.folder.join("state.json") }
    fn backup(&self) -> PathBuf { self.folder.join("state.json.bak") }

    pub fn load(&self) -> io::Result<State> {
        fs::create_dir_all(&self.folder)?;
        let file = self.file();
        if !file.exists() {
            return Ok(read(&self.backup())?.unwrap_or_default());
        }
        if let Some(s) = read(&file)? {
            return Ok(s);
        }
        let (now, mut n) = (sys::now(), 0);
        let aside = loop {
            let p = self.folder.join(format!("state.unreadable-{}-{n}.json", now / SECOND));
            if !p.exists() { break p }
            n += 1;
        };
        fs::rename(&file, aside)?;
        Ok(read(&self.backup())?.unwrap_or_default())
    }

    pub fn save(&self, s: &State) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let temp = self.folder.join("state.json.tmp");
        let mut f = fs::File::create(&temp)?;
        f.write_all(write(s).as_bytes())?;
        f.sync_all()?;
        drop(f);
        if self.file().exists() { sys::replace_file(&self.file(), &temp, &self.backup()) } else { fs::rename(temp, self.file()) }
    }
}

/// None when the file is missing or its content is bad. A locked or denied file is an error, or we would start empty.
fn read(path: &Path) -> io::Result<Option<State>> {
    match fs::read(path) {
        Ok(b) => Ok(std::str::from_utf8(&b).ok().and_then(|s| Json::parse(s.trim_start_matches('\u{feff}'))).and_then(|j| state(&j))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn new_id() -> u128 { sys::random() & !(0xF << 76) & !(0x3 << 62) | 4 << 76 | 2 << 62 }

// ---- reading ------------------------------------------------------------------------------------------------------

// Each reader takes the value to fill in, and gives None when the file holds something of another kind.
fn text(j: &Json, k: &str, to: &mut String) -> Option<()> { match j.get(k) { None => {} Some(Json::Str(s)) => *to = s.clone(), _ => return None } Some(()) }
fn flag(j: &Json, k: &str, to: &mut bool) -> Option<()> { match j.get(k) { None => {} Some(Json::Bool(b)) => *to = *b, _ => return None } Some(()) }
fn number(j: &Json, k: &str) -> Option<Option<f64>> { match j.get(k) { None => Some(None), Some(Json::Num(n)) => Some(Some(*n)), _ => None } }
fn moment(j: &Json, k: &str) -> Option<Option<Time>> { match j.get(k) { None => Some(None), Some(Json::Str(s)) => read_time(s).map(Some), _ => None } }

fn state(j: &Json) -> Option<State> {
    let Json::Map(_) = j else { return None };
    let mut s = State::default();
    for (key, list) in [("Open", &mut s.open), ("Done", &mut s.done)] {
        match j.get(key) { None => {} Some(Json::List(v)) => for t in v { list.push(task(t)?) }, _ => return None }
    }
    match j.get("FocusByDay") {
        None => {}
        Some(Json::Map(m)) => for (k, v) in m { let Json::Num(n) = v else { return None }; s.focus.insert(k.clone(), *n); },
        _ => return None,
    }
    flag(j, "Paused", &mut s.paused)?;
    if let Some(c) = j.get("Settings") {
        let Json::Map(_) = c else { return None };
        let o = &mut s.settings;
        text(c, "Accent", &mut o.accent)?;
        text(c, "Size", &mut o.size)?;
        flag(c, "Border", &mut o.border)?;
        flag(c, "Sounds", &mut o.sounds)?;
        flag(c, "HideInFullScreen", &mut o.hide_full_screen)?;
        flag(c, "HideFromCapture", &mut o.hide_capture)?;
        flag(c, "ShowOnAllScreens", &mut o.all_screens)?;
        flag(c, "FollowActiveWindow", &mut o.follow)?;
        flag(c, "StartWithWindows", &mut o.start_with_windows)?;
        text(c, "ClaudeModel", &mut o.model)?;
        text(c, "ClaudeEffort", &mut o.effort)?;
        text(c, "ClaudeMode", &mut o.mode)?;
        text(c, "ClaudeFolder", &mut o.folder)?;
        text(c, "ClaudeAccount", &mut o.account)?;
        if let Some(n) = number(c, "HotkeyModifiers")? { o.key_mods = n as u32 & 15 }
        if let Some(n) = number(c, "HotkeyKey")? { o.key = n as u32 }
    }
    Some(s)
}

fn task(j: &Json) -> Option<Task> {
    let Json::Map(_) = j else { return None };
    let (mut t, mut id, mut link) = (Task::default(), String::new(), String::new());
    text(j, "Id", &mut id)?;
    t.id = if id.is_empty() { new_id() } else { u128::from_str_radix(&id.replace('-', ""), 16).ok()? };
    text(j, "Title", &mut t.title)?;
    text(j, "Link", &mut link)?;
    t.link = parse::normalize_link(&link);
    t.planned = number(j, "PlannedSeconds")?.map(|n| n as i32);
    t.elapsed = number(j, "ElapsedSeconds")?.unwrap_or(0.0);
    t.created = moment(j, "CreatedAt")?.unwrap_or(0);
    t.done = moment(j, "DoneAt")?;
    flag(j, "TimeUpAnnounced", &mut t.announced)?;
    Some(t)
}

/// 2026-12-23T10:00:00.1234567+05:00
pub fn read_time(s: &str) -> Option<Time> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let mut t = day_number(n(0..4)?, n(5..7)?, n(8..10)?) * DAY + (n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?) * SECOND;
    let mut rest = s.get(19..)?;
    if let Some(f) = rest.strip_prefix('.') {
        let len = f.bytes().take_while(u8::is_ascii_digit).count();
        t += format!("{:0<7.7}", &f[..len]).parse::<i64>().ok()?;
        rest = &f[len..];
    }
    if rest.is_empty() || rest == "Z" { return Some(t) }
    let sign = match rest.as_bytes()[0] { b'+' => 1, b'-' => -1, _ => return None };
    let (h, m) = rest[1..].split_once(':')?;
    Some(t - sign * (h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?) * 60 * SECOND)
}

// ---- writing ------------------------------------------------------------------------------------------------------

fn write_time(t: Time) -> String {
    let offset = sys::local_offset(t);
    let l = t + offset;
    let ((y, m, d), s, o) = (civil(l.div_euclid(DAY)), l.rem_euclid(DAY), offset / SECOND / 60);
    format!("\"{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:07}{}{:02}:{:02}\"", s / SECOND / 3600, s / SECOND / 60 % 60, s / SECOND % 60, s % SECOND, if o < 0 { '-' } else { '+' }, o.abs() / 60, o.abs() % 60)
}

fn write(s: &State) -> String {
    let mut o = String::from("{\n  \"Version\": 1");
    for (name, list) in [("Open", &s.open), ("Done", &s.done)] {
        let _ = write!(o, ",\n  \"{name}\": [");
        for (i, t) in list.iter().enumerate() {
            let h = format!("{:032x}", t.id);
            let _ = write!(o, "{}\n    {{ \"Id\": \"{}-{}-{}-{}-{}\", \"Title\": {}, \"Link\": {}, \"PlannedSeconds\": {}, \"ElapsedSeconds\": {}, \"CreatedAt\": {}, \"DoneAt\": {}, \"TimeUpAnnounced\": {} }}",
                if i > 0 { "," } else { "" }, &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..], quote(&t.title),
                t.link.as_deref().map_or("null".into(), quote), t.planned.map_or("null".into(), |p| p.to_string()), t.elapsed,
                write_time(t.created), t.done.map_or("null".into(), write_time), t.announced);
        }
        o += if list.is_empty() { "]" } else { "\n  ]" };
    }
    o += ",\n  \"FocusByDay\": {";
    for (i, (k, v)) in s.focus.iter().enumerate() {
        let _ = write!(o, "{} {}: {v}", if i > 0 { "," } else { "" }, quote(k));
    }
    let c = &s.settings;
    let _ = write!(o, " }},\n  \"Paused\": {},\n  \"Settings\": {{ \"Accent\": {}, \"Size\": {}, \"Border\": {}, \"Sounds\": {}, \"HideInFullScreen\": {}, \"HideFromCapture\": {}, \"ShowOnAllScreens\": {}, \"FollowActiveWindow\": {}, \"StartWithWindows\": {}, \"HotkeyModifiers\": {}, \"HotkeyKey\": {}, \"ClaudeModel\": {}, \"ClaudeEffort\": {}, \"ClaudeMode\": {}, \"ClaudeFolder\": {}, \"ClaudeAccount\": {} }}\n}}\n",
        s.paused, quote(&c.accent), quote(&c.size), c.border, c.sounds, c.hide_full_screen, c.hide_capture, c.all_screens, c.follow, c.start_with_windows, c.key_mods, c.key, quote(&c.model), quote(&c.effort), quote(&c.mode), quote(&c.folder), quote(&c.account));
    o
}
