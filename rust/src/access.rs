//! Tells screen readers what is on the notch. We draw everything ourselves, so without this Windows would only see a
//! picture. Nothing here is loaded or created until some program asks.

use crate::{app::{with, APP_PRESS}, notch::Item, sys::*};
use std::{ffi::c_void, mem::transmute, ptr::null_mut, sync::atomic::{AtomicU32, Ordering::Relaxed}};

type Hr = i32;
const OK: Hr = 0;
const NOTHING: Hr = 1;
const FAIL: Hr = 0x8000_4005u32 as i32;
const BAD_ARG: Hr = 0x8007_0057u32 as i32;
const NOT_HERE: Hr = 0x8000_4001u32 as i32;

#[repr(C)] #[derive(Clone, Copy, PartialEq)] pub struct Guid(u32, u16, u16, [u8; 8]);
const UNKNOWN: Guid = Guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const DISPATCH: Guid = Guid(0x20400, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const ACCESSIBLE: Guid = Guid(0x618736E0, 0x3C3D, 0x11CF, [0x81, 0x0C, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);

/// Windows' VARIANT. Only empty (0) and whole numbers (3) are used here.
#[repr(C)] #[derive(Clone, Copy)] struct Variant { kind: u16, pad: [u16; 3], n: i32, rest: [u32; 3] }
impl Variant {
    const EMPTY: Variant = Variant { kind: 0, pad: [0; 3], n: 0, rest: [0; 3] };
    fn of(n: i32) -> Variant { Variant { kind: 3, n, ..Variant::EMPTY } }
}

#[link(name = "ole32")] extern "system" {
    fn CoInitializeEx(p: H, f: u32) -> Hr;
    fn CoCreateInstance(c: *const Guid, o: H, f: u32, i: *const Guid, p: *mut *mut *const PropServices) -> Hr;
}
#[link(name = "oleaut32")] extern "system" { fn SysAllocStringLen(s: *const u16, n: u32) -> *mut u16; }
#[link(name = "kernel32")] extern "system" {
    fn LoadLibraryW(n: *const u16) -> H;
    fn GetProcAddress(m: H, n: *const u8) -> *const c_void;
}

type V = Variant;
type Me = *mut Object;
type Text = *mut *mut u16;
/// The IAccessible interface, function by function, in the order Windows expects.
#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(Me, *const Guid, *mut Me) -> Hr,
    add_ref: unsafe extern "system" fn(Me) -> u32,
    release: unsafe extern "system" fn(Me) -> u32,
    dispatch: [unsafe extern "system" fn() -> Hr; 4],
    parent: unsafe extern "system" fn(Me, *mut H) -> Hr,
    child_count: unsafe extern "system" fn(Me, *mut i32) -> Hr,
    child: unsafe extern "system" fn(Me, V, *mut H) -> Hr,
    name: unsafe extern "system" fn(Me, V, Text) -> Hr,
    value: unsafe extern "system" fn(Me, V, Text) -> Hr,
    description: unsafe extern "system" fn(Me, V, Text) -> Hr,
    role: unsafe extern "system" fn(Me, V, *mut V) -> Hr,
    state: unsafe extern "system" fn(Me, V, *mut V) -> Hr,
    help: unsafe extern "system" fn(Me, V, Text) -> Hr,
    help_topic: unsafe extern "system" fn() -> Hr,
    shortcut: unsafe extern "system" fn(Me, V, Text) -> Hr,
    focus: unsafe extern "system" fn(Me, *mut V) -> Hr,
    selection: unsafe extern "system" fn(Me, *mut V) -> Hr,
    default_action: unsafe extern "system" fn(Me, V, Text) -> Hr,
    select: unsafe extern "system" fn() -> Hr,
    location: unsafe extern "system" fn(Me, *mut i32, *mut i32, *mut i32, *mut i32, V) -> Hr,
    navigate: unsafe extern "system" fn(Me, i32, V, *mut V) -> Hr,
    hit_test: unsafe extern "system" fn(Me, i32, i32, *mut V) -> Hr,
    press: unsafe extern "system" fn(Me, V) -> Hr,
    put_name: unsafe extern "system" fn() -> Hr,
    put_value: unsafe extern "system" fn() -> Hr,
}
#[repr(C)] struct Object { table: *const Table, refs: AtomicU32, hwnd: H }

static TABLE: Table = Table {
    query, add_ref, release, dispatch: [refuse; 4], parent, child_count, child, name, value: no_text, description: no_text, role, state,
    help: no_text, help_topic: refuse, shortcut: no_text, focus: nothing, selection: nothing, default_action, select: refuse,
    location, navigate, hit_test, press, put_name: refuse, put_value: refuse,
};

unsafe extern "system" fn query(me: Me, id: *const Guid, out: *mut Me) -> Hr {
    if [UNKNOWN, DISPATCH, ACCESSIBLE].contains(&*id) { add_ref(me); *out = me; OK } else { *out = null_mut(); 0x8000_4002u32 as i32 }
}
unsafe extern "system" fn add_ref(me: Me) -> u32 { (*me).refs.fetch_add(1, Relaxed) + 1 }
unsafe extern "system" fn release(me: Me) -> u32 {
    let left = (*me).refs.fetch_sub(1, Relaxed) - 1;
    if left == 0 { drop(Box::from_raw(me)) }
    left
}
unsafe extern "system" fn refuse() -> Hr { NOT_HERE }
unsafe extern "system" fn no_text(_: Me, _: V, out: Text) -> Hr { *out = null_mut(); NOTHING }
unsafe extern "system" fn nothing(_: Me, out: *mut V) -> Hr { *out = V::EMPTY; NOTHING }

fn items(me: Me) -> Option<Vec<Item>> {
    let h = unsafe { (*me).hwnd };
    with(|a| a.notches.iter().find(|n| n.hwnd == h).map(|n| n.items(&a.engine, &a.extra))).flatten()
}
/// The item a number stands for; 0 is the notch itself and gives None.
fn item(me: Me, v: V) -> Result<Option<Item>, Hr> {
    if v.kind != 3 || v.n < 0 { return Err(BAD_ARG) }
    if v.n == 0 { return Ok(None) }
    items(me).ok_or(FAIL)?.into_iter().nth(v.n as usize - 1).map(Some).ok_or(BAD_ARG)
}
unsafe fn say(out: Text, s: &str) -> Hr {
    let s: Vec<u16> = s.encode_utf16().collect();
    *out = SysAllocStringLen(s.as_ptr(), s.len() as u32);
    OK
}

unsafe extern "system" fn parent(me: Me, out: *mut H) -> Hr {
    *out = null_mut();
    let f = oleacc(b"AccessibleObjectFromWindow\0");
    if f.is_null() { return NOTHING }
    transmute::<*const c_void, unsafe extern "system" fn(H, u32, *const Guid, *mut H) -> Hr>(f)((*me).hwnd, 0, &ACCESSIBLE, out)
}
unsafe extern "system" fn child_count(me: Me, out: *mut i32) -> Hr {
    let Some(v) = items(me) else { return FAIL };
    *out = v.len() as i32;
    OK
}
unsafe extern "system" fn child(_: Me, _: V, out: *mut H) -> Hr { *out = null_mut(); NOTHING } // simple parts, not objects
unsafe extern "system" fn name(me: Me, v: V, out: Text) -> Hr {
    *out = null_mut();
    match item(me, v) { Ok(None) => say(out, "Notch"), Ok(Some(i)) => say(out, &i.name), Err(e) => e }
}
unsafe extern "system" fn role(me: Me, v: V, out: *mut V) -> Hr {
    *out = V::EMPTY;
    match item(me, v) { Ok(None) => *out = V::of(0x10), Ok(Some(i)) => *out = V::of(i.role), Err(e) => return e } // 0x10: pane
    OK
}
unsafe extern "system" fn state(me: Me, v: V, out: *mut V) -> Hr {
    *out = V::EMPTY;
    match item(me, v) { Ok(None) => *out = V::of(0), Ok(Some(i)) => *out = V::of(i.state), Err(e) => return e }
    OK
}
unsafe extern "system" fn default_action(me: Me, v: V, out: Text) -> Hr {
    *out = null_mut();
    match item(me, v) { Ok(Some(i)) if i.act.is_some() => say(out, "Press"), Ok(_) => NOTHING, Err(e) => e }
}
unsafe extern "system" fn location(me: Me, l: *mut i32, t: *mut i32, w: *mut i32, h: *mut i32, v: V) -> Hr {
    let r = match item(me, v) {
        Ok(Some(i)) => i.at,
        Ok(None) => { let mut r = RECT::default(); GetWindowRect((*me).hwnd, &mut r); r }
        Err(e) => return e,
    };
    (*l, *t, *w, *h) = (r.l, r.t, r.r - r.l, r.b - r.t);
    OK
}
unsafe extern "system" fn navigate(me: Me, way: i32, v: V, out: *mut V) -> Hr {
    *out = V::EMPTY;
    let Some(n) = items(me).map(|i| i.len() as i32) else { return FAIL };
    let to = match (way, v.n) { (5, i) if i > 0 => i + 1, (6, i) if i > 0 => i - 1, (7, 0) => 1, (8, 0) => n, _ => 0 }; // next, previous, first, last
    if to < 1 || to > n { return NOTHING }
    *out = V::of(to);
    OK
}
unsafe extern "system" fn hit_test(me: Me, x: i32, y: i32, out: *mut V) -> Hr {
    let Some(v) = items(me) else { return FAIL };
    let i = v.iter().rposition(|i| x >= i.at.l && x < i.at.r && y >= i.at.t && y < i.at.b).map_or(0, |i| i + 1);
    *out = V::of(i as i32);
    OK
}
unsafe extern "system" fn press(me: Me, v: V) -> Hr {
    let act = match item(me, v) { Ok(Some(i)) => i.act, Ok(None) => None, Err(e) => return e };
    let (Some(act), h) = (act, (*me).hwnd) else { return NOTHING };
    // Later, so the program that asked does not wait for it.
    match with(|a| { a.asked = Some((h, act)); PostMessageW(a.ear, APP_PRESS, 0, 0) }) { Some(_) => OK, None => FAIL }
}

fn oleacc(name: &[u8]) -> *const c_void {
    unsafe {
        let m = LoadLibraryW(wide("oleacc.dll").as_ptr());
        if m.is_null() { std::ptr::null() } else { GetProcAddress(m, name.as_ptr()) }
    }
}

/// The answer to WM_GETOBJECT.
pub fn answer(hwnd: H, w: usize) -> isize {
    unsafe {
        CoInitializeEx(null_mut(), 2);
        let f = oleacc(b"LresultFromObject\0");
        if f.is_null() { return 0 }
        let o = Box::into_raw(Box::new(Object { table: &TABLE, refs: AtomicU32::new(1), hwnd }));
        let r = transmute::<*const c_void, unsafe extern "system" fn(*const Guid, usize, Me) -> isize>(f)(&ACCESSIBLE, w, o);
        release(o);
        r
    }
}

/// The part of IAccPropServices up to the one function that is used.
#[repr(C)] struct PropServices { unknown: [usize; 2], release: unsafe extern "system" fn(*mut *const PropServices) -> u32, skip: [usize; 4], set_text: unsafe extern "system" fn(*mut *const PropServices, H, u32, u32, Guid, *const u16) -> Hr }

/// Text boxes describe themselves, all but what they are for.
pub fn name_box(h: H, name: &str) {
    const CLASS: Guid = Guid(0xB5F8350B, 0x0548, 0x48B1, [0xA6, 0xEE, 0x88, 0xBD, 0, 0xB4, 0xA5, 0xE7]);
    const SERVICES: Guid = Guid(0x6E26E776, 0x04F0, 0x495D, [0x80, 0xE4, 0x33, 0x30, 0x35, 0x2E, 0x31, 0x69]);
    const NAME: Guid = Guid(0x608D3DF8, 0x8128, 0x4AA7, [0xA4, 0x28, 0xF5, 0x5E, 0x49, 0x26, 0x72, 0x91]);
    unsafe {
        CoInitializeEx(null_mut(), 2);
        let mut s = null_mut();
        if CoCreateInstance(&CLASS, null_mut(), 1, &SERVICES, &mut s) == 0 && !s.is_null() {
            ((**s).set_text)(s, h, -4i32 as u32, 0, NAME, wide(name).as_ptr());
            ((**s).release)(s);
        }
    }
}
