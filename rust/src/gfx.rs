//! Drawing: plain memory, filled in by us. Windows only draws the ordinary letters.

use crate::sys::*;
use std::{collections::HashMap, ptr::null_mut};

pub const TEXT: u32 = 0xF1EEE8;
pub const DIM: u32 = 0x9A968E;
pub const FAINT: u32 = 0x6E6B65;
pub const LINE: u32 = 0x242321;
pub const HOVER: u32 = 0x171615;
pub const OVER: u32 = 0xFF8A5C;
pub const ACCENTS: [(&str, u32); 6] = [("mint", 0x3EDCBE), ("amber", 0xFFB43C), ("pink", 0xFF7EB0), ("blue", 0x5CB2FF), ("lime", 0xB4E64B), ("white", 0xF1EEE8)];

/// A picture in memory that Windows can also draw letters into.
pub struct Canvas {
    pub dc: H, bmp: H, px: *mut u32, pub w: i32, pub h: i32,
    /// Where (0, 0) of what is drawn ends up in the picture.
    pub origin: (i32, i32),
}

impl Canvas {
    /// With no memory for it the picture is empty, and what is drawn on it goes nowhere.
    pub fn new(w: i32, h: i32) -> Canvas {
        let info = BITMAPINFO { size: 40, w, h: -h, planes: 1, bits: 32, rest: [0; 7] };
        let mut px = null_mut();
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let bmp = CreateDIBSection(dc, &info, 0, &mut px, null_mut(), 0);
            if bmp.is_null() || px.is_null() { return Canvas { dc, bmp, px, w: 0, h: 0, origin: (0, 0) } }
            SelectObject(dc, bmp);
            Canvas { dc, bmp, px, w, h, origin: (0, 0) }
        }
    }
    #[cfg(test)]
    pub fn alpha(&self, x: i32, y: i32) -> u32 { assert!(x >= 0 && x < self.w && y >= 0 && y < self.h); unsafe { *self.px.add((y * self.w + x) as usize) >> 24 } }
    #[cfg(test)]
    pub fn whole(&self, x: i32, y: i32) -> u32 { assert!(x >= 0 && x < self.w && y >= 0 && y < self.h); unsafe { *self.px.add((y * self.w + x) as usize) } }
    #[cfg(test)]
    pub fn at(&mut self, x: i32, y: i32) -> u32 { self.row(y, x, x + 1)[0] & 0xFFFFFF }
    fn row(&mut self, y: i32, l: i32, r: i32) -> &mut [u32] {
        let (y, l, r) = (y + self.origin.1, (l + self.origin.0).clamp(0, self.w), (r + self.origin.0).clamp(0, self.w));
        if y < 0 || y >= self.h || l >= r { return &mut [] }
        unsafe { std::slice::from_raw_parts_mut(self.px.add((y * self.w + l) as usize), (r - l) as usize) }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) { unsafe { DeleteDC(self.dc); DeleteObject(self.bmp); } }
}

/// Whether text runs from right to left, as Urdu does. Its first letter decides.
pub fn leftward(s: &str) -> bool {
    s.chars().find_map(|c| match c {
        '\u{200F}' => Some(true),
        '\u{200E}' => Some(false),
        '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}' => (!c.is_numeric()).then_some(true),
        c => c.is_alphabetic().then_some(false),
    }).unwrap_or(false)
}

/// Marks above and below Urdu letters, and the invisible signs that hold emoji together.
pub fn clings(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x610..=0x61A | 0x64B..=0x65F | 0x670 | 0x6D6..=0x6DC | 0x6DF..=0x6E4 | 0x6E7 | 0x6E8 | 0x6EA..=0x6ED
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF | 0x1F3FB..=0x1F3FF)
}

/// Whether text must not be cut here, because what follows belongs to the letter or emoji before it.
fn glued(s: &[u16], i: usize) -> bool {
    if i == 0 || i >= s.len() { return false }
    (0xDC00..0xE000).contains(&s[i]) || s[i - 1] == 0x200D || char::decode_utf16(s[i..].iter().copied()).next().is_some_and(|c| c.is_ok_and(clings))
}

struct Font { h: H, height: i32 }

/// Fonts, and a small scratch picture that letters are drawn on before they are tinted.
pub struct Kit {
    fonts: HashMap<(i32, bool), Font>,
    scratch: Canvas,
    /// Windows draws white letters a little heavy; this puts each strength where it belongs.
    strength: [u8; 256],
}

impl Kit {
    pub fn new() -> Kit { Kit { fonts: HashMap::new(), scratch: Canvas::new(1, 1), strength: std::array::from_fn(|i| ((i as f32 / 255.0).powf(1.2) * 255.0).round() as u8) } }

    fn font(&mut self, px: i32, bold: bool) -> (H, i32) {
        let dc = self.scratch.dc;
        let f = self.fonts.entry((px, bold)).or_insert_with(|| unsafe {
            const CLEARTYPE: u32 = 5;
            let h = CreateFontW(-px, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, 1, 0, 0, CLEARTYPE, 0, wide(if bold { "Segoe UI Semibold" } else { "Segoe UI" }).as_ptr());
            SelectObject(dc, h);
            let mut m = TEXTMETRIC::default();
            GetTextMetricsW(dc, &mut m);
            Font { h, height: m.height }
        });
        (f.h, f.height)
    }

    pub fn text_width(&mut self, s: &str, size: f32, bold: bool, scale: f32) -> f32 {
        let (f, _) = self.font((size * scale).round() as i32, bold);
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe { SelectObject(self.scratch.dc, f) };
        measure(self.scratch.dc, &s, 0).0 as f32 / scale
    }

    /// Lets go of the picture for letters, which has grown to the largest text so far.
    pub fn rest(&mut self) { if self.scratch.w > 1 { self.scratch = Canvas::new(1, 1) } }

    /// Cuts one paragraph into lines that fit in `max`, between words where possible.
    pub fn wrap(&mut self, s: &str, size: f32, bold: bool, scale: f32, max: f32) -> Vec<String> {
        let turned = leftward(s);
        let (f, _) = self.font((size * scale).round() as i32, bold);
        unsafe { SelectObject(self.scratch.dc, f) };
        let (s, room): (Vec<u16>, i32) = (s.encode_utf16().collect(), (max * scale) as i32);
        let (mut out, mut i) = (vec![], 0);
        while i < s.len() {
            // Usually a line has far fewer letters than this. Measuring more than needed takes time.
            let some = (i + (room as usize / 3).clamp(40, 400)).min(s.len());
            let mut fit = measure(self.scratch.dc, &s[i..some], room).1.max(1);
            if i + fit >= some { fit = measure(self.scratch.dc, &s[i..(i + 400).min(s.len())], room).1.max(1) }
            if i + fit < s.len() {
                if let Some(space) = s[i..=i + fit].iter().rposition(|&c| c == 32).filter(|&p| s[i..i + p].iter().any(|&c| c != 32)) {
                    out.push(String::from_utf16_lossy(&s[i..i + space]));
                    i += space;
                    while i < s.len() && s[i] == 32 { i += 1 }
                    continue;
                }
                let most = fit;
                while fit > 0 && glued(&s, i + fit) { fit -= 1 }
                if fit == 0 { fit = most; while glued(&s, i + fit) { fit += 1 } }
            }
            out.push(String::from_utf16_lossy(&s[i..i + fit]));
            i += fit;
        }
        if out.is_empty() { out.push(String::new()) }
        // A line runs the way its paragraph does, whatever word it happens to start with.
        for l in out.iter_mut().filter(|l| leftward(l) != turned) { l.insert(0, if turned { '\u{200F}' } else { '\u{200E}' }) }
        out
    }

    pub fn edit_font(&mut self, size: f32, scale: f32) -> (H, i32) { self.font((size * scale).round() as i32, false) }

    fn scratch(&mut self, w: i32, h: i32) {
        if self.scratch.w < w || self.scratch.h < h {
            self.scratch = Canvas::new(w.max(self.scratch.w), h.max(self.scratch.h));
        }
    }
}

/// How wide text is, and how many UTF-16 units of it fit in `max` pixels.
fn measure(dc: H, s: &[u16], max: i32) -> (i32, usize) {
    let (mut fit, mut size) = (0, POINT::default());
    unsafe { GetTextExtentExPointW(dc, s.as_ptr(), s.len() as i32, max, &mut fit, null_mut(), &mut size) };
    (size.x, fit as usize)
}

/// Draws on one canvas in screen-independent units. Everything lands on whole pixels, so it stays sharp at any scaling.
pub struct Pen<'a> {
    pub c: &'a mut Canvas,
    pub kit: &'a mut Kit,
    pub scale: f32,
    /// Where (0, 0) is, in pixels.
    pub ox: i32,
    pub oy: i32,
    /// Nothing is drawn right of or below this, in pixels.
    pub right: i32,
    pub bottom: i32,
    pub opacity: f32,
}

fn mix(px: &mut u32, color: u32, a: u32) {
    // a runs 0..=256.
    let (p, q) = (*px, 256 - a);
    let rb = ((p & 0xFF00FF) * q + (color & 0xFF00FF) * a) >> 8 & 0xFF00FF;
    let g = ((p & 0xFF00) * q + (color & 0xFF00) * a) >> 8 & 0xFF00;
    *px = rb | g;
}

impl Pen<'_> {
    pub fn px(&self, v: f32) -> i32 { (v * self.scale).round() as i32 }
    fn alpha(&self) -> u32 { (self.opacity.clamp(0.0, 1.0) * 256.0) as u32 }

    fn fill(&mut self, l: i32, t: i32, r: i32, b: i32, color: u32) {
        let (a, l, r) = (self.alpha(), (l + self.ox).max(self.ox), (r + self.ox).min(self.right));
        if a == 0 { return }
        for y in (t + self.oy).max(0)..(b + self.oy).min(self.bottom) {
            let row = self.c.row(y, l, r);
            if a == 256 { row.fill(color) } else { row.iter_mut().for_each(|p| mix(p, color, a)) }
        }
    }

    /// Equally large wherever it is, so that blocks which should look alike do.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let (l, t, r, b) = (self.px(x), self.px(y), self.px(w).max(1), self.px(h).max(1));
        if w > 0.0 && h > 0.0 { self.fill(l, t, l + r, t + b, color) }
    }

    /// The nearest length that is a whole number of pixels, and at least one.
    pub fn snap(&self, v: f32) -> f32 { self.units(self.px(v).max(1)) }

    /// Blocks in a row, all alike and equally far apart, as many as fit in `w`. The first of them, up to `share` of all,
    /// are lit.
    #[allow(clippy::too_many_arguments)]
    pub fn blocks(&mut self, x: f32, y: f32, w: f32, (wide, step, high): (f32, f32, f32), share: f32, lit: u32, rest: u32) {
        let (wide, step, high) = (self.px(wide).max(1), self.px(step).max(2), self.px(high).max(1));
        let (l, t, n) = (self.px(x), self.px(y), (self.px(w) + step - wide) / step);
        let done = (share * n as f32).round() as i32;
        for i in 0..n { self.fill(l + i * step, t, l + i * step + wide, t + high, if i < done { lit } else { rest }) }
    }

    /// A switch of 32 by 16. `at` goes from 0, off, to 1, on.
    pub fn switch(&mut self, x: f32, y: f32, at: f32, frame: u32, knob: u32) {
        let (l, t, w, h, thick) = (self.px(x), self.px(y), self.px(32.0), self.px(16.0), self.px(2.0).max(1));
        for (a, b, c, d) in [(0, 0, w, thick), (0, h - thick, w, h), (0, thick, thick, h - thick), (w - thick, thick, w, h - thick)] { self.fill(l + a, t + b, l + c, t + d, frame) }
        let edge = thick + self.px(1.0).max(1);
        let size = h - 2 * edge;
        let left = l + edge + (at * (w - 2 * edge - size) as f32).round() as i32;
        self.fill(left, t + edge, left + size, t + edge + size, knob);
    }

    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32) {
        let (l, t, r, b, rad) = (self.px(x), self.px(y), self.px(x + w), self.px(y + h), radius * self.scale);
        let a = self.alpha();
        for py in t..b {
            for px in l..r {
                let dx = (l as f32 + rad - px as f32 - 0.5).max(px as f32 + 0.5 - r as f32 + rad).max(0.0);
                let dy = (t as f32 + rad - py as f32 - 0.5).max(py as f32 + 0.5 - b as f32 + rad).max(0.0);
                let cover = if dx > 0.0 && dy > 0.0 { (rad - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
                let (tx, ty) = (px + self.ox, py + self.oy);
                if ty < self.bottom && tx < self.right { if let [p] = self.c.row(ty, tx, tx + 1) { mix(p, color, (a as f32 * cover) as u32) } }
            }
        }
    }

    // ---- pixel art --------------------------------------------------------------------------------------------------

    pub fn units(&self, px: i32) -> f32 { px as f32 / self.scale }

    /// `of`: how many cells the whole picture is wide and high, of which this may be a part that begins at cell `from`.
    fn art(&mut self, art: &str, from: (i32, i32), of: (i32, i32), x: i32, y: i32, c: f32, color: u32) {
        for (r, row) in art.split(',').enumerate() {
            let (r, row) = (r as i32 + from.1, row.as_bytes());
            let mut i = 0;
            while i < row.len() {
                let start = i;
                while i < row.len() && row[i] == b'#' { i += 1 }
                if i > start { self.fill(x + cells(start as i32 + from.0, of.0, c), y + cells(r, of.1, c), x + cells(i as i32 + from.0, of.0, c), y + cells(r + 1, of.1, c), color) }
                i += 1;
            }
        }
    }

    /// An icon in the middle of a square box.
    pub fn icon(&mut self, art: &str, x: f32, y: f32, size: f32, color: u32) {
        let (c, of) = (cell(self.scale), shape(art));
        let place = |s: &Self, v: f32, n: i32| s.px(v + (size - s.units(cells(n, n, c))) / 2.0);
        let (l, t) = (place(self, x, of.0), place(self, y, of.1));
        self.art(art, (0, 0), of, l, t, c, color);
    }

    pub fn pixel_width(&self, s: &str) -> f32 { pixel_width(s, self.scale) }
    pub fn pixel_height(&self) -> f32 { self.units(cells(5, 5, cell(self.scale))) }

    /// Capital letters and digits in our own five-pixel-high font. `size` 1 is normal; it grows from the top left.
    pub fn pixel_text(&mut self, s: &str, x: f32, y: f32, size: f32, color: u32) {
        let c = cell(self.scale) * size;
        let (mut left, top) = (self.px(x), self.px(y));
        for ch in s.chars() {
            if let Some(g) = glyph(ch) { self.art(g, (0, 0), shape(g), left, top, c, color) }
            left += advance(ch, c);
        }
    }

    // ---- ordinary letters -------------------------------------------------------------------------------------------

    /// One line, centred on `middle`. Too long for `max`, it ends in …, or with `slide` it runs on, moved left by that much.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, x: f32, middle: f32, max: f32, size: f32, bold: bool, slide: Option<f32>, color: u32) {
        let (f, h) = self.kit.font((size * self.scale).round() as i32, bold);
        let (mut room, shift) = ((max * self.scale) as i32, slide.map_or(0, |v| self.px(v)));
        if room <= 0 || s.is_empty() || self.alpha() == 0 { return }
        self.kit.scratch(room, h);
        let dc = self.kit.scratch.dc;
        let leftward = leftward(s);
        let mut s: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            SelectObject(dc, f);
            SetBkMode(dc, 1);
            SetTextColor(dc, 0xFFFFFF);
            let full = measure(dc, &s, 0).0;
            if slide.is_none() && full <= room { room = room.min(full + 2) } // no need to look at the empty rest
            else if slide.is_none() {
                let dots = measure(dc, &[0x2026], 0).0;
                let mut fit = measure(dc, &s, (room - dots).max(0)).1.min(s.len());
                while glued(&s, fit) { fit -= 1 }
                while fit > 0 && s[fit - 1] == 32 { fit -= 1 }
                s.truncate(fit);
                s.push(0x2026);
            }
            for y in 0..h { self.kit.scratch.row(y, 0, room).fill(0) }
            // Running on, right-to-left text starts at its right end.
            let from = if leftward && slide.is_some() { room - full.max(room) + shift } else { -shift };
            ExtTextOutW(dc, from, 0, if leftward { 0x80 } else { 0 }, std::ptr::null(), s.as_ptr(), s.len() as u32, std::ptr::null()); // ETO_RTLREADING
            GdiFlush();
        }
        let top = (middle * self.scale - h as f32 / 2.0).round() as i32;
        self.tint(self.px(x), top, room, h, color);
    }

    /// Copies the letters on the scratch picture over. Of the three colour channels, green alone gives clean grey edges.
    fn tint(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let a = self.alpha();
        let Kit { scratch, strength, .. } = &mut *self.kit;
        for r in 0..h {
            let ty = y + r + self.oy;
            let l = x + self.ox;
            let right = (l + w).min(self.right).min(self.c.w);
            if ty < 0 || ty >= self.bottom || l < 0 || l >= right { continue }
            for (p, from) in self.c.row(ty, l, right).iter_mut().zip(scratch.row(r, 0, right - l)) {
                let cover = strength[(*from >> 8 & 0xFF) as usize] as u32;
                if cover > 0 { mix(p, color, (cover + (cover >> 7)) * a >> 8) }
            }
        }
    }

    /// Draws what a real Windows text box shows, in our own colours: letters, selection and caret. `line` is how high a line is.
    #[allow(clippy::too_many_arguments)]
    pub fn edit(&mut self, box_: H, x: i32, y: i32, w: i32, h: i32, line: i32, caret: Option<POINT>, accent: u32) {
        if w <= 0 { return }
        // Windows takes long to draw a box, so one without any text is left out.
        if unsafe { GetWindowTextLengthW(box_) } > 0 { self.letters_of(box_, x, y, w, h, line, accent) }
        if let Some(c) = caret { self.fill(x + c.x, y + c.y, x + c.x + self.px(1.0).max(1), y + (c.y + line).min(h), accent) }
    }

    #[allow(clippy::too_many_arguments)]
    fn letters_of(&mut self, box_: H, x: i32, y: i32, w: i32, h: i32, line: i32, accent: u32) {
        const WM_PRINTCLIENT: u32 = 0x318;
        self.kit.scratch(w, h);
        for r in 0..h { self.kit.scratch.row(r, 0, w).fill(0) }
        unsafe {
            // The box leaves its own limits behind, which would cut off whatever is drawn next.
            let before = SaveDC(self.kit.scratch.dc);
            SendMessageW(box_, WM_PRINTCLIENT, self.kit.scratch.dc as usize, 4);
            RestoreDC(self.kit.scratch.dc, before);
            GdiFlush();
        }
        // The selection comes in the system's own colour. It fills whole columns, and letters do not reach the top row of a line.
        let sys = unsafe { GetSysColor(13) };
        let back = (sys & 0xFF) << 16 | sys & 0xFF00 | sys >> 16;
        let base = (back >> 8) & 0xFF;
        let full = self.opacity;
        for top in (0..h).step_by(line.max(1) as usize) {
            let end = (top + line).min(h);
            let picked: Vec<bool> = self.kit.scratch.row(top, 0, w).iter().map(|p| p & 0xFFFFFF == back).collect();
            for r in top..end {
                for (i, p) in self.kit.scratch.row(r, 0, w).iter_mut().enumerate() {
                    if picked[i] { *p = ((*p >> 8 & 0xFF).saturating_sub(base) * 255 / (255 - base).max(1)) << 8 }
                }
            }
            self.opacity = full * 0.4;
            for (i, _) in picked.iter().enumerate().filter(|(_, &on)| on) { self.fill(x + i as i32, y + top, x + i as i32 + 1, y + end, accent) }
            self.opacity = full;
        }
        self.tint(x, y, w, h, TEXT);
    }
}

/// Cuts the black shape out of the finished picture: rounded below, with small ears that curve into the screen edge.
/// `border` is a line along that shape, inside it: how many pixels thick, and its color. The screen edge gets none.
pub fn cut(c: &mut Canvas, w: i32, h: i32, ear: i32, radius: f32, border: Option<(i32, u32)>) {
    const SOLID: u32 = 0xFF00_0000;
    if ear < 0 || w <= 2 * ear { return }
    let radius = radius.clamp(0.0, (w - 2 * ear) as f32 / 2.0);
    let (thick, color) = border.unwrap_or((0, 0));
    // How much of a pixel the line covers, `deep` pixels inside the shape.
    let line = |deep: f32| ((thick as f32 - deep + 0.5).clamp(0.0, 1.0) * 256.0) as u32;
    let sides = thick.min((w - 2 * ear) / 2).max(0) as usize;
    for y in 0..h {
        let row = c.row(y, 0, w);
        if row.len() != w as usize { continue }
        let body = ear as usize..(w - ear) as usize;
        if thick > 0 && y >= h - thick { row[body.clone()].fill(color) }
        for i in 0..sides {
            let on = if y < ear { line((i as f32 + 0.5 + ear as f32).hypot(ear as f32 - y as f32 - 0.5) - ear as f32) } else { 256 };
            for at in [body.start + i, body.end - 1 - i] { mix(&mut row[at], color, on) }
        }
        for p in &mut row[body.clone()] { *p |= SOLID }
        for i in 0..ear as usize {
            let (dx, dy, e) = (i as f32 + 0.5, ear as f32 - y as f32 - 0.5, ear as f32);
            let deep = dx.hypot(dy) - e;
            let a = if y < ear { ((deep + 0.5).clamp(0.0, 1.0) * 255.0) as u32 } else { 0 };
            let mut p = 0;
            if a > 0 && thick > 0 { mix(&mut p, color, line(deep) * a / 255) }
            row[i] = a << 24 | p;
            row[w as usize - 1 - i] = a << 24 | p;
        }
        let dy = radius - (h - y) as f32 + 0.5;
        if dy <= 0.0 { continue }
        for i in 0..radius.ceil() as usize {
            let far = (radius - i as f32 - 0.5).max(0.0).hypot(dy);
            let a = ((radius - far + 0.5).clamp(0.0, 1.0) * 256.0) as u32;
            let on = if thick > 0 { line(radius - far) } else { 0 };
            for at in [body.start + i, body.end - 1 - i] {
                if on > 0 { mix(&mut row[at], color, on) }
                let p = row[at];
                row[at] = ((p & 0xFF00FF) * a >> 8 & 0xFF00FF) | ((p & 0xFF00) * a >> 8 & 0xFF00) | (a * 255 >> 8) << 24;
            }
        }
    }
}

/// How many real pixels one pixel-art pixel is wide and high: two units, or the next half pixel below that. Never more,
/// because the pages have no room for it.
pub fn cell(scale: f32) -> f32 { ((4.0 * scale + 0.02).floor() / 2.0).max(1.0) }

/// Where cell `k` of `n` begins, in real pixels. With half pixels some cells are wider than others, but always the same
/// ones on the left as on the right.
pub fn cells(k: i32, n: i32, c: f32) -> i32 {
    let at = |k: i32| (k as f32 * c).round() as i32;
    if 2 * k <= n { at(k) } else { at(n) - at(n - k) }
}
fn shape(art: &str) -> (i32, i32) { (art.find(',').unwrap_or(art.len()) as i32, art.split(',').count() as i32) }

/// From one pixel letter to the next, and the gap in that.
fn advance(ch: char, c: f32) -> i32 { let n = glyph(ch).map_or(2, |g| shape(g).0); cells(n, n, c) + gap(c) }
fn gap(c: f32) -> i32 { (c + 0.01) as i32 }

pub fn pixel_width(s: &str, scale: f32) -> f32 {
    let c = cell(scale);
    (s.chars().map(|ch| advance(ch, c)).sum::<i32>() - gap(c)).max(0) as f32 / scale
}

pub fn wipe(c: &mut Canvas, w: i32, h: i32) { for y in 0..h { c.row(y, 0, w).fill(0) } }

fn glyph(ch: char) -> Option<&'static str> {
    GLYPHS.iter().find(|g| g.0 == ch.to_ascii_uppercase()).map(|g| g.1)
}

const GLYPHS: [(char, &str); 43] = [
    ('0', "###,#.#,#.#,#.#,###"),
    ('1', ".#.,##.,.#.,.#.,###"),
    ('2', "###,..#,###,#..,###"),
    ('3', "###,..#,.##,..#,###"),
    ('4', "#.#,#.#,###,..#,..#"),
    ('5', "###,#..,###,..#,###"),
    ('6', "###,#..,###,#.#,###"),
    ('7', "###,..#,..#,.#.,.#."),
    ('8', "###,#.#,###,#.#,###"),
    ('9', "###,#.#,###,..#,###"),
    ('A', ".##.,#..#,####,#..#,#..#"),
    ('B', "###.,#..#,###.,#..#,###."),
    ('C', ".###,#...,#...,#...,.###"),
    ('D', "###.,#..#,#..#,#..#,###."),
    ('E', "###,#..,##.,#..,###"),
    ('F', "###,#..,##.,#..,#.."),
    ('G', ".###,#...,#.##,#..#,.###"),
    ('H', "#..#,#..#,####,#..#,#..#"),
    ('I', "#,#,#,#,#"),
    ('J', "..#,..#,..#,#.#,.#."),
    ('K', "#..#,#.#.,##..,#.#.,#..#"),
    ('L', "#..,#..,#..,#..,###"),
    ('M', "#...#,##.##,#.#.#,#...#,#...#"),
    ('N', "#..#,##.#,#.##,#..#,#..#"),
    ('O', ".##.,#..#,#..#,#..#,.##."),
    ('P', "###.,#..#,###.,#...,#..."),
    ('Q', ".##.,#..#,#..#,#.#.,.#.#"),
    ('R', "###.,#..#,###.,#.#.,#..#"),
    ('S', ".###,#...,.##.,...#,###."),
    ('T', "###,.#.,.#.,.#.,.#."),
    ('U', "#..#,#..#,#..#,#..#,.##."),
    ('V', "#.#,#.#,#.#,#.#,.#."),
    ('W', "#...#,#...#,#.#.#,##.##,#...#"),
    ('X', "#.#,#.#,.#.,#.#,#.#"),
    ('Y', "#.#,#.#,.#.,.#.,.#."),
    ('Z', "###,..#,.#.,#..,###"),
    (':', ".,#,.,#,."),
    ('+', "...,.#.,###,.#.,..."),
    ('-', "...,...,###,...,..."),
    ('.', ".,.,.,.,#"),
    (',', ".,.,.,#,#"),
    ('/', "..#,..#,.#.,#..,#.."),
    ('\'', "#,#,.,.,."),
];

pub mod icons {
    pub const PLAY: &str = "##.....,####...,######.,#######,######.,####...,##.....";
    pub const PAUSE: &str = "##..##,##..##,##..##,##..##,##..##,##..##,##..##";
    pub const PLUS: &str = "...#...,...#...,...#...,#######,...#...,...#...,...#...";
    pub const CLOSE: &str = "#.....#,.#...#.,..#.#..,...#...,..#.#..,.#...#.,#.....#";
    pub const NEXT: &str = "#..,.#.,..#,.#.,#..";
    pub const BACK: &str = "..#,.#.,#..,.#.,..#";
    pub const STATS: &str = "......##.,......##.,...##.##.,...##.##.,##.##.##.,##.##.##.,##.##.##.";
    pub const SOUND_ON: &str = "...#...#.,..##....#,####..#.#,####..#.#,####..#.#,..##....#,...#...#.";
    pub const SOUND_OFF: &str = "...#.....,..##.#.#.,####.#.#.,####..#..,####.#.#.,..##.#.#.,...#.....";
    pub const GEAR: &str = "...##...,.#.##.#.,..####..,###..###,###..###,..####..,.#.##.#.,...##...";
    pub const TASKS: &str = "#.#######,.........,.........,#.#######,.........,.........,#.#######";
    pub const CLAUDE: &str = "....#....,.#..#..#.,..#.#.#..,...###...,#########,...###...,..#.#.#..,.#..#..#.,....#....";
    pub const MIC: &str = "..###..,..###..,..###..,#.###.#,#.###.#,.#...#.,..###..,...#...,..###..";
    pub const FLAG: &str = "##.......,#.####...,#.#######,#.#######,#.#######,#....####,#........,#........,#........";
    /// The 20 cells of a 9x9 circle, clockwise from the top.
    pub const RING: [(i32, i32); 20] = [(4, 0), (5, 0), (6, 1), (7, 2), (8, 3), (8, 4), (8, 5), (7, 6), (6, 7), (5, 8), (4, 8), (3, 8), (2, 7), (1, 6), (0, 5), (0, 4), (0, 3), (1, 2), (2, 1), (3, 0)];
    pub const TICK: &str = "......#,.....#.,#...#..,.#.#...,..#....";
}

impl Pen<'_> {
    /// The ring that finishes a task, in a 28 unit box. It fills as a timed task runs, and all at once when it is done.
    pub fn ring(&mut self, x: f32, y: f32, lit: usize, done: bool, track: u32, accent: u32) {
        let c = cell(self.scale);
        let at = |k: i32| cells(k, 9, c);
        let gap = (28.0 - self.units(at(9))) / 2.0;
        let (l, t) = (self.px(x) + self.px(gap), self.px(y) + self.px(gap));
        for (i, (cx, cy)) in icons::RING.into_iter().enumerate() {
            self.fill(l + at(cx), t + at(cy), l + at(cx + 1), t + at(cy + 1), if i < lit { accent } else { track });
        }
        if done { self.art(icons::TICK, (1, 2), (9, 9), l, t, c, accent) }
    }
}
