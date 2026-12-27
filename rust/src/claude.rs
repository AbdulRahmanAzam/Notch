//! The conversation with Claude Code. We run the installed `claude` program, signed in as you are, and speak its
//! line-by-line JSON. With everything it loads it takes a lot of memory, so it is let go soon after it has answered.
//! The next message starts it again, and it picks up the conversation where it was.

use crate::{app::APP_WAKE, gfx::Kit, json::Json, sys::*};
use std::{collections::VecDeque, fs::DirEntry, io::{BufRead, BufReader, Read, Write}, os::windows::{io::AsRawHandle, process::CommandExt}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{mpsc::{channel, Receiver, Sender}, Arc, Mutex}, thread::JoinHandle, time::{Duration, Instant, SystemTime}};

const NO_WINDOW: u32 = 0x0800_0000;
// Times in milliseconds.
/// How long Claude is kept running after its answer, for the next message to be quick.
const IDLE: f64 = 60_000.0;
/// The same once nobody looks at the chat any more.
const LEFT: f64 = 15_000.0;
/// The same while something it has started still runs in the background.
const JOB_IDLE: f64 = 3_600_000.0;
/// How long it may take to stop when asked, before it is made to.
const PATIENCE: f64 = 6_000.0;
/// How long it may take to leave once it is let go. It usually takes well under a second.
const LEAVE: u32 = 20_000;
/// The same when the whole notch ends.
const QUIT_LEAVE: u32 = 5_000;
/// How long reading one web page may take.
const ONCE: u32 = 180_000;
/// Nothing is answered by a click or key this soon after it appeared: that was meant for something else.
const FRESH: u128 = 600;
/// The oldest parts of a very long chat are dropped from the notch. Claude still has them.
const MOST: usize = 400;
/// The same for how much text there is, in bytes.
const MOST_TEXT: usize = 400_000;
const ABOUT: &str = "The person is talking to you through Notch, a small panel at the top of the screen that is about 60 characters wide and shows plain text. Keep answers short, and avoid tables and wide code blocks.";

pub const MODELS: [(&str, &str); 5] = [("DEFAULT", ""), ("FABLE", "fable"), ("OPUS", "opus"), ("SONNET", "sonnet"), ("HAIKU", "haiku")];
pub const EFFORTS: [(&str, &str); 6] = [("DEFAULT", ""), ("LOW", "low"), ("MEDIUM", "medium"), ("HIGH", "high"), ("XHIGH", "xhigh"), ("MAX", "max")];
pub const MODES: [(&str, &str); 4] = [("ASK FIRST", "manual"), ("EDITS OK", "acceptEdits"), ("AUTO", "auto"), ("PLAN", "plan")];

/// How Claude is started. A change takes effect with the next message.
#[derive(Clone, PartialEq, Default)]
pub struct Config { pub model: String, pub effort: String, pub mode: String, pub folder: PathBuf, pub account: PathBuf }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { You, Claude, Tool, Note, Error, Ask }

pub struct Entry {
    pub kind: Kind,
    pub text: String,
    /// The text cut into lines, the size it was cut for, and how long it was then.
    pub lines: Vec<(String, bool)>,
    laid: (f32, usize),
    /// Up to here, in the text and in the lines, all is final while more is coming in. And whether that is inside code.
    firm: (usize, usize, bool),
}

/// Something Claude waits for: leave to do something, or answers to its questions.
pub struct Ask {
    id: String,
    /// What the chat says when it comes into view.
    about: String,
    input: Json,
    pub questions: Vec<Question>,
    pub answers: Vec<(String, String)>,
    pub picked: Vec<usize>,
    /// When it came into view.
    since: Instant,
}
pub struct Question { pub text: String, pub options: Vec<(String, String)>, pub many: bool }
impl Ask {
    pub fn question(&self) -> Option<&Question> { self.questions.get(self.answers.len()) }
    /// Whether it has only just come into view.
    pub fn fresh(&self) -> bool { self.since.elapsed().as_millis() < FRESH }
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Ready { session: String, model: String },
    Started,
    Paragraph,
    Text(String),
    Tool(String),
    Ask { id: String, tool: String, input: Json },
    Withdrawn(String),
    /// It waits for something that we know nothing about.
    Other { id: String, about: String },
    Limit(String),
    /// What it has running in the background.
    Jobs(Vec<String>),
    Result { failed: bool, text: String },
    Gone(String),
}

struct Running {
    to: Sender<String>,
    config: Config,
    number: u32,
    /// Claude and all that it has started.
    job: Arc<Job>,
    keeper: JoinHandle<()>,
}
/// One that was let go and may not have left yet.
struct Leaving { job: Arc<Job>, keeper: JoinHandle<()>, since: Instant }

pub struct Chat {
    pub entries: Vec<Entry>,
    pub busy: bool,
    /// Waiting for Claude Code itself to start.
    pub starting: bool,
    pub since: f64,
    pub ask: Option<Ask>,
    /// What it waits for besides that. They come into view one by one.
    more: VecDeque<Ask>,
    /// What you wrote while it was still starting, until it has read that.
    sent: Vec<String>,
    /// Words that Claude never read. They go back into the message box.
    pub back: Option<String>,
    /// An answer nobody has looked at yet.
    pub unread: bool,
    /// The model that really answers, as Claude Code reports it.
    pub model: String,
    pub limit: String,
    /// How many lines there are, with the gaps between them.
    pub total: usize,
    /// How many lines up from the end.
    pub scroll: usize,
    pub changed: bool,
    /// What Claude has running in the background, by its own numbers.
    pub jobs: Vec<String>,
    session: String,
    /// Conversations that are over, whose leftovers have to go.
    ended: Vec<String>,
    last: Config,
    running: Option<Running>,
    leaving: Vec<Leaving>,
    count: u32,
    writing: bool,
    spoke: bool,
    stopping: Option<f64>,
    heard: f64,
    /// When the chat was last in view.
    seen: f64,
    tx: Sender<(u32, Event)>,
    rx: Receiver<(u32, Event)>,
}

/// What just happened that a person may want to hear about.
#[derive(PartialEq)]
pub enum News { None, Answer, Ask }

impl Chat {
    pub fn new() -> Chat {
        let (tx, rx) = channel();
        Chat { entries: vec![], busy: false, starting: false, since: 0.0, ask: None, more: VecDeque::new(), sent: vec![], back: None, unread: false, model: String::new(), limit: String::new(), total: 0, scroll: 0, changed: false, jobs: vec![], session: String::new(), ended: vec![], last: Config::default(), running: None, leaving: vec![], count: 0, writing: false, spoke: false, stopping: None, heard: 0.0, seen: 0.0, tx, rx }
    }

    fn say(&mut self, kind: Kind, text: impl Into<String>) {
        self.entries.push(Entry { kind, text: text.into(), lines: vec![], laid: (0.0, 0), firm: (0, 0, false) });
        if self.entries.len() > MOST { self.entries.drain(..MOST / 4); }
        while self.entries.len() > 8 && self.entries.iter().map(|e| e.text.len()).sum::<usize>() > MOST_TEXT { self.entries.drain(..4); }
        self.changed = true;
    }

    // ---- talking ----------------------------------------------------------------------------------------------------

    pub fn send(&mut self, text: &str, config: Config, ear: H, t: f64) {
        // While it works it stays as it is. New settings count from the next message on.
        let config = match &self.running { Some(r) if self.busy => r.config.clone(), _ => config };
        if self.running.as_ref().is_some_and(|r| r.config != config) {
            let jobs = !self.jobs.is_empty();
            self.dismiss();
            if jobs { self.say(Kind::Note, "The settings changed, so what ran in the background was stopped.") }
        }
        // A conversation belongs to one folder and one account.
        if !self.session.is_empty() && (self.last.folder != config.folder || self.last.account != config.account) {
            self.over();
            self.say(Kind::Note, "The folder or account changed, so this is a new chat.");
        }
        self.say(Kind::You, text);
        self.scroll = 0;
        self.limit.clear();
        self.last = config.clone();
        if self.running.is_none() {
            match self.start(config, ear) {
                Ok(r) => { self.running = Some(r); self.starting = true }
                Err(e) => { self.back = Some(text.into()); return self.say(Kind::Error, e) }
            }
        }
        if self.starting { self.sent.push(text.into()) }
        if !self.busy { (self.busy, self.since, self.spoke) = (true, t, false) }
        self.heard = t;
        self.tell(object([("type", string("user")), ("message", object([("role", string("user")), ("content", string(text))]))]));
    }

    fn tell(&self, j: Json) {
        let mut s = String::new();
        j.write(&mut s, None);
        s.push('\n');
        if let Some(r) = &self.running { let _ = r.to.send(s); }
    }

    /// Asks Claude Code itself to do something.
    fn demand<const N: usize>(&self, id: &str, what: [(&str, Json); N]) { self.tell(object([("type", string("control_request")), ("request_id", string(id)), ("request", object(what))])) }
    fn interrupt(&self) { self.demand("stop", [("subtype", string("interrupt"))]) }
    fn end_jobs(&self) { for j in &self.jobs { self.demand(j, [("subtype", string("stop_task")), ("task_id", string(j))]) } }

    /// Claude starts on a thread of its own: looking for a folder on a network, or starting a freshly updated program, can
    /// take seconds. What it is told meanwhile waits.
    fn start(&mut self, config: Config, ear: H) -> Result<Running, String> {
        self.count += 1;
        let (number, tx, ear, session, c, job) = (self.count, self.tx.clone(), ear as usize, self.session.clone(), config.clone(), Arc::new(Job::new()));
        let send = move |e| { let _ = tx.send((number, e)); unsafe { PostMessageW(ear as H, APP_WAKE, 0, 0) }; };
        let ((to, from), own) = (channel::<String>(), job.clone());
        let keeper = thread(move || {
            let since = SystemTime::now();
            let mut child = match open(&c, &session) { Ok(c) => c, Err(e) => return send(Event::Gone(e)) };
            own.take(child.as_raw_handle());
            let (stdin, stdout, stderr, hear, id) = (child.stdin.take(), child.stdout.take(), child.stderr.take(), send.clone(), Arc::new(Mutex::new(session)));
            let known = id.clone();
            let ears = thread(move || stderr.map(last_words).unwrap_or_default()).and_then(|errors| thread(move || {
                let news = |e| { if let (Event::Ready { session, .. }, Ok(mut id)) = (&e, known.lock()) { id.clone_from(session) } hear(e) };
                if let Some(o) = stdout {
                    let (mut from, mut line) = (BufReader::new(o), vec![]);
                    while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                        read(&String::from_utf8_lossy(&line), &news);
                        line.clear();
                        line.shrink_to(1 << 16);
                    }
                }
                hear(Event::Gone(errors.join().unwrap_or_default()));
            }));
            match (ears, stdin) {
                (Ok(_), Some(mut to)) => for s in from { if to.write_all(s.as_bytes()).and_then(|_| to.flush()).is_err() { break } },
                (Err(e), _) => send(Event::Gone(e)),
                _ => {}
            }
            // Its line has ended, which tells Claude to leave.
            let _ = child.wait();
            own.hold(false); // what it has opened for you stays
            let id = id.lock().map(|s| s.clone()).unwrap_or_default();
            sweep(&its_place(), &id, false);
            sweep_trial(&its_place(), since);
        })?;
        Ok(Running { to, config, number, job, keeper })
    }

    /// Lets Claude finish by itself.
    fn let_go(&mut self) {
        if let Some(r) = self.running.take() { self.leaving.push(Leaving { job: r.job, keeper: r.keeper, since: Instant::now() }) }
        (self.busy, self.starting, self.stopping, self.writing, self.changed) = (false, false, None, false, true);
        self.jobs.clear();
        self.sent.clear();
        self.nothing_asked();
    }

    fn nothing_asked(&mut self) { self.ask = None; self.more.clear() }

    /// Has Claude drop whatever it is doing, and lets it go. It clears up after itself, which takes well under a second.
    fn dismiss(&mut self) {
        if self.busy { self.interrupt() }
        self.end_jobs();
        self.let_go();
    }

    pub fn stop(&mut self, t: f64) {
        if self.stopping.is_some() || !self.busy && self.jobs.is_empty() { return }
        if self.starting {
            // It has not read a word yet.
            self.back = Some(self.sent.join("\n"));
            self.dismiss();
            return self.say(Kind::Note, "Stopped.");
        }
        (self.stopping, self.changed) = (Some(t), true);
        if self.busy { self.nothing_asked(); self.interrupt() } else { self.end_jobs() }
    }

    /// Ends Claude and whatever it was running by force, because it does not stop.
    fn kill(&mut self) {
        if let Some(r) = &self.running { r.job.end() }
        self.let_go();
        self.say(Kind::Note, "Stopped.");
    }

    pub fn new_chat(&mut self) {
        self.dismiss();
        self.over();
        self.entries = vec![];
        self.limit.clear();
        (self.scroll, self.unread, self.changed) = (0, false, true);
    }

    /// Nobody can come back to this conversation.
    fn over(&mut self) { if !self.session.is_empty() { self.ended.push(std::mem::take(&mut self.session)) } }

    /// The notch is ending. Waits until every Claude has left.
    pub fn quit(&mut self) {
        self.dismiss();
        let from = Instant::now();
        for l in self.leaving.drain(..) {
            if !wait_for(&l.keeper, QUIT_LEAVE.saturating_sub(from.elapsed().as_millis() as u32)) { l.job.end(); wait_for(&l.keeper, 1_000); }
        }
        self.over();
        for s in self.ended.drain(..) { sweep(&its_place(), &s, true) }
    }

    /// Runs now and then. `looking` when the chat is in view.
    pub fn tick(&mut self, t: f64, looking: bool) {
        if looking { self.seen = t }
        if self.stopping.is_some_and(|s| t - s > PATIENCE) { self.kill() }
        if self.running.is_some() && !self.busy && done_with(t - self.heard, t - self.seen, self.jobs.len()) { self.dismiss() }
        // Should the notch itself be ended, a Claude that waits for you leaves by itself. One that works would go on unseen,
        // so it ends with us, unless that would close a window you are using.
        if let Some(r) = &self.running { r.job.hold((self.busy || !self.jobs.is_empty()) && !r.job.shows()) }
        self.leaving.retain(|l| !l.keeper.is_finished());
        for l in self.leaving.iter().filter(|l| l.since.elapsed().as_millis() > LEAVE as u128) { l.job.end() }
        if self.leaving.is_empty() && !self.ended.is_empty() {
            let ended = std::mem::take(&mut self.ended);
            let _ = thread(move || for s in ended { sweep(&its_place(), &s, true) });
        }
    }

    /// The next message is being typed, so Claude is kept a little longer.
    pub fn typing(&mut self, t: f64) { self.heard = t }

    // ---- answering Claude's questions -------------------------------------------------------------------------------

    fn reply(&mut self, response: Json) {
        let Some(a) = self.ask.take() else { return };
        self.tell(object([("type", string("control_response")), ("response", object([("subtype", string("success")), ("request_id", string(&a.id)), ("response", response)]))]));
        // It may have been about a whole file. Once answered, the start of it will do.
        if let Some(e) = self.entries.iter_mut().rev().find(|e| e.kind == Kind::Ask) {
            if let Some((at, _)) = e.text.char_indices().nth(3_000) { e.text.truncate(at); e.text.shrink_to_fit(); e.text.push('…') }
        }
        self.changed = true;
    }

    /// Shows the next thing that Claude waits for, if there is one.
    fn next_ask(&mut self) {
        self.ask = self.more.pop_front();
        let Some(a) = &mut self.ask else { return };
        a.since = Instant::now();
        let about = std::mem::take(&mut a.about);
        self.writing = false;
        self.say(Kind::Ask, about);
        self.scroll = 0;
    }

    pub fn allow(&mut self) {
        let Some(a) = &self.ask else { return };
        let input = a.input.clone();
        self.reply(object([("behavior", string("allow")), ("updatedInput", input)]));
        self.say(Kind::Note, "You allowed it.");
        self.next_ask();
    }

    pub fn deny(&mut self, why: &str) {
        let message = if why.is_empty() { "The user said no.".into() } else { format!("The user said no, and: {why}") };
        self.reply(object([("behavior", string("deny")), ("message", string(&message))]));
        if why.is_empty() { self.say(Kind::Note, "You said no.") } else { self.say(Kind::You, why) }
        self.next_ask();
    }

    /// Picks one of the choices Claude gave.
    pub fn pick(&mut self, i: usize) {
        let Some(a) = &mut self.ask else { return };
        let Some(q) = a.question() else { return };
        if !q.many { let s = q.options.get(i).map(|o| o.0.clone()).unwrap_or_default(); return self.answer(&s) }
        match a.picked.iter().position(|&p| p == i) { Some(at) => { a.picked.remove(at); } None => a.picked.push(i) }
        self.changed = true;
    }

    pub fn picked_all(&mut self) {
        let Some(a) = &self.ask else { return };
        let Some(q) = a.question() else { return };
        let s: Vec<&str> = q.options.iter().enumerate().filter(|(i, _)| a.picked.contains(i)).map(|(_, o)| o.0.as_str()).collect();
        if !s.is_empty() { self.answer(&s.join(", ")) }
    }

    pub fn answer(&mut self, s: &str) {
        let Some(a) = &mut self.ask else { return };
        let Some(q) = a.question().map(|q| q.text.clone()) else { return };
        a.answers.push((q, s.into()));
        a.picked.clear();
        a.since = Instant::now();
        let next = a.question().map(|q| q.text.clone());
        self.say(Kind::You, s);
        if let Some(q) = next { return self.say(Kind::Ask, q) }
        let Some(a) = &mut self.ask else { return };
        let mut input = std::mem::replace(&mut a.input, Json::Null);
        input.set("answers", Json::Map(std::mem::take(&mut a.answers).into_iter().map(|(k, v)| (k, Json::Str(v))).collect()));
        self.reply(object([("behavior", string("allow")), ("updatedInput", input)]));
        self.next_ask();
    }

    // ---- listening --------------------------------------------------------------------------------------------------

    /// Takes in what Claude has said since last time.
    pub fn hear(&mut self, t: f64) -> News {
        let mut news = News::None;
        while let Ok((number, e)) = self.rx.try_recv() {
            if self.running.as_ref().is_none_or(|r| r.number != number) { continue }
            self.heard = t;
            match self.take(e, t) { News::None => {} n => news = n }
        }
        news
    }

    fn take(&mut self, e: Event, t: f64) -> News {
        self.changed = true;
        match e {
            // At the start of every turn, also of one for a message that had to wait for the last answer.
            Event::Ready { session, model } => {
                (self.session, self.model, self.starting) = (session, model, false);
                self.sent.clear();
                if !self.busy { (self.busy, self.since, self.spoke) = (true, t, false) }
            }
            // Also when a job that Claude left running has finished and it speaks up by itself.
            Event::Started => { if !self.busy { (self.busy, self.since, self.spoke) = (true, t, false) } self.writing = false }
            Event::Paragraph => self.writing = false,
            Event::Text(s) => {
                if !self.writing { self.say(Kind::Claude, "") }
                (self.writing, self.spoke) = (true, true);
                if let Some(l) = self.entries.last_mut() { l.text += &s }
            }
            Event::Tool(s) => { self.writing = false; self.say(Kind::Tool, s) }
            Event::Ask { id, tool, input } => {
                if self.stopping.is_some() { return News::None }
                let questions: Vec<Question> = if tool == "AskUserQuestion" { input.list("questions").iter().map(|q| Question {
                    text: q.text("question").into(), many: q.yes("multiSelect"),
                    options: q.list("options").iter().map(|o| (o.text("label").into(), o.text("description").into())).collect(),
                }).collect() } else { vec![] };
                let about = match questions.first() { Some(q) => q.text.clone(), None => describe(&tool, &input) };
                self.more.push_back(Ask { id, about, input, questions, answers: vec![], picked: vec![], since: Instant::now() });
                if self.ask.is_none() { self.next_ask(); return News::Ask }
            }
            Event::Withdrawn(id) => {
                self.more.retain(|a| a.id != id);
                if self.ask.as_ref().is_some_and(|a| a.id == id) { self.next_ask() }
            }
            // Without an answer, Claude would wait for ever.
            Event::Other { id, about } => {
                self.tell(object([("type", string("control_response")), ("response", object([("subtype", string("error")), ("request_id", string(&id)), ("error", string("This chat can't show that."))]))]));
                if !about.is_empty() { self.say(Kind::Note, format!("A tool asked something that can't be answered here: {about}")) }
            }
            Event::Limit(s) => self.limit = s,
            Event::Jobs(v) => {
                self.jobs = v;
                if self.jobs.is_empty() && !self.busy && self.stopping.take().is_some() { self.say(Kind::Note, "Stopped.") }
            }
            Event::Result { failed, text } => {
                let stopped = self.stopping.take().is_some();
                (self.busy, self.starting, self.writing) = (false, false, false);
                self.nothing_asked();
                if stopped { self.say(Kind::Note, "Stopped."); return News::None }
                // Text that already came in piece by piece is not repeated.
                if failed && self.entries.last().is_none_or(|l| l.text != text) { self.say(Kind::Error, if text.is_empty() { "Claude could not finish this.".into() } else { text }) }
                else if !self.spoke && !text.is_empty() { self.say(Kind::Claude, text) }
                return News::Answer;
            }
            Event::Gone(error) => {
                let (busy, sent) = (self.busy, std::mem::take(&mut self.sent));
                // It did not wait to be let go, so nobody looks after what it was running.
                if let (true, Some(r)) = (busy || !self.jobs.is_empty(), &self.running) { r.job.end() }
                self.let_go();
                if !busy { return News::None }
                if !sent.is_empty() { self.back = Some(sent.join("\n")) }
                // The conversation may be gone or damaged; do not run into the same wall again.
                if error.contains("No conversation found") { self.session.clear() }
                self.say(Kind::Error, if error.is_empty() { "Claude Code stopped before it answered.".into() } else { error });
                return News::Answer;
            }
        }
        News::None
    }

    // ---- showing ----------------------------------------------------------------------------------------------------

    /// Cuts what is new into lines. `width` is in the notch's own units.
    pub fn lay(&mut self, kit: &mut Kit, scale: f32, width: f32) {
        for e in &mut self.entries {
            if e.laid == (scale, e.text.len()) && !e.lines.is_empty() { continue }
            if e.laid.0 != scale { e.firm = (0, 0, false) }
            e.laid = (scale, e.text.len());
            e.lines.truncate(e.firm.1);
            let mut cut = |lines: Vec<(String, bool)>, to: &mut Vec<(String, bool)>| for (l, bold) in lines { to.extend(kit.wrap(&l, 13.0, bold, scale, width).into_iter().map(|l| (l, bold))) };
            if e.kind != Kind::Claude {
                cut(e.text.trim().split('\n').map(|l| (l.trim_end().replace('\t', "    "), false)).collect(), &mut e.lines);
                continue;
            }
            // An answer grows at its end, so only its last paragraph has to be cut again and again.
            let end = e.text.trim_end().len();
            let from = if e.firm.0 > 0 { e.firm.0 } else { (e.text.len() - e.text.trim_start().len()).min(end) };
            let mut last = from;
            if let Some(i) = e.text[from..end].rfind('\n') {
                last = from + i + 1;
                cut(plain(&e.text[from..last - 1], &mut e.firm.2), &mut e.lines);
                (e.firm.0, e.firm.1) = (last, e.lines.len());
            }
            cut(plain(&e.text[last..end], &mut e.firm.2.clone()), &mut e.lines);
        }
        let (before, now) = (self.total, self.rows().count());
        self.total = now;
        // Scrolled up, the lines being read stay where they are while new ones come in below.
        if self.scroll > 0 { self.scroll = (self.scroll + self.total).saturating_sub(before).min(self.total.saturating_sub(1)) }
    }

    /// Every line from the top, with an empty one before each of your messages.
    pub fn rows(&self) -> impl Iterator<Item = (Kind, Option<&(String, bool)>)> {
        self.entries.iter().enumerate().flat_map(|(i, e)| {
            let gap = i > 0 && (e.kind == Kind::You || e.kind != self.entries[i - 1].kind && matches!(e.kind, Kind::Claude | Kind::Ask));
            gap.then_some((e.kind, None)).into_iter().chain(e.lines.iter().map(|l| (e.kind, Some(l))))
        })
    }

    /// A chat with nobody behind it, and what it tells them.
    #[cfg(test)]
    pub fn wired() -> (Chat, Receiver<String>) {
        let ((to, from), mut c) = (channel(), Chat::new());
        c.running = Some(Running { to, config: Config::default(), number: 0, job: Arc::new(Job::new()), keeper: std::thread::spawn(|| {}) });
        (c, from)
    }
    #[cfg(test)]
    pub fn feed(&mut self, line: &str, t: f64) { let v = std::cell::RefCell::new(vec![]); read(line, &|e| v.borrow_mut().push(e)); for e in v.into_inner() { self.take(e, t); } }
    #[cfg(test)]
    pub fn note(&mut self, s: &str) { self.say(Kind::Note, s) }
    #[cfg(test)]
    pub fn bench(&mut self, s: &str) { if self.entries.is_empty() { self.say(Kind::Claude, "") } if let Some(l) = self.entries.last_mut() { l.text += s } }
    pub fn last_answer(&self) -> Option<&str> { self.entries.iter().rev().find(|e| e.kind == Kind::Claude).map(|e| e.text.trim()) }
}

/// A thread, or why Windows does not give us one.
fn thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<JoinHandle<T>, String> { std::thread::Builder::new().spawn(f).map_err(|e| format!("Claude Code could not be started: {e}")) }

/// The end of what a program says: all of it, unless it talks a lot.
fn last_words(mut from: impl Read) -> String {
    let (mut all, mut b) = (vec![], [0u8; 4096]);
    while let Ok(n @ 1..) = from.read(&mut b) {
        all.extend_from_slice(&b[..n]);
        if all.len() > 1 << 16 { all.drain(..all.len() - (1 << 15)); }
    }
    String::from_utf8_lossy(&all).trim().to_string()
}

/// Whether Claude can go: how long ago it last said something and the chat was last in view, and what it still runs.
pub fn done_with(quiet: f64, unseen: f64, jobs: usize) -> bool {
    if jobs > 0 { quiet > JOB_IDLE } else { quiet > IDLE || quiet.min(unseen) > LEFT }
}

/// Starts Claude Code for a chat, or tells why it can't.
fn open(config: &Config, session: &str) -> Result<Child, String> {
    if !config.folder.is_dir() { return Err(format!("The folder {} does not exist. Pick another in Settings.", config.folder.display())) }
    let mut c = command(&config.account);
    c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--permission-prompt-tool", "stdio", "--append-system-prompt", ABOUT]);
    for (name, value) in [("--model", config.model.as_str()), ("--effort", &config.effort), ("--permission-mode", &config.mode), ("--resume", session)] {
        if !value.is_empty() { c.args([name, value]); }
    }
    c.current_dir(&config.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(no_claude)
}

/// Where Claude Code keeps what it needs only for a while.
fn its_place() -> PathBuf { std::env::temp_dir().join("claude") }
fn inside(p: &Path) -> impl Iterator<Item = DirEntry> { std::fs::read_dir(p).into_iter().flatten().flatten() }

/// Claude Code leaves empty folders behind for every conversation. A folder with something in it stays. Once the conversation
/// is `over`, what its commands have printed goes too, because nobody can ask for that any more.
pub fn sweep(all: &Path, session: &str, over: bool) {
    if session.is_empty() { return }
    for d in inside(all) {
        let own = d.path().join(session);
        for f in inside(&own) {
            if over && f.file_name() == "tasks" {
                for o in inside(&f.path()) { if o.path().extension().is_some_and(|e| e == "output") { let _ = std::fs::remove_file(o.path()); } }
            }
            let _ = std::fs::remove_dir(f.path());
        }
        let _ = std::fs::remove_dir(own);
    }
}

/// As it starts, Claude Code tries for less than half a second whether it hears about changed files. Let go in that very
/// moment, it leaves the folder for that behind.
pub fn sweep_trial(all: &Path, since: SystemTime) {
    let left: Vec<_> = inside(all).filter(|d| d.file_name().to_string_lossy().starts_with("fswatch-probe-") && d.metadata().and_then(|m| m.created()).is_ok_and(|t| t >= since)).collect();
    if left.is_empty() { return }
    std::thread::sleep(Duration::from_secs(1)); // should it be that of another Claude, which takes it away by itself
    for d in left { let _ = std::fs::remove_file(d.path().join("probe")); let _ = std::fs::remove_dir(d.path()); }
}

/// Runs Claude Code for a single answer: whether it went well, and what it said. Nothing that it started stays behind.
pub fn once(mut c: Command, job: &Job) -> Result<(bool, String), String> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(no_claude)?;
    job.take(child.as_raw_handle());
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let (out, err) = (thread(move || out.map(last_words).unwrap_or_default()), thread(move || err.map(last_words).unwrap_or_default()));
    unsafe { WaitForSingleObject(child.as_raw_handle(), ONCE) };
    job.end();
    let _ = child.kill(); // nothing happens if it has left
    let ok = child.wait().is_ok_and(|s| s.success());
    let said = [out, err].into_iter().filter_map(|t| t.ok()?.join().ok()).find(|s| !s.is_empty()).unwrap_or_default();
    Ok((ok, said))
}

pub fn string(s: &str) -> Json { Json::Str(s.into()) }
pub fn object<const N: usize>(v: [(&str, Json); N]) -> Json { Json::Map(v.into_iter().map(|(k, v)| (k.into(), v)).collect()) }

fn no_claude(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound { "Claude Code is not installed on this PC, or could not be found.".into() } else { format!("Claude Code could not be started: {e}") }
}

/// The installed Claude Code, using the subscription that this account is signed in with.
pub fn command(account: &Path) -> Command {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r".local\bin\claude.exe");
    let mut c = Command::new(if home.is_file() { home.as_os_str() } else { "claude".as_ref() });
    // For trying things out with a stand-in.
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("NOTCH_CLAUDE") { c = Command::new(p) }
    // With a key in the environment, Claude Code would bill that key and leave the subscription alone.
    c.env_remove("ANTHROPIC_API_KEY").env_remove("ANTHROPIC_AUTH_TOKEN");
    if std::env::var_os("CLAUDECODE").is_some() {
        // We were started from inside a Claude session; its private settings are not for ours.
        for (k, _) in std::env::vars_os() { if k.to_string_lossy().starts_with("CLAUDE") { c.env_remove(k); } }
    }
    if account.as_os_str().is_empty() { c.env_remove("CLAUDE_CONFIG_DIR"); } else { c.env("CLAUDE_CONFIG_DIR", account); }
    c.creation_flags(NO_WINDOW);
    c
}

/// Accounts that are signed in: the usual one first, as an empty name, then every .claude-something.
pub fn accounts(home: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(home).into_iter().flatten().flatten().filter_map(|d| d.file_name().into_string().ok())
        .filter(|n| n.starts_with(".claude-") && home.join(n).join(".credentials.json").is_file()).collect();
    v.sort();
    v.insert(0, String::new());
    v
}

/// Turns one line from Claude Code into what matters to us.
pub fn read(line: &str, send: &dyn Fn(Event)) {
    // The results of its tools can be huge, and are not shown.
    if line.starts_with(r#"{"type":"user""#) { return }
    let Some(j) = Json::parse(line.trim()) else { return };
    let helper = j.get("parent_tool_use_id").is_some();
    match j.text("type") {
        "system" if j.text("subtype") == "init" => send(Event::Ready { session: j.text("session_id").into(), model: j.text("model").into() }),
        "system" if j.text("subtype") == "background_tasks_changed" => send(Event::Jobs(j.list("tasks").iter().map(|t| t.text("task_id").into()).collect())),
        "stream_event" if !helper => {
            let Some(e) = j.get("event") else { return };
            match e.text("type") {
                "message_start" => send(Event::Started),
                "content_block_start" => send(Event::Paragraph),
                "content_block_delta" => if let Some(d) = e.get("delta").filter(|d| d.text("type") == "text_delta") { send(Event::Text(d.text("text").into())) },
                _ => {}
            }
        }
        "assistant" => for b in j.get("message").map_or(&[][..], |m| m.list("content")) {
            if b.text("type") == "tool_use" && b.text("name") != "AskUserQuestion" { send(Event::Tool(caption(b.text("name"), b.get("input").unwrap_or(&Json::Null)))) }
        },
        "control_request" => {
            let (id, r) = (j.text("request_id").into(), j.get("request").unwrap_or(&Json::Null));
            send(if r.text("subtype") == "can_use_tool" { Event::Ask { id, tool: r.text("tool_name").into(), input: r.get("input").cloned().unwrap_or(Json::Map(vec![])) } } else { Event::Other { id, about: r.text("message").into() } })
        }
        "control_cancel_request" => send(Event::Withdrawn(j.text("request_id").into())),
        "rate_limit_event" => {
            let Some(i) = j.get("rate_limit_info") else { return };
            if let (Some(Json::Num(used)), "allowed_warning" | "rejected") = (i.get("utilization"), i.text("status")) {
                let which = match i.text("rateLimitType") { "five_hour" => "5-hour", _ => "weekly" };
                send(Event::Limit(format!("{:.0}% of the {which} limit used", used * 100.0)));
            }
        }
        "result" => send(Event::Result { failed: j.yes("is_error"), text: j.text("result").into() }),
        _ => {}
    }
}

fn file_name(p: &str) -> &str { p.rsplit(['\\', '/']).next().unwrap_or(p) }

/// One short line about something Claude does.
pub fn caption(tool: &str, input: &Json) -> String {
    let name = tool.rsplit("__").next().unwrap_or(tool);
    let file = file_name(input.text("file_path"));
    let s = match tool {
        "Read" => format!("Reading {file}"),
        "Write" => format!("Writing {file}"),
        "Edit" | "NotebookEdit" => format!("Editing {}", if file.is_empty() { file_name(input.text("notebook_path")) } else { file }),
        _ => {
            let about = ["description", "command", "url", "query", "pattern", "skill", "subject"].iter().map(|k| input.text(k)).find(|s| !s.is_empty()).unwrap_or("");
            if about.is_empty() { name.into() } else { format!("{name}: {about}") }
        }
    };
    s.lines().next().unwrap_or("").into()
}

/// Everything there is to know before saying yes. Nothing is left out: it scrolls instead.
pub fn describe(tool: &str, input: &Json) -> String {
    let file = input.text("file_path");
    match tool {
        "Bash" | "PowerShell" => format!("Claude wants to run this command:\n{}", input.text("command")),
        "Write" => format!("Claude wants to write {file}:\n{}", input.text("content")),
        "Edit" => format!("Claude wants to change {file}{}:\n{}\n\nto:\n{}", if input.yes("replace_all") { " everywhere" } else { "" }, input.text("old_string"), input.text("new_string")),
        "ExitPlanMode" if !input.text("plan").is_empty() => format!("Claude's plan. Shall it start?\n{}", input.text("plan")),
        _ => {
            let mut s = format!("Claude wants to use {}", tool.trim_start_matches("mcp__").replace("__", ": "));
            if let Json::Map(m) = input {
                for (k, v) in m {
                    s += &format!("\n{k}: ");
                    if let Json::Str(v) = v { s += v } else { v.write(&mut s, None) }
                }
            }
            s
        }
    }
}

/// Markdown as plain lines. True marks a heading. `code`: whether we are inside a block of code, before and after.
pub fn plain(s: &str, code: &mut bool) -> Vec<(String, bool)> {
    let mut out = vec![];
    for l in s.split('\n') {
        let l = l.trim_end().replace('\t', "    ");
        if l.trim_start().starts_with("```") { *code = !*code; continue }
        if *code { out.push((l, false)); continue }
        let body = l.trim_start();
        let pad = &l[..l.len() - body.len()];
        let marks = body.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&marks) && body[marks..].starts_with(' ') { out.push((inline(body[marks..].trim()), true)); continue }
        let body = match body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")) { Some(b) => format!("• {}", inline(b)), None => inline(body) };
        out.push((format!("{pad}{body}"), false));
    }
    out
}

/// Takes away `code` and **bold** marks, and turns [words](link) into words (link).
fn inline(s: &str) -> String {
    let s = s.replace("**", "").replace('`', "");
    let (mut out, mut rest) = (String::new(), s.as_str());
    while let Some(at) = rest.find("](") {
        let Some((from, end)) = rest[..at].rfind('[').zip(rest[at..].find(')')) else { break };
        let (words, link) = (&rest[from + 1..at], &rest[at + 2..at + end]);
        out += &rest[..from];
        out += words;
        if words != link { out += " ("; out += link; out += ")" }
        rest = &rest[at + end + 1..];
    }
    out + rest
}
