//! Hackathons, in the same file that Boba and the hack-clock mod for Claude Code use, so all of them show the same list.
//! Reading a page is done by that mod; countdowns are worked out here.

use crate::{app::APP_WAKE, claude::{command, object, once, string}, gfx::Kit, json::Json, model::*, parse, store::read_time, sys::*};
use std::{fs, io, io::Write, path::{Path, PathBuf}, sync::{mpsc::{channel, Receiver, Sender}, Arc}, thread::JoinHandle, time::SystemTime};

const HOUR: i64 = 3600 * SECOND;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase { Register, Submit, Starts, Missing, Submitted, Closed }

pub struct Hacks {
    home: PathBuf,
    /// Where the reader of a page and its browser keep their temporary files, some 20 MB.
    place: PathBuf,
    pub events: Vec<Json>,
    seen: Option<SystemTime>,
    /// The one that is open, by its id.
    pub view: Option<String>,
    pub page: usize,
    pub removing: bool,
    /// The id of the one whose page is being read.
    pub reading: Option<String>,
    /// The id of the one whose site turned us away, so that its page has to be copied by hand.
    pub blocked: Option<String>,
    pub note: String,
    pub bad: bool,
    pub note_lines: Vec<String>,
    pub title: Vec<String>,
    /// What is known about the open one: a label and its lines.
    pub facts: Vec<(&'static str, Vec<String>)>,
    /// Who reads the page, and all the programs that takes.
    thread: Option<JoinHandle<()>>,
    job: Option<Arc<Job>>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}
struct Done { id: String, name: String, ok: bool, message: String }

fn when(e: &Json, k: &str) -> Option<Time> { read_time(e.text(k)) }

/// Where a hackathon stands and the moment that counts, by the same rules as the mod.
pub fn phase(e: &Json, now: Time) -> (Phase, Option<Time>) {
    use Phase::*;
    if e.yes("isSubmitted") { return (Submitted, None) }
    let (reg, start, sub) = (when(e, "registrationDeadline"), when(e, "start"), when(e, "submissionDeadline"));
    if !e.yes("isRegistered") {
        match reg {
            Some(r) if now < r => return (Register, reg),
            Some(_) => return (Closed, None),
            None if start.is_none_or(|s| now < s) => return (Missing, None),
            None => {}
        }
    }
    if start.is_some_and(|s| now < s) { return (Starts, start) }
    match sub { None => (Missing, None), Some(s) if now < s => (Submit, sub), _ => (Closed, None) }
}

pub fn urgent(p: Phase, at: Option<Time>, now: Time) -> bool { matches!(p, Phase::Register | Phase::Submit) && at.is_some_and(|a| a - now < 6 * HOUR) }

/// 3D 4H, or a running clock on the last day.
fn span(t: i64) -> String {
    let s = t.max(0) / SECOND;
    if s >= 86_400 { format!("{}D {}H", s / 86_400, s / 3600 % 24) } else { format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// 6 Dec, 10:00 AM in local time.
fn date(t: Time) -> String {
    let l = t + local_offset(t);
    let ((_, m, d), s) = (civil(l.div_euclid(DAY)), l.rem_euclid(DAY) / SECOND);
    let h = s / 3600;
    format!("{d} {}, {}:{:02} {}", MONTHS[m as usize - 1], (h + 11) % 12 + 1, s / 60 % 60, if h < 12 { "AM" } else { "PM" })
}

/// Pixel letters only.
pub fn countdown(e: &Json, now: Time) -> String {
    match phase(e, now) {
        (Phase::Register, Some(a)) => format!("REGISTER {}", span(a - now)),
        (Phase::Submit, Some(a)) => format!("SUBMIT {}", span(a - now)),
        (Phase::Starts, Some(a)) => format!("STARTS {}", span(a - now)),
        (Phase::Submitted, _) => "SUBMITTED".into(),
        (Phase::Missing, _) => "NO DATES".into(),
        _ => "CLOSED".into(),
    }
}

/// How far through the current stretch, 0 to 1.
pub fn progress(e: &Json, now: Time) -> Option<f32> {
    let (p, at) = phase(e, now);
    if p == Phase::Submitted { return Some(1.0) }
    let (at, added) = (at?, when(e, "addedAt").unwrap_or(now));
    let from = match p { Phase::Register => added, Phase::Starts => when(e, "registrationDeadline").unwrap_or(added).min(added), _ => when(e, "start").unwrap_or(added) };
    let from = if from < at && from <= now { from } else { now.min(at - DAY) };
    Some(((now - from) as f32 / (at - from).max(1) as f32).clamp(0.0, 1.0))
}

/// The page that matters now. Only web addresses: the file is filled in from other people's pages.
pub fn link(e: &Json, now: Time) -> Option<String> {
    let l = e.get("links").unwrap_or(&Json::Null);
    let s = match phase(e, now).0 { Phase::Register => l.text("registration"), Phase::Submit => l.text("submission"), _ => "" };
    parse::normalize_link(s).or_else(|| parse::normalize_link(e.text("url")))
}
pub fn community(e: &Json) -> Option<String> { parse::normalize_link(e.get("details")?.text("community")) }

fn no_dates(e: &Json) -> bool { ["registrationDeadline", "start", "submissionDeadline"].iter().all(|k| e.text(k).is_empty()) }

impl Hacks {
    pub fn new(home: PathBuf, place: PathBuf) -> Hacks {
        let (tx, rx) = channel();
        Hacks { home, place, events: vec![], seen: None, view: None, page: 0, removing: false, reading: None, blocked: None, note: String::new(), bad: false, note_lines: vec![], title: vec![], facts: vec![], thread: None, job: None, tx, rx }
    }

    fn file(&self) -> PathBuf { self.home.join(r".hackclock\hackathons.json") }

    fn read(&self) -> io::Result<Vec<Json>> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "the list of hackathons can't be read");
        match fs::read_to_string(self.file()) {
            Ok(s) => match Json::parse(s.trim_start_matches('\u{feff}')).ok_or_else(bad)?.get("events") { Some(Json::List(v)) => Ok(v.clone()), _ => Err(bad()) },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    /// Picks up what Boba or the mod changed. True when something did.
    pub fn look(&mut self) -> bool {
        let at = fs::metadata(self.file()).and_then(|m| m.modified()).ok();
        if at == self.seen { return false }
        // Caught halfway through being written, it is read again next time.
        let Ok(v) = self.read() else { return false };
        (self.events, self.seen) = (v, at);
        if self.view.as_ref().is_some_and(|id| !self.events.iter().any(|e| e.text("id") == id)) { self.view = None }
        true
    }

    /// Changes the newest list there is, never one that could not be read.
    fn edit(&mut self, change: impl FnOnce(&mut Vec<Json>)) -> bool {
        let saved = self.read().and_then(|mut v| {
            change(&mut v);
            let file = self.file();
            fs::create_dir_all(file.parent().unwrap_or(Path::new("")))?;
            let mut s = String::new();
            object([("version", Json::Num(1.0)), ("events", Json::List(v))]).write(&mut s, Some(0));
            s.push('\n');
            let temp = file.with_extension("notch-tmp");
            let mut f = fs::File::create(&temp)?;
            f.write_all(s.as_bytes())?;
            f.sync_all()?; // or a power cut could leave an empty list
            drop(f);
            fs::rename(&temp, &file)
        });
        if let Err(e) = &saved { self.tell(&format!("Could not save: {e}"), true) }
        self.look();
        saved.is_ok()
    }

    fn change(&mut self, id: &str, key: &str, to: Json) -> bool { self.edit(|v| for e in v.iter_mut().filter(|e| e.text("id") == id) { e.set(key, to.clone()) }) }

    pub fn tell(&mut self, s: &str, bad: bool) { (self.note, self.bad) = (s.into(), bad) }

    /// The nearest deadline first.
    pub fn ranked(&self, now: Time) -> Vec<&Json> {
        let mut v: Vec<_> = self.events.iter().map(|e| { let (p, at) = phase(e, now); (match p { Phase::Register | Phase::Submit => 0, p => p as i32 }, at.unwrap_or(0), e) }).collect();
        v.sort_by_key(|x| (x.0, x.1));
        v.into_iter().map(|x| x.2).collect()
    }

    pub fn open(&self) -> Option<&Json> { let id = self.view.as_ref()?; self.events.iter().find(|e| e.text("id") == id) }

    // ---- changing ---------------------------------------------------------------------------------------------------

    /// Takes "My hackathon https://..." and saves it at once. The page is read afterwards. False if there is no link in it.
    pub fn add(&mut self, typed: &str, account: &Path, ear: H) -> bool {
        let Some((name, link)) = parse::parse_link(typed) else { self.tell("Type a name and paste its link, like: AI Cup https://aicup.com", true); return false };
        self.look();
        if let Some(old) = self.events.iter().find(|e| parse::normalize_link(e.text("url")).as_ref() == Some(&link)) {
            let (id, empty) = (old.text("id").to_string(), no_dates(old));
            if !name.is_empty() && !self.change(&id, "name", string(&name)) { return false }
            self.tell("This one was already on your list.", false);
            if empty { self.fetch(&id, false, account, ear) }
            return true;
        }
        let id = format!("notch-{:012x}", random() >> 80);
        let shown = if name.is_empty() { parse::site_name(&link).to_string() } else { name.clone() };
        let null = || Json::Null;
        let mut e = object([
            ("id", string(&id)), ("name", string(&shown)), ("url", string(&link)), ("timezone", null()), ("utcOffset", null()), ("registrationDeadline", null()), ("start", null()), ("submissionDeadline", null()),
            ("links", object([("registration", null()), ("submission", null())])), ("isRegistered", Json::Bool(false)), ("isSubmitted", Json::Bool(false)), ("isConfirmed", Json::Bool(false)), ("ambiguous", Json::List(vec![])),
            ("details", object([("mode", null()), ("location", null()), ("prize", null()), ("teamSize", null()), ("theme", null()), ("community", null()), ("notes", null())])), ("extra", Json::List(vec![])),
            ("addedAt", string(&utc(now()))),
        ]);
        // On a page with several competitions, the name says which one is meant.
        if !name.is_empty() { e.set("focus", string(&name)) }
        if !self.edit(|v| v.push(e)) { return false }
        self.fetch(&id, false, account, ear);
        true
    }

    /// Has the mod read the page, or the copy of it on the clipboard, and fill in dates, prize and the rest. One small
    /// Claude Haiku request.
    pub fn fetch(&mut self, id: &str, copied: bool, account: &Path, ear: H) {
        if self.reading.is_some() { return self.tell("Still reading the last page. Press READ PAGE on this one afterwards.", false) }
        let Some(e) = self.events.iter().find(|e| e.text("id") == id) else { return };
        let (url, focus) = (e.text("url").to_string(), e.text("focus").to_string());
        let name = own_name(e);
        let Some(plugin) = plugin() else { return self.tell("Saved. The dates can't be read, because the hack-clock mod for Claude Code was not found.", true) };
        self.reading = Some(id.into());
        self.tell(if copied { "Claude is reading what you copied…" } else { "Saved. Claude is reading the page for the dates…" }, false);
        let verb = if copied { "paste" } else { "add" };
        let (tx, ear, account, home, place, id) = (self.tx.clone(), ear as usize, account.to_path_buf(), self.home.clone(), self.place.clone(), id.to_string());
        let job = Arc::new(Job::new());
        self.job = Some(job.clone());
        let thread = std::thread::Builder::new().spawn(move || {
            let run = |focus: &str| {
                let mut c = command(&account);
                // A separate copy for trying things out has its own list, but the same sign-in.
                let real = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
                if home != real {
                    c.env("USERPROFILE", &home);
                    if account.as_os_str().is_empty() { c.env("CLAUDE_CONFIG_DIR", real.join(".claude")); }
                }
                c.args(["-p", format!("/hack {verb} {url} {focus}").trim(), "--plugin-dir"]).arg(&plugin).current_dir(&home);
                // Only that mod: everything else you have added to Claude Code would start too, and use memory for nothing.
                c.args(["--setting-sources", "", "--strict-mcp-config", "--no-session-persistence"]);
                // Stopped halfway, it can't clear up after itself.
                if fs::create_dir_all(&place).is_ok() { c.env("TEMP", &place).env("TMP", &place); }
                let said = once(c, &job);
                clear_away(&place);
                match said {
                    Ok((well, s)) => {
                        let s = s.trim_start_matches("hack-clock:").trim().to_string();
                        (well && (s.contains("Saved") || s.contains("Already saved")), s)
                    }
                    Err(e) => (false, e),
                }
            };
            let (mut ok, mut message) = run(&focus);
            if !ok && !focus.is_empty() && message.contains("Nothing on that page matches") {
                // Then it was just your own name for it.
                if Hacks::new(home.clone(), place.clone()).change(&id, "focus", Json::Null) { (ok, message) = run("") }
            }
            let _ = tx.send(Done { id, name, ok, message });
            unsafe { PostMessageW(ear as H, APP_WAKE, 0, 0) };
        });
        match thread {
            Ok(t) => self.thread = Some(t),
            Err(e) => { (self.reading, self.job) = (None, None); self.tell(&format!("Saved, but the page was not read. {e}"), true) }
        }
    }

    /// The notch is ending. Waits until nothing is being read any more.
    pub fn quit(&mut self) {
        if let Some(j) = self.job.take() { j.end() }
        if let Some(t) = self.thread.take() { wait_for(&t, 5_000); }
    }

    /// Takes in a page that has been read. True when there was one.
    pub fn hear(&mut self) -> bool {
        let Ok(d) = self.rx.try_recv() else { return false };
        (self.reading, self.blocked, self.job) = (None, None, None);
        self.look();
        // The page has its own name for it. Yours stays.
        if d.ok && !d.name.is_empty() && !self.change(&d.id, "name", string(&d.name)) { return true }
        let empty = self.events.iter().find(|e| e.text("id") == d.id).is_some_and(no_dates);
        if !d.ok && d.message.contains("/hack paste") {
            self.tell("Saved, but this site does not let programs read it. Press OPEN PAGE, press Ctrl+A and Ctrl+C there, come back and press USE COPIED.", true);
            if self.view.is_none() { self.view = Some(d.id.clone()) }
            self.blocked = Some(d.id);
        }
        else { let (s, bad) = outcome(d.ok, empty, &d.message); self.tell(&s, bad) }
        true
    }

    pub fn toggle(&mut self, key: &str) {
        let Some((id, on)) = self.open().map(|e| (e.text("id").to_string(), e.yes(key))) else { return };
        self.change(&id, key, Json::Bool(!on));
    }

    /// The first press only asks.
    pub fn remove(&mut self) {
        if !std::mem::replace(&mut self.removing, true) { return }
        let Some(id) = self.view.clone() else { return };
        if self.edit(|v| v.retain(|e| e.text("id") != id)) { self.close(); self.tell("Removed.", false) }
    }

    pub fn close(&mut self) { (self.view, self.removing) = (None, false); self.tell("", false) }

    /// The start of a message to Claude about the open one.
    pub fn about(&self) -> Option<String> {
        let e = self.open()?;
        let by = when(e, "submissionDeadline").map(|t| format!(", submit by {}", date(t))).unwrap_or_default();
        Some(format!("About the hackathon \"{}\" ({}{by}): ", e.text("name"), e.text("url")))
    }

    pub fn can_read(&self) -> bool { self.open().is_some_and(no_dates) && self.reading.is_none() && !self.can_paste() }
    pub fn can_paste(&self) -> bool { self.blocked.is_some() && self.blocked == self.view && self.reading.is_none() }

    // ---- showing ----------------------------------------------------------------------------------------------------

    pub fn lay(&mut self, kit: &mut Kit, scale: f32, width: f32) {
        self.note_lines = if self.note.is_empty() { vec![] } else { kit.wrap(&self.note, 11.5, false, scale, width - 20.0) };
        (self.title, self.facts) = (vec![], vec![]);
        let Some(e) = self.open().cloned() else { return };
        self.title = kit.wrap(e.text("name"), 15.0, true, scale, width - 40.0);
        let d = e.get("details").unwrap_or(&Json::Null);
        let place = [d.text("mode"), d.text("location")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let day = |k| when(&e, k).map(date).unwrap_or_default();
        let mut facts = vec![("REGISTER", day("registrationDeadline")), ("STARTS", day("start")), ("SUBMIT", day("submissionDeadline")), ("PRIZE", d.text("prize").into()), ("TEAM", d.text("teamSize").into()), ("WHERE", place), ("THEME", d.text("theme").into()), ("NOTES", d.text("notes").into())];
        for x in e.list("extra") { facts.push(("MORE", format!("{}: {}", x.text("label"), x.text("value")))) }
        facts.push(("PAGE", parse::site_name(e.text("url")).into()));
        self.facts = facts.into_iter().filter(|f| !f.1.is_empty()).map(|(k, v)| (k, v.split('\n').flat_map(|l| kit.wrap(l, 12.5, false, scale, width - 100.0)).collect())).collect();
    }

    /// Takes the last line of whatever is longest. False if everything is down to one line.
    pub fn shorten(&mut self) -> bool {
        let all = self.facts.iter_mut().map(|f| &mut f.1).chain([&mut self.title, &mut self.note_lines]);
        let Some(v) = all.max_by_key(|v| v.len()).filter(|v| v.len() > 1) else { return false };
        v.pop();
        if let Some(l) = v.last_mut().filter(|l| !l.ends_with('…')) { l.push('…') }
        true
    }
}

/// What to tell after a page was read, from what the mod said and whether there are dates now. True for bad news.
pub fn outcome(ok: bool, empty: bool, said: &str) -> (String, bool) {
    // First comes "Saved ...", then what went wrong if anything did, and then what to do in the mod's own panel.
    let wrong = said.lines().skip(1).find(|l| !l.starts_with("Enter or check") && !l.starts_with("Confirm the dates")).unwrap_or("").trim();
    match (ok, empty) {
        (false, _) => (format!("Saved, but the page was not read. {}", said.lines().next().unwrap_or("")), true),
        (_, false) => ("Done. The page has been read.".into(), false),
        _ if wrong.contains("gave no answer") => ("Saved, but Claude gave no answer. Your usage limit may be reached. Open it here later and press READ PAGE.".into(), true),
        _ if !wrong.is_empty() => (format!("Saved, but the page was not read. {wrong}"), true),
        _ => ("Saved, but the page names no dates.".into(), true),
    }
}

/// Removes a folder of temporary files. Programs that have just ended may hold on to some of them for a moment.
pub fn clear_away(folder: &Path) {
    for _ in 0..30 {
        if fs::remove_dir_all(folder).is_ok() || !folder.exists() { return }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn utc(t: Time) -> String {
    let ((y, m, d), s) = (civil(t.div_euclid(DAY)), t.rem_euclid(DAY) / SECOND);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", s / 3600, s / 60 % 60, s % 60)
}

/// The name you gave it. Nothing if it is only called after its site, because then the page may name it.
pub fn own_name(e: &Json) -> String {
    let name = e.text("name");
    if name == parse::site_name(e.text("url")) { String::new() } else { name.into() }
}

/// The hack-clock mod, from whichever Claude Code profile has it. The installed copy can be older than its source, and
/// then does not know about names, so the source goes first.
fn plugin() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let is = |p: &PathBuf| p.join(".claude-plugin").is_dir();
    let mut profiles: Vec<PathBuf> = fs::read_dir(&home).ok()?.flatten().filter(|d| d.file_name().to_string_lossy().starts_with(".claude")).map(|d| d.path()).filter(|p| p.is_dir()).collect();
    profiles.sort();
    profiles.iter().find_map(|p| {
        let list = fs::read_to_string(p.join(r"plugins\installed_plugins.json")).ok().and_then(|s| Json::parse(&s));
        let installed = list.as_ref().and_then(|j| j.get("plugins")).map_or(&[][..], |j| j.list("hack-clock@azam-local"));
        Some(p.join(r"local-marketplace\plugins\hack-clock")).filter(is).or_else(|| installed.iter().map(|e| PathBuf::from(e.text("installPath"))).find(is))
    })
}
