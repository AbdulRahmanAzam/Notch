#![windows_subsystem = "windows"]
//! Notch: one task at a time, at the top of every screen.

mod access;
mod app;
mod claude;
mod gfx;
mod hacks;
mod json;
mod model;
mod notch;
mod pages;
mod parse;
mod sounds;
mod store;
mod sys;
mod voice;
#[cfg(test)]
mod tests;

use app::*;
use std::{io::Write, path::PathBuf, ptr::null_mut, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use sys::*;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn main() {
    if std::env::args_os().nth(1).is_some_and(|a| a == PICK_FOLDER) {
        if let Some(f) = pick_folder("Where should Claude work?") { tell(&f) }
        return;
    }

    // --data <folder> runs a separate copy with its own tasks, for trying things out. It never touches startup.
    let args: Vec<_> = std::env::args_os().collect();
    let custom = args.iter().position(|a| a == "--data").and_then(|i| args.get(i + 1)).map(|p| std::path::absolute(p).unwrap_or(p.into()));
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    let folder = custom.clone().unwrap_or_else(|| local.join("Notch"));

    // The same names as the first version, so the two can never write to the same file at once.
    let name = match &custom {
        None => "Local\\Notch.App".to_string(),
        Some(p) => format!("Local\\Notch.App.{:016x}", p.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))),
    };
    let (only, wake) = unsafe {
        let only = CreateMutexW(null_mut(), 1, wide(&name).as_ptr());
        // One that runs as administrator does not even let us look at it.
        let second = only.is_null() || GetLastError() == 183;
        let wake = CreateEventW(null_mut(), 0, 0, wide(&(name + ".Open")).as_ptr());
        if second {
            SetEvent(wake);
            return;
        }
        (only, wake)
    };

    let log = folder.join("error.log");
    std::panic::set_hook(Box::new(move |p| {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(&log) { let _ = writeln!(f, "{} {p}\n", sys::now()); }
    }));

    // Hackathons are shared with other programs through the home folder. A separate copy keeps its own.
    let home = custom.clone().unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()));
    let store = store::Store { folder };
    let state = match store.load() {
        Ok(s) => s,
        Err(e) => {
            // Starting empty here could overwrite real tasks later, so stop and say why.
            unsafe { MessageBoxW(null_mut(), wide(&format!("Notch can't open its saved tasks:\n\n{e}")).as_ptr(), wide("Notch").as_ptr(), 0x30) };
            std::process::exit(1);
        }
    };
    come_back_after_a_crash(&custom.as_ref().map_or(String::new(), |p| format!("--data \"{}\"", p.display())));
    let engine = model::Engine::new(state, model::Clock { now: Box::new(sys::now), offset: sys::local_offset });
    let exe = std::env::current_exe().ok().filter(|e| {
        let home = local.join("Programs").join("Notch");
        custom.is_none() && e.parent().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(&home))
    });

    let (class, host) = (wide("Notch"), wide("NotchHost"));
    let ear = unsafe {
        let inst = GetModuleHandleW(null_mut());
        for (name, proc) in [(&class, on_notch as WndProc), (&host, on_host as WndProc)] {
            RegisterClassW(&WNDCLASS { style: 0, proc, extra: 0, wextra: 0, inst, icon: null_mut(), cursor: null_mut(), back: null_mut(), menu: null_mut(), name: name.as_ptr() });
        }
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Relaxed);
        // A hidden window that hears the shortcut, the lock screen and screens coming and going, whichever notches exist.
        let ear = CreateWindowExW(0x80, host.as_ptr(), host.as_ptr(), 0x8000_0000, 0, 0, 0, 0, null_mut(), null_mut(), inst, null_mut());
        WTSRegisterSessionNotification(ear, 0);
        ear
    };
    let mut a = App::new(engine, store, home, exe, ear, class);
    a.start();
    APP.with(|c| *c.borrow_mut() = Some(a));
    unsafe { SetWinEventHook(3, 3, null_mut(), on_foreground, 0, 0, 0) };
    run(wake);
    with(App::vanish);
    unsafe { CloseHandle(only) }; // from here on Notch can be started again
    with(App::leave);
}

fn run(wake: H) {
    let mut m: MSG = unsafe { std::mem::zeroed() };
    loop {
        while unsafe { PeekMessageW(&mut m, null_mut(), 0, 0, 1) } != 0 {
            if m.msg == 0x12 { return } // WM_QUIT
            let (typed, clicked) = (m.msg == 0x100 || m.msg == 0x104, matches!(m.msg, 0x201..=0x20E));
            // Of the mouse, only what may change a selection in a text box.
            let at = if typed || clicked || matches!(m.msg, 0x100..=0x10F) || m.msg == 0x200 && m.w & 1 == 1 { with(|a| a.find(m.hwnd)).flatten() } else { None };
            let mut handled = false;
            if let Some(i) = at {
                with(|a| {
                    if typed { handled = a.key(i, m.w as u32, m.l >> 30 & 1 == 1) }
                    if m.msg == 0x20A { handled = a.wheel(i, (m.w >> 16) as i16 as i32) }
                    if m.msg == 0x201 && m.hwnd != a.notches[i].hwnd { a.box_clicked(i, m.hwnd) }
                });
            }
            if !handled {
                unsafe {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                // A text box has just dealt with this itself, so show what it did.
                if at.is_some() { with(|a| if let Some(i) = a.find(m.hwnd).filter(|&i| a.notches[i].hwnd != m.hwnd) { a.touched(i) }); }
            }
        }
        let wait = with(App::step).unwrap_or(10.0);
        unsafe {
            if wait == 0.0 {
                // In motion: keep pace with the screen.
                if DwmFlush() != 0 { MsgWaitForMultipleObjectsEx(0, null_mut(), 8, 0, 0); }
            } else if MsgWaitForMultipleObjectsEx(!wake.is_null() as u32, &wake, wait.min(60_000.0) as u32, 0x1CFF, 4) == 0 && !wake.is_null() {
                with(|a| a.open_here());
            }
        }
    }
}

unsafe extern "system" fn on_foreground(_: H, _: u32, _: H, _: i32, _: i32, _: u32, _: u32) {
    if let Some(ear) = with(|a| a.ear) { PostMessageW(ear, APP_FOLLOW, 0, 0); }
}

/// Messages for the notches. Windows also sends some in the middle of our own calls; those only leave a note for later.
unsafe extern "system" fn on_notch(h: H, msg: u32, w: usize, l: isize) -> isize {
    let mouse = || POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    let to_screen = |p: POINT| { let mut r = RECT::default(); GetWindowRect(h, &mut r); POINT { x: p.x + r.l, y: p.y + r.t } };
    match msg {
        // Clicking the notch must not take the keyboard away from the app you are in. Text boxes ask for it themselves.
        0x21 => return 3,
        0x3D if l as i32 == -4 => { // WM_GETOBJECT: a screen reader wants to know what is here
            for (b, name) in with(|a| a.find(h).map(|i| a.notches[i].unnamed())).flatten().unwrap_or_default() { access::name_box(b, name) }
            return access::answer(h, w);
        }
        0x112 if w & 0xFFF0 == 0xF060 => return 0, // Alt+F4 does not end it
        0x10 => { with(App::quit); return 0 } // another program, such as our installer, asks us to close
        0x2E0 => { with(|a| PostMessageW(a.ear, APP_SCREENS, 0, 0)); return 0 }
        0x06 if w & 0xFFFF == 0 => { PostMessageW(h, APP_DEACTIVATED, 0, 0); }
        APP_DEACTIVATED => { with(|a| a.deactivated(h)); }
        0x111 if w >> 16 == 0x200 => { PostMessageW(h, APP_LEFT_BOX, l as usize, 0); } // EN_KILLFOCUS
        APP_LEFT_BOX => { with(|a| a.left_box(w as H)); }
        0x133 => { // WM_CTLCOLOREDIT: white on black, tinted later
            SetTextColor(w as H, 0xFFFFFF);
            SetBkColor(w as H, 0);
            return GetStockObject(4) as isize;
        }
        0x200 | 0x201 | 0x202 => {
            let p = to_screen(mouse());
            #[cfg(debug_assertions)]
            let p = MOUSE.lock().ok().and_then(|m| *m).unwrap_or(p);
            TrackMouseEvent(&mut TRACK { size: std::mem::size_of::<TRACK>() as u32, flags: 2, hwnd: h, time: 0 });
            with(|a| if let Some(i) = a.find(h) {
                let before = a.notches[i].hit();
                a.notches[i].mouse = Some(p);
                match msg { 0x201 => a.mouse_down(i), 0x202 => a.mouse_up(i), _ => a.mouse_moved(i, before) }
            });
            return 0;
        }
        #[cfg(debug_assertions)]
        0x2A3 if MOUSE.lock().is_ok_and(|m| m.is_some()) => return 0, // it is the real mouse that is not here
        0x2A3 => { with(|a| if let Some(i) = a.find(h) { a.notches[i].mouse = None; a.notches[i].dirty = true }); return 0 }
        0x215 => { with(|a| if let Some(i) = a.find(h) { a.drop_row(i) }); } // the mouse was taken away
        0x20 if l & 0xFFFF == 1 && w == h as usize => {
            let shape = with(|a| a.find(h).map(|i| a.notches[i].pointer())).flatten().unwrap_or(32512);
            SetCursor(LoadCursorW(null_mut(), shape));
            return 1;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}

unsafe extern "system" fn on_host(h: H, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        0x113 => { with(App::on_clock); }
        0x312 if w == HIDE_KEY as usize => { with(App::toggle_hidden); }
        0x312 => { with(App::on_shortcut); }
        0x7E => { PostMessageW(h, APP_SCREENS, 0, 0); }
        APP_SCREENS => { with(App::screens); }
        APP_PRESS => { with(App::press_asked); }
        #[cfg(debug_assertions)]
        0x8100 => if let Ok(mut m) = MOUSE.lock() { *m = Some(POINT { x: w as i32, y: l as i32 }) },
        APP_WAKE => {} // news from another thread, taken in by the next step
        APP_PICK => { with(App::folder_picked); }
        APP_FOLLOW => { with(App::follow); }
        0x1A => {
            with(|a| a.read_motion());
            if w == 0x2F { PostMessageW(h, APP_SCREENS, 0, 0); } // the taskbar takes more or less of a screen
        }
        0x2B1 if w == 7 || w == 8 => { with(|a| a.set_away(w == 7)); } // locked, unlocked
        0x16 if w != 0 => { with(App::wind_up); } // Windows is shutting down
        0x10 => { with(App::quit); } // another program asks us to close
        APP_TRAY if l as u32 == 0x202 => { with(|a| a.open_here()); }
        APP_TRAY if l as u32 == 0x205 => tray_menu(h),
        m if m == TASKBAR_CREATED.load(Relaxed) && m != 0 => { with(|a| a.tray(0)); }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    // While a menu is open its own loop runs instead of ours.
    0
}

unsafe fn tray_menu(h: H) {
    let Some((paused, any, hidden)) = with(|a| (a.engine.state.paused, a.engine.left() > 0, a.hidden)) else { return };
    let menu = CreatePopupMenu();
    let add = |id: usize, s: &str, grey: bool| { AppendMenuW(menu, if s.is_empty() { 0x800 } else { grey as u32 }, id, wide(s).as_ptr()); };
    add(1, "Open", false);
    add(2, if paused { "Back to work" } else { "Take a break" }, !any);
    add(3, "Settings", false);
    add(5, if hidden { "Show notch\tCtrl+Alt+Space" } else { "Hide notch\tCtrl+Alt+Space" }, false);
    add(0, "", false);
    add(4, "Quit", false);
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(h); // or the menu would not close when clicking elsewhere
    let picked = TrackPopupMenu(menu, 0x182, p.x, p.y, 0, h, null_mut());
    DestroyMenu(menu);
    with(|a| match picked { 1 => { a.open_here(); } 2 => a.toggle_break(), 3 => a.open_settings(), 4 => a.quit(), 5 => a.toggle_hidden(), _ => {} });
}
