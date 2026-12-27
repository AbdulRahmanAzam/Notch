use crate::{model::*, parse::*, store::*, sys};
use std::{cell::Cell, fs, rc::Rc};

fn p(s: &str) -> Parsed { parse(s).unwrap() }

#[test]
fn reads_title_and_time() {
    for (input, title, seconds) in [
        ("Fix login bug 20m", "Fix login bug", Some(1200)), ("Write report 1h", "Write report", Some(3600)), ("Write report 1h30m", "Write report", Some(5400)),
        ("Write report 1h 30m", "Write report", Some(5400)), ("Write report 1.5h", "Write report", Some(5400)), ("Call bank 15 min", "Call bank", Some(900)),
        ("  Call   bank  5M ", "Call bank", Some(300)), ("Buy milk", "Buy milk", None), ("20m", "20m", None), ("Run 20m sprint", "Run 20m sprint", None),
        ("Read iphone16m", "Read iphone16m", None), ("Nap 0m", "Nap 0m", None), ("Wait 99h", "Wait 99h", None),
        ("Plan 2 hours 5 minutes", "Plan", Some(7500)), ("Plan 1h30", "Plan", Some(5400)), ("Plan 90 mins", "Plan", Some(5400)), ("کام 10m", "کام", Some(600)),
    ] {
        assert_eq!(p(input), Parsed { title: title.into(), planned: seconds, link: None }, "{input}");
    }
}

#[test]
fn reads_links() {
    for (input, title, link, seconds) in [
        ("Review PR https://github.com/org/repo/pull/12 25m", "Review PR", "https://github.com/org/repo/pull/12", Some(1500)),
        ("Review PR 25m https://github.com/org/repo", "Review PR", "https://github.com/org/repo", Some(1500)),
        ("Read www.example.com/a.", "Read .", "https://www.example.com/a", None),
        ("https://example.com/doc/", "example.com/doc", "https://example.com/doc/", None),
        ("See HTTPS://Example.COM:443?q=a b", "See b", "https://example.com/?q=a", None),
        ("Dev http://localhost:3000/x", "Dev", "http://localhost:3000/x", None),
        ("(www.example.com/é)", "()", "https://www.example.com/%C3%A9", None),
    ] {
        assert_eq!(p(input), Parsed { title: title.into(), planned: seconds, link: Some(link.into()) }, "{input}");
    }
    assert_eq!(site_name("https://me:pw@www.x.com:81/a"), "x.com");
}

#[test]
fn never_treats_programs_as_links() {
    for raw in ["file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "C:\\Windows\\System32\\calc.exe", "ms-settings:display", "http://", "https:///x", "http://a:b:c/", "http://..", "http://x y"] {
        assert_eq!(normalize_link(raw), None, "{raw}");
    }
    assert_eq!(p("Open file:///C:/x.exe").link, None);
}

#[test]
fn nothing_typed_is_nothing() { assert!(parse("").is_none() && parse("   ").is_none()); }

#[test]
fn edit_text_reads_back_the_same() {
    for input in ["Fix login bug 20m", "Plan 1h30m", "Review https://github.com/a/b 25m"] {
        let a = p(input);
        let t = Task { title: a.title.clone(), link: a.link.clone(), planned: a.planned, ..Default::default() };
        assert_eq!(p(&edit_text(&t)), a);
    }
}

#[test]
fn odd_input_never_crashes() {
    // Every slice of awkward text, so no cut can land inside a character.
    let s = "é www.é https://ü.x/😀 1h٣m (http://[::1]:80/?#) 1.h 5m 😀 99999m 1 h 2 m\u{202e}ک";
    let marks: Vec<usize> = s.char_indices().map(|x| x.0).chain([s.len()]).collect();
    for (i, &a) in marks.iter().enumerate() {
        for &b in &marks[i..] {
            if let Some(x) = parse(&s[a..b]) {
                if let Some(l) = &x.link { site_name(l); assert_eq!(normalize_link(l).as_ref(), Some(l)); }
            }
        }
    }
}

// ---- the engine ---------------------------------------------------------------------------------------------------

struct Rig { e: Engine, now: Rc<Cell<Time>> }

impl Rig {
    fn new() -> Rig {
        let now = Rc::new(Cell::new(day_number(2026, 12, 23) * DAY + 10 * 3600 * SECOND));
        let n = now.clone();
        Rig { e: Engine::new(State::default(), Clock { now: Box::new(move || n.get()), offset: |_| 0 }), now }
    }
    fn skip(&mut self, seconds: i64) { self.now.set(self.now.get() + seconds * SECOND) }
    fn run(&mut self, seconds: i64) -> usize {
        let mut hits = 0;
        for _ in 0..seconds { self.skip(1); self.e.tick(); hits += std::mem::take(&mut self.e.time_up) as usize }
        hits
    }
    fn add(&mut self, s: &str) -> u128 { self.e.add(s).unwrap() }
    fn order(&self) -> String { self.e.state.open.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(",") }
    fn spent(&self, i: usize) -> f64 { self.e.state.open[i].elapsed }
}

#[test]
fn first_task_starts_and_the_rest_wait() {
    let mut r = Rig::new();
    r.add("A"); r.add("B"); r.run(5);
    assert_eq!((r.order().as_str(), r.spent(0), r.spent(1)), ("A,B", 5.0, 0.0));
}

#[test]
fn finishing_starts_the_next_and_counts() {
    let mut r = Rig::new();
    let a = r.add("A"); r.add("B"); r.run(60);
    assert!(r.e.finish(a)); r.run(3);
    assert_eq!((r.order().as_str(), r.spent(0)), ("B", 3.0));
    let s = r.e.stats();
    assert_eq!((s.done_today, s.streak, s.total_done, s.focus_today), (1, 1, 1, 63.0));
    assert!(!r.e.finish(a));
}

#[test]
fn switching_keeps_time_and_ends_a_break() {
    let mut r = Rig::new();
    r.add("A"); r.add("B"); let c = r.add("C"); r.run(10);
    r.e.set_paused(true); r.e.start(c);
    assert_eq!((r.order().as_str(), r.e.running(), r.spent(1)), ("C,A,B", true, 10.0));
}

#[test]
fn breaks_stop_the_clock() {
    let mut r = Rig::new();
    r.add("A"); r.run(5); r.e.set_paused(true); r.run(100); r.e.set_paused(false); r.run(5);
    assert_eq!(r.spent(0), 10.0);
}

#[test]
fn locking_is_a_break_and_a_manual_pause_survives_it() {
    let mut r = Rig::new();
    r.add("A"); r.e.set_away(true); r.run(50); r.e.set_away(false);
    assert!(r.e.running() && r.spent(0) == 0.0);
    r.e.set_paused(true); r.e.set_away(true); r.e.set_away(false);
    assert!(!r.e.running());
}

#[test]
fn finds_todays_tasks_in_a_long_history() {
    // Real time zones cost something, so the list of today's tasks must not go through everything ever done.
    let mut e = Engine::new(State::default(), Clock { now: Box::new(sys::now), offset: sys::local_offset });
    let now = sys::now();
    let done = |t: Time| Task { title: "x".into(), done: Some(t), created: t, ..Default::default() };
    e.state.done = (0..5_000).map(|i| done(now - 3 * DAY - i * DAY / 8)).collect();
    let time = |f: &dyn Fn()| { let t = std::time::Instant::now(); for _ in 0..20 { f() } t.elapsed().as_micros() / 20 };
    assert_eq!(e.done_today().count(), 0);
    let list = time(&|| { std::hint::black_box(e.done_today().count()); });
    let stats = time(&|| { std::hint::black_box(e.stats().total_done); });
    println!("5000 finished tasks: today's list {list} us, statistics {stats} us");
    assert!(list < 1_000);
    // One from tomorrow, by a clock that was wrong, does not hide the others.
    for t in [now, now, now + 2 * DAY] { e.state.done.insert(0, done(t)) }
    assert_eq!(e.done_today().count(), 2);
}

#[test]
fn sleep_without_warning_and_clock_changes_are_not_work() {
    let mut r = Rig::new();
    r.add("A"); r.run(2);
    r.skip(8 * 3600); r.e.tick(); r.skip(-3 * 3600); r.e.tick(); r.run(1);
    assert_eq!(r.spent(0), 3.0);
}

#[test]
fn time_up_is_announced_once_then_counts_over() {
    let mut r = Rig::new();
    let a = r.add("A 1m");
    assert_eq!((r.run(30), for_task(&r.e.state.open[0]).as_str()), (0, "0:30"));
    assert_eq!((r.run(30), for_task(&r.e.state.open[0]).as_str()), (1, "0:00"));
    assert_eq!((r.run(65), for_task(&r.e.state.open[0]).as_str()), (0, "+1:05"));
    r.e.edit(a, "A 5m");
    assert_eq!(r.run(240), 1);
}

#[test]
fn reorders_only_the_queue() {
    let mut r = Rig::new();
    let a = r.add("A"); r.add("B"); r.add("C"); let d = r.add("D");
    r.e.move_in_queue(d, 0); assert_eq!(r.order(), "A,D,B,C");
    r.e.move_in_queue(d, 99); assert_eq!(r.order(), "A,B,C,D");
    r.e.move_in_queue(a, 2); assert_eq!(r.order(), "A,B,C,D");
}

#[test]
fn edit_delete_undo_and_restore() {
    let mut r = Rig::new();
    r.add("A"); let b = r.add("B"); r.add("C");
    r.e.edit(b, "B2 https://x.com 10m");
    let t = &r.e.state.open[1];
    assert_eq!((t.title.as_str(), t.link.as_deref(), t.planned), ("B2", Some("https://x.com/"), Some(600)));
    r.e.edit(b, " "); assert_eq!(r.order(), "A,C");
    r.e.undo_delete(); assert_eq!(r.order(), "A,B2,C");
    r.e.undo_delete(); assert_eq!(r.order(), "A,B2,C");
    r.e.finish(b); r.e.restore(b);
    assert_eq!(r.order(), "A,B2,C");
    assert!(r.e.state.done.is_empty() && r.e.state.open[1].done.is_none());
}

#[test]
fn streak_counts_back_from_yesterday_until_today_is_over() {
    let mut r = Rig::new();
    for _ in 0..3 { let x = r.add("x"); r.e.finish(x); r.skip(86400); }
    assert_eq!(r.e.stats().streak, 3);
    r.skip(86400);
    let s = r.e.stats();
    assert_eq!((s.streak, s.week.iter().map(|d| d.1).sum::<usize>()), (0, 3));
}

#[test]
fn days_convert_both_ways() {
    assert_eq!((day_number(1601, 1, 1), civil(0), day_number(1970, 1, 1)), (0, (1601, 1, 1), 134_774));
    for d in 100_000..200_000 { let (y, m, n) = civil(d); assert_eq!(day_number(y, m, n), d); }
}

// ---- saving -------------------------------------------------------------------------------------------------------

struct Dir(Store);
impl Dir { fn new() -> Dir { Dir(Store { folder: std::env::temp_dir().join(format!("notch-test-{:x}", new_id())) }) } }
impl Drop for Dir { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0.folder); } }

fn sample() -> State {
    let mut s = State::default();
    s.open.push(Task { id: new_id(), title: "کام \"مکمل\" \\ کریں 😀\t".into(), link: Some("https://x.com/".into()), planned: Some(60), elapsed: 12.503_123_4, created: sys::now(), done: None, announced: true });
    s.done.push(Task { id: 7, title: "b".into(), created: sys::now() - DAY * 200, done: Some(sys::now()), ..Default::default() });
    s.focus.insert("2026-12-23".into(), 1.0 / 3.0);
    s.paused = true;
    s.settings = Settings { accent: "amber".into(), border: false, sounds: false, key_mods: 6, key: 0x41, ..Default::default() };
    s
}

#[test]
fn saves_and_loads_everything() {
    let d = Dir::new();
    assert_eq!(d.0.load().unwrap(), State::default());
    let s = sample();
    d.0.save(&s).unwrap(); d.0.save(&s).unwrap();
    assert_eq!(d.0.load().unwrap(), s);
}

#[test]
fn damaged_file_falls_back_to_backup_and_is_kept() {
    for bad in ["{ broken", "", "[]", "{\"Open\": 5}", "{\"Open\":[{\"Title\":3}]}"] {
        let d = Dir::new();
        let s = sample();
        d.0.load().unwrap(); d.0.save(&s).unwrap(); d.0.save(&s).unwrap();
        fs::write(d.0.file(), bad).unwrap();
        assert_eq!(d.0.load().unwrap(), s, "{bad}");
        assert_eq!(fs::read_dir(&d.0.folder).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().starts_with("state.unreadable-")).count(), 1);
    }
}

#[test]
fn reads_what_the_first_version_wrote() {
    let d = Dir::new();
    fs::create_dir_all(&d.0.folder).unwrap();
    fs::write(d.0.file(), "\u{feff}{\r\n  \"Version\": 1,\r\n  \"Open\": [ { \"Id\": \"0f8fad5b-d9cb-469f-a165-70867728950e\", \"Title\": \"\\u06A9\\u0627\\u0645 \\uD83D\\uDE00 \\u0022x\\u0022\", \"Link\": null, \"PlannedSeconds\": 600, \"ElapsedSeconds\": 1.25E-1, \"CreatedAt\": \"2026-12-23T10:00:00.5+05:00\", \"DoneAt\": null, \"TimeUpAnnounced\": false } ],\r\n  \"Done\": [], \"FocusByDay\": { \"2026-12-23\": 4 }, \"Settings\": { \"HotkeyKey\": 65 }, \"Later\": [1, {}] }").unwrap();
    let s = d.0.load().unwrap();
    let t = &s.open[0];
    assert_eq!((t.title.as_str(), t.planned, t.elapsed, t.id), ("کام 😀 \"x\"", Some(600), 0.125, 0x0f8fad5bd9cb469fa16570867728950e));
    assert_eq!(t.created, day_number(2026, 12, 23) * DAY + 5 * 3600 * SECOND + SECOND / 2);
    assert_eq!((s.settings.key, s.settings.sounds, s.settings.border), (65, true, true));
}

#[test]
fn unsafe_links_in_the_file_are_dropped() {
    let d = Dir::new();
    fs::create_dir_all(&d.0.folder).unwrap();
    fs::write(d.0.file(), r#"{"Open":[{"Title":"A","Link":"file:///C:/x.exe"}],"Settings":null}"#).unwrap();
    let s = d.0.load().unwrap();
    assert_eq!((s.open[0].link.clone(), s.settings), (None, Settings::default()));
}

#[test]
fn a_locked_file_is_an_error_not_an_empty_list() {
    let d = Dir::new();
    d.0.save(&sample()).unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let _held = fs::OpenOptions::new().read(true).share_mode(0).open(d.0.file()).unwrap();
    assert!(d.0.load().is_err());
}

// ---- Claude and hackathons ------------------------------------------------------------------------------------------

use crate::{claude::{self, Event}, hacks::{self, Hacks, Phase}, json::Json, pages};
use std::{cell::RefCell, path::Path, ptr::null_mut};

fn heard(line: &str) -> Vec<Event> {
    let v = RefCell::new(vec![]);
    claude::read(line, &|e| v.borrow_mut().push(e));
    v.into_inner()
}

#[test]
fn json_goes_round() {
    let s = r#"{"a":[1,-2.5,true,null,"x\"\\\u000a😀"],"b":{},"c":[]}"#;
    let j = Json::parse(s).unwrap();
    for indent in [None, Some(0)] {
        let mut o = String::new();
        j.write(&mut o, indent);
        assert_eq!(Json::parse(&o).unwrap(), j);
        if indent.is_none() { assert_eq!(o, s) }
    }
    let mut j = Json::parse(r#"{"keep":1,"x":null}"#).unwrap();
    j.set("x", Json::Bool(true));
    j.set("y", claude::string("z"));
    assert!(j.yes("x") && j.text("y") == "z" && j.get("keep") == Some(&Json::Num(1.0)));
}

#[test]
fn understands_claude_code() {
    assert_eq!(heard(r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-6"}"#), [Event::Ready { session: "s1".into(), model: "claude-opus-5-6".into() }]);
    let text = |parent: &str| format!(r#"{{"type":"stream_event","event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"Hi"}}}},"parent_tool_use_id":{parent}}}"#);
    assert_eq!(heard(&text("null")), [Event::Text("Hi".into())]);
    assert_eq!(heard(&text("\"t1\"")), [], "a helper's words are not the answer");
    assert_eq!(heard(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"x"},{"type":"tool_use","name":"Edit","input":{"file_path":"C:\\a\\b.rs"}}]}}"#), [Event::Tool("Editing b.rs".into())]);
    assert!(matches!(&heard(r#"{"type":"control_request","request_id":"r","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}"#)[..], [Event::Ask { id, tool, .. }] if id == "r" && tool == "Bash"));
    assert_eq!(heard(r#"{"type":"result","is_error":true,"result":"No"}"#), [Event::Result { failed: true, text: "No".into() }]);
    assert_eq!(heard(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","rateLimitType":"seven_day","utilization":0.98}}"#), [Event::Limit("98% of the weekly limit used".into())]);
    for odd in ["", "not json", "{}", r#"{"type":"user","x":"#, r#"{"type":"keep_alive"}"#] { assert_eq!(heard(odd), [], "{odd}") }
    assert_eq!(heard(r#"{"type":"control_request","request_id":"r","request":{"subtype":"new thing"}}"#), [Event::Other { id: "r".into(), about: "".into() }]);
}

#[test]
fn shows_all_of_what_it_asks_leave_for() {
    let long = format!("echo {}\nrm -r x", "a".repeat(5000));
    let input = claude::object([("command", claude::string(&long)), ("description", claude::string("Say hello"))]);
    assert!(claude::describe("Bash", &input).ends_with(&long));
    assert!(claude::describe("mcp__mail__send", &Json::parse(r#"{"to":"a@b.c","n":[1]}"#).unwrap()).contains("mail: send\nto: a@b.c\nn: [1]"));
}

#[test]
fn markdown_becomes_plain() {
    let lines: Vec<_> = claude::plain("# Title\nUse **bold** and `code`, see [docs](https://a.b/c).\n- one\n  * two\n```rust\nlet a = **b;\n```\n#tag", &mut false).into_iter().collect();
    let want = [("Title", true), ("Use bold and code, see docs (https://a.b/c).", false), ("• one", false), ("  • two", false), ("let a = **b;", false), ("#tag", false)];
    assert_eq!(lines, want.map(|(s, b)| (s.to_string(), b)));
    for odd in ["](", "[](", "[a](b", "a](b)", "[[a](b)](c)", "é](é)[é"] { claude::plain(odd, &mut false); }
}

#[test]
fn model_names() {
    for (id, name) in [("claude-opus-5-6", "Opus 5.6"), ("claude-haiku-5-5-20261001", "Haiku 5.5"), ("claude-fable-5-2[1m]", "Fable 5.2"), ("sonnet", "Sonnet"), ("", "")] { assert_eq!(pages::model_name(id), name) }
}

#[test]
fn reads_a_name_and_a_link() {
    let p = |s| parse_link(s).map(|(a, b)| format!("{a}|{b}"));
    for (s, want) in [
        ("AI Cup https://aicup.com/x", "AI Cup|https://aicup.com/x"), ("https://aicup.com/x AI Cup", "AI Cup|https://aicup.com/x"), ("AI Cup - aicup.dev/join", "AI Cup|https://aicup.dev/join"),
        ("https://aicup.com/", "|https://aicup.com/"), ("NaSCon'26: www.nascon.com.pk", "NaSCon'26|https://www.nascon.com.pk/"),
    ] { assert_eq!(p(s).as_deref(), Some(want), "{s}") }
    for s in ["", "just words", "version 2.0", "end.", "file:///c:/x.exe", "é.é"] { assert_eq!(p(s), None, "{s}") }
}

#[test]
fn hackathon_phases() {
    let at = |s: &str| read_time(s).unwrap();
    let e = |s: &str| Json::parse(&format!(r#"{{"registrationDeadline":"2026-12-10T00:00:00.000Z","start":"2026-12-12T00:00:00.000Z","submissionDeadline":"2026-12-14T00:00:00.000Z"{s}}}"#)).unwrap();
    let now = at("2026-12-09T00:00:00Z");
    assert_eq!(hacks::phase(&e(""), now).0, Phase::Register);
    assert_eq!(hacks::countdown(&e(""), now), "REGISTER 1D 0H");
    assert_eq!(hacks::phase(&e(""), at("2026-12-11T00:00:00Z")).0, Phase::Closed);
    let joined = e(r#","isRegistered":true"#);
    assert_eq!(hacks::phase(&joined, at("2026-12-11T00:00:00Z")).0, Phase::Starts);
    assert_eq!(hacks::countdown(&joined, at("2026-12-13T22:59:58Z")), "SUBMIT 01:00:02");
    assert_eq!(hacks::progress(&joined, at("2026-12-13T00:00:00Z")), Some(0.5));
    assert_eq!(hacks::phase(&joined, at("2026-12-15T00:00:00Z")).0, Phase::Closed);
    assert_eq!(hacks::phase(&e(r#","isSubmitted":true"#), now).0, Phase::Submitted);
    assert_eq!(hacks::phase(&Json::parse("{}").unwrap(), now).0, Phase::Missing);
    let bad = Json::parse(r#"{"url":"file:///C:/x.exe","links":{"registration":"javascript:alert(1)"},"details":{"community":"C:\\x.exe"}}"#).unwrap();
    assert!(hacks::link(&bad, now).is_none() && hacks::community(&bad).is_none(), "only web pages are opened");
}

#[test]
fn hackathons_share_their_file_politely() {
    let d = std::env::temp_dir().join(format!("notch-hacks-{:x}", sys::random()));
    let file = d.join(r".hackclock\hackathons.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, r#"{"version":1,"events":[{"id":"a","name":"A","url":"https://a.com/","later":[1,{"x":null}],"isSubmitted":false}]}"#).unwrap();
    let mut h = Hacks::new(d.clone(), d.join("page"));
    assert!(h.look() && !h.look() && h.events.len() == 1);
    h.view = Some("a".into());
    h.toggle("isSubmitted");
    let now = fs::read_to_string(&file).unwrap();
    assert!(now.contains(r#""isSubmitted": true"#) && Json::parse(&now).unwrap().list("events")[0].list("later").len() == 2, "what others wrote stays");
    // The same link again only renames; no page is read because it has a date.
    h.toggle("isSubmitted");
    fs::write(&file, r#"{"version":1,"events":[{"id":"a","name":"A","url":"https://a.com/","start":"2026-12-12T00:00:00.000Z"}]}"#).unwrap();
    assert!(h.add("My name https://a.com", Path::new(""), null_mut()) && h.reading.is_none());
    assert!(h.events.len() == 1 && h.events[0].text("name") == "My name");
    assert!(!h.add("no link here", Path::new(""), null_mut()) && h.bad);
    h.view = Some("a".into());
    h.remove();
    assert_eq!(h.events.len(), 1, "the first press only asks");
    h.remove();
    assert!(h.events.is_empty() && h.view.is_none());
    // A file that can't be read is never written over.
    fs::write(&file, "{ broken").unwrap();
    h.look();
    h.view = Some("a".into());
    h.toggle("isSubmitted");
    assert_eq!(fs::read_to_string(&file).unwrap(), "{ broken");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn no_letter_is_lost_when_lines_are_cut() {
    use crate::gfx::*;
    let mut kit = Kit::new();
    // A text box drawn first must not leave its mark on what is drawn after it.
    let desk = unsafe { sys::CreateWindowExW(0, sys::wide("STATIC").as_ptr(), null_mut(), 0x8000_0000, 0, 0, 10, 10, null_mut(), null_mut(), null_mut(), null_mut()) };
    let b = crate::notch::text_box(desk, true);
    unsafe { sys::SetWindowPos(b, null_mut(), 0, 0, 100, 18, 0x1C) };
    let mut c = Canvas::new(1300, 60);
    let mut pen = Pen { c: &mut c, kit: &mut kit, scale: 1.0, ox: 0, oy: 0, right: 1300, bottom: 60, opacity: 1.0 };
    pen.text("makes room", 0.0, 30.0, 1300.0, 40.0, false, None, 0);
    pen.edit(b, 0, 0, 100, 18, 18, None, 0);
    let path = r"C:\Users\someone\AppData\Local\Temp\claude\s\738097648695\scratchpad\t\work\hi.txt:";
    for s in [path, "a few words, then a_very_long_word_that_does_not_fit_on_any_line_because_it_has_no_spaces_at_all_in_it ok", "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀", "  indented words"] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let v = kit.wrap(s, 13.0, false, scale, 364.0);
            assert_eq!(v.concat().replace(' ', ""), s.replace(' ', ""));
            for l in &v {
                // Drawn with plenty of room, nothing may fall outside what it was cut for.
                let (w, h) = ((600.0 * scale) as i32, (24.0 * scale) as i32);
                let mut c = Canvas::new(w, h);
                Pen { c: &mut c, kit: &mut kit, scale, ox: 0, oy: 0, right: w, bottom: h, opacity: 1.0 }.text(l, 0.0, 12.0, 590.0, 13.0, false, None, 0xFFFFFF);
                let end = (0..w).rev().find(|&x| (0..h).any(|y| c.at(x, y) != 0)).unwrap_or(0);
                let wide = kit.text_width(l, 13.0, false, scale);
                assert!((end as f32 / scale - wide).abs() < 4.0, "{l} is {wide} wide but drawn up to {}", end as f32 / scale);
                assert!(end as f32 <= 366.0 * scale, "{l} ends at {} of 364 at {scale}", end as f32 / scale);
            }
        }
    }
}

#[test]
fn reads_the_hidden_terminal() {
    use crate::voice::*;
    let words = |s: &Screen| s.words().unwrap();
    let mut s = Screen::new();
    assert_eq!((s.words(), s.ready()), (None, false));
    // As a real Claude Code 2.1.357 writes it, cut in the middle of commands and letters.
    let real = "\x1b[?9001h\x1b[?25l\x1b[2J\x1b[m\x1b[H\x1b]0;✳ Claude Code\x07Claude Code v2.1.357\r\nOpus 5.6 with high effort · Claude Pro\r\nmanual mode on\r\n$ \x1b[?2004h\x1b[<u\x1b[>5u\x1b[>4;2m  one two three";
    for b in real.as_bytes().chunks(3) { s.take(b) }
    assert_eq!(words(&s), "one two three");
    assert!(s.around().contains("Opus 5.6 with high effort · Claude Pro\nmanual mode on"));
    // Cleared: what it says below the line is not a message.
    s.take("\x1b[4;1Hctrl+y to paste deleted text\x1b[K\r\n$ \x1b[K\r\none two three\x1b[5;3H".as_bytes());
    assert_eq!(words(&s), "");
    assert!(s.around().ends_with("one two three"));
    // Longer than the terminal is wide, and longer than it is high.
    s.take(format!("{}\r\n  end", "word ".repeat(199)).as_bytes());
    assert_eq!(words(&s), format!("{}end", "word ".repeat(199)));
    s.take("\r\n".repeat(60).as_bytes());
    assert_eq!(s.around(), "");
    s.take(b"$ abc\x1b[2D\x1b[P");
    s.take(b"\x1b[C");
    assert_eq!(words(&s), "ac");
    // The other commands: insert, erase some, erase before and behind.
    s.take(b"\r\x1b[K$ abcdef\x1b[4D\x1b[2@xy\x1b[4C"); assert_eq!(words(&s), "abxycdef");
    s.take(b"\x1b[6D\x1b[2X\x1b[6C"); assert_eq!(words(&s), "ab cdef");
    s.take(b"\x1b[3D\x1b[K"); assert_eq!(words(&s), "ab c");
    s.take(b"\x1b[H\x1b[J$ new"); assert_eq!((words(&s).as_str(), s.around().as_str()), ("new", ""));
    // Nonsense must not hurt.
    let mut n = 7u64;
    let set = b"\x1b[];HJKXP@ABCDGd0123456789\r\n\x08\t$ab\xe2\x9c\xb3\xd9\x8f\xf0\x9f\x91\x8d\xff";
    let noise: Vec<u8> = (0..200_000).map(|_| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); set[(n >> 33) as usize % set.len()] }).collect();
    for b in noise.chunks(17) { s.take(b); s.words(); s.around(); }
}

/// What a real Claude Code 2.1.357 wrote while these words arrived in its message line one after the other.
#[test]
fn reads_english_urdu_and_emoji_from_the_real_program() {
    let Some(Json::List(steps)) = Json::parse(include_str!("testdata/typed.json")) else { panic!() };
    let mut s = crate::voice::Screen::new();
    let mut seen = 0;
    for step in &steps {
        let Json::List(v) = step else { panic!() };
        let (Json::Str(said), Json::Str(raw)) = (&v[0], &v[1]) else { panic!() };
        // Also when it comes in small pieces.
        for b in raw.as_bytes().chunks(7) { s.take(b) }
        assert!(s.ready());
        // Nothing said is where the line was cleared for the next one, which we never do.
        if !said.is_empty() { assert_eq!(s.words().unwrap(), said.trim()) }
        seen += said.chars().filter(|c| ('\u{600}'..='\u{6FF}').contains(c)).count();
    }
    assert!(steps.len() > 30 && seen > 500);
}

#[test]
fn keeps_its_hands_off_questions() {
    // A folder that is not trusted, as the real one shows it. Nothing may be pressed here.
    let mut s = crate::voice::Screen::new();
    s.take("\x1b[?9001h\x1b[?1004h\x1b[?25l\x1b[2J\x1b[m\x1b[H\x1b]0;claude\x07\x1b[?25h[Screen Reader Mode: on via flag]\r\n\x1b[?2004h\x1b[?2031h\x1b[>4;2m\x1b[>0q\x1b[?u\x1b]7501;?\x07".as_bytes());
    assert!(!s.ready());
    s.take("\x1b[?25lPermission Required: Trust this folder?\r\n> C:\\Users\\x\\new\r\nFiles here can run code without asking.\r\nLearn more: https://code.claude.com/docs/en/permissions\r\ny. Yes, I trust this folder\r\nn. No, exit\r\nEnter y/n:\r\nenter to confirm · esc to cancel\x1b[8;12H\x1b[?25h".as_bytes());
    assert!(!s.ready() && crate::voice::trouble(&s.around()).unwrap().contains("trust"));
}

#[test]
fn explains_why_it_cannot_listen() {
    use crate::voice::*;
    assert_eq!(trouble("Claude Code v2.1.357\nwarning: Safe mode: all customizations are off (CLAUDE.md, skills, plugins, hooks, MCP, agents, and more)\nRestart without --safe-mode to turn customizations back on\n⚠ Transcript saving is off — CLAUDE_CODE_SKIP_PROMPT_HISTORY is set · --resume will not find this session; if unintended, unset it and restart\nmanual mode on  ·  keep holding…\nlistening…\nTranscribing…"), None);
    let mut kit = crate::gfx::Kit::new();
    for (it_says, we_say) in [
        ("No audio detected from microphone. Open Settings → System → Sound → Input to pick your microphone, and check that Claude Code or your terminal app has microphone access.", "silent"),
        ("Microphone access is denied. Allow it in Windows Settings.", "Windows blocks"), ("Please run /login", "signed out"), ("Permission Required: Trust this folder?", "trust"),
        ("Voice mode needs a Claude.ai account", "sign-in"), ("Voice mode couldn't read your Claude.ai sign-in.", "signed out"), ("Voice mode is disabled by your organization's policy", "organization"),
        ("Voice mode needs a microphone, and there's no audio device here", "can't be opened"), ("Couldn't start recording. Check that your microphone is accessible.", "can't be opened"),
        ("Voice input is failing repeatedly and has been paused", "paused"), ("Voice connection failed", "connection"), ("Dictation error: x", "connection"), ("Voice stream error: x", "connection"),
        ("voice mode isn't ready yet, try again in a moment", "not ready"), ("No speech detected", "No words"), ("dictation stopped: lost the connection", "connection"), ("dictation stopped: lost the microphone", "disconnected"),
        ("dictation stopped: after 1m with no new words", "can't listen"),
    ] {
        let s = trouble(it_says).unwrap_or_else(|| panic!("nothing for {it_says}"));
        assert!(s.contains(we_say), "{it_says} became {s}");
        assert!(kit.text_width(&s, 11.5, false, 1.0) <= 364.0, "does not fit on the notch: {s}");
    }
}

#[test]
fn listens_only_in_a_folder_already_trusted() {
    use crate::voice::trusted;
    let home = std::env::temp_dir().join(format!("notch-voice-{:x}", sys::random()));
    let (a, b, none) = (home.join("a"), home.join("b"), Path::new(""));
    for d in [&a, &b] { fs::create_dir_all(d.join("inner")).unwrap() }
    for i in 0..9 { fs::write(a.join("inner").join(i.to_string()), "").unwrap() }
    assert_eq!(trusted(none, &home), None);
    let name = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let write = |yes_b: bool| fs::write(home.join(".claude.json"), format!(r#"{{"projects":{{"C:/Windows":{{"hasTrustDialogAccepted":true}},"{}":{{"hasTrustDialogAccepted":true}},"{}":{{"hasTrustDialogAccepted":{yes_b}}},"{}/gone":{{"hasTrustDialogAccepted":true}}}}}}"#, name(&a), name(&b), name(&home))).unwrap();
    write(true);
    assert_eq!(trusted(none, &home).as_ref(), Some(&b), "the one with the least in it");
    write(false);
    assert_eq!(trusted(none, &home).as_ref(), Some(&a));
    // Another account has its own list.
    assert_eq!(trusted(&a, &home), None);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn follows_a_real_dictation() {
    // What Claude Code 2.1.357 wrote while a sentence was spoken. The blank after the "$" does not break lines.
    let mut s = crate::voice::Screen::new();
    s.take("\x1b[2J\x1b[HClaude Code v2.1.357\r\nOpus 5.6 with high effort · Claude Pro\r\n~\\VS Code\\PROJECTS\r\nwarning: Safe mode\r\nRestart without\r\n\r\nmanual mode on\r\n$ ".as_bytes());
    s.take("  \x1b[?25l\x1b[7;1Hmanual mode on  ·  keep holding…\x1b[K\r\n$\u{a0}\x1b[K\x1b[3C\x1b[?25h".as_bytes());
    assert!(s.words().unwrap().is_empty() && !s.around().contains("listening"));
    s.take("\x1b[?25l\x1b[7;1Hmanual mode on\x1b[K\r\nlistening…\x1b[K\r\n$\x1b[?25h".as_bytes());
    assert!(s.words().unwrap().is_empty() && s.around().contains("listening…"));
    s.take("\u{a0} Please".as_bytes()); s.take(b" add a"); s.take(b" dark");
    assert_eq!(s.words().unwrap(), "Please add a dark");
    s.take("\x1b[?25l\x1b[8;1HTranscribing…\x1b[K\r\n$\u{a0} Please add a dark mode switch.\x1b[K\x1b[?25h".as_bytes());
    assert_eq!(s.words().unwrap(), "Please add a dark mode switch.");
    assert!(s.around().contains("Transcribing"));
    s.take("\x1b[?25l\x1b[8;1H$\u{a0} Please add a dark mode switch.\x1b[K\r\n\x1b[K\x1b[8;34H\x1b[?25h".as_bytes());
    assert_eq!(s.words().unwrap(), "Please add a dark mode switch.");
    assert!(!s.around().contains("Transcribing"));
}

#[test]
fn urdu_runs_from_right_to_left() {
    use crate::gfx::{leftward, Kit};
    for (s, yes) in [("", false), ("hello", false), ("123 !", false), ("میں React app بنا رہا ہوں", true), ("React app بنا رہا ہوں", false), ("1. یہ پہلا ہے", true), ("• یہ", true), ("🙂 یہ", true), ("🙂 ok", false), ("۱۲۳", false), ("\u{200F}React", true)] {
        assert_eq!(leftward(s), yes, "{s}");
    }
    let mut kit = Kit::new();
    let marks = ['\u{200E}', '\u{200F}'];
    // Every line runs the way its paragraph does, whatever it starts with, and no word is lost.
    for (s, yes) in [("یہ ایک لمبا پیغام ہے React app message box deadline میں جو ایک سے زیادہ لائنوں میں آنا چاہیے Visual Studio Code اور ٹھیک نظر آنا چاہیے", true), ("Here is what you said: یہ ایک لمبا پیغام ہے جو ایک سے زیادہ لائنوں میں آنا چاہیے اور ٹھیک نظر آنا چاہیے", false)] {
        for width in [60.0, 110.0, 170.0, 230.0] {
            let lines = kit.wrap(s, 13.0, false, 1.25, width);
            assert!(lines.len() > 2 && lines.iter().all(|l| leftward(l) == yes), "{lines:?}");
            assert_eq!(lines.iter().map(|l| l.trim_start_matches(marks)).collect::<Vec<_>>().join(" "), s);
        }
    }
    // Emoji and letters with marks stay whole, even with no blank anywhere.
    for one in ["👨\u{200D}👩\u{200D}👧", "👍🏽", "❤\u{FE0F}", "🙂", "مُّ"] {
        let s = one.repeat(70);
        for width in [5.0, 40.0, 101.0, 333.0] {
            let lines = kit.wrap(&s, 13.0, false, 1.0, width);
            assert!(lines.iter().all(|l| l.trim_start_matches(marks).replace(one, "").is_empty()), "{one} was cut: {lines:?}");
            assert_eq!(lines.iter().map(|l| l.trim_start_matches(marks)).collect::<String>(), s);
        }
    }
}

#[test]
fn sees_programs_off() {
    use std::{io::Read, os::windows::process::CommandExt, process::{Child, Command, Stdio}, time::Instant};
    // Without a window: Windows would open a terminal for each of them, in front of whoever is at the PC.
    let run = |s: &str| { let mut c = Command::new("cmd"); c.args(["/d", "/c", s]).creation_flags(0x0800_0000); c };
    let once = |c: Command| claude::once(c, &sys::Job::new());
    assert_eq!(once(run("echo hi")).unwrap(), (true, "hi".into()));
    assert_eq!(once(run("echo no 1>&2 & exit 3")).unwrap(), (false, "no".into()));
    assert!(once(Command::new("no-such-program-here")).is_err());
    // More than a pipe holds must not block it, and only the end is kept.
    let (ok, s) = once(run("for /l %i in (1,1,9000) do @echo line %i")).unwrap();
    assert!(ok && s.ends_with("line 9000") && s.len() <= 1 << 16);
    // One that leaves something behind: that has to go too, or this would take a minute. The same job serves twice.
    let (t, job) = (Instant::now(), sys::Job::new());
    for _ in 0..2 { assert!(claude::once(run("start /b ping -n 60 127.0.0.1"), &job).unwrap().0) }
    // Its output stays open for as long as anything of it runs.
    let start = |s: &str| { let mut c = run(s).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap(); let j = sys::Job::with(std::os::windows::io::AsRawHandle::as_raw_handle(&c)); let o = c.stdout.take().unwrap(); (c, j, o) };
    let over = |mut c: Child, mut o: std::process::ChildStdout| { let mut rest = vec![]; o.read_to_end(&mut rest).unwrap(); c.wait().unwrap(); };
    // One that does not want to end, together with what it has started.
    let (c, j, o) = start("ping -n 60 127.0.0.1 >nul"); j.end(); over(c, o);
    // What it left behind has no parent any more, so only the job knows it.
    let (mut c, j, o) = start("start /b ping -n 60 127.0.0.1"); c.wait().unwrap(); j.end(); over(c, o);
    // Whoever holds on to them is gone, as when the notch crashes.
    let (c, j, o) = start("ping -n 60 127.0.0.1"); drop(j); over(c, o);
    assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
    // Let go of first, it goes on.
    let t = Instant::now();
    let (c, j, o) = start("ping -n 3 127.0.0.1"); assert!(!j.shows()); j.hold(false); drop(j); over(c, o);
    assert!(t.elapsed().as_millis() > 1_500, "{:?}", t.elapsed());
}

/// What Claude Code asks and what it is told, without one.
#[test]
fn answers_every_question() {
    use claude::{Chat, Config, Kind};
    let ask = |id: &str, tool: &str| format!(r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"{tool}","input":{{"command":"do {id}"}}}}}}"#);
    let (mut c, told) = Chat::wired();
    let heard = |id: &str| { let s = told.try_recv().unwrap(); assert!(s.contains(&format!("\"request_id\":\"{id}\"")) && s.contains("control_response"), "{s}"); Json::parse(&s).unwrap() };
    let shown = |c: &Chat| c.entries.iter().filter(|e| e.kind == Kind::Ask).count();
    // It may want several things at once. They are shown one after the other, and each gets its answer.
    for id in ["a", "b", "x", "c", "y"] { c.feed(&ask(id, "Bash"), 0.0) }
    assert!(shown(&c) == 1 && c.entries.last().unwrap().text.ends_with("do a") && c.ask.as_ref().unwrap().fresh());
    c.feed(r#"{"type":"control_cancel_request","request_id":"x"}"#, 0.0); // it has changed its mind about one of them
    c.allow();
    assert_eq!(heard("a").get("response").unwrap().get("response").unwrap().text("behavior"), "allow");
    assert!(shown(&c) == 2 && c.entries.last().unwrap().text.ends_with("do b") && c.ask.as_ref().unwrap().fresh());
    c.deny("use tabs");
    assert!(heard("b").get("response").unwrap().get("response").unwrap().text("message").ends_with("use tabs"));
    assert!(c.entries.last().unwrap().text.ends_with("do c"));
    c.feed(r#"{"type":"control_cancel_request","request_id":"c"}"#, 0.0); // and about the one in view
    assert!(shown(&c) == 4 && c.entries.last().unwrap().text.ends_with("do y"));
    c.allow();
    heard("y");
    assert!(c.ask.is_none());
    // Questions with choices, two in one, and leave to do something right behind them.
    c.feed(r#"{"type":"control_request","request_id":"q","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which?","options":[{"label":"One"},{"label":"Two"}]},{"question":"And?","multiSelect":true,"options":[{"label":"A"},{"label":"B"}]}]}}}"#, 0.0);
    c.feed(&ask("z", "Write"), 0.0);
    c.pick(1);
    assert!(c.ask.as_ref().unwrap().question().unwrap().text == "And?" && c.ask.as_ref().unwrap().fresh());
    c.pick(0); c.pick(1); c.picked_all();
    let j = heard("q");
    let a = j.get("response").unwrap().get("response").unwrap().get("updatedInput").unwrap().get("answers").unwrap();
    assert_eq!((a.text("Which?"), a.text("And?")), ("Two", "A, B"));
    assert!(c.ask.as_ref().unwrap().questions.is_empty());
    // Something it can't show gets an answer too, or Claude would wait for ever.
    c.feed(r#"{"type":"control_request","request_id":"e","request":{"subtype":"elicitation","message":"Which colour?"}}"#, 0.0);
    assert_eq!(heard("e").get("response").unwrap().text("subtype"), "error");
    assert!(c.entries.last().unwrap().text.contains("Which colour?") && c.ask.is_some());
    // The end of the turn takes away whatever is left.
    c.feed(&ask("w", "Bash"), 0.0);
    c.feed(r#"{"type":"result","is_error":false,"result":"ok"}"#, 0.0);
    assert!(c.ask.is_none() && told.try_recv().is_err());

    // A message that had to wait for the last answer starts a turn of its own.
    c.send("one", Config::default(), std::ptr::null_mut(), 5.0);
    c.send("two", Config::default(), std::ptr::null_mut(), 6.0);
    assert!(c.busy && told.try_iter().count() == 2);
    let init = r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-opus-5-6"}"#;
    c.feed(init, 7.0);
    c.feed(r#"{"type":"result","is_error":false,"result":"1"}"#, 8.0);
    assert!(!c.busy);
    c.feed(init, 9.0);
    assert!(c.busy && c.since == 9.0);
    // Settings changed meanwhile leave the running one alone.
    c.send("three", Config { model: "haiku".into(), ..Default::default() }, std::ptr::null_mut(), 10.0);
    assert!(told.try_recv().unwrap().contains("three"));
    // Stopping asks Claude Code to, and then waits for it.
    c.stop(11.0); c.stop(12.0);
    assert!(told.try_recv().unwrap().contains(r#""subtype":"interrupt""#) && told.try_recv().is_err() && c.busy);
    c.feed(&ask("late", "Bash"), 12.0);
    assert!(c.ask.is_none());
    c.feed(r#"{"type":"result","is_error":true,"result":""}"#, 13.0);
    assert!(!c.busy && c.entries.last().unwrap().text == "Stopped.");
    // The same for what runs in the background.
    c.feed(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"j1"},{"task_id":"j2"}]}"#, 14.0);
    c.stop(15.0);
    let ends: Vec<String> = told.try_iter().collect();
    assert!(ends.len() == 2 && ends[0].contains("stop_task") && ends[0].contains("j1") && ends[1].contains("j2"));
    c.feed(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#, 16.0);
    assert!(c.jobs.is_empty() && c.entries.iter().filter(|e| e.text == "Stopped.").count() == 2);
}

#[test]
fn gives_unread_words_back() {
    use claude::{Chat, Config};
    // The folder is gone: the reason is told, and what you wrote is not lost.
    let mut c = Chat::new();
    c.send("first", Config { folder: r"C:\no\such\folder".into(), ..Default::default() }, std::ptr::null_mut(), 0.0);
    c.send("second", Config::default(), std::ptr::null_mut(), 0.0);
    let t = std::time::Instant::now();
    while c.busy && t.elapsed().as_secs() < 5 { c.hear(0.0); std::thread::sleep(std::time::Duration::from_millis(5)) }
    assert_eq!(c.back.take().as_deref(), Some("first\nsecond"));
    assert!(c.entries.last().unwrap().text.contains("does not exist"));
    // Stopped before it had read a word.
    let (mut c, told) = Chat::wired();
    c.starting = true;
    c.send("a wrong one", Config::default(), std::ptr::null_mut(), 0.0);
    c.stop(1.0);
    assert!(c.back.as_deref() == Some("a wrong one") && !c.busy && told.try_iter().count() == 2);
}

#[test]
fn sweeps_empty_folders_only() {
    let all = std::env::temp_dir().join(format!("notch-sweep-{}", std::process::id()));
    let make = |p: &str| fs::create_dir_all(all.join(p)).unwrap();
    for p in [r"x\mine\tasks", r"x\mine\started", r"x\other\tasks", r"y\mine\tasks", r"y\mine\started"] { make(p) }
    fs::write(all.join(r"y\mine\tasks\out.txt"), "kept").unwrap();
    claude::sweep(&all, "", true);
    assert!(all.join(r"x\mine\started").is_dir());
    fs::write(all.join(r"y\mine\tasks\b1.output"), "printed").unwrap();
    claude::sweep(&all, "mine", false);
    assert!(!all.join(r"x\mine").exists() && all.join(r"x\other\tasks").is_dir());
    assert!(all.join(r"y\mine\tasks\out.txt").is_file() && !all.join(r"y\mine\started").exists());
    // What a command has printed stays for as long as the conversation can go on.
    assert!(all.join(r"y\mine\tasks\b1.output").is_file());
    for p in [r"z\mine\tasks", r"z\mine\scratchpad"] { make(p) }
    for f in [r"z\mine\tasks\b2.output", r"z\mine\scratchpad\made for you.output"] { fs::write(all.join(f), "x").unwrap() }
    claude::sweep(&all, "mine", true);
    assert!(all.join(r"y\mine\tasks\out.txt").is_file() && !all.join(r"y\mine\tasks\b1.output").exists());
    assert!(!all.join(r"z\mine\tasks").exists() && all.join(r"z\mine\scratchpad\made for you.output").is_file());
    // What it tries out as it starts: only its own, and only if nothing else is in there.
    let trial = |n: &str| { make(n); fs::write(all.join(n).join("probe"), "x").unwrap() };
    trial("fswatch-probe-before");
    std::thread::sleep(std::time::Duration::from_millis(60));
    let since = std::time::SystemTime::now();
    std::thread::sleep(std::time::Duration::from_millis(60));
    trial("fswatch-probe-ours"); trial("fswatch-probe-full"); trial("something else");
    fs::write(all.join(r"fswatch-probe-full\more"), "x").unwrap();
    claude::sweep_trial(&all, since);
    let left = |n: &str| all.join(n).exists();
    assert!(!left("fswatch-probe-ours") && left("fswatch-probe-before") && left(r"fswatch-probe-full\more") && left(r"something else\probe"));
    fs::remove_dir_all(&all).unwrap();
}

#[test]
fn knows_which_programs_belong_together() {
    // Number, number of the parent, start. The parent of 50 also had the number 10, but long before ours.
    let all = [(1, 0, 1), (10, 1, 100), (11, 10, 110), (12, 11, 120), (13, 12, 115), (50, 10, 40), (51, 50, 130), (60, 1, 90), (70, 11, 110)];
    let of = |root| sys::family(root, &all).iter().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(of((10, 100)), [10, 11, 12, 70]);
    assert_eq!(of((50, 40)), [50, 51]);
    // The number is in use again by something else.
    assert!(of((10, 99)).is_empty() && of((99, 5)).is_empty());
    // A program that is its own parent, or two that are each other's, must not keep us busy for ever.
    assert_eq!(sys::family((1, 5), &[(1, 1, 5), (2, 1, 5)]).len(), 2);
    assert_eq!(sys::family((1, 5), &[(1, 2, 5), (2, 1, 5)]).len(), 2);
}

#[test]
fn hears_about_background_jobs() {
    let said = |s: &str| { let v = std::cell::RefCell::new(vec![]); claude::read(s, &|e| v.borrow_mut().push(e)); v.into_inner() };
    assert_eq!(said(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a"},{"task_id":"b"}]}"#), [claude::Event::Jobs(vec!["a".into(), "b".into()])]);
    assert_eq!(said(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#), [claude::Event::Jobs(vec![])]);
    assert_eq!(said(r#"{"type":"system","subtype":"task_started","task_id":"a"}"#), []);
    // Something deep that Claude asks leave for must not get lost, and nonsense must not exhaust us.
    let deep = |n: usize| "[".repeat(n) + &"]".repeat(n);
    assert!(Json::parse(&deep(100)).is_some() && Json::parse(&deep(100_000)).is_none());
}

#[test]
fn waits_for_a_file_that_is_being_written() {
    let home = std::env::temp_dir().join(format!("notch-half-{:x}", sys::random()));
    fs::create_dir_all(home.join("a")).unwrap();
    let all = format!(r#"{{"projects":{{"{}":{{"hasTrustDialogAccepted":true}}}}}}"#, home.join("a").to_string_lossy().replace('\\', "/"));
    fs::write(home.join(".claude.json"), &all[..all.len() / 2]).unwrap();
    let (file, whole) = (home.join(".claude.json"), all.clone());
    let writer = std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(70)); fs::write(file, whole).unwrap() });
    assert_eq!(crate::voice::trusted(Path::new(""), &home), Some(home.join("a")));
    writer.join().unwrap();
    fs::remove_dir_all(home).unwrap();
}

/// While an answer comes in piece by piece, only its end is cut into lines again. That must give the same as cutting it all.
#[test]
fn cuts_a_growing_answer_like_a_whole_one() {
    use crate::{claude::Chat, gfx::Kit};
    let mut kit = Kit::new();
    let pieces = ["word ", "**bold** ", "`code` ", "\n", "\n\n", "\n\n\n", "# Title\n", "- item ", "```rust\n", "```\n", "```", "\tlet a = 1;\n", "یہ ایک پیغام ہے ", "🙂 ", "a very long piece of text that takes more than one line of the notch all by itself, really ", "[link](https://a.b) ", "   ", "x"];
    let mut n = 5u64;
    let mut dice = |of: usize| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (n >> 33) as usize % of };
    for round in 0..40 {
        let (mut grown, mut all) = (Chat::new(), String::new());
        for step in 0..60 {
            let s = pieces[dice(pieces.len())];
            grown.bench(s);
            all += s;
            if dice(3) == 0 { continue } // sometimes several pieces come at once
            // Moving to a screen of another size starts over.
            let scale = if round % 4 == 3 && step > 30 { 1.5 } else { 1.0 };
            grown.lay(&mut kit, scale, 364.0);
            let mut whole = Chat::new();
            whole.bench(&all);
            whole.lay(&mut kit, scale, 364.0);
            assert_eq!(grown.entries[0].lines, whole.entries[0].lines, "after {all:?}");
            assert_eq!(grown.total, whole.total);
        }
    }
}

/// Giving a window another size is slow, so it keeps one while the notch grows, shrinks or slides away inside it.
#[test]
fn window_keeps_its_size_while_the_notch_moves() {
    use crate::{gfx::Kit, notch::*, pages::Extra, voice::Voice, hacks::Hacks, claude::Chat};
    let e = Engine::new(State { open: (0..5).map(|i| Task { id: i, title: format!("Task {i}"), ..Default::default() }).collect(), ..Default::default() }, Clock { now: Box::new(sys::now), offset: sys::local_offset });
    let x = Extra { chat: Chat::new(), hacks: Hacks::new(std::env::temp_dir(), std::env::temp_dir().join("notch-page")), voice: Voice::new(std::env::temp_dir().join("notch-window")), accounts: vec![] };
    let mut kit = Kit::new();
    for scale in [1.0, 1.25, 1.75] {
        let mut n = Notch::new(&sys::wide("Static"), sys::primary_monitor(), 1.0);
        n.banish();
        n.scale = scale;
        let time = std::cell::Cell::new(1000.0);
        let mut run = |n: &mut Notch, ms: f64| {
            let (mut seen, end) = (vec![], time.get() + ms);
            while time.get() < end {
                let t = time.get();
                n.paint(&e, &x, &mut kit, 0x3EDCBE, t);
                let w = n.checked();
                if seen.last() != Some(&(w.r - w.l, w.b - w.t)) { seen.push((w.r - w.l, w.b - w.t)) }
                time.set(t + 13.88);
            }
            (seen, time.get())
        };
        n.fit(&e, &x, &mut Kit::new(), 1000.0);
        let (closed, now) = run(&mut n, 20.0);
        assert_eq!(closed.len(), 1);
        n.show_open(now);
        n.sync(&e, &x, now);
        n.grow(&e, &x, now);
        // As it was, then the largest on the way, then what it came to.
        let (sizes, _) = run(&mut n, 600.0);
        assert!(sizes.len() == 3 && sizes[0] == closed[0] && sizes[1].0 >= sizes[2].0 && sizes[1].1 >= sizes[2].1 && sizes[2].1 > closed[0].1, "{sizes:?}");
        // Another page, higher or lower.
        for page in [Page::Settings, Page::Stats, Page::Claude, Page::Hacks, Page::Tasks] {
            n.turn_to(page, time.get());
            n.grow(&e, &x, time.get());
            let (sizes, _) = run(&mut n, 500.0);
            assert!(sizes.len() <= 3, "{sizes:?}");
        }
        n.show_closed(time.get());
        n.fit(&e, &x, &mut Kit::new(), time.get());
        let (sizes, now) = run(&mut n, 500.0);
        assert!(sizes.len() <= 3 && sizes.last() == closed.last(), "{sizes:?} {closed:?}");
        n.tidy(now);
        n.slide.go(now, -40.0, 160.0); // full screen: off the top
        let (sizes, now) = run(&mut n, 150.0);
        assert_eq!(sizes.len(), 1);
        n.slide.go(now, 0.0, 260.0);
        let (sizes, _) = run(&mut n, 400.0);
        assert_eq!(sizes.last(), closed.last());
        unsafe { sys::DestroyWindow(n.hwnd) };
    }
}

#[test]
fn keeps_your_name_for_a_hackathon() {
    let own = |name: &str, url: &str| crate::hacks::own_name(&Json::parse(&format!(r#"{{"name":"{name}","url":"{url}"}}"#)).unwrap());
    assert_eq!(own("My cup", "https://aicup.com/2026"), "My cup");
    assert_eq!(own(crate::parse::site_name("https://aicup.com/2026"), "https://aicup.com/2026"), "");
    assert_eq!(own("AI Cup 2026", "https://aicup.com/2026"), "AI Cup 2026");
}

#[test]
fn tells_why_it_ended() {
    let said = |s: &str| { let mut x = crate::voice::Screen::new(); x.take(s.as_bytes()); x.parting() };
    assert_eq!(said(""), "no reason given");
    assert_eq!(said("Error: it is broken\r\n"), "Error: it is broken");
    assert_eq!(said("manual mode on\r\nlistening…\r\n$\u{a0} Please add"), "no reason given");
    assert_eq!(said("manual mode on\r\nlistening…\r\n$\u{a0} Please add\r\n\r\nFATAL ERROR: out of memory\r\n\r\n"), "FATAL ERROR: out of memory");
}

/// Whatever is in the files and messages that we read, damaged in thousands of ways: nothing may crash or hang.
#[test]
fn survives_damaged_input() {
    use crate::{claude::plain, gfx::{leftward, Kit}, hacks, parse::*, store::read_time, voice::Screen};
    let more = |name: &str, usual: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual);
    let mut n = more("STORM_SEED", 77);
    let mut dice = |of: usize| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (n >> 33) as usize % of.max(1) };
    let now = sys::now();
    let samples: Vec<String> = [
        r#"{"Version":1,"Open":[{"Id":"0f0e0d0c-0b0a-4908-8706-050403020100","Title":"Write report","Link":"https://a.b/c?d=e#f","PlannedSeconds":1200,"ElapsedSeconds":12.5,"CreatedAt":"2026-12-23T10:00:00.1234567+05:00","DoneAt":null,"TimeUpAnnounced":true}],"Done":[],"FocusByDay":{"2026-12-23":100.5},"Paused":false,"Settings":{"Accent":"mint","HotkeyModifiers":7,"HotkeyKey":32}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"یہ ایک **پیغام** ہے 🙂"}},"parent_tool_use_id":null}"#,
        r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which?","multiSelect":true,"options":[{"label":"A","description":"b"}]}]}}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"dir","description":"List"}},{"type":"text","text":"x"}]}}"#,
        r#"{"type":"result","is_error":false,"result":"done \u06cc\ud83d\ude42","tasks":[{"task_id":"a"}]}"#,
        r#"{"id":"k","name":"AI Cup","url":"https://aicup.com","timezone":"Asia/Karachi","registrationDeadline":"2026-12-25T10:00:00.000Z","start":"2026-12-26T10:00:00.000Z","submissionDeadline":"2026-12-30T10:00:00+05:00","isRegistered":true,"details":{"community":"https://x.y","prize":"1"},"addedAt":"2026-12-01T10:00:00.000Z"}"#,
        "# Title\n- [link](https://a.b/c) and **bold** `code`\n```rust\nlet a = 1;\n```\n1. یہ ایک لمبا پیغام ہے 👨‍👩‍👧",
        "Buy milk 25m https://www.shop.com/a_b?c=d 1h 30 min [x](y) tomorrow 10:30",
        "\x1b]0;✳ Claude Code\x07manual mode on\r\n$\u{a0} یہ ایک\x1b[K\x1b[10;2H\x1b[3P\x1b[2@\x1b[1J\x1b[5X\x1b7\x1b8\x1b[999;999H👍🏽\r\n",
        "2026-12-23T10:00:00.1234567+05:00", "https://user:pw@[::1]:8080/a/../b?c#d",
    ].map(String::from).to_vec();
    let bits: Vec<&[u8]> = vec![b"\"", b"\\", b"{", b"}", b"[", b"]", b"\\u", b"\\ud83d", b"-", b"1e999", b"99999999999999999999", b"\x1b[", b"\x1b]", b"\xd9", b"\xf0\x9f", b"\n", b"\r\n", b"```", b"**", b"](", b":", b"://", b"%", b"\0", "\u{200d}".as_bytes(), "\u{fe0f}".as_bytes(), "\u{202e}".as_bytes(), b" ", b"\t", b"+99:99", b"T", b".", b";"];
    let mut kit = Kit::new();
    let mut screen = Screen::new();
    let start = std::time::Instant::now();
    for round in 0..more("STORM", 6000) {
        let mut b = samples[dice(samples.len())].clone().into_bytes();
        for _ in 0..1 + dice(5) {
            let at = dice(b.len() + 1);
            match dice(6) {
                0 => b.truncate(at),
                1 => { b.splice(at..at, bits[dice(bits.len())].iter().copied()); }
                2 => { let to = (at + dice(12)).min(b.len()); b.drain(at..to); }
                3 => { let to = (at + dice(30)).min(b.len()); let part = b[at..to].to_vec(); b.splice(at..at, part); }
                4 => if at < b.len() { b[at] = dice(256) as u8 },
                _ => { let other = samples[dice(samples.len())].as_bytes(); let i = dice(other.len()); b.splice(at..at, other[i..].iter().copied()); }
            }
        }
        screen.take(&b);
        let _ = (screen.words(), screen.around(), screen.parting(), screen.ready());
        let s = String::from_utf8_lossy(&b).into_owned();
        claude::read(&s, &|_| {});
        if let Some(j) = Json::parse(&s) {
            let mut o = String::new();
            j.write(&mut o, (round % 2 == 0).then_some(0));
            assert_eq!(Json::parse(&o).as_ref(), Some(&j));
            let _ = (hacks::countdown(&j, now), hacks::progress(&j, now), hacks::link(&j, now), hacks::community(&j), hacks::own_name(&j));
        }
        let _ = (read_time(&s), normalize_link(&s), parse_link(&s), site_name(&s), leftward(&s), crate::voice::trouble(&s));
        if let Some(p) = parse(&s) { let _ = parse(&p.title); }
        let mut code = false;
        for (l, _) in plain(&s, &mut code) { if round % 4 == 0 { kit.wrap(&l, 13.0, false, 1.25, 20.0 + dice(400) as f32); } }
    }
    assert!(more("STORM", 0) > 0 || start.elapsed().as_secs() < 60, "something is very slow: {:?}", start.elapsed());
}

/// A notch narrower than its own corners cannot happen, but must not crash either.
#[test]
fn draws_any_size() {
    use crate::gfx::*;
    let mut c = Canvas::new(80, 40);
    for w in 0..80 { for h in 0..40 { for ear in [0, 1, 7, 20, 60] { for radius in [0.0, 3.0, 25.0, 90.0] { for border in [None, Some((1, TEXT)), Some((3, TEXT)), Some((50, TEXT))] { cut(&mut c, w, h, ear, radius, border) } } } } }
    c.origin = (30, -10);
    cut(&mut c, 80, 40, 10, 25.0, Some((2, TEXT)));
}

/// The border follows the whole shape without a gap, looks the same on both sides, and changes neither the shape nor
/// what is inside. Without it nothing is drawn.
#[test]
fn a_border_runs_all_the_way_round() {
    use crate::gfx::*;
    for (thick, ear, radius) in [(1, 10, 10.0), (2, 13, 12.5), (2, 13, 25.0), (3, 20, 40.0), (6, 40, 80.0)] {
        let (w, h) = (300, 200);
        let [mut plain, mut lined] = [(); 2].map(|_| Canvas::new(w, h));
        for c in [&mut plain, &mut lined] { wipe(c, w, h) }
        cut(&mut plain, w, h, ear, radius, None);
        cut(&mut lined, w, h, ear, radius, Some((thick, 0xFFFFFF)));
        let lit = |x: i32, y: i32| lined.whole(x, y) & 0xFF;
        for y in 0..h { for x in 0..w {
            assert_eq!(plain.whole(x, y) & 0xFFFFFF, 0);
            assert_eq!(plain.alpha(x, y), lined.alpha(x, y), "the shape changed at {x} {y}");
            assert_eq!(lit(x, y), lit(w - 1 - x, y), "uneven at {x} {y}");
            assert!(lit(x, y) <= lined.alpha(x, y) + 1, "brighter than it is solid at {x} {y}");
        } }
        // Every row and every column between the corners crosses the line once, and it is as thick as it should be there.
        let sum = |v: &mut dyn Iterator<Item = u32>| v.sum::<u32>() as f32 / 255.0;
        for y in 0..h - thick { assert!(sum(&mut (0..w / 2).map(|x| lit(x, y))) >= thick as f32 * 0.9, "a gap in row {y}: {thick} {ear} {radius}") }
        for x in ear + thick..w - ear - thick { assert!(sum(&mut (h / 2..h).map(|y| lit(x, y))) >= thick as f32 * 0.9, "a gap in column {x}: {thick} {ear} {radius}") }
        let (side, below) = (sum(&mut (0..w / 2).map(|x| lit(x, h / 2))), sum(&mut (0..h).map(|y| lit(w / 2, y))));
        assert!(side == thick as f32 && below == thick as f32, "{side} {below} {thick}");
    }
}

#[test]
fn a_very_long_chat_stays_small() {
    let mut c = claude::Chat::new();
    for i in 0..3000 { c.note(&format!("{i} {}", "x".repeat(1000))) }
    assert!(c.entries.len() > 100 && c.entries.iter().map(|e| e.text.len()).sum::<usize>() < 420_000);
    assert!(c.entries.last().unwrap().text.starts_with("2999 "));
    // Even when a single one is larger than all may be together.
    for i in 0..20 { c.note(&format!("{i} {}", "y".repeat(500_000))) }
    assert!(c.entries.len() <= 12 && c.entries.last().unwrap().text.starts_with("19 "));
}

#[test]
fn clears_away_what_is_still_held_for_a_moment() {
    let d = std::env::temp_dir().join(format!("notch-clear-{:x}", sys::random()));
    fs::create_dir_all(d.join("a").join("b")).unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::OpenOptions::new().write(true).create(true).share_mode(0).open(d.join("a").join("file")).unwrap();
    let t = std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(400)); drop(held) });
    hacks::clear_away(&d);
    assert!(!d.exists());
    t.join().unwrap();
    hacks::clear_away(&d); // nothing there is fine too
}

#[test]
fn says_why_a_hackathon_has_no_dates() {
    let say = |ok, empty, s: &str| hacks::outcome(ok, empty, s).0;
    let saved = "Saved UniAgent: Uni agents. register by not set · starts not set · submit by not set (your time).";
    let hand = "Enter or check by hand in the panel: registration deadline, start date, submission deadline.";
    assert!(say(true, true, &format!("{saved}\nClaude Haiku 5.5 gave no answer (api-error).\n{hand}")).contains("usage limit"));
    assert_eq!(say(true, true, &format!("{saved}\nThe page answered HTTP 404.\n{hand}")), "Saved, but the page was not read. The page answered HTTP 404.");
    assert_eq!(say(true, true, &format!("{saved}\n{hand}")), "Saved, but the page names no dates.");
    assert_eq!(say(true, true, saved), "Saved, but the page names no dates.");
    assert_eq!(hacks::outcome(true, false, &format!("{saved}\nConfirm the dates from the strip when they look right.")), ("Done. The page has been read.".into(), false));
    assert_eq!(say(false, true, "Claude Code is not installed on this PC, or could not be found."), "Saved, but the page was not read. Claude Code is not installed on this PC, or could not be found.");
    assert_eq!(say(false, true, ""), "Saved, but the page was not read. ");
}

#[test]
fn lets_claude_go_when_it_is_not_needed() {
    use claude::done_with;
    let s = 1000.0;
    assert!(!done_with(30.0 * s, 0.0, 0)); // looked at: a minute
    assert!(done_with(61.0 * s, 0.0, 0));
    assert!(!done_with(40.0 * s, 10.0 * s, 0) && done_with(40.0 * s, 16.0 * s, 0)); // left ten and sixteen seconds ago
    assert!(!done_with(5.0 * s, 900.0 * s, 0) && done_with(16.0 * s, 900.0 * s, 0)); // answered while nobody looked
    assert!(!done_with(3000.0 * s, 3000.0 * s, 1) && done_with(3700.0 * s, 0.0, 1)); // something still runs
}

#[test] #[ignore]
fn bench() {
    use crate::{gfx::*, notch::*, pages::*, voice::Voice, hacks::Hacks, claude::Chat};
    use std::time::Instant;
    let e = Engine::new(State { open: (0..6).map(|i| Task { id: i, title: format!("A task with a title, number {i}"), ..Default::default() }).collect(), ..Default::default() }, Clock { now: Box::new(sys::now), offset: sys::local_offset });
    let mut x = Extra { chat: Chat::new(), hacks: Hacks::new(std::env::temp_dir(), std::env::temp_dir().join("notch-page")), voice: Voice::new(std::env::temp_dir().join("notch-bench")), accounts: vec![] };
    let (mut kit, mut n) = (Kit::new(), Notch::new(&sys::wide("Static"), sys::primary_monitor(), 1.0));
    let t0 = Instant::now();
    let t = || t0.elapsed().as_secs_f64() * 1000.0;
    n.show_open(t()); n.sync(&e, &x, t()); std::thread::sleep(std::time::Duration::from_millis(500));
    let time = |name: &str, times: usize, f: &mut dyn FnMut()| { let mut best = f64::MAX; for _ in 0..times { let s = Instant::now(); f(); best = best.min(s.elapsed().as_secs_f64()) } eprintln!("{name:34} {:7.0} us", best * 1e6) };
    time("tasks page, one picture", 200, &mut || n.paint(&e, &x, &mut kit, 0x3EDCBE, t()));
    n.turn_to(Page::Claude, t());
    x.chat.bench(&"some words that come one after the other, as they do. ".repeat(12));
    for size in [1, 4, 16] {
        for _ in 0..size * 2 { x.chat.bench(&("\n\n".to_string() + &"some words that come one after the other, as they do. ".repeat(9))) }
        time(&format!("cut {} KB into lines again", x.chat.last_answer().unwrap().len() / 1024), 40, &mut || { x.chat.bench("x "); x.chat.lay(&mut kit, n.scale, CHAT_WIDTH) });
    }
    n.grow(&e, &x, t()); std::thread::sleep(std::time::Duration::from_millis(500));
    time("chat page, one picture", 200, &mut || n.paint(&e, &x, &mut kit, 0x3EDCBE, t()));
    let mut c = Canvas::new(560, 440);
    time("  wipe", 200, &mut || wipe(&mut c, 560, 440));
    time("  cut", 200, &mut || cut(&mut c, 560, 440, 13, 25.0, Some((2, TEXT))));
    time("  16 lines of text", 200, &mut || { let mut p = Pen { c: &mut c, kit: &mut kit, scale: n.scale, ox: 13, oy: 0, right: 540, bottom: 440, opacity: 1.0 }; for i in 0..16 { p.text("some words that come one after the other, as they do. some", 14.0, 20.0 + 18.0 * i as f32, 366.0, 13.0, false, None, TEXT) } });
    time("  measure 16 lines", 200, &mut || for _ in 0..16 { kit.text_width("some words that come one after the other, as they do. some", 13.0, false, 1.25); });
    let r = n.body; time("  hand it to Windows", 200, &mut || unsafe { let (pos, size, from) = (sys::POINT { x: r.l, y: r.t }, sys::POINT { x: 546, y: 440 }, sys::POINT::default()); sys::UpdateLayeredWindow(n.hwnd, std::ptr::null_mut(), &pos, &size, c.dc, &from, 0, &0x01FF_0000, 2); });
    // The same with the window on the screen, in processor time.
    #[link(name = "kernel32")] extern "system" { fn QueryThreadCycleTime(h: isize, c: *mut u64) -> i32; }
    let cycles = || { let mut c = 0; unsafe { QueryThreadCycleTime(-2, &mut c) }; c as f64 };
    let (s, c0) = (Instant::now(), cycles());
    while s.elapsed().as_millis() < 200 {}
    let per_us = (cycles() - c0) / 200_000.0;
    let (r, mut big) = (n.body, Canvas::new(600, 460));
    wipe(&mut big, 600, 460);
    cut(&mut big, 600, 460, 13, 25.0, None);
    let put = |w: i32, h: i32| unsafe { let (pos, size, from) = (sys::POINT { x: r.l, y: r.t }, sys::POINT { x: w, y: h }, sys::POINT::default()); sys::UpdateLayeredWindow(n.hwnd, std::ptr::null_mut(), &pos, &size, big.dc, &from, 0, &0x01FF_0000, 2); };
    put(560, 440);
    unsafe { sys::ShowWindow(n.hwnd, 8) };
    let spend = |name: &str, f: &mut dyn FnMut(i32)| { let c = cycles(); for i in 0..60 { f(i) } eprintln!("{name:44} {:7.0} us", (cycles() - c) / per_us / 60.0) };
    let flush = || unsafe { sys::DwmFlush(); };
    spend("wait for the screen", &mut |_| flush());
    spend("wait, twice", &mut |_| { flush(); flush() });
    spend("wait + same size, 560 x 440", &mut |_| { flush(); put(560, 440) });
    spend("wait + size changes, up to 560 x 440", &mut |i| { flush(); put(560 - i, 440 - i) });
    spend("wait + only the height changes", &mut |i| { flush(); put(560, 440 - i) });
    spend("wait + size changes, up to 240 x 100", &mut |i| { flush(); put(240 - i, 100 - i) });
    spend("wait + same size, 200 x 34", &mut |_| { flush(); put(200, 34) });
    unsafe { sys::DestroyWindow(n.hwnd) };
}

/// What the heap holds and what Windows gave it, in KB, and the private bytes of the program.
#[cfg(test)]
fn heap() -> (usize, usize, usize) {
    #[link(name = "kernel32")] extern "system" { fn GetProcessHeap() -> sys::H; fn HeapSummary(h: sys::H, f: u32, s: *mut [usize; 5]) -> i32; fn K32GetProcessMemoryInfo(p: isize, m: *mut [usize; 10], n: u32) -> i32; }
    let (mut s, mut m) = ([40usize, 0, 0, 0, 0], [80usize; 10]);
    unsafe { HeapSummary(GetProcessHeap(), 0, &mut s); K32GetProcessMemoryInfo(-1, &mut m, 80); }
    (s[1] / 1024, s[2] / 1024, m[9] / 1024)
}

#[test] #[ignore]
fn leak() {
    use crate::voice::*;
    let home = std::env::temp_dir().join("notch-leak");
    fs::create_dir_all(home.join("a")).unwrap();
    fs::write(home.join(".claude.json"), format!(r#"{{"projects":{{"{}":{{"hasTrustDialogAccepted":true}}}}}}"#, home.join("a").to_string_lossy().replace('\\', "/"))).unwrap();
    let mut v = Voice::new(home.join("voice"));
    let config = claude::Config::default();
    for round in 0..5 {
        let before = heap();
        sys::trim_memory();
        eprintln!("after {:4} dictations: {before:?} KB (heap holds, heap got, private), resting {:?} KB", round * 40, heap());
        for _ in 0..40 {
            v.start(&config, &home, std::ptr::null_mut(), 0.0);
            while v.on() { v.hear(); std::thread::sleep(std::time::Duration::from_millis(2)); }
            v.quit();
        }
    }
    eprintln!("last: {:?} {}", heap(), v.note);
    fs::remove_dir_all(home).unwrap();
}

// ---- sizes ----------------------------------------------------------------------------------------------------------

use crate::{gfx::Kit, notch::{largest, Act, Notch, Page, SIZES}, pages::{lay_hacks, Extra, CHAT_WIDTH}};

/// Tasks, a chat and hackathons. With `most`, as much of everything as there can be.
fn contents(most: bool) -> (Engine, Extra) {
    let (now, long) = (sys::now(), "with a title that is far too long to fit on one line of the notch, whatever its size is, so it has to be cut");
    let task = |i: u128, title: String| Task { id: i, title, link: most.then(|| "https://www.example.com/a".into()), planned: Some(3000), elapsed: if i == 1 { 754.0 } else { 0.0 }, created: now, ..Default::default() };
    let titles = ["Finish the report for Monday", "Call the bank", "یہ کام آج مکمل کرنا ہے 🙂", "Buy a new keyboard"];
    let open = (0..if most { 30 } else { 4 }).map(|i| task(i + 1, if most { format!("Task {i} {long}") } else { titles[i as usize].into() })).collect();
    let done = (0..if most { 9 } else { 3 }).map(|i| Task { id: 100 + i, title: if most { format!("Done {i} {long}") } else { "Write the invitation".into() }, elapsed: 1500.0, done: Some(now - i as i64 * SECOND), ..Default::default() }).collect();
    let mut e = Engine::new(State { open, done, ..Default::default() }, Clock { now: Box::new(sys::now), offset: sys::local_offset });
    if most { e.delete(30); }
    let mut chat = claude::Chat::new();
    chat.feed(r#"{"type":"system","subtype":"init","session_id":"s","model":"claude-opus-5-6"}"#, 0.0);
    chat.note("Which files are in here?");
    chat.bench(&if most { "Quite a few words of an answer that takes many lines on the notch.\n".repeat(40) } else { "There are **three** files:\n- report.docx\n- notes.txt\n- یہ ایک فائل ہے 🙂\n\nShall I open one of them for you?".into() });
    let time = |days: i64| { let ((y, m, d), s) = (civil((now + days * DAY).div_euclid(DAY)), 3600 * 9); format!("{y:04}-{m:02}-{d:02}T{:02}:00:00.000Z", s / 3600) };
    let hack = |i: i64| Json::parse(&format!(r#"{{"id":"h{i}","name":"{}","url":"https://aicup{i}.com","registrationDeadline":"{}","start":"{}","submissionDeadline":"{}","addedAt":"{}","details":{{"prize":"$10,000 in prizes","teamSize":"1 to 4","mode":"online","location":"Karachi","theme":"AI for everyone","community":"https://x.y","notes":"{}"}}}}"#,
        if most { format!("Hackathon {i} {long}") } else { format!("AI Cup {i}") }, time(i + 1), time(i + 3), time(i + 5), time(-2), if most { long.repeat(6) } else { "Bring your own laptop.".into() })).unwrap();
    let mut hacks = crate::hacks::Hacks::new(std::env::temp_dir(), std::env::temp_dir().join("notch-page"));
    hacks.events = (0..if most { 14 } else { 3 }).map(hack).collect();
    if most { hacks.note = long.repeat(4) }
    (e, Extra { chat, hacks, voice: crate::voice::Voice::new(std::env::temp_dir().join("notch-sizes")), accounts: ["", ".claude-work", ".claude-office", ".claude-office2"].map(String::from).to_vec() })
}

/// Turns to a page and lets it come to rest. The time goes on by itself.
fn show(n: &mut Notch, page: Page, e: &Engine, x: &mut Extra, kit: &mut Kit, t: &mut f64) {
    if !n.open { n.show_open(*t) }
    n.turn_to(page, *t);
    for _ in 0..3 {
        n.sync(e, x, *t);
        match page { Page::Claude => x.chat.lay(kit, n.scale, CHAT_WIDTH), Page::Hacks => lay_hacks(x, kit, n.scale, n.room()), _ => {} }
        n.grow(e, x, *t);
        *t += 1000.0;
        n.paint(e, x, kit, 0x3EDCBE, *t);
    }
    assert!(!n.dirty, "{page:?} does not come to rest");
}

/// However small the screen and however large the notch: all of every page is on the screen, and no two things that can
/// be pressed lie on top of each other.
#[test]
fn every_page_fits_every_screen() {
    let screens = [(1920, 1080), (3440, 1440), (1366, 768), (1280, 720), (1080, 1920), (2560, 1600), (3840, 2160), (1024, 768)];
    let ask = r#"{"type":"control_request","request_id":"q","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which of them?","multiSelect":true,"options":[{"label":"One","description":"the first"},{"label":"Two","description":"the second"},{"label":"Three","description":"the third"},{"label":"Four","description":"the fourth"}]}]}}}"#;
    // One screen after the other takes a minute.
    std::thread::scope(|all| for (w, h) in screens { all.spawn(move || {
    let (mut kit, mut t) = (Kit::new(), 1000.0);
    for dpi in [1.0, 1.25, 1.5, 2.0] { for (name, _, size) in SIZES {
        let mut n = Notch::new(&sys::wide("Static"), sys::primary_monitor(), 1.0);
        n.pretend(w, h, dpi * size);
        assert!(n.scale <= dpi * size && n.scale > 0.5);
        for (most, open_hack, asking) in [(false, false, false), (true, false, false), (true, true, true)] {
            let (e, mut x) = contents(most);
            if open_hack { x.hacks.view = Some("h1".into()) }
            if asking {
                x.chat.feed(ask, 0.0);
                (x.chat.busy, x.chat.limit) = (true, "95% of the 5-hour limit used".into());
                unsafe { sys::SetWindowTextW(n.boxes[1], sys::wide(&"a line\r\n".repeat(9)).as_ptr()) };
            }
            for page in [Page::Tasks, Page::Claude, Page::Hacks, Page::Stats, Page::Settings] {
                show(&mut n, page, &e, &mut x, &mut kit, &mut t);
                let (places, wide, high) = n.places();
                let what = format!("{page:?}, {name} on {w}x{h} at {dpi}, most: {most}");
                assert!(high * n.scale <= (h - 48) as f32 + 0.5, "{what}: {high} units of {} are too high", n.scale);
                assert!((wide + 20.0) * n.scale <= w as f32, "{what}: too wide");
                for (act, [l, t, r, b]) in &places {
                    assert!(*l >= 0.0 && *t >= 0.0 && *r <= wide + 0.6 && *b <= high + 0.6, "{what}: {act:?} at {l} {t} {r} {b} is not inside {wide} {high}");
                }
                let one: Vec<_> = places.iter().filter(|p| !matches!(p.0, Act::Blank | Act::Add | Act::Row(_) | Act::Words(_))).collect();
                for (i, (a, p)) in one.iter().enumerate() {
                    for (b, q) in &one[i + 1..] {
                        let over = (p[2].min(q[2]) - p[0].max(q[0])).min(p[3].min(q[3]) - p[1].max(q[1]));
                        assert!(a == b || over < 2.0, "{what}: {a:?} {p:?} and {b:?} {q:?} lie on top of each other");
                    }
                }
                let has = |a: Act| assert!(places.iter().any(|p| p.0 == a), "{what}: {a:?} is missing");
                match page {
                    Page::Tasks => { has(Act::Add); has(if most { Act::Undo } else { Act::Restore(100) }) }
                    Page::Claude => { has(Act::Add); has(Act::Mic); if asking { has(Act::Option(3)); has(Act::Picked) } }
                    Page::Hacks => if open_hack { has(Act::HackRemove); has(Act::HackAsk) } else { has(Act::Add) },
                    Page::Settings => {
                        for a in [Act::Size(0), Act::Size(3), Act::Switch(6), Act::Color(5), Act::Choice(2, 0), Act::Account, Act::Quit] { has(a) }
                        // The names on the left have room for themselves.
                        for (a, p) in &places { if matches!(a, Act::Size(_) | Act::Choice(..)) { assert!(p[0] >= 90.0, "{what}: {a:?} begins at {}", p[0]) } }
                    }
                    Page::Stats => {}
                }
            }
        }
        unsafe { sys::DestroyWindow(n.hwnd) };
    } }
    }); });
}

/// The pixel art grows with the notch, stays even, and is never wider than the pages are laid out for.
#[test]
fn pixels_grow_with_the_size() {
    use crate::gfx::{cell, cells, pixel_width};
    assert_eq!(SIZES.map(|s| cell(s.2)), [2.0, 2.5, 3.0, 4.0]);
    let widths = |n: i32, c: f32| (0..n).map(|k| cells(k + 1, n, c) - cells(k, n, c)).collect::<Vec<_>>();
    assert_eq!((widths(3, 2.0), widths(3, 2.5), widths(4, 2.5), widths(5, 2.5)), (vec![2, 2, 2], vec![3, 2, 3], vec![3, 2, 2, 3], vec![3, 2, 3, 2, 3]));
    let words = "THE QUICK BROWN FOX JUMPS OVER 13 LAZY DOGS, 24:56:07";
    for i in 50..500 {
        let s = i as f32 / 100.0;
        let units = cell(s) / s;
        assert!(units <= 2.02 && units > if s < 1.0 { 1.3 } else { 1.6 }, "{units} at {s}");
        assert!(pixel_width(words, s) <= pixel_width(words, 1.0) * 1.021, "{words} is too wide at {s}");
        for n in 1..=9 {
            let v = widths(n, cell(s));
            // Half pixels can't be shared out evenly over 2 or 6 cells.
            assert!((n % 4 == 2 || v.iter().eq(v.iter().rev())) && v.iter().max().unwrap() - v.iter().min().unwrap() <= 1 && *v.iter().min().unwrap() > 0, "{v:?} at {s}");
        }
    }
    // The choice is kept where there is room for it, and no screen is too small to show anything.
    assert_eq!((largest(1.5, 1920, 1032), largest(2.0, 1920, 1032), largest(2.0, 3440, 1392)), (1.5, 2.0, 2.0));
    assert!(largest(4.0, 1920, 1032) < 2.3 && largest(2.0, 0, 0) == 0.5);
}

/// Blocks, frames and lines that belong together are equally large, wherever they are and whatever the size.
#[test]
fn blocks_look_alike_at_every_size() {
    use crate::gfx::*;
    let mut kit = Kit::new();
    for scale in [1.0, 1.05, 1.25, 1.5, 1.75, 1.875, 2.0, 2.29] {
        let mut c = Canvas::new(1000, 60);
        let mut draw = |f: &dyn Fn(&mut Pen)| {
            wipe(&mut c, 1000, 60);
            f(&mut Pen { c: &mut c, kit: &mut kit, scale, ox: 0, oy: 0, right: 1000, bottom: 60, opacity: 1.0 });
            (0..60).map(|y| (0..1000).map(|x| c.at(x, y) != 0).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        // How long each stretch of the same is, along a line.
        let runs = |line: &[bool]| { let mut v = vec![1]; for w in line.windows(2) { if w[0] == w[1] { *v.last_mut().unwrap() += 1 } else { v.push(1) } } v };
        for x in [8.0, 10.3, 13.7] {
            let p = draw(&|p| p.blocks(x, 4.0, 369.0, (5.0, 7.0, 3.0), 0.0, 0, TEXT));
            let v = runs(&p[(5.0 * scale) as usize]);
            let (blocks, gaps): (Vec<_>, Vec<_>) = v[1..v.len() - 1].chunks(2).map(|c| (c[0], c.get(1).copied().unwrap_or(0))).unzip();
            assert!(blocks.iter().all(|&b| b == blocks[0]) && gaps[..gaps.len() - 1].iter().all(|&g| g == gaps[0]) && blocks.len() > 45, "{blocks:?} {gaps:?} at {scale}");
            let end = 1000 - v[v.len() - 1];
            assert!((end as f32) < (x + 370.0) * scale + 1.0, "ends at {end} at {scale}");
            for at in [0.0, 1.0] {
                let p = draw(&|p| p.switch(x, 6.0, at, TEXT, TEXT));
                let across = runs(&p[(14.0 * scale) as usize]);
                let column: Vec<bool> = p.iter().map(|l| l[(x * scale) as usize + (if at == 0.0 { 9.0 } else { 24.0 } * scale) as usize]).collect();
                let down = runs(&column);
                // Edge, gap, knob, gap, edge: the same from above as from below, and next to it as above it.
                assert!(down.len() == 7 && down[1] == down[5] && down[2] == down[4], "{down:?} at {scale}");
                let near = if at == 0.0 { &across[1..4] } else { &across[3..6] };
                let mut near = near.to_vec();
                if at == 1.0 { near.reverse() }
                assert!(near == down[1..4] && across[1] == across[5], "{across:?} {down:?} at {scale}");
            }
        }
    }
}

/// The second half of a double click does nothing that the first half didn't mean.
#[test]
fn a_double_click_hits_nothing_new() {
    use crate::notch::{Act::{self, Add, Blank, Choice, Claude, Delete, Gear, Hack, HackRemove, Hacks, Mic, Pause, Play, Restore, Ring, Row, Size, Sound, Stats, Switch, Turn, Words}, Notch};
    let mut n = Notch::new(&sys::wide("Static"), sys::primary_monitor(), 1.0);
    let soon = sys::double_click() / 2.0;
    let mut t = 0.0;
    let mut two = |first: Option<Act>, second: Option<Act>, apart: i32, wait: f64| {
        t += 10_000.0;
        n.mouse = Some(sys::POINT { x: 500, y: 40 });
        assert!(n.meant(first, t), "{first:?} alone");
        n.mouse = Some(sys::POINT { x: 500 + apart, y: 40 });
        n.meant(second, t + wait)
    };
    // Something else is there now: the next task, another line of the settings, a page that has just opened.
    for (a, b) in [(Delete(1), Delete(2)), (Ring(1), Ring(2)), (Size(0), Choice(0, 2)), (Size(3), Switch(1)), (Restore(1), Restore(2)), (HackRemove, Hack(3)), (Pause, Play(1)), (Words(1), Row(2))] {
        assert!(!two(Some(a), Some(b), 0, soon) && !two(Some(a), Some(b), 3, soon), "{a:?} {b:?}");
        // Two clicks and not a double click: somewhere else, or later.
        assert!(two(Some(a), Some(b), 30, soon) && two(Some(a), Some(b), 0, 3.0 * soon), "{a:?} {b:?}");
    }
    // The notch has only just opened.
    assert!(!two(None, Some(Gear), 0, soon) && two(None, None, 0, soon));
    // A page stays open when its icon is double clicked. A moment later a click closes it.
    for a in [Claude, Hacks, Stats, Gear] { assert!(!two(Some(a), Some(a), 0, soon) && two(Some(a), Some(a), 0, 3.0 * soon)) }
    // The same thing twice is fine.
    for (a, b) in [(Turn(1), Turn(1)), (Switch(1), Switch(1)), (Sound, Sound), (Size(1), Size(1)), (Mic, Mic), (Blank, Blank), (Add, Add), (Row(1), Row(1)), (Words(1), Words(1)), (Words(1), Row(1))] { assert!(two(Some(a), Some(b), 0, soon), "{a:?} {b:?}") }
    // Three quick clicks: the third is no more meant than the second.
    n.mouse = Some(sys::POINT { x: 500, y: 40 });
    let t = 9e9;
    assert!(n.meant(Some(Delete(1)), t) && !n.meant(Some(Delete(2)), t + 0.4 * soon) && !n.meant(Some(Delete(3)), t + 0.8 * soon) && n.meant(Some(Delete(3)), t + 2.0 * soon + 1.0));
}

/// Every page at every size as a file, to look at: NOTCH_PICTURES names the folder.
#[test] #[ignore]
fn pictures() {
    let to = std::path::PathBuf::from(std::env::var("NOTCH_PICTURES").unwrap());
    let (w, h) = std::env::var("NOTCH_SCREEN").ok().and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((1920, 1080));
    let (mut kit, mut t) = (Kit::new(), 1000.0);
    for (name, _, size) in SIZES { for most in [false, true] {
        let (mut e, mut x) = contents(most);
        let mut n = Notch::new(&sys::wide("Static"), sys::primary_monitor(), 1.0);
        n.pretend(w, h, size);
        let save = |n: &Notch, what: &str| { let (w, h, px) = n.picture(); fs::write(to.join(format!("{what}-{name}-{}.{w}x{h}", if most { "full" } else { "usual" })), px).unwrap() };
        n.fit(&e, &x, &mut kit, t);
        t += 1000.0;
        n.paint(&e, &x, &mut kit, 0x3EDCBE, t);
        save(&n, "closed");
        for page in [Page::Tasks, Page::Claude, Page::Stats, Page::Settings, Page::Hacks] { show(&mut n, page, &e, &mut x, &mut kit, &mut t); save(&n, &format!("{page:?}")) }
        x.hacks.view = Some("h1".into());
        show(&mut n, Page::Hacks, &e, &mut x, &mut kit, &mut t);
        save(&n, "Hack");
        if !most {
            e.state.settings.border = false;
            show(&mut n, Page::Settings, &e, &mut x, &mut kit, &mut t);
            save(&n, "Settings-without");
        }
        unsafe { sys::DestroyWindow(n.hwnd) };
    } }
}
