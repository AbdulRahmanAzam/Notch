//! Reading and writing JSON.

use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(s: &str) -> Option<Json> {
        let mut r = Reader { s: s.as_bytes(), i: 0 };
        let v = r.value(0)?;
        r.space();
        (r.i == r.s.len()).then_some(v)
    }
    /// A missing key and null mean the same: leave the default.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self { Json::Map(m) => m.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v).filter(|v| !matches!(v, Json::Null)), _ => None }
    }
    /// The text at this key, or nothing.
    pub fn text(&self, key: &str) -> &str { match self.get(key) { Some(Json::Str(s)) => s, _ => "" } }
    pub fn yes(&self, key: &str) -> bool { matches!(self.get(key), Some(Json::Bool(true))) }
    pub fn list(&self, key: &str) -> &[Json] { match self.get(key) { Some(Json::List(v)) => v, _ => &[] } }
    /// Changes one key and leaves everything else as it was. Null takes the key's value away.
    pub fn set(&mut self, key: &str, to: Json) {
        if let Json::Map(m) = self {
            match m.iter_mut().rev().find(|(k, _)| k == key) { Some(x) => x.1 = to, None => m.push((key.into(), to)) }
        }
    }

    /// `indent` puts every value on its own line, that deep; without it everything goes on one line.
    pub fn write(&self, o: &mut String, indent: Option<usize>) {
        let line = |o: &mut String, deeper: usize| if let Some(n) = indent { o.push('\n'); o.extend(std::iter::repeat_n("  ", n + deeper)) };
        let (open, close, len) = match self {
            Json::Null => return o.push_str("null"),
            Json::Bool(b) => return o.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => return o.push_str(&n.to_string()),
            Json::Str(s) => return o.push_str(&quote(s)),
            Json::List(v) => ('[', ']', v.len()),
            Json::Map(m) => ('{', '}', m.len()),
        };
        o.push(open);
        for i in 0..len {
            if i > 0 { o.push(',') }
            line(o, 1);
            let v = match self { Json::List(v) => &v[i], Json::Map(m) => { o.push_str(&quote(&m[i].0)); o.push(':'); if indent.is_some() { o.push(' ') } &m[i].1 } _ => unreachable!() };
            v.write(o, indent.map(|n| n + 1));
        }
        if len > 0 { line(o, 0) }
        o.push(close);
    }
}

struct Reader<'a> { s: &'a [u8], i: usize }

impl Reader<'_> {
    fn space(&mut self) { while self.s.get(self.i).is_some_and(|b| b" \t\r\n".contains(b)) { self.i += 1 } }
    fn eat(&mut self, w: &str) -> Option<()> { self.s[self.i..].starts_with(w.as_bytes()).then(|| self.i += w.len()) }
    fn next(&mut self) -> Option<u8> { self.space(); self.s.get(self.i).copied() }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > 128 { return None }
        match self.next()? {
            b'n' => self.eat("null").map(|_| Json::Null),
            b't' => self.eat("true").map(|_| Json::Bool(true)),
            b'f' => self.eat("false").map(|_| Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut v = vec![];
                if self.next()? == b']' { self.i += 1; return Some(Json::List(v)) }
                loop {
                    v.push(self.value(depth + 1)?);
                    let c = self.next()?;
                    self.i += 1;
                    match c { b',' => {} b']' => return Some(Json::List(v)), _ => return None }
                }
            }
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                if self.next()? == b'}' { self.i += 1; return Some(Json::Map(v)) }
                loop {
                    self.space();
                    let k = self.string()?;
                    self.space();
                    self.eat(":")?;
                    v.push((k, self.value(depth + 1)?));
                    let c = self.next()?;
                    self.i += 1;
                    match c { b',' => {} b'}' => return Some(Json::Map(v)), _ => return None }
                }
            }
            _ => {
                let from = self.i;
                while self.s.get(self.i).is_some_and(|b| b.is_ascii_digit() || b"+-.eE".contains(b)) { self.i += 1 }
                std::str::from_utf8(&self.s[from..self.i]).ok()?.parse().ok().filter(|n: &f64| n.is_finite()).map(Json::Num)
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.eat("\"")?;
        let mut out = vec![];
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n', b't' => '\t', b'r' => '\r', b'b' => '\u{8}', b'f' => '\u{c}', b'"' | b'\\' | b'/' => e as char,
                        b'u' => {
                            let hi = self.hex()?;
                            if (0xD800..0xDC00).contains(&hi) && self.eat("\\u").is_some() {
                                let lo = self.hex()?;
                                char::decode_utf16([hi, lo]).next()?.ok()?
                            } else { char::from_u32(hi as u32).unwrap_or('\u{FFFD}') }
                        }
                        _ => return None,
                    };
                    out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                _ => out.push(c),
            }
        }
    }

    fn hex(&mut self) -> Option<u16> {
        let v = u16::from_str_radix(std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?, 16).ok()?;
        self.i += 4;
        Some(v)
    }
}

pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c { '"' => o += "\\\"", '\\' => o += "\\\\", c if (c as u32) < 32 => { let _ = write!(o, "\\u{:04x}", c as u32); } c => o.push(c) }
    }
    o.push('"');
    o
}
