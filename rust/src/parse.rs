//! What a typed line means: a title, an optional time at the end and an optional link. Also how times are written.

use crate::model::Task;

#[derive(Debug, PartialEq, Clone)]
pub struct Parsed {
    pub title: String,
    pub planned: Option<i32>,
    pub link: Option<String>,
}

const MAX_SECONDS: f64 = 24.0 * 3600.0;

/// Returns None when there is nothing to add.
pub fn parse(input: &str) -> Option<Parsed> {
    let mut text = tidy(input);
    let mut link = None;
    if let Some((at, end)) = find_url(&text) {
        let raw = text[at..end].trim_end_matches(['.', ',', ';', '!', '?', ')', '"', '\'']);
        link = normalize_link(raw);
        if link.is_some() {
            text = tidy(&format!("{}{}", &text[..at], &text[at + raw.len()..]));
        }
    }
    let mut planned = None;
    if let Some((at, seconds)) = find_time(&text) {
        let rest = text[..at].trim_end().to_string();
        // "20m" on its own is a title, unless a link supplies one.
        if !rest.is_empty() || link.is_some() {
            planned = Some(seconds);
            text = rest;
        }
    }
    if text.is_empty() {
        text = link.as_deref().map(link_title).unwrap_or_default();
    }
    (!text.is_empty()).then_some(Parsed { title: text, planned, link })
}

/// The line a person would type to get this task back, used when editing.
pub fn edit_text(t: &Task) -> String {
    let mut s = t.title.clone();
    if let Some(l) = &t.link {
        s = s + " " + l;
    }
    if let Some(p) = t.planned {
        s = s + " " + &planned_text(p).to_lowercase();
    }
    s
}

/// A name and a link, in either order. The name may be missing, and the link may lack its https.
pub fn parse_link(input: &str) -> Option<(String, String)> {
    let text = tidy(input);
    let (at, end) = find_url(&text).or_else(|| {
        let at = text.rfind(' ').map_or(0, |i| i + 1);
        let host = text[at..].split('/').next()?;
        let (name, top) = host.rsplit_once('.')?;
        (!name.is_empty() && top.len() >= 2 && top.bytes().all(|b| b.is_ascii_alphabetic())).then_some((at, text.len()))
    })?;
    let raw = text[at..end].trim_end_matches(['.', ',', ';', '!', '?', ')', '"', '\'']);
    let link = normalize_link(raw).or_else(|| normalize_link(&format!("https://{raw}")))?;
    let name = tidy(&format!("{} {}", &text[..at], &text[end..]));
    Some((name.trim_matches([' ', '-', '–', ':', ',', '|']).into(), link))
}

fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn starts_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix))
}

fn find_url(text: &str) -> Option<(usize, usize)> {
    let mut before = ' ';
    for (i, c) in text.char_indices() {
        if before.is_whitespace() || before == '(' || before == '<' {
            for p in ["https://", "http://", "www."] {
                if starts_ci(&text[i..], p) {
                    let end = text[i..].find(|c: char| c.is_whitespace() || c == '<' || c == '>').map_or(text.len(), |n| i + n);
                    if end > i + p.len() {
                        return Some((i, end));
                    }
                }
            }
        }
        before = c;
    }
    None
}

/// Only web links are ever kept, so opening a task can never start a program.
pub fn normalize_link(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let full;
    let raw = if starts_ci(raw, "www.") { full = format!("https://{raw}"); &full } else { raw };
    let (scheme, rest) = if starts_ci(raw, "https://") { ("https", &raw[8..]) } else if starts_ci(raw, "http://") { ("http", &raw[7..]) } else { return None };
    let cut = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(cut);
    let (user, hostport) = authority.rsplit_once('@').map_or(("", authority), |(u, h)| (u, h));
    let (host, port) = match hostport.rfind(':') {
        Some(i) if !hostport.ends_with(']') => (&hostport[..i], &hostport[i + 1..]),
        _ => (hostport, ""),
    };
    let good = if host.starts_with('[') { host.ends_with(']') && host[1..host.len() - 1].chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.') && host.len() > 3 }
        else { host.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.' || c == '_') && host.chars().any(char::is_alphanumeric) && !host.starts_with('.') };
    if !good || (!port.is_empty() && port.parse::<u16>().is_err()) {
        return None;
    }
    let mut out = format!("{scheme}://");
    if !user.is_empty() {
        escape(&mut out, user);
        out.push('@');
    }
    out += &host.to_lowercase();
    if !port.is_empty() && port != (if scheme == "https" { "443" } else { "80" }) {
        out = out + ":" + port;
    }
    let (path, query) = tail.split_at(tail.find(['?', '#']).unwrap_or(tail.len()));
    if path.is_empty() {
        out.push('/');
    }
    escape(&mut out, &path.replace('\\', "/"));
    escape(&mut out, query);
    Some(out)
}

fn escape(out: &mut String, s: &str) {
    for b in s.bytes() {
        if b <= 32 || b >= 127 || b"\"<>\\^`{|}".contains(&b) { *out += &format!("%{b:02X}") } else { out.push(b as char) }
    }
}

pub fn site_name(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |x| x.1);
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = if host.ends_with(']') { host } else { host.split(':').next().unwrap_or("") };
    if starts_ci(host, "www.") { &host[4..] } else { host }
}

fn link_title(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |x| x.1);
    let path = rest.find('/').map_or("", |i| &rest[i..]);
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    format!("{}{}", site_name(link), path.trim_end_matches('/'))
}

/// The time must be its own word(s) at the very end: 20m, 1h, 1h30m, 1h 30m, 1.5h, 20 min.
fn find_time(text: &str) -> Option<(usize, i32)> {
    let mut starts: Vec<usize> = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, c)| i + c.len_utf8()).collect();
    starts.insert(0, 0);
    // "1 h 30 m" is the longest form: four words.
    let from = starts.len().saturating_sub(4);
    starts[from..].iter().find_map(|&i| read_time(&text[i..].to_ascii_lowercase()).map(|s| (i, s))).and_then(|(i, s)| {
        (s > 0.0 && s <= MAX_SECONDS).then(|| (i, s.round_ties_even() as i32))
    })
}

fn digits(s: &str, max: usize) -> Option<(&str, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    (n > 0 && n <= max).then(|| s.split_at(n))
}

fn read_time(s: &str) -> Option<f64> {
    const MINUTES: [&str; 5] = ["m", "min", "mins", "minute", "minutes"];
    let gap = |s: &str| s.strip_prefix(' ').unwrap_or(s).to_string();
    if let Some((n, rest)) = digits(s, 4) {
        if MINUTES.contains(&gap(rest).as_str()) {
            return Some(n.parse::<f64>().ok()? * 60.0);
        }
    }
    let (whole, mut rest) = digits(s, 2)?;
    let mut number = whole.to_string();
    if let Some((d, r)) = rest.strip_prefix('.').and_then(|r| digits(r, 2)) {
        number = number + "." + d;
        rest = r;
    }
    let hours = number.parse::<f64>().ok()? * 3600.0;
    let rest = gap(rest);
    for unit in ["hours", "hour", "hrs", "hr", "h"] {
        let Some(after) = rest.strip_prefix(unit) else { continue };
        if after.is_empty() {
            return Some(hours);
        }
        if let Some((m, tail)) = digits(&gap(after), 2) {
            if tail.is_empty() || MINUTES.contains(&gap(tail).as_str()) {
                return Some(hours + m.parse::<f64>().ok()? * 60.0);
            }
        }
    }
    None
}

// ---- how times are written ----------------------------------------------------------------------------------------

/// 0:34, 12:05, 1:02:15.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// What the clock beside a task reads: time spent, or time left, or +time over.
pub fn for_task(t: &Task) -> String {
    let Some(p) = t.planned else { return clock(t.elapsed) };
    let left = p as f64 - t.elapsed.floor();
    if left >= 0.0 { clock(left) } else { format!("+{}", clock(-left)) }
}

/// 25M, 1H, 1H30M.
pub fn planned_text(seconds: i32) -> String {
    let minutes = ((seconds as f64 / 60.0).round_ties_even() as i32).max(1);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}M"),
        (h, 0) => format!("{h}H"),
        (h, m) => format!("{h}H{m}M"),
    }
}

/// A total such as 45M or 3H 20M.
pub fn total(seconds: f64) -> String {
    let m = (seconds / 60.0) as i64;
    if m < 60 { format!("{m}M") } else { format!("{}H {}M", m / 60, m % 60) }
}
