//! The Claude page and the hackathons page.

use crate::{voice::{State, Voice}, claude::*, gfx::*, hacks, json::Json, model::Settings, notch::*, sys};

/// What the notch shows besides tasks.
pub struct Extra {
    pub chat: Chat,
    pub hacks: hacks::Hacks,
    pub voice: Voice,
    /// Signed-in Claude Code accounts, looked up when the settings are opened.
    pub accounts: Vec<String>,
}

const LINE_H: f32 = 18.0;
const MOST_LINES: usize = 16;
pub const CHAT_WIDTH: f32 = PAGE_WIDTH - 28.0;
const ROW: f32 = 40.0;
pub const HACKS_PER_PAGE: usize = 6;

/// A short number for a hackathon, whose own id is text.
pub fn key(id: &str) -> u64 { id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) }

/// "claude-opus-5-6" as "Opus 5.6".
pub fn model_name(id: &str) -> String {
    let mut parts = id.split('[').next().unwrap_or("").trim_start_matches("claude-").split('-');
    let name = parts.next().unwrap_or("");
    let version: Vec<&str> = parts.take_while(|p| p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit())).collect();
    let mut c = name.chars();
    let name = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if version.is_empty() { name } else { format!("{name} {}", version.join(".")) }
}

pub fn folder_name(c: &Settings) -> &str { if c.folder.is_empty() { "Home folder" } else { c.folder.trim_end_matches('\\').rsplit('\\').next().unwrap_or(&c.folder) } }
pub fn account_name(a: &str) -> String { if a.is_empty() { "MAIN".into() } else { a.trim_start_matches(".claude-").to_uppercase() } }

/// What the closed notch says instead of the task when Claude wants something.
pub fn calling(chat: &Chat) -> Option<&'static str> {
    match &chat.ask {
        Some(a) if !a.questions.is_empty() => Some("Claude has a question"),
        Some(_) => Some("Claude needs your OK"),
        None if chat.unread => Some("Claude answered"),
        None => None,
    }
}

fn intro(c: &Settings) -> [(&'static str, String); 2] {
    let how = match c.mode.as_str() {
        "acceptEdits" => "It changes files by itself and asks before other things.",
        "auto" => "It decides by itself what is safe to do.",
        "plan" => "It only makes plans and changes nothing.",
        _ => "It asks you before it changes or runs anything.",
    };
    [("", "Ask Claude anything. This is the full Claude Code.".into()), ("", how.into())]
}

// ---- how high the pages are -------------------------------------------------------------------------------------------

fn view(chat: &Chat, most: usize) -> usize { if chat.entries.is_empty() { 2 } else { chat.total.clamp(1, most) } }
fn panel(chat: &Chat) -> f32 {
    match &chat.ask {
        None => 0.0,
        Some(a) => match a.question() { Some(q) => 26.0 * q.options.len() as f32 + if q.many { 28.0 } else { 6.0 }, None => 34.0 },
    }
}
fn status(x: &Extra) -> f32 { if x.chat.busy || !x.chat.jobs.is_empty() || !x.chat.limit.is_empty() || x.voice.on() || !x.voice.note.is_empty() { 20.0 } else { 0.0 } }

/// What is going on with the microphone, and whether that is bad news.
pub fn speaking(x: &Extra, t: f64) -> Option<(String, bool)> {
    let s = ((t - x.voice.since) / 1000.0).max(0.0) as u64;
    match x.voice.state {
        State::Opening => Some((format!("Getting the microphone ready… {s}s"), false)),
        State::Listening => Some((format!("Listening… {s}s"), false)),
        State::Finishing => Some(("Writing down the last words…".into(), false)),
        State::Off if !x.voice.note.is_empty() => Some((x.voice.note.clone(), true)),
        State::Off => None,
    }
}

/// Everything but the conversation itself.
fn claude_rest(x: &Extra, box_lines: usize) -> f32 { 28.0 + status(x) + panel(&x.chat) + 20.0 + 18.0 * box_lines as f32 }
pub fn claude_height(x: &Extra, box_lines: usize, most: usize) -> f32 { claude_rest(x, box_lines) + view(&x.chat, most) as f32 * LINE_H }
/// How many lines of the conversation there is room for.
pub fn most_lines(x: &Extra, box_lines: usize, room: f32) -> usize { (((room - claude_rest(x, box_lines)) / LINE_H) as usize).clamp(3, MOST_LINES) }

pub fn last_hack_page(x: &Extra) -> usize { x.hacks.events.len().saturating_sub(1) / HACKS_PER_PAGE }

pub fn hacks_height(x: &Extra) -> f32 {
    let h = &x.hacks;
    let note = if h.note_lines.is_empty() { 0.0 } else { h.note_lines.len() as f32 * 16.0 + 6.0 };
    if h.open().is_some() {
        let facts: usize = h.facts.iter().map(|f| f.1.len()).sum();
        return h.title.len().max(1) as f32 * 21.0 + 13.0 + 38.0 + facts as f32 * 17.0 + h.facts.len() as f32 * 4.0 + 8.0 + note + 56.0;
    }
    let rows = (h.events.len() - (h.page * HACKS_PER_PAGE).min(h.events.len())).min(HACKS_PER_PAGE);
    (if rows == 0 { 26.0 } else { rows as f32 * ROW }) + if last_hack_page(x) > 0 { 24.0 } else { 0.0 } + note + 36.0
}

/// Cuts what the hackathons page says into lines, no more of them than there is room for.
pub fn lay_hacks(x: &mut Extra, kit: &mut Kit, scale: f32, room: f32) {
    x.hacks.lay(kit, scale, PAGE_WIDTH);
    while hacks_height(x) > room && x.hacks.shorten() {}
}

// ---- painting -----------------------------------------------------------------------------------------------------------

impl Notch {
    /// How many lines the message box needs.
    pub fn box_lines(&self) -> usize { unsafe { sys::SendMessageW(self.boxes[1], 0xBA, 0, 0) }.clamp(1, 6) as usize } // EM_GETLINECOUNT

    pub(crate) fn paint_claude(&mut self, p: &mut Painter, c: &Settings, x: &Extra) {
        let chat = &x.chat;
        let (lines, most) = (self.box_lines(), self.chat_lines(x));
        p.hit(0.0, 0.0, PAGE_WIDTH, claude_height(x, lines, most), Act::Blank);

        // Which Claude this is, and what can be done with the chat.
        let mut right = PAGE_WIDTH - 4.0;
        for (label, act, show) in [("NEW", Act::NewChat, !chat.entries.is_empty()), ("COPY", Act::Copy, chat.last_answer().is_some()), ("STOP", Act::Stop, chat.busy || !chat.jobs.is_empty())] {
            if !show { continue }
            right -= p.pen.pixel_width(label) + 12.0;
            p.link(label, right, 11.0, act, if act == Act::Stop { OVER } else { FAINT });
        }
        let chosen = MODELS.iter().find(|m| m.1 == c.model && !c.model.is_empty()).map(|m| model_name(m.1));
        let model = if chat.model.is_empty() { chosen.unwrap_or("Claude".into()) } else { model_name(&chat.model) };
        let mut about = format!("{model} · {}", folder_name(c));
        if !c.account.is_empty() { about += &format!(" · {}", account_name(&c.account).to_lowercase()) }
        let w = p.pen.kit.text_width(&about, 11.0, false, p.pen.scale).min(right - 18.0);
        let on = p.press(8.0, 0.0, w + 8.0, 22.0, Act::Gear);
        p.pen.text(&about, 10.0, 11.0, w + 1.0, 11.0, false, None, if on { TEXT } else { FAINT });

        // The conversation, always on whole lines.
        let (mut y, view) = (26.0, view(chat, most));
        if chat.entries.is_empty() {
            for (_, s) in intro(c) { p.pen.text(&s, 14.0, y + 9.0, CHAT_WIDTH, 13.0, false, None, DIM); y += LINE_H }
        } else {
            let from = chat.total.saturating_sub(view + chat.scroll);
            for (i, (kind, line)) in chat.rows().skip(from).take(view).enumerate() {
                let Some((s, bold)) = line else { continue };
                let top = y + i as f32 * LINE_H;
                let ink = match kind { Kind::You => p.accent, Kind::Claude | Kind::Ask => TEXT, Kind::Tool | Kind::Note => FAINT, Kind::Error => OVER };
                if matches!(kind, Kind::You | Kind::Ask) { p.pen.rect(6.0, top + 1.0, 2.0, LINE_H - 2.0, if kind == Kind::Ask { OVER } else { ink }) }
                let x = if leftward(s) { (14.0 + CHAT_WIDTH - p.pen.kit.text_width(s, 13.0, *bold, p.pen.scale)).max(14.0) } else { 14.0 };
                p.pen.text(s, x, top + 9.0, CHAT_WIDTH + 2.0, 13.0, *bold, None, ink);
            }
            if chat.total > view {
                let (all, part) = (view as f32 * LINE_H, view as f32 / chat.total as f32);
                let h = (all * part).max(12.0);
                p.pen.rect(PAGE_WIDTH - 5.0, y + (all - h) * from as f32 / (chat.total - view) as f32, 2.0, h, FAINT);
            }
            y += view as f32 * LINE_H;
        }

        if let Some((s, bad)) = speaking(x, p.t) {
            p.pen.text(&s, 14.0, y + 11.0, PAGE_WIDTH - 28.0, 11.5, false, None, if bad { OVER } else { p.accent });
            y += 20.0;
        } else if status(x) > 0.0 {
            let s = if chat.busy {
                let doing = if chat.ask.is_some() { "Waiting for you" } else if chat.starting { "Starting Claude Code" } else { "Working" };
                format!("{doing}… {}s", ((p.t - chat.since) / 1000.0).max(0.0) as u64)
            } else if !chat.jobs.is_empty() { "Something still runs in the background".into() } else { String::new() };
            p.pen.text(&s, 14.0, y + 11.0, if chat.limit.is_empty() { CHAT_WIDTH } else { 210.0 }, 11.5, false, None, p.accent);
            let w = p.pen.kit.text_width(&chat.limit, 11.0, false, p.pen.scale) + 1.0;
            p.pen.text(&chat.limit, PAGE_WIDTH - 14.0 - w, y + 11.0, w, 11.0, false, None, OVER);
            y += 20.0;
        }

        if let Some(a) = &chat.ask {
            match a.question() {
                Some(q) => {
                    for (i, (label, about)) in q.options.iter().enumerate() {
                        let on = p.press(6.0, y, PAGE_WIDTH - 12.0, 26.0, Act::Option(i));
                        if on { p.pen.round_rect(6.0, y, PAGE_WIDTH - 12.0, 26.0, 6.0, HOVER) }
                        p.pen.rect(14.0, y + 9.0, 8.0, 8.0, if on || a.picked.contains(&i) { p.accent } else { FAINT });
                        let w = p.pen.kit.text_width(label, 13.0, false, p.pen.scale).ceil().min(PAGE_WIDTH - 46.0) + 1.0;
                        p.pen.text(label, 30.0, y + 13.0, w, 13.0, false, None, TEXT);
                        p.pen.text(about, 38.0 + w, y + 13.0, PAGE_WIDTH - 52.0 - w, 11.0, false, None, FAINT);
                        y += 26.0;
                    }
                    if q.many { p.link("DONE", 8.0, y + 12.0, Act::Picked, p.accent); y += 28.0 } else { y += 6.0 }
                }
                None => {
                    let w = p.link("ALLOW", 8.0, y + 16.0, Act::Allow, p.accent);
                    p.link("DENY", 16.0 + w, y + 16.0, Act::Deny, OVER);
                    y += 34.0;
                }
            }
        }

        p.pen.rect(8.0, y + 3.0, PAGE_WIDTH - 16.0, 1.0, LINE);
        let (h, middle) = (18.0 * lines as f32, y + 11.0 + 9.0 * lines as f32);
        p.hit(0.0, y + 4.0, PAGE_WIDTH, h + 14.0, Act::Add);
        p.pen.icon(icons::CLAUDE, 0.0, y + 6.0, 28.0, p.accent);
        if unsafe { sys::GetWindowTextLengthW(self.boxes[1]) } == 0 {
            let hint = match (x.voice.state, &chat.ask) {
                (State::Opening, _) => "One moment before you speak",
                (State::Listening, _) if x.voice.held => "Speak now, let go of Space when done",
                (State::Listening, _) => "Speak now, press the microphone when done",
                (State::Finishing, _) => "",
                (_, Some(a)) if a.question().is_some() => "Pick one, or type your own answer",
                (_, Some(_)) => "Or say what to do instead",
                _ if chat.busy => "Add something while it works",
                _ => "Message Claude · hold Space to talk",
            };
            p.pen.text(hint, 32.0, middle, PAGE_WIDTH - 72.0, 13.0, false, None, FAINT);
        }
        let caret = self.caret_on(p.t);
        p.edit(self.boxes[1], &mut self.box_places[1], 32.0, middle, PAGE_WIDTH - 72.0, 13.0, lines as i32, caret);
        // At another size the same words may take more lines or fewer.
        if self.box_lines() != lines { self.dirty = true }
        // Lit while the microphone is on.
        let ink = match x.voice.state { State::Listening => OVER, State::Off => DIM, _ => p.accent };
        p.button(icons::MIC, PAGE_WIDTH - 32.0, y + 6.0, 28.0, Act::Mic, ink, if x.voice.on() { ink } else { TEXT });
    }

    pub(crate) fn paint_hacks(&mut self, p: &mut Painter, x: &Extra) {
        let (h, now) = (&x.hacks, sys::now());
        let mut y = 0.0;
        let ink = |e: &Json, p: &Painter| {
            let (phase, at) = hacks::phase(e, now);
            if hacks::urgent(phase, at, now) { OVER } else if matches!(phase, hacks::Phase::Missing | hacks::Phase::Closed) { FAINT } else { p.accent }
        };
        let bar = |p: &mut Painter, e: &Json, y: f32, h: f32, ink: u32| {
            p.pen.blocks(10.0, y, 369.0, (5.0, 7.0, h), hacks::progress(e, now).unwrap_or(0.0), ink, LINE);
        };
        let note = |p: &mut Painter, y: &mut f32| {
            for l in &h.note_lines { p.pen.text(l, 10.0, *y + 9.0, PAGE_WIDTH - 18.0, 11.5, false, None, if h.bad { OVER } else { DIM }); *y += 16.0 }
            if !h.note_lines.is_empty() { *y += 6.0 }
        };

        if let Some(e) = h.open() {
            p.button(icons::BACK, 0.0, 0.0, 26.0, Act::HackBack, DIM, TEXT);
            for l in &h.title { p.pen.text(l, 30.0, y + 12.0, PAGE_WIDTH - 36.0, 15.0, true, None, TEXT); y += 21.0 }
            y += 13.0;
            let ink = ink(e, p);
            p.pen.pixel_text(&hacks::countdown(e, now), 10.0, y, 1.5, ink);
            bar(p, e, y + 22.0, 5.0, ink);
            y += 38.0;
            for (label, lines) in &h.facts {
                p.pen.pixel_text(label, 10.0, y + 8.5 - p.pen.pixel_height() / 2.0, 1.0, FAINT);
                for l in lines { p.pen.text(l, 90.0, y + 8.5, PAGE_WIDTH - 98.0, 12.5, false, None, TEXT); y += 17.0 }
                y += 4.0;
            }
            y += 8.0;
            note(p, &mut y);
            let mut left = 4.0;
            for (label, act, show) in [("OPEN PAGE", Act::HackLink, hacks::link(e, now).is_some()), ("READ PAGE", Act::HackRead, h.can_read()), ("USE COPIED", Act::HackPaste, h.can_paste()), ("COMMUNITY", Act::HackCommunity, hacks::community(e).is_some()), ("ASK CLAUDE", Act::HackAsk, true)] {
                if show { left += p.link(label, left, y + 12.0, act, p.accent) }
            }
            y += 28.0;
            left = 4.0;
            for (label, act, on) in [("REGISTERED", Act::HackRegistered, e.yes("isRegistered")), ("SUBMITTED", Act::HackSubmitted, e.yes("isSubmitted"))] {
                p.pen.rect(left + 6.0, y + 8.0, 8.0, 8.0, if on { p.accent } else { LINE });
                p.hit(left, y, 20.0, 24.0, act);
                left += 14.0 + p.link(label, left + 14.0, y + 12.0, act, if on { p.accent } else { FAINT });
            }
            let label = if h.removing { "REALLY REMOVE" } else { "REMOVE" };
            let w = p.pen.pixel_width(label) + 12.0;
            p.link(label, PAGE_WIDTH - 4.0 - w, y + 12.0, Act::HackRemove, if h.removing { OVER } else { FAINT });
            return;
        }

        p.hit(0.0, 0.0, PAGE_WIDTH, hacks_height(x), Act::Blank);
        let all = h.ranked(now);
        let from = (h.page * HACKS_PER_PAGE).min(all.len());
        let rows = &all[from..(from + HACKS_PER_PAGE).min(all.len())];
        if rows.is_empty() { p.pen.text("No hackathons yet.", 10.0, 12.0, 300.0, 13.0, false, None, DIM); y += 26.0 }
        for e in rows {
            if p.press(0.0, y, PAGE_WIDTH, ROW, Act::Hack(key(e.text("id")))) { p.pen.round_rect(0.0, y, PAGE_WIDTH, ROW, 8.0, HOVER) }
            let ink = ink(e, p);
            let clock = if h.reading.as_deref() == Some(e.text("id")) { "READING".into() } else { hacks::countdown(e, now) };
            let w = p.pen.pixel_width(&clock);
            p.pen.pixel_text(&clock, PAGE_WIDTH - 12.0 - w, y + 14.0 - p.pen.pixel_height() / 2.0, 1.0, ink);
            p.pen.text(e.text("name"), 10.0, y + 14.0, PAGE_WIDTH - 34.0 - w, 13.0, false, None, if ink == FAINT { DIM } else { TEXT });
            bar(p, e, y + 28.0, 3.0, ink);
            y += ROW;
        }
        if last_hack_page(x) > 0 {
            let rest = all.len() - from - rows.len();
            let mut left = 4.0;
            if h.page > 0 { p.button(icons::BACK, left, y, 22.0, Act::HackTurn(-1), DIM, TEXT); left += 22.0 }
            left += p.link(&if rest > 0 { format!("+{rest} MORE") } else { "BACK TO TOP".into() }, left, y + 11.0, Act::HackTurn(1), FAINT);
            if rest > 0 { p.button(icons::NEXT, left, y, 22.0, Act::HackTurn(1), DIM, TEXT); }
            y += 24.0;
        }
        note(p, &mut y);
        p.hit(0.0, y, PAGE_WIDTH, 36.0, Act::Add);
        p.button(icons::PLUS, 0.0, y + 4.0, 28.0, Act::Add, p.accent, p.accent);
        if unsafe { sys::GetWindowTextLengthW(self.boxes[2]) } == 0 { p.pen.text("Name and link, like: AI Cup https://aicup.com", 32.0, y + 18.0, PAGE_WIDTH - 44.0, 13.0, false, None, FAINT) }
        let caret = self.caret_on(p.t);
        p.edit(self.boxes[2], &mut self.box_places[2], 32.0, y + 18.0, PAGE_WIDTH - 44.0, 13.0, 1, caret);
    }

    /// The Claude part of the settings. Gives back where it ends.
    pub(crate) fn paint_claude_settings(&mut self, p: &mut Painter, c: &Settings, x: &Extra, mut y: f32, line: f32) -> f32 {
        let (right, half) = (PAGE_WIDTH - 10.0, line / 2.0);
        p.pen.rect(10.0, y + 5.0, PAGE_WIDTH - 20.0, 1.0, LINE);
        p.pen.pixel_text("CLAUDE CODE", 10.0, y + 13.0, 1.0, FAINT);
        y += 24.0;
        for (row, (name, choices, now)) in [("Model", &MODELS[..], &c.model), ("Effort", &EFFORTS[..], &c.effort), ("Permission", &MODES[..], &c.mode)].into_iter().enumerate() {
            p.pen.text(name, 10.0, y + half, 90.0, 13.0, false, None, TEXT);
            p.choices(y, line, choices.iter().map(|o| o.0), choices.iter().position(|o| o.1 == now), |i| Act::Choice(row, i));
            y += line;
        }
        p.pen.text("Works in", 10.0, y + half, 90.0, 13.0, false, None, TEXT);
        let folder = folder_name(c);
        let w = p.pen.kit.text_width(folder, 13.0, false, p.pen.scale).ceil().min(250.0) + 1.0;
        let on = p.press(right - w - 6.0, y, w + 12.0, line, Act::PickFolder);
        p.pen.text(folder, right - w, y + half, w, 13.0, false, None, if on { TEXT } else { p.accent });
        y += line;
        if x.accounts.len() > 1 {
            p.pen.text("Account", 10.0, y + half, 90.0, 13.0, false, None, TEXT);
            let s = account_name(&c.account);
            let w = p.pen.pixel_width(&s) + 12.0;
            p.link(&s, right + 6.0 - w, y + half, Act::Account, p.accent);
            y += line;
        }
        y
    }
}
