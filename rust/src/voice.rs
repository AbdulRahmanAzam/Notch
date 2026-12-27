//! Talking to Claude with Claude Code's own voice dictation.
//!
//! Dictation (/voice) belongs to Claude Code's terminal screen, so a second, unmodified Claude Code runs in a terminal
//! nobody sees. We hold its Space key down while you talk and read the words from its message line. It is never sent
//! anything: the words go into the notch's message box. Sign-in, microphone and transcription are Claude Code's own.
//! It is started for one dictation and ends right after it.

use crate::{claude, hacks::clear_away, json::Json, sys::*};
use std::{collections::HashMap, ffi::OsString, os::windows::ffi::OsStrExt, path::{Path, PathBuf}, ptr::null_mut, sync::mpsc::*, thread::JoinHandle, time::{Duration, Instant}};

/// The microphone never stays on longer than this without a new word.
const SILENCE: Duration = Duration::from_secs(60);
/// How often the key is pressed while it is held. Claude Code takes a fifth of a second without it for letting go.
const PULSE: Duration = Duration::from_millis(40);
/// The size of the terminal: wide, so that a message rarely takes a second row.
const WIDE: usize = 1000;
const HIGH: usize = 40;
/// Only what dictation needs, so that it starts quickly and stays small.
const FLAGS: &str = r#"--safe-mode --ax-screen-reader --permission-mode manual --tools "" --no-chrome --disable-slash-commands --strict-mcp-config --setting-sources """#;
const SETTINGS: &str = r#"{"voice":{"enabled":true,"mode":"hold","autoSubmit":false},"remoteControlAtStartup":false,"prefersReducedMotion":true}"#;
const NO_FOLDER: &str = "Run claude once in a folder you trust, then try again.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State { Off, Opening, Listening, Finishing }

#[derive(Debug, PartialEq)]
pub enum Heard { Listening, Words(String), Done(String), Failed(String) }

enum In { Bytes(Vec<u8>), Closed, Finish, End }

pub struct Voice {
    pub state: State,
    /// What went wrong the last time.
    pub note: String,
    pub since: f64,
    /// Talking for as long as the notch's own Space key is held.
    pub held: bool,
    /// The text box the words go into, and what stands before them, what was selected there and what comes after them.
    pub into: H,
    pub around: (String, String, String),
    to: Option<Sender<In>>,
    /// This dictation, and earlier ones that are still leaving.
    threads: Vec<JoinHandle<()>>,
    /// Where the hidden Claude Codes keep their temporary files, each in a folder of its own that goes when it does.
    place: PathBuf,
    count: u32,
    tx: Sender<(u32, Heard)>,
    rx: Receiver<(u32, Heard)>,
}

impl Voice {
    pub fn new(place: PathBuf) -> Voice {
        let _ = std::fs::remove_dir_all(&place); // from a time when we were ended while you talked
        let (tx, rx) = channel();
        Voice { state: State::Off, note: String::new(), since: 0.0, held: false, into: null_mut(), around: Default::default(), to: None, threads: vec![], place, count: 0, tx, rx }
    }

    pub fn on(&self) -> bool { self.state != State::Off }

    pub fn start(&mut self, config: &claude::Config, home: &Path, ear: H, t: f64) {
        self.let_go();
        self.note.clear();
        self.count += 1;
        let (to, from) = channel();
        let (number, tx, ear, own, account, home, place) = (self.count, self.tx.clone(), ear as usize, to.clone(), config.account.clone(), home.to_path_buf(), self.place.join(self.count.to_string()));
        let thread = std::thread::Builder::new().spawn(move || {
            let say = |e| { let _ = tx.send((number, e)); unsafe { PostMessageW(ear as H, crate::app::APP_WAKE, 0, 0) }; };
            let Some(folder) = trusted(&account, &home) else { return say(Heard::Failed(NO_FOLDER.into())) };
            match open(&account, &folder, &language(&account, &home), &place) {
                Ok(p) => listen(p, own, from, &say),
                Err(e) => say(Heard::Failed(format!("Claude Code did not start for voice: {e}"))),
            }
            clear_away(&place);
            if let Some(all) = place.parent() { let _ = std::fs::remove_dir(all); } // unless there is another one in it
        });
        match thread {
            Ok(h) => {
                self.threads.retain(|t| !t.is_finished());
                self.threads.push(h);
                (self.to, self.state, self.since) = (Some(to), State::Opening, t);
            }
            Err(e) => self.note = format!("Voice could not start: {e}"),
        }
    }

    fn tell(&self, i: In) { if let Some(to) = &self.to { let _ = to.send(i); } }

    /// Lets go of the key. The last words still come.
    pub fn finish(&mut self) {
        match self.state {
            State::Opening => { self.let_go(); self.note = "Too quick. Wait for “Listening”, then speak.".into() }
            State::Listening => { self.tell(In::Finish); self.state = State::Finishing }
            _ => {}
        }
    }

    /// Microphone off, and the words are not wanted. The hidden Claude Code leaves by itself.
    pub fn let_go(&mut self) {
        self.tell(In::End);
        (self.to, self.state, self.held) = (None, State::Off, false);
    }

    /// Lets go and waits until it has left.
    pub fn quit(&mut self) {
        self.let_go();
        for t in self.threads.drain(..) { wait_for(&t, 8_000); }
    }

    /// The next piece of news from the dictation that is going on now.
    pub fn hear(&mut self) -> Option<Heard> {
        while let Ok((number, e)) = self.rx.try_recv() {
            if number != self.count || !self.on() { continue } // from one that was let go
            match &e {
                Heard::Listening => if self.state == State::Opening { self.state = State::Listening },
                Heard::Words(_) => {}
                Heard::Done(_) => self.let_go(),
                Heard::Failed(s) => { self.let_go(); self.note = s.clone() }
            }
            return Some(e);
        }
        None
    }
}

/// Reads a file that Claude Code may be writing at this very moment.
fn read(file: &Path) -> Option<Json> {
    for wait in [40, 80, 160, 0] {
        match std::fs::read_to_string(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Ok(s) => if let Some(j) = Json::parse(s.trim_start_matches('\u{feff}')) { return Some(j) },
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(wait));
    }
    None
}

/// Where Claude Code keeps what it knows about an account.
fn config_file(account: &Path, home: &Path, name: &str, usual: &str) -> PathBuf { if account.as_os_str().is_empty() { home.join(usual) } else { account.join(name) } }

/// A folder this account has already said yes to in Claude Code, so there is no question to answer on anybody's behalf.
/// Nothing is done in it. It is the one with the least in it, because Claude Code keeps a list of all files in memory.
pub fn trusted(account: &Path, home: &Path) -> Option<PathBuf> {
    let j = read(&config_file(account, home, ".claude.json", ".claude.json"))?;
    let Some(Json::Map(all)) = j.get("projects") else { return None };
    let below = |f: &str| f.replace('/', "\\").to_lowercase().starts_with(&(home.to_string_lossy().trim_end_matches('\\').to_lowercase() + "\\"));
    let yes = |near: bool| all.iter().filter(move |(f, p)| p.yes("hasTrustDialogAccepted") && below(f) == near).map(|(f, _)| PathBuf::from(f.replace('/', "\\"))).filter(|f| f.is_dir());
    // Folders elsewhere may be on a drive that is slow or gone.
    yes(true).min_by_key(|f| size(f)).or_else(|| yes(false).next())
}

/// How much there is in a folder, counted only as far as it takes to tell small from large.
fn size(folder: &Path) -> usize {
    let (mut n, mut todo) = (0, vec![folder.to_path_buf()]);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            n += 1;
            if n == 200 { return n }
            if e.file_type().is_ok_and(|t| t.is_dir()) { todo.push(e.path()) }
        }
    }
    n
}

/// The language you chose in Claude Code, which goes for dictation too. Ours does not read your settings otherwise.
fn language(account: &Path, home: &Path) -> String {
    let l = read(&config_file(account, home, "settings.json", r".claude\settings.json")).map(|j| j.text("language").to_string()).unwrap_or_default();
    if l.chars().all(|c| c.is_alphanumeric() || " -_()".contains(c)) { l } else { String::new() }
}

// ---- the terminal nobody sees -------------------------------------------------------------------------------------------

struct Terminal { console: H, process: H, input: H, output: H, job: Job }
unsafe impl Send for Terminal {}

impl Terminal {
    /// Whether the program in it has ended, or does so in time. The terminal itself stays open.
    fn gone(&self, ms: u32) -> bool { unsafe { WaitForSingleObject(self.process, ms) == 0 } }

    fn press(&self, keys: &str) -> bool {
        let mut n = 0;
        unsafe { WriteFile(self.input, keys.as_ptr(), keys.len() as u32, &mut n, null_mut()) != 0 }
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        // Ctrl+C ends a recording at once, then clears the line, then leaves. That way it clears up after itself, which
        // takes a second or two. If it does not go by itself, it is made to.
        let gone = (0..11).any(|i| { self.press("\x03"); self.gone(if i < 3 { 60 } else { 500 }) });
        unsafe {
            if !gone { self.job.end(); self.gone(1_000); }
            CloseHandle(self.input);
            ClosePseudoConsole(self.console);
            CloseHandle(self.process);
        }
    }
}

fn open(account: &Path, folder: &Path, language: &str, place: &Path) -> std::io::Result<Terminal> {
    std::fs::create_dir_all(place)?;
    let mut c = claude::command(account);
    // It lives for seconds: no time to update itself, and nothing in it is worth keeping. Its title says when it is ready.
    c.env("DISABLE_AUTOUPDATER", "1").env("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1").env("CLAUDE_CODE_TMPDIR", place).env_remove("CLAUDE_CODE_DISABLE_TERMINAL_TITLE");
    let mut env: HashMap<OsString, OsString> = std::env::vars_os().collect();
    for (k, v) in c.get_envs() {
        env.retain(|have, _| !have.eq_ignore_ascii_case(k));
        if let Some(v) = v { env.insert(k.into(), v.into()); }
    }
    let mut block: Vec<u16> = vec![];
    for (k, v) in &env { block.extend(k.encode_wide().chain([b'=' as u16]).chain(v.encode_wide()).chain([0])) }
    block.push(0);
    let (mut settings, mut json) = (Json::parse(SETTINGS).unwrap_or(Json::Null), String::new());
    if !language.is_empty() { settings.set("language", claude::string(language)) }
    settings.write(&mut json, None);
    let line = format!("\"{}\" {FLAGS} --settings \"{}\"", c.get_program().to_string_lossy(), json.replace('"', "\\\""));
    unsafe {
        let fail = std::io::Error::last_os_error;
        let (mut from_us, mut input, mut output, mut to_us) = (null_mut(), null_mut(), null_mut(), null_mut());
        if CreatePipe(&mut from_us, &mut input, null_mut(), 0) == 0 { return Err(fail()) }
        if CreatePipe(&mut output, &mut to_us, null_mut(), 0) == 0 { let e = fail(); CloseHandle(from_us); CloseHandle(input); return Err(e) }
        let mut console = null_mut();
        let bad = CreatePseudoConsole(WIDE as u32 | (HIGH as u32) << 16, from_us, to_us, 0, &mut console);
        CloseHandle(from_us);
        CloseHandle(to_us);
        if bad != 0 { CloseHandle(input); CloseHandle(output); return Err(std::io::Error::from_raw_os_error(bad)) }
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
        let mut room = vec![0usize; size.div_ceil(8)];
        let list = room.as_mut_ptr() as H;
        let mut start = STARTUPINFOEX { size: std::mem::size_of::<STARTUPINFOEX>() as u32, flags: 0x100, list, ..std::mem::zeroed() };
        let mut p: PROCESS = std::mem::zeroed();
        let listed = InitializeProcThreadAttributeList(list, 1, 0, &mut size) != 0;
        let ok = listed
            && UpdateProcThreadAttribute(list, 0, 0x20016, console, 8, null_mut(), null_mut()) != 0 // the console it belongs to
            && CreateProcessW(std::ptr::null(), wide(&line).as_mut_ptr(), null_mut(), null_mut(), 0, 0x8_0400, block.as_ptr(), wide(&folder.to_string_lossy()).as_ptr(), &mut start, &mut p) != 0;
        let e = fail();
        if listed { DeleteProcThreadAttributeList(list) }
        if !ok {
            CloseHandle(input);
            CloseHandle(output); // older versions of Windows wait for this one
            ClosePseudoConsole(console);
            return Err(e);
        }
        CloseHandle(p.thread);
        Ok(Terminal { console, process: p.process, input, output, job: Job::with(p.process) })
    }
}

/// What the terminal shows, as far as it takes to read text from it: the letters in every row, each with its column. Marks
/// that belong to a letter have the same column as the letter.
#[derive(Default)]
pub struct Screen { rows: Vec<Vec<(usize, char)>>, x: usize, y: usize, kept: (usize, usize), title: String, joined: bool, rest: Vec<u8> }

/// How many columns a letter takes: marks on Urdu letters and the glue in emoji none, emoji two.
fn width(c: char) -> usize {
    match c as u32 {
        0..=0x2FF => 1,
        _ if crate::gfx::clings(c) => 0,
        0x231A | 0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD | 0x25FE | 0x2614 | 0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA | 0x26AB | 0x26BD | 0x26BE | 0x26C4 | 0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2 | 0x26F3 | 0x26F5 | 0x26FA | 0x26FD => 2,
        0x2705 | 0x270A | 0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B | 0x2B1C | 0x2B50 | 0x2B55 | 0x1F300..=0x1FAFF => 2,
        _ => 1, // also half a flag
    }
}
/// Turns the sign before it into an emoji, which is wider.
const AS_EMOJI: char = '\u{FE0F}';

impl Screen {
    pub fn new() -> Screen { Screen { rows: vec![vec![]; HIGH], ..Default::default() } }

    pub fn take(&mut self, bytes: &[u8]) {
        self.rest.extend_from_slice(bytes);
        // The end of a letter may still be on its way.
        let whole = match std::str::from_utf8(&self.rest) { Err(e) if e.error_len().is_none() => e.valid_up_to(), _ => self.rest.len() };
        let s: Vec<char> = String::from_utf8_lossy(&self.rest[..whole]).chars().collect();
        let mut i = 0;
        while i < s.len() {
            let Some(n) = self.one(&s[i..]) else { break };
            i += n;
        }
        let mut left = s[i..].iter().collect::<String>().into_bytes();
        left.extend_from_slice(&self.rest[whole..]);
        self.rest = if left.len() < 1 << 16 { left } else { vec![] };
    }

    /// Deals with one letter or command and says how long it was, or nothing when its end is not here yet.
    fn one(&mut self, s: &[char]) -> Option<usize> {
        match s[0] {
            '\x1b' => match *s.get(1)? {
                '[' => {
                    let end = 2 + s[2..].iter().position(|c| ('@'..='~').contains(c))?;
                    let args: String = s[2..end].iter().collect();
                    if !args.starts_with(['?', '<', '>', '=']) { self.command(s[end], &args) }
                    return Some(end + 1);
                }
                ']' | 'P' | '_' | '^' => {
                    let at = 2 + s[2..].iter().position(|&c| c == '\x07' || c == '\x1b')?;
                    if s[1] == ']' && s[2..at].starts_with(&['0', ';']) { self.title = s[4..at].iter().collect() }
                    if s[at] == '\x07' { return Some(at + 1) }
                    s.get(at + 1)?;
                    return Some(at + 2);
                }
                '7' => self.kept = (self.x, self.y),
                '8' => (self.x, self.y) = self.kept,
                '(' | ')' => { s.get(2)?; return Some(3) }
                _ => {}
            },
            '\r' => self.x = 0,
            '\n' => self.down(),
            '\x08' => self.x = self.x.saturating_sub(1),
            '\t' => self.x = (self.x / 8 * 8 + 8).min(WIDE - 1),
            c if c < ' ' => {}
            c => self.put(c),
        }
        Some(if s[0] == '\x1b' { 2 } else { 1 })
    }

    fn put(&mut self, c: char) {
        // What follows the glue in 👨‍👩‍👧 is part of the same picture.
        let wide = if std::mem::replace(&mut self.joined, c == '\u{200D}') { 0 } else { width(c) };
        if self.x + wide > WIDE { self.x = 0; self.down() }
        let (from, to) = (self.at(self.x), self.at(self.x + wide));
        let row = &mut self.rows[self.y];
        if wide > 0 { row.splice(from..to, [(self.x, c)]); }
        else if let Some(&(x, _)) = from.checked_sub(1).and_then(|i| row.get(i)) {
            row.insert(from, (x, c));
            if c == AS_EMOJI && x + 1 == self.x { self.x += 1 }
        }
        self.x += wide;
    }

    /// Where in the row of the cursor a column starts.
    fn at(&self, x: usize) -> usize { self.rows[self.y].partition_point(|e| e.0 < x) }

    fn down(&mut self) {
        if self.y + 1 < HIGH { self.y += 1; return }
        self.rows.rotate_left(1);
        self.rows[HIGH - 1].clear();
    }

    fn command(&mut self, what: char, args: &str) {
        let v: Vec<usize> = args.split(';').map(|a| a.parse().unwrap_or(0)).collect();
        let n = v[0].clamp(1, WIDE);
        let (x, y) = (self.x.min(WIDE - 1), self.y);
        let (from, to) = (self.at(x), self.at(x + n));
        match what {
            'H' | 'f' => (self.y, self.x) = (n.min(HIGH) - 1, v.get(1).copied().unwrap_or(1).clamp(1, WIDE) - 1),
            'A' => self.y = y.saturating_sub(n),
            'B' => self.y = (y + n).min(HIGH - 1),
            'C' => self.x = (x + n).min(WIDE - 1),
            'D' => self.x = x.saturating_sub(n),
            'G' => self.x = n - 1,
            'd' => self.y = n.min(HIGH) - 1,
            'K' | 'J' => {
                match v[0] { 0 => self.rows[y].truncate(from), 1 => { let to = self.at(x + 1); self.rows[y].drain(..to); } _ => self.rows[y].clear() }
                if what == 'J' { for (i, r) in self.rows.iter_mut().enumerate() { if i != y && (v[0] > 1 || (i > y) == (v[0] == 0)) { r.clear() } } }
            }
            'X' => { self.rows[y].drain(from..to); }
            'P' => { self.rows[y].drain(from..to); self.rows[y][from..].iter_mut().for_each(|e| e.0 -= n) }
            '@' => { self.rows[y][from..].iter_mut().for_each(|e| e.0 += n); let end = self.at(WIDE); self.rows[y].truncate(end) }
            _ => {}
        }
    }

    /// The text in a row, up to a column.
    fn text(&self, y: usize, end: usize) -> String {
        let (mut s, mut at) = (String::new(), 0);
        for &(x, c) in self.rows[y].iter().take_while(|e| e.0 < end) {
            s.extend(std::iter::repeat_n(' ', x.saturating_sub(at)));
            s.push(c);
            at = at.max(x + if c == AS_EMOJI { 2 } else { width(c) });
        }
        s
    }

    /// Whether a row starts with such a sign and a blank. The blank may be one that does not break lines.
    fn starts(&self, y: usize, sign: impl Fn(char) -> bool) -> bool {
        let r = &self.rows[y];
        r.first().is_some_and(|e| e.0 == 0 && sign(e.1)) && r.get(1).is_none_or(|e| e.0 > 1 || e.1.is_whitespace())
    }

    /// Where the message line starts: the nearest row, from the cursor up, that starts with a sign such as "$".
    fn prompt(&self) -> Option<usize> { (0..=self.y).rev().find(|&y| self.starts(y, |c| c.is_ascii_punctuation() || c == '❯')) }

    /// Whether it takes keys. A question about trust or signing in comes before that and must never get one from us, so
    /// this is only said once the title has its star, or the message line is there.
    pub fn ready(&self) -> bool { self.title.starts_with(|c: char| !c.is_ascii()) || (0..=self.y).any(|y| self.starts(y, |c| c == '$')) }

    /// What stands in the message line.
    pub fn words(&self) -> Option<String> {
        let from = self.prompt()?;
        let rows: Vec<String> = (from..=self.y).map(|y| self.text(y, if y == self.y { self.x } else { WIDE })).collect();
        let all = rows.join(" ");
        let mut c = all.chars();
        c.next(); // the sign
        Some(c.as_str().split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// Everything but the message line.
    pub fn around(&self) -> String {
        let from = self.prompt().unwrap_or(HIGH);
        (0..HIGH).filter(|y| !(from..=self.y).contains(y)).map(|y| self.text(y, WIDE).trim_end().to_string()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join("\n")
    }
}

impl Screen {
    /// What it said last, below the message line if there is one: the reason, if it ended by itself.
    pub fn parting(&self) -> String {
        let from = self.prompt().map_or(0, |y| y + 1);
        (from..HIGH).rev().map(|y| self.text(y, WIDE).trim().to_string()).find(|r| !r.is_empty()).unwrap_or("no reason given".into())
    }
}

/// What Claude Code says when it cannot listen, in our words, short enough for one line. The first that fits counts.
const TROUBLE: [(&[&str], &str); 13] = [
    (&["trust this folder"], NO_FOLDER),
    (&["claude.ai account"], "Voice needs a Claude.ai sign-in. Run claude auth login."),
    (&["/login", "not logged in", "sign in to", "claude.ai sign-in"], "This account is signed out. Run claude auth login."),
    (&["your organization"], "Your organization has turned voice off."),
    (&["no audio detected"], "The microphone is silent. Check it in Windows' Sound settings."),
    (&["microphone access", "microphone permission"], "Windows blocks the microphone. Allow it in Privacy settings."),
    (&["lost the microphone"], "The microphone was disconnected."),
    (&["needs a microphone", "no audio device", "start recording", "recording failed"], "The microphone can't be opened. Is it connected?"),
    (&["failing repeatedly"], "Claude Code has paused voice after errors. Try again later."),
    (&["lost the connection", "connection failed", "stream error", "dictation error"], "No connection to Claude's voice service. Try again."),
    (&["isn't ready yet"], "Claude Code's voice is not ready yet. Try again in a moment."),
    (&["no speech detected"], "No words heard."),
    (&["dictation stopped", "voice mode is not available", "voice is not available", "voice mode is disabled"], "Claude Code can't listen right now."),
];
pub fn trouble(screen: &str) -> Option<String> {
    let s = screen.to_lowercase();
    TROUBLE.iter().find(|t| t.0.iter().any(|w| s.contains(w))).map(|t| t.1.into())
}

#[derive(Clone, Copy, PartialEq)]
enum Step { Start, Hold, Release }

/// One dictation, from start to end. Says one `Done` or `Failed`, unless it is told to end.
fn listen(p: Terminal, own: Sender<In>, from: Receiver<In>, say: &dyn Fn(Heard)) {
    let output = p.output as usize;
    let reader = std::thread::Builder::new().spawn(move || {
        let mut b = vec![0u8; 1 << 14];
        let mut n = 0;
        // To the very end, also when nobody listens any more: Windows waits for that before it closes the terminal.
        while unsafe { ReadFile(output as H, b.as_mut_ptr(), b.len() as u32, &mut n, null_mut()) } != 0 && n > 0 { let _ = own.send(In::Bytes(b[..n as usize].to_vec())); }
        let _ = own.send(In::Closed);
        unsafe { CloseHandle(output as H) };
    });
    if let Err(e) = reader {
        unsafe { CloseHandle(output as H) };
        return say(Heard::Failed(format!("Claude Code could not be started: {e}")));
    }

    let ms = Duration::from_millis;
    let (mut screen, mut step, mut words) = (Screen::new(), Step::Start, String::new());
    let (mut wanted, mut listening, mut written) = (true, false, false);
    // When this step began, when the screen last changed, when the words last did, and when the key was last pressed.
    let now = Instant::now();
    let (mut began, mut moved, mut spoke, mut pressed) = (now, now, now, now);
    loop {
        match from.recv_timeout(PULSE) {
            Ok(In::Bytes(b)) => { screen.take(&b); moved = Instant::now() }
            Ok(In::Finish) => if step == Step::Hold { (step, began) = (Step::Release, Instant::now()) },
            Ok(In::End) => wanted = false,
            Ok(In::Closed) | Err(RecvTimeoutError::Disconnected) => return say(Heard::Failed("Claude Code's voice stopped. Try again.".into())),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        let (here, quiet) = (now - began, now - moved);
        // Not in the middle of starting, where it could not leave properly.
        if !wanted && (step != Step::Start || screen.ready() || here > ms(5_000)) { return }
        let around = screen.around();
        if p.gone(0) {
            while let Ok(In::Bytes(b)) = from.recv_timeout(ms(150)) { screen.take(&b) }
            return if wanted { say(Heard::Failed(format!("Claude Code stopped: {}", screen.parting()))) };
        }
        let bad = trouble(&around);
        let shows = |w: &str| around.to_lowercase().contains(w);
        if step != Step::Start {
            let new = screen.words().unwrap_or_default();
            if !listening && (shows("listening") || !new.is_empty()) { (listening, spoke) = (true, now); say(Heard::Listening) }
            if new != words && !new.is_empty() { (words, spoke) = (new, now); say(Heard::Words(words.clone())) }
        }
        match step {
            Step::Start => {
                if screen.ready() { (step, began) = (Step::Hold, now) }
                else if quiet > ms(400) && bad.is_some() { return say(Heard::Failed(bad.unwrap_or_default())) }
                else if here > ms(20_000) { return say(Heard::Failed("Claude Code took too long to start.".into())) }
            }
            Step::Hold => {
                if !listening && (bad.is_some() || here > ms(10_000)) { return say(Heard::Failed(bad.unwrap_or("Claude Code did not start listening.".into()))) }
                // It has stopped by itself, or nobody speaks any more.
                if listening && (bad.is_some() || now - spoke > SILENCE) { (step, began) = (Step::Release, now) }
                else if now - pressed >= PULSE { p.press(" "); pressed = now }
            }
            Step::Release => {
                // It writes down the last words and says so meanwhile.
                let writing = shows("transcribing");
                written |= writing;
                let over = if written { !writing && quiet > ms(60) } else { here > ms(1_200) && quiet > ms(400) };
                if over || here > ms(10_000) {
                    return say(match bad { None if !words.is_empty() => Heard::Done(words), bad => Heard::Failed(bad.unwrap_or("No words heard.".into())) });
                }
            }
        }
    }
}
