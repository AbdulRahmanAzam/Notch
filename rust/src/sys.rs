//! The parts of Windows that Notch uses, declared by hand so there is nothing to download.
#![allow(non_snake_case, clippy::upper_case_acronyms, clippy::too_many_arguments)]

use std::{ffi::c_void, io, os::windows::{ffi::OsStrExt, io::AsRawHandle}, path::Path, ptr::null_mut, sync::Mutex, thread::JoinHandle};

pub type H = *mut c_void;
pub type WndProc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;

#[repr(C)] #[derive(Clone, Copy, Default, Debug, PartialEq)] pub struct RECT { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }
#[repr(C)] #[derive(Clone, Copy, Default, Debug, PartialEq)] pub struct POINT { pub x: i32, pub y: i32 }
#[repr(C)] #[derive(Clone, Copy)] pub struct MSG { pub hwnd: H, pub msg: u32, pub w: usize, pub l: isize, pub time: u32, pub pt: POINT, pub private: u32 }
#[repr(C)] pub struct WNDCLASS { pub style: u32, pub proc: WndProc, pub extra: i32, pub wextra: i32, pub inst: H, pub icon: H, pub cursor: H, pub back: H, pub menu: *const u16, pub name: *const u16 }
#[repr(C)] #[derive(Default)] pub struct MONITORINFO { pub size: u32, pub mon: RECT, pub work: RECT, pub flags: u32 }
#[repr(C)] pub struct BITMAPINFO { pub size: u32, pub w: i32, pub h: i32, pub planes: u16, pub bits: u16, pub rest: [u32; 7] }
#[repr(C)] #[derive(Default)] pub struct TEXTMETRIC { pub height: i32, pub ascent: i32, pub descent: i32, pub rest: [i32; 8], pub chars: [u16; 4], pub flags: [u8; 5] }
#[repr(C)] pub struct TRACK { pub size: u32, pub flags: u32, pub hwnd: H, pub time: u32 }
#[repr(C)] pub struct STARTUPINFOEX { pub size: u32, pub names: [H; 3], pub place: [u32; 7], pub flags: u32, pub show: [u16; 2], pub more: H, pub pipes: [H; 3], pub list: H }
#[repr(C)] pub struct PROCESS { pub process: H, pub thread: H, pub ids: [u32; 2] }
#[repr(C)] pub struct SYSTEMTIME(pub [u16; 8]);
#[repr(C)] pub struct NOTIFYICONDATA { pub size: u32, pub hwnd: H, pub id: u32, pub flags: u32, pub callback: u32, pub icon: H, pub tip: [u16; 128], pub state: u32, pub mask: u32, pub info: [u16; 256], pub version: u32, pub title: [u16; 64], pub info_flags: u32, pub guid: [u32; 4], pub balloon: H }

#[link(name = "user32")] extern "system" {
    pub fn RegisterClassW(c: *const WNDCLASS) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, inst: H, p: H) -> H;
    pub fn DestroyWindow(h: H) -> i32;
    pub fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    pub fn PostQuitMessage(c: i32);
    pub fn PeekMessageW(m: *mut MSG, h: H, a: u32, b: u32, r: u32) -> i32;
    pub fn TranslateMessage(m: *const MSG) -> i32;
    pub fn DispatchMessageW(m: *const MSG) -> isize;
    pub fn MsgWaitForMultipleObjectsEx(n: u32, h: *const H, ms: u32, mask: u32, flags: u32) -> u32;
    pub fn RegisterWindowMessageW(s: *const u16) -> u32;
    pub fn ShowWindow(h: H, c: i32) -> i32;
    pub fn IsWindow(h: H) -> i32;
    pub fn IsZoomed(h: H) -> i32;
    fn IsIconic(h: H) -> i32;
    fn IsWindowVisible(h: H) -> i32;
    fn EnumWindows(f: unsafe extern "system" fn(H, isize) -> i32, p: isize) -> i32;
    fn GetWindowThreadProcessId(h: H, p: *mut u32) -> u32;
    fn IsWindowEnabled(h: H) -> i32;
    fn GetWindow(h: H, what: u32) -> H;
    fn GetShellWindow() -> H;
    pub fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, hh: i32, f: u32) -> i32;
    pub fn UpdateLayeredWindow(h: H, dc: H, pos: *const POINT, size: *const POINT, src: H, from: *const POINT, key: u32, blend: *const u32, f: u32) -> i32;
    pub fn SetWindowDisplayAffinity(h: H, a: u32) -> i32;
    pub fn GetForegroundWindow() -> H;
    pub fn SetForegroundWindow(h: H) -> i32;
    pub fn AllowSetForegroundWindow(p: u32) -> i32;
    pub fn GetFocus() -> H;
    pub fn SetFocus(h: H) -> H;
    pub fn SetCapture(h: H) -> H;
    pub fn ReleaseCapture() -> i32;
    pub fn GetWindowRect(h: H, r: *mut RECT) -> i32;
    pub fn GetWindowLongPtrW(h: H, i: i32) -> isize;
    pub fn SetWindowLongPtrW(h: H, i: i32, v: isize) -> isize;
    pub fn GetClassNameW(h: H, s: *mut u16, n: i32) -> i32;
    pub fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
    pub fn GetWindowTextLengthW(h: H) -> i32;
    pub fn SetWindowTextW(h: H, s: *const u16) -> i32;
    pub fn GetCursorPos(p: *mut POINT) -> i32;
    fn GetMessageTime() -> i32;
    fn GetDoubleClickTime() -> u32;
    pub fn GetCaretPos(p: *mut POINT) -> i32;
    pub fn GetCaretBlinkTime() -> u32;
    pub fn GetKeyState(k: i32) -> i16;
    pub fn GetKeyNameTextW(l: i32, s: *mut u16, n: i32) -> i32;
    pub fn MapVirtualKeyW(k: u32, t: u32) -> u32;
    pub fn LoadCursorW(i: H, n: usize) -> H;
    pub fn SetCursor(h: H) -> H;
    pub fn LoadImageW(i: H, n: usize, t: u32, w: i32, h: i32, f: u32) -> H;
    pub fn GetSystemMetrics(i: i32) -> i32;
    pub fn GetSysColor(i: i32) -> u32;
    pub fn SystemParametersInfoW(a: u32, b: u32, p: *mut c_void, f: u32) -> i32;
    pub fn TrackMouseEvent(t: *mut TRACK) -> i32;
    pub fn SetTimer(h: H, id: usize, ms: u32, f: H) -> usize;
    pub fn RegisterHotKey(h: H, id: i32, mods: u32, key: u32) -> i32;
    pub fn UnregisterHotKey(h: H, id: i32) -> i32;
    pub fn SetWinEventHook(min: u32, max: u32, m: H, f: unsafe extern "system" fn(H, u32, H, i32, i32, u32, u32), p: u32, t: u32, fl: u32) -> H;
    pub fn MonitorFromWindow(h: H, f: u32) -> H;
    pub fn MonitorFromPoint(p: POINT, f: u32) -> H;
    pub fn GetMonitorInfoW(m: H, i: *mut MONITORINFO) -> i32;
    pub fn EnumDisplayMonitors(d: H, r: H, f: unsafe extern "system" fn(H, H, *const RECT, isize) -> i32, p: isize) -> i32;
    pub fn MessageBoxW(h: H, t: *const u16, c: *const u16, f: u32) -> i32;
    pub fn CreatePopupMenu() -> H;
    pub fn AppendMenuW(m: H, f: u32, id: usize, s: *const u16) -> i32;
    pub fn TrackPopupMenu(m: H, f: u32, x: i32, y: i32, r: i32, h: H, rc: H) -> i32;
    pub fn DestroyMenu(m: H) -> i32;
    fn OpenClipboard(h: H) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(f: u32, m: H) -> H;
    fn CloseClipboard() -> i32;
}
#[link(name = "gdi32")] extern "system" {
    pub fn CreateFontW(h: i32, w: i32, e: i32, o: i32, weight: i32, i: u32, u: u32, s: u32, cs: u32, op: u32, cp: u32, q: u32, pf: u32, n: *const u16) -> H;
    pub fn CreateCompatibleDC(d: H) -> H;
    pub fn DeleteDC(d: H) -> i32;
    pub fn CreateDIBSection(d: H, b: *const BITMAPINFO, u: u32, p: *mut *mut u32, s: H, o: u32) -> H;
    pub fn SelectObject(d: H, o: H) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn GetStockObject(i: i32) -> H;
    pub fn SetBkMode(d: H, m: i32) -> i32;
    pub fn SetBkColor(d: H, c: u32) -> u32;
    pub fn SetTextColor(d: H, c: u32) -> u32;
    pub fn ExtTextOutW(d: H, x: i32, y: i32, how: u32, r: *const RECT, s: *const u16, n: u32, dx: *const i32) -> i32;
    pub fn GetTextExtentExPointW(d: H, s: *const u16, n: i32, max: i32, fit: *mut i32, dx: *mut i32, size: *mut POINT) -> i32;
    pub fn GetTextMetricsW(d: H, m: *mut TEXTMETRIC) -> i32;
    pub fn GdiFlush() -> i32;
    pub fn SaveDC(d: H) -> i32;
    pub fn RestoreDC(d: H, n: i32) -> i32;
}
#[link(name = "kernel32")] extern "system" {
    fn GetSystemTimePreciseAsFileTime(t: *mut i64);
    fn GetTickCount() -> u32;
    fn FileTimeToSystemTime(f: *const i64, s: *mut SYSTEMTIME) -> i32;
    fn SystemTimeToFileTime(s: *const SYSTEMTIME, f: *mut i64) -> i32;
    fn SystemTimeToTzSpecificLocalTime(z: H, u: *const SYSTEMTIME, l: *mut SYSTEMTIME) -> i32;
    fn ReplaceFileW(to: *const u16, from: *const u16, backup: *const u16, f: u32, a: H, b: H) -> i32;
    pub fn CreateMutexW(a: H, own: i32, n: *const u16) -> H;
    pub fn CreateEventW(a: H, manual: i32, init: i32, n: *const u16) -> H;
    pub fn SetEvent(h: H) -> i32;
    pub fn GetLastError() -> u32;
    pub fn GetModuleHandleW(n: *const u16) -> H;
    pub fn CreatePipe(r: *mut H, w: *mut H, a: H, n: u32) -> i32;
    pub fn CreatePseudoConsole(size: u32, input: H, output: H, f: u32, c: *mut H) -> i32;
    pub fn ClosePseudoConsole(c: H);
    pub fn InitializeProcThreadAttributeList(l: H, n: u32, f: u32, size: *mut usize) -> i32;
    pub fn UpdateProcThreadAttribute(l: H, f: u32, a: usize, v: H, n: usize, p: H, r: H) -> i32;
    pub fn DeleteProcThreadAttributeList(l: H);
    pub fn CreateProcessW(app: *const u16, line: *mut u16, pa: H, ta: H, inherit: i32, f: u32, env: *const u16, dir: *const u16, s: *mut STARTUPINFOEX, p: *mut PROCESS) -> i32;
    pub fn WaitForSingleObject(h: H, ms: u32) -> u32;
    pub fn TerminateProcess(p: H, code: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, number: u32) -> H;
    fn GetProcessTimes(p: H, start: *mut i64, end: *mut i64, kernel: *mut i64, user: *mut i64) -> i32;
    fn CreateToolhelp32Snapshot(f: u32, p: u32) -> H;
    fn Process32FirstW(h: H, e: *mut PROGRAM) -> i32;
    fn Process32NextW(h: H, e: *mut PROGRAM) -> i32;
    fn CreateJobObjectW(a: H, name: *const u16) -> H;
    fn SetInformationJobObject(j: H, class: i32, info: *const [u64; 18], n: u32) -> i32;
    fn AssignProcessToJobObject(j: H, p: H) -> i32;
    fn TerminateJobObject(j: H, code: u32) -> i32;
    fn IsProcessInJob(p: H, j: H, r: *mut i32) -> i32;
    fn GetProcessId(p: H) -> u32;
    pub fn ReadFile(f: H, b: *mut u8, n: u32, got: *mut u32, o: H) -> i32;
    pub fn WriteFile(f: H, b: *const u8, n: u32, put: *mut u32, o: H) -> i32;
    pub fn CloseHandle(h: H) -> i32;
    fn SetProcessWorkingSetSize(p: H, least: usize, most: usize) -> i32;
    fn GetProcessHeap() -> H;
    fn RegisterApplicationRestart(args: *const u16, f: u32) -> i32;
    fn GetStdHandle(n: u32) -> H;
    fn SetErrorMode(m: u32) -> u32;
    fn HeapCompact(h: H, f: u32) -> usize;
    fn GlobalAlloc(f: u32, n: usize) -> H;
    fn GlobalLock(m: H) -> *mut u16;
    fn GlobalUnlock(m: H) -> i32;
    fn GlobalFree(m: H) -> H;
}
#[link(name = "advapi32")] extern "system" {
    #[link_name = "SystemFunction036"] fn RtlGenRandom(p: *mut u128, n: u32) -> u8;
    fn RegSetKeyValueW(k: isize, sub: *const u16, v: *const u16, t: u32, d: *const u16, n: u32) -> i32;
    fn RegDeleteKeyValueW(k: isize, sub: *const u16, v: *const u16) -> i32;
}
#[link(name = "shell32")] extern "system" {
    pub fn ShellExecuteW(h: H, v: *const u16, f: *const u16, p: *const u16, d: *const u16, s: i32) -> H;
    pub fn Shell_NotifyIconW(m: u32, d: *const NOTIFYICONDATA) -> i32;
    fn SHBrowseForFolderW(b: *const BROWSEINFO) -> H;
    fn SHGetPathFromIDListW(i: H, s: *mut u16) -> i32;
}
#[repr(C)] struct BROWSEINFO { owner: H, root: H, shown: *mut u16, title: *const u16, flags: u32, f: H, p: isize, image: i32 }
#[link(name = "ole32")] extern "system" { fn CoTaskMemFree(p: H); fn OleInitialize(p: H) -> i32; }
#[link(name = "shcore")] extern "system" { fn GetDpiForMonitor(m: H, t: i32, x: *mut u32, y: *mut u32) -> i32; }
#[link(name = "dwmapi")] extern "system" {
    pub fn DwmFlush() -> i32;
    fn DwmGetWindowAttribute(h: H, a: u32, p: *mut u32, n: u32) -> i32;
}
#[link(name = "wtsapi32")] extern "system" { pub fn WTSRegisterSessionNotification(h: H, f: u32) -> i32; }
#[link(name = "winmm")] extern "system" { pub fn PlaySoundW(s: *const u8, m: H, f: u32) -> i32; }

// ---- other programs --------------------------------------------------------------------------------------------------

#[repr(C)] struct PROGRAM { size: u32, uses: u32, number: u32, heap: usize, module: u32, threads: u32, parent: u32, priority: i32, flags: u32, name: [u16; 260] }

/// When a program started, or 0 if Windows does not say.
pub fn started(p: H) -> i64 {
    let (mut t, mut other) = (0, [0i64; 3]);
    let [a, b, c] = &mut other;
    unsafe { GetProcessTimes(p, &mut t, a, b, c) };
    t
}

/// Every program that started before now: its number, the number of the one that started it, and when that was.
fn programs() -> Vec<(u32, u32, i64)> {
    let (mut v, now) = (vec![], now());
    unsafe {
        let list = CreateToolhelp32Snapshot(2, 0);
        let mut e: PROGRAM = std::mem::zeroed();
        e.size = std::mem::size_of::<PROGRAM>() as u32;
        let mut more = Process32FirstW(list, &mut e);
        while more != 0 {
            let p = OpenProcess(0x1000, 0, e.number);
            if !p.is_null() {
                let t = started(p);
                CloseHandle(p);
                if t > 0 && t <= now { v.push((e.number, e.parent, t)) }
            }
            more = Process32NextW(list, &mut e);
        }
        CloseHandle(list);
    }
    v
}

/// A program and all that it started, directly or not. Numbers are given out again and a program remembers the number of
/// its parent for good, so what is older than its parent has nothing to do with it.
pub fn family(root: (u32, i64), all: &[(u32, u32, i64)]) -> Vec<(u32, u32, i64)> {
    let mut v: Vec<_> = all.iter().filter(|p| (p.0, p.2) == root).copied().collect();
    let mut i = 0;
    while let Some(&(number, _, start)) = v.get(i) {
        for p in all { if p.1 == number && p.2 >= start && !v.iter().any(|x| x.0 == p.0) { v.push(*p) } }
        i += 1;
    }
    v
}

/// Ends a program and all that it started. `root` is its number and when it started.
pub fn end_family(root: (u32, i64)) {
    let mut ended: Vec<((u32, u32, i64), H)> = vec![];
    // Again, for what was started in the meantime. While we hold on to them, their numbers are not given out again.
    for _ in 0..4 {
        let mut all = programs();
        all.retain(|p| !ended.iter().any(|e| e.0.0 == p.0));
        all.extend(ended.iter().map(|e| e.0));
        let new: Vec<_> = family(root, &all).into_iter().filter(|p| !ended.iter().any(|e| e.0.0 == p.0)).collect();
        if new.is_empty() { break }
        for p in new {
            unsafe {
                let h = OpenProcess(0x1001, 0, p.0);
                if h.is_null() { continue }
                if started(h) == p.2 { TerminateProcess(h, 1); ended.push((p, h)) } else { CloseHandle(h); }
            }
        }
    }
    for e in ended { unsafe { CloseHandle(e.1) }; }
}

/// A program and what it starts from now on, however it does that. All of it ends with the notch, in whatever way that
/// ends, for as long as this holds on to it.
pub struct Job { h: H, first: Mutex<(u32, i64)> }
unsafe impl Send for Job {}
unsafe impl Sync for Job {}
impl Job {
    pub fn new() -> Job {
        let j = Job { h: unsafe { CreateJobObjectW(null_mut(), std::ptr::null()) }, first: Mutex::default() };
        j.hold(true);
        j
    }

    pub fn with(p: H) -> Job { let j = Job::new(); j.take(p); j }

    /// Puts a program in that has only just started.
    pub fn take(&self, p: H) {
        unsafe {
            if let Ok(mut f) = self.first.lock() { *f = (GetProcessId(p), started(p)) }
            AssignProcessToJobObject(self.h, p);
        }
    }

    pub fn hold(&self, on: bool) {
        let mut limits = [0; 18];
        if on { limits[2] = 0x2000 } // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        unsafe { SetInformationJobObject(self.h, 9, &limits, 144) };
    }

    /// Whether something in it has a window that you can see, such as a browser that was opened for you.
    pub fn shows(&self) -> bool {
        unsafe extern "system" fn each(w: H, p: isize) -> i32 {
            let (job, found) = &mut *(p as *mut (H, bool));
            if IsWindowVisible(w) != 0 {
                let (mut number, mut inside) = (0, 0);
                GetWindowThreadProcessId(w, &mut number);
                let p = OpenProcess(0x1000, 0, number);
                if !p.is_null() { IsProcessInJob(p, *job, &mut inside); CloseHandle(p); }
                *found |= inside != 0;
            }
            !*found as i32
        }
        let mut x = (self.h, false);
        if !self.h.is_null() { unsafe { EnumWindows(each, &mut x as *mut _ as isize) }; }
        x.1
    }

    /// Ends all of it now. With something in it that you can see, only what still hangs on the first program.
    pub fn end(&self) {
        if !self.shows() { unsafe { TerminateJobObject(self.h, 1) }; }
        let first = self.first.lock().map(|f| *f).unwrap_or_default();
        if first.0 != 0 { end_family(first) }
    }
}
impl Drop for Job { fn drop(&mut self) { if !self.h.is_null() { unsafe { CloseHandle(self.h) }; } } }

/// Waits for a thread, but not for ever. Whether it has ended.
pub fn wait_for(t: &JoinHandle<()>, ms: u32) -> bool { unsafe { WaitForSingleObject(t.as_raw_handle(), ms) == 0 } }

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn wide_path(p: &Path) -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() }

pub fn now() -> i64 {
    let mut t = 0;
    unsafe { GetSystemTimePreciseAsFileTime(&mut t) };
    t
}

/// What to add to a UTC moment to get local time then, daylight saving included.
pub fn local_offset(t: i64) -> i64 {
    let (mut u, mut l, mut back) = (SYSTEMTIME([0; 8]), SYSTEMTIME([0; 8]), 0i64);
    let whole = t - t.rem_euclid(600_000_000);
    unsafe {
        if FileTimeToSystemTime(&whole, &mut u) == 0 || SystemTimeToTzSpecificLocalTime(null_mut(), &u, &mut l) == 0 || SystemTimeToFileTime(&l, &mut back) == 0 { return 0 }
    }
    back - whole
}

pub fn random() -> u128 {
    let mut v = 0;
    unsafe { RtlGenRandom(&mut v, 16) };
    v
}

pub fn replace_file(to: &Path, from: &Path, backup: &Path) -> io::Result<()> {
    let ok = unsafe { ReplaceFileW(wide_path(to).as_ptr(), wide_path(from).as_ptr(), wide_path(backup).as_ptr(), 2, null_mut(), null_mut()) };
    if ok != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

pub fn monitor_rect(m: H) -> RECT { monitor_area(m).0 }

/// A screen, and where its taskbar begins if that is below.
pub fn monitor_area(m: H) -> (RECT, i32) {
    let mut i = MONITORINFO { size: 40, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut i) };
    (i.mon, i.work.b)
}

pub fn monitor_scale(m: H) -> f32 {
    // For trying other scalings on a screen that does not have them.
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("NOTCH_SCALE").ok().and_then(|s| s.parse().ok()) { return s }
    let (mut x, mut y) = (96, 96);
    if unsafe { GetDpiForMonitor(m, 0, &mut x, &mut y) } == 0 { x as f32 / 96.0 } else { 1.0 }
}

/// How many milliseconds ago the message being handled was sent. On a busy PC it may have had to wait.
pub fn message_age() -> f64 { unsafe { (GetTickCount().wrapping_sub(GetMessageTime() as u32) as i32).clamp(0, 60_000) as f64 } }

/// How many milliseconds after one click another one still makes a double click.
pub fn double_click() -> f64 { unsafe { GetDoubleClickTime() as f64 } }

/// Where the mouse is. Not even Windows tells while the PC is locked.
pub fn cursor() -> Option<POINT> {
    // For trying things out where there is no mouse.
    #[cfg(debug_assertions)]
    if let Some(p) = MOUSE.lock().ok().and_then(|m| *m) { return Some(p) }
    let mut p = POINT::default();
    (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
}
#[cfg(debug_assertions)]
pub static MOUSE: Mutex<Option<POINT>> = Mutex::new(None);

pub fn primary_monitor() -> H { unsafe { MonitorFromPoint(POINT::default(), 1) } }

/// Every screen, the main one first.
pub fn monitors() -> Vec<H> {
    unsafe extern "system" fn each(m: H, _: H, _: *const RECT, p: isize) -> i32 {
        (*(p as *mut Vec<H>)).push(m);
        1
    }
    let mut v: Vec<H> = vec![];
    unsafe { EnumDisplayMonitors(null_mut(), null_mut(), each, &mut v as *mut _ as isize) };
    let main = primary_monitor();
    v.sort_by_key(|&m| m != main);
    v
}

fn class_is(h: H, names: &[&str]) -> bool {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, b.as_mut_ptr(), 64) }.max(0) as usize;
    names.iter().any(|s| s.encode_utf16().eq(b[..n].iter().copied()))
}

pub fn is_desktop(h: H) -> bool { class_is(h, &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"]) }

/// A window that covers its whole monitor without a title bar: games, full-screen video, F11, slideshows.
pub fn is_full_screen(h: H) -> bool {
    let mut r = RECT::default();
    if h.is_null() || unsafe { GetWindowRect(h, &mut r) } == 0 { return false }
    let m = monitor_rect(unsafe { MonitorFromWindow(h, 2) });
    if !(r.l <= m.l && r.t <= m.t && r.r >= m.r && r.b >= m.b) || is_desktop(h) { return false }
    // Task view, Start and Alt+Tab cover the screen for a moment but are part of Windows.
    if class_is(h, &["XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow", "ForegroundStaging", "MultitaskingViewFrame"]) { return false }
    const WS_CAPTION: isize = 0xC0_0000;
    !(unsafe { IsZoomed(h) } != 0 && unsafe { GetWindowLongPtrW(h, -16) } & WS_CAPTION == WS_CAPTION)
}

/// The ordinary window right behind this one: where the keyboard goes when a window closes. The desktop if there is none.
pub fn window_behind(h: H) -> H {
    unsafe {
        let mut w = GetWindow(h, 2);
        while !w.is_null() {
            let mut cloaked = 0; // on another virtual desktop, or a store app that is asleep
            DwmGetWindowAttribute(w, 14, &mut cloaked, 4);
            // Not tool windows and not ones that refuse the keyboard, such as our own.
            if IsWindowVisible(w) != 0 && IsIconic(w) == 0 && IsWindowEnabled(w) != 0 && cloaked == 0 && GetWindowLongPtrW(w, -20) & 0x800_0080 == 0 && !is_desktop(w) { return w }
            w = GetWindow(w, 2);
        }
        GetShellWindow()
    }
}

/// Opens a web page or folder the way a double-click would.
pub fn shell_open(file: &str, args: &str) {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(file).as_ptr(), if args.is_empty() { std::ptr::null() } else { wide(args).as_ptr() }, std::ptr::null(), 1) };
}

/// Should Notch ever crash, Windows starts it again, unless it had only just started. Not after an update or a restart
/// of the PC: whether it starts with Windows is up to you.
pub fn come_back_after_a_crash(args: &str) {
    unsafe {
        SetErrorMode(1); // whoever started us may have told Windows to look away from crashes, and that is handed down
        RegisterApplicationRestart(wide(args).as_ptr(), 4 | 8);
    }
}

/// Gives memory that is not in use right now back to Windows.
pub fn trim_memory() {
    unsafe {
        HeapCompact(GetProcessHeap(), 0); // what was freed goes back to Windows
        SetProcessWorkingSetSize(-1isize as H, usize::MAX, usize::MAX);
    }
}

/// Starts a Notch that only asks for a folder, tells it and ends. Windows' window for that loads a good part of Windows,
/// some 5 MB that would stay with us from then on.
pub const PICK_FOLDER: &str = "--pick-folder";

/// Hands a few words to the program that started us.
pub fn tell(s: &str) { unsafe { WriteFile(GetStdHandle(-11i32 as u32), s.as_ptr(), s.len() as u32, &mut 0, null_mut()) }; }

/// Asks for a folder with Windows' own window. Nothing else runs until it is answered.
pub fn pick_folder(title: &str) -> Option<String> {
    let (mut shown, mut path, title) = ([0u16; 260], [0u16; 260], wide(title));
    unsafe {
        OleInitialize(null_mut());
        // Folders that exist on disk, in the newer window that can be resized and can make folders.
        let id = SHBrowseForFolderW(&BROWSEINFO { owner: null_mut(), root: null_mut(), shown: shown.as_mut_ptr(), title: title.as_ptr(), flags: 0x41, f: null_mut(), p: 0, image: 0 });
        if id.is_null() { return None }
        let ok = SHGetPathFromIDListW(id, path.as_mut_ptr()) != 0;
        CoTaskMemFree(id);
        ok.then(|| String::from_utf16_lossy(&path[..path.iter().position(|&c| c == 0).unwrap_or(0)]))
    }
}

pub fn copy(h: H, s: &str) -> bool {
    let s = wide(&s.replace("\r\n", "\n").replace('\n', "\r\n"));
    unsafe {
        if OpenClipboard(h) == 0 { return false }
        EmptyClipboard();
        let m = GlobalAlloc(2, s.len() * 2);
        let p = if m.is_null() { null_mut() } else { GlobalLock(m) };
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(s.as_ptr(), p, s.len());
            GlobalUnlock(m);
        }
        // Windows owns the memory once it has taken it.
        let ok = !p.is_null() && !SetClipboardData(13, m).is_null();
        if !ok && !m.is_null() { GlobalFree(m); }
        CloseClipboard();
        ok
    }
}

/// Starts Notch when you sign in.
pub fn run_at_sign_in(command: Option<&str>) {
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Run"), wide("Notch"));
    match command {
        Some(c) => { let c = wide(c); unsafe { RegSetKeyValueW(HKCU, key.as_ptr(), name.as_ptr(), 1, c.as_ptr(), c.len() as u32 * 2) }; }
        None => { unsafe { RegDeleteKeyValueW(HKCU, key.as_ptr(), name.as_ptr()) }; }
    }
}

pub fn window_text(h: H) -> String {
    unsafe {
        let mut b = vec![0u16; GetWindowTextLengthW(h).max(0) as usize + 1];
        let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&b[..n])
    }
}

/// A text box runs from right to left when its first letter does.
pub fn turn_box(h: H) {
    let mut b = [0u16; 100];
    unsafe {
        let n = GetWindowTextW(h, b.as_mut_ptr(), 100).max(0) as usize;
        let (is, leftward) = (GetWindowLongPtrW(h, -20), crate::gfx::leftward(&String::from_utf16_lossy(&b[..n])));
        if (is & 0x2000 != 0) != leftward { SetWindowLongPtrW(h, -20, is ^ 0x3000); } // WS_EX_RTLREADING, WS_EX_RIGHT
    }
}
