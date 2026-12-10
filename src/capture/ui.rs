//! Full-screen overlay over a frozen screenshot: area selection and window picking.
//! Plain Xlib, server-side pixmaps (no compositor needed). On X11 an override-redirect
//! window over a grab of the root; on Wayland a fullscreen Xwayland window over the
//! portal's image of the desktop (Xwayland cannot see native Wayland windows).
use super::{
    Rect,
    windows::{WindowInfo, at, visible_rect},
    x11::{Conn, Frame},
    xlib::*,
};
use crate::{
    cursor::Cursor,
    png::Rgb,
    select::{Hit, Selector},
};
use std::{
    ffi::{CString, c_char, c_int, c_uint, c_ulong, c_void},
    io, thread,
    time::Duration,
};

pub enum Mode<'a> {
    /// Select an area; starts from the given selection.
    Crop(Option<Rect>),
    /// Pick one of the listed windows (topmost first).
    Window(&'a [WindowInfo]),
}
pub enum Picked {
    Crop(Rect),
    Window(WindowInfo, Box<Frame>),
}

/// Maps between layout coordinates (what the user and the config see) and X root pixels.
/// Identity on X11; on Wayland the Xwayland root may be scaled against the GNOME layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub layout: Rect,
    pub root: Rect,
}
impl View {
    pub fn identity(r: Rect) -> Self {
        Self { layout: r, root: r }
    }
    pub fn new(layout: Rect, root: Rect) -> io::Result<Self> {
        let sx = f64::from(root.width) / f64::from(layout.width.max(1));
        let sy = f64::from(root.height) / f64::from(layout.height.max(1));
        if root.width == 0 || root.height == 0 || (sx - sy).abs() > 0.02 * sx.max(sy) {
            return Err(io::Error::other(format!(
                "Xwayland screen {}x{} does not match the monitor layout {}x{}",
                root.width, root.height, layout.width, layout.height
            )));
        }
        Ok(Self { layout, root })
    }
    fn map(r: Rect, from: Rect, to: Rect) -> Rect {
        let f = |v: i64, a: i32, al: u32, b: i32, bl: u32| {
            i64::from(b)
                + ((v - i64::from(a)) as f64 * f64::from(bl) / f64::from(al)).round() as i64
        };
        let x0 = f(r.x.into(), from.x, from.width, to.x, to.width);
        let y0 = f(r.y.into(), from.y, from.height, to.y, to.height);
        let x1 = f(
            i64::from(r.x) + i64::from(r.width),
            from.x,
            from.width,
            to.x,
            to.width,
        );
        let y1 = f(
            i64::from(r.y) + i64::from(r.height),
            from.y,
            from.height,
            to.y,
            to.height,
        );
        Rect {
            x: x0 as i32,
            y: y0 as i32,
            width: (x1 - x0).max(1) as u32,
            height: (y1 - y0).max(1) as u32,
        }
    }
    pub fn to_root(&self, r: Rect) -> Rect {
        Self::map(r, self.layout, self.root)
    }
    pub fn to_layout(&self, r: Rect) -> Rect {
        Self::map(r, self.root, self.layout)
    }
}
/// A frozen image of the whole desktop to select on (Wayland).
pub struct Backdrop<'a> {
    pub img: &'a Rgb,
    pub view: View,
    /// Primary monitor in layout coordinates, for placing the hint.
    pub primary: Option<Rect>,
}

const XK_ESCAPE: c_ulong = 0xff1b;
const XK_RETURN: c_ulong = 0xff0d;
const XK_KP_ENTER: c_ulong = 0xff8d;
const XK_SPACE: c_ulong = 0x20;
const XK_Q: c_ulong = 0x71;
const XK_LEFT: c_ulong = 0xff51;
const XK_UP: c_ulong = 0xff52;
const XK_RIGHT: c_ulong = 0xff53;
const XK_DOWN: c_ulong = 0xff54;
// X cursor font shapes.
const XC_BOTTOM_LEFT_CORNER: c_uint = 12;
const XC_BOTTOM_RIGHT_CORNER: c_uint = 14;
const XC_BOTTOM_SIDE: c_uint = 16;
const XC_CROSSHAIR: c_uint = 34;
const XC_FLEUR: c_uint = 52;
const XC_HAND2: c_uint = 60;
const XC_LEFT_SIDE: c_uint = 70;
const XC_RIGHT_SIDE: c_uint = 96;
const XC_TOP_LEFT_CORNER: c_uint = 134;
const XC_TOP_RIGHT_CORNER: c_uint = 136;
const XC_TOP_SIDE: c_uint = 138;
const SHAPES: [c_uint; 11] = [
    XC_CROSSHAIR,
    XC_FLEUR,
    XC_HAND2,
    XC_TOP_LEFT_CORNER,
    XC_TOP_RIGHT_CORNER,
    XC_BOTTOM_LEFT_CORNER,
    XC_BOTTOM_RIGHT_CORNER,
    XC_LEFT_SIDE,
    XC_RIGHT_SIDE,
    XC_TOP_SIDE,
    XC_BOTTOM_SIDE,
];
const CROP_HINT: &str = "Drag: new area  |  Drag inside: move  |  Edges/corners: resize  |  Arrows: move (Shift x10, Ctrl: size)  |  Enter or double-click: confirm  |  Esc: cancel";
const WINDOW_HINT: &str =
    "Click a window to capture it  |  Enter: capture highlighted  |  Esc: cancel";

/// RAII for every X resource of the overlay.
struct Overlay<'a> {
    c: &'a Conn,
    win: XID,
    bright: XID,
    dark: XID,
    buf: XID,
    gc: *mut c_void,
    font: *mut XFontStruct,
    cursors: Vec<(c_uint, XID)>,
    current_cursor: c_uint,
    screen: Rect,
    /// Part of the root the window actually covers (a WM may refuse to span monitors).
    win_rect: Rect,
    view: View,
    managed: bool,
    hint_area: Rect,
    accent: c_ulong,
    white: c_ulong,
    panel: c_ulong,
}
impl Drop for Overlay<'_> {
    fn drop(&mut self) {
        let d = self.c.dpy();
        unsafe {
            XUngrabPointer(d, 0);
            XUngrabKeyboard(d, 0);
            XDestroyWindow(d, self.win);
            for p in [self.bright, self.dark, self.buf] {
                XFreePixmap(d, p);
            }
            for &(_, c) in &self.cursors {
                XFreeCursor(d, c);
            }
            if !self.font.is_null() {
                XFreeFont(d, self.font);
            }
            XFreeGC(d, self.gc);
            XSync(d, 0);
        }
        let _ = self.c.check();
    }
}
fn latin1(s: &str, max: usize) -> Vec<u8> {
    let mut v: Vec<u8> = s
        .chars()
        .map(|c| match c as u32 {
            0x20..=0x7e | 0xa0..=0xff => c as u32 as u8,
            _ => b'?',
        })
        .collect();
    if v.len() > max {
        v.truncate(max.saturating_sub(3));
        v.extend_from_slice(b"...");
    }
    v
}
fn rgb(v: &Visual, r: u8, g: u8, b: u8) -> c_ulong {
    let ch = |mask: c_ulong, c: u8| {
        if mask == 0 {
            return 0;
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        ((u64::from(c) * max + 127) / 255) << shift
    };
    ch(v.red_mask, r) | ch(v.green_mask, g) | ch(v.blue_mask, b)
}
impl<'a> Overlay<'a> {
    fn new(c: &'a Conn, hint_on: Rect, bg: Option<&Backdrop>) -> io::Result<Self> {
        let d = c.dpy();
        let s = c.root_rect();
        let depth = c.depth as c_uint;
        let managed = bg.is_some();
        unsafe {
            let gc = XCreateGC(d, c.root, 0, std::ptr::null_mut());
            let mk = || XCreatePixmap(d, c.root, s.width, s.height, depth);
            let (bright, dark, buf) = (mk(), mk(), mk());
            let mut shot = match bg {
                Some(b) => {
                    let mut shot = c.grab_from(bright, s)?;
                    shot.paint(b.img)?;
                    shot
                }
                None => c.grab(s)?,
            };
            XPutImage(d, bright, gc, shot.ximage(), 0, 0, 0, 0, s.width, s.height);
            shot.dim();
            XPutImage(d, dark, gc, shot.ximage(), 0, 0, 0, 0, s.width, s.height);
            drop(shot);
            let cursors = SHAPES
                .iter()
                .map(|&sh| (sh, XCreateFontCursor(d, sh)))
                .collect::<Vec<_>>();
            let mut font = std::ptr::null_mut();
            for name in [
                "-misc-fixed-bold-r-normal--15-*-*-*-*-*-iso8859-1",
                "-misc-fixed-bold-r-normal--13-*-*-*-*-*-iso8859-1",
                "9x15bold",
                "fixed",
            ] {
                let n = CString::new(name).unwrap_or_default();
                font = XLoadQueryFont(d, n.as_ptr());
                if !font.is_null() {
                    XSetFont(d, gc, (*font).fid);
                    break;
                }
            }
            let mut attrs: XSetWindowAttributes = std::mem::zeroed();
            attrs.override_redirect = 1;
            attrs.save_under = 1;
            attrs.background_pixmap = dark;
            attrs.cursor = cursors[0].1;
            attrs.event_mask = KEY_PRESS_MASK
                | BUTTON_PRESS_MASK
                | BUTTON_RELEASE_MASK
                | POINTER_MOTION_MASK
                | EXPOSURE_MASK;
            // Wayland: a normal window the compositor fullscreens and focuses (an
            // override-redirect window never gets keyboard focus under Xwayland).
            let mask = if managed {
                attrs.event_mask |= STRUCTURE_NOTIFY_MASK;
                CW_EVENT_MASK | CW_CURSOR
            } else {
                CW_BACK_PIXMAP | CW_OVERRIDE_REDIRECT | CW_SAVE_UNDER | CW_EVENT_MASK | CW_CURSOR
            };
            let win = XCreateWindow(
                d,
                c.root,
                s.x,
                s.y,
                s.width,
                s.height,
                0,
                0,
                1,
                std::ptr::null_mut(),
                mask,
                &mut attrs,
            );
            let v = &*c.visual;
            let mut o = Overlay {
                c,
                win,
                bright,
                dark,
                buf,
                gc,
                font,
                current_cursor: XC_CROSSHAIR,
                cursors,
                screen: s,
                win_rect: s,
                view: bg.map_or(View::identity(s), |b| b.view),
                managed,
                hint_area: hint_on,
                accent: rgb(v, 0xff, 0x8c, 0x1a),
                white: rgb(v, 0xff, 0xff, 0xff),
                panel: rgb(v, 0x1e, 0x1e, 0x1e),
            };
            let title = CString::new("ScreenCraft").unwrap_or_default();
            XStoreName(d, win, title.as_ptr());
            if managed {
                let state = [
                    c.atom("_NET_WM_STATE_FULLSCREEN") as std::ffi::c_long,
                    c.atom("_NET_WM_STATE_ABOVE") as std::ffi::c_long,
                ];
                XChangeProperty(
                    d,
                    win,
                    c.atom("_NET_WM_STATE"),
                    XA_ATOM,
                    32,
                    0,
                    state.as_ptr().cast(),
                    2,
                );
            }
            XMapWindow(d, win);
            c.check()?;
            if managed {
                o.await_map();
                o.span_monitors();
                o.locate();
            }
            o.grab(!managed)?;
            Ok(o)
        }
    }
    /// Waits (bounded) until the window manager has mapped the window.
    fn await_map(&self) {
        let d = self.c.dpy();
        let mut ev = XEvent::zeroed();
        for _ in 0..200 {
            while unsafe { XPending(d) } > 0 {
                unsafe { XNextEvent(d, &mut ev) };
                if ev.kind() == MAP_NOTIFY {
                    return;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    /// Asks the WM to fullscreen the window across all monitors (EWMH
    /// _NET_WM_FULLSCREEN_MONITORS, indices in Xinerama/RandR order).
    fn span_monitors(&self) {
        let Ok(m) = self.c.monitors() else { return };
        if m.len() < 2 {
            return;
        }
        let pick = |key: &dyn Fn(&Rect) -> i64| {
            (0..m.len()).min_by_key(|&i| key(&m[i].rect)).unwrap_or(0) as std::ffi::c_long
        };
        let data = [
            pick(&|r| r.y.into()),
            pick(&|r| -(i64::from(r.y) + i64::from(r.height))),
            pick(&|r| r.x.into()),
            pick(&|r| -(i64::from(r.x) + i64::from(r.width))),
            1,
        ];
        unsafe {
            let mut ev = XEvent::zeroed();
            let msg = &mut *(&mut ev as *mut XEvent).cast::<XClientMessageEvent>();
            msg.kind = 33; // ClientMessage
            msg.send_event = 1;
            msg.window = self.win;
            msg.message_type = self.c.atom("_NET_WM_FULLSCREEN_MONITORS");
            msg.format = 32;
            msg.data = data;
            XSendEvent(
                self.c.dpy(),
                self.c.root,
                0,
                SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
                &mut ev,
            );
        }
        let _ = self.c.check();
    }
    /// Where the window really is (root coordinates), after the WM placed it.
    fn locate(&mut self) {
        let d = self.c.dpy();
        unsafe {
            let mut a: XWindowAttributes = std::mem::zeroed();
            let (mut x, mut y, mut child) = (0, 0, 0);
            if XGetWindowAttributes(d, self.win, &mut a) != 0
                && XTranslateCoordinates(d, self.win, self.c.root, 0, 0, &mut x, &mut y, &mut child)
                    != 0
            {
                let r = Rect {
                    x,
                    y,
                    width: a.width.max(1) as u32,
                    height: a.height.max(1) as u32,
                };
                self.win_rect = super::clip(r, self.screen).unwrap_or(self.screen);
            }
        }
        let _ = self.c.check();
    }
    /// Exclusive pointer + keyboard; retries while a hotkey still holds the keyboard.
    /// Not `required` (Xwayland): the compositor's focus is enough, grabs are a bonus.
    fn grab(&self, required: bool) -> io::Result<()> {
        let d = self.c.dpy();
        let mask = (BUTTON_PRESS_MASK | BUTTON_RELEASE_MASK | POINTER_MOTION_MASK) as c_uint;
        let (mut p, mut k) = (false, false);
        for _ in 0..200 {
            unsafe {
                if !p {
                    p = XGrabPointer(d, self.win, 0, mask, 1, 1, 0, 0, 0) == 0
                }
                if !k {
                    k = XGrabKeyboard(d, self.win, 0, 1, 1, 0) == 0
                }
            }
            if p && k {
                unsafe { XSetInputFocus(d, self.win, 1, 0) };
                return self.c.check();
            }
            thread::sleep(Duration::from_millis(10));
            if !required && (p || k) {
                break;
            }
        }
        if !required {
            unsafe { XSetInputFocus(d, self.win, 1, 0) };
            let _ = self.c.check();
            return Ok(());
        }
        Err(io::Error::other(
            "cannot grab mouse and keyboard (another program holds them)",
        ))
    }
    fn set_cursor(&mut self, shape: c_uint) {
        if shape == self.current_cursor {
            return;
        }
        if let Some(&(_, c)) = self.cursors.iter().find(|(s, _)| *s == shape) {
            unsafe { XDefineCursor(self.c.dpy(), self.win, c) };
            self.current_cursor = shape;
        }
    }
    fn text_size(&self, s: &[u8]) -> (i32, i32, i32) {
        if self.font.is_null() {
            return (s.len() as i32 * 7, 13, 10);
        }
        unsafe {
            let f = &*self.font;
            let w = XTextWidth(self.font, s.as_ptr().cast::<c_char>(), s.len() as c_int);
            (w, f.ascent + f.descent, f.ascent)
        }
    }
    /// Draws a text label in a dark box; (x,y) is the box's top-left.
    fn label(&self, x: i32, y: i32, s: &[u8]) -> Rect {
        let (w, h, asc) = self.text_size(s);
        let r = Rect {
            x,
            y,
            width: (w + 16) as u32,
            height: (h + 10) as u32,
        };
        let d = self.c.dpy();
        unsafe {
            XSetForeground(d, self.gc, self.panel);
            XFillRectangle(d, self.buf, self.gc, r.x, r.y, r.width, r.height);
            XSetForeground(d, self.gc, self.white);
            XDrawString(
                d,
                self.buf,
                self.gc,
                x + 8,
                y + 5 + asc,
                s.as_ptr().cast(),
                s.len() as c_int,
            );
        }
        r
    }
    fn frame_rect(&self, r: Rect, handles: bool) {
        let d = self.c.dpy();
        unsafe {
            XCopyArea(
                d,
                self.bright,
                self.buf,
                self.gc,
                r.x,
                r.y,
                r.width,
                r.height,
                r.x,
                r.y,
            );
            XSetForeground(d, self.gc, self.accent);
            XSetLineAttributes(d, self.gc, 2, 0, 0, 0);
            XDrawRectangle(
                d,
                self.buf,
                self.gc,
                r.x - 1,
                r.y - 1,
                r.width + 1,
                r.height + 1,
            );
            if handles {
                let (x0, y0) = (r.x, r.y);
                let (x1, y1) = (r.x + r.width as i32 - 1, r.y + r.height as i32 - 1);
                let (xm, ym) = ((x0 + x1) / 2, (y0 + y1) / 2);
                for (hx, hy) in [
                    (x0, y0),
                    (xm, y0),
                    (x1, y0),
                    (x0, ym),
                    (x1, ym),
                    (x0, y1),
                    (xm, y1),
                    (x1, y1),
                ] {
                    XSetForeground(d, self.gc, self.accent);
                    XFillRectangle(d, self.buf, self.gc, hx - 4, hy - 4, 9, 9);
                    XSetForeground(d, self.gc, self.white);
                    XFillRectangle(d, self.buf, self.gc, hx - 2, hy - 2, 5, 5);
                }
            }
        }
    }
    /// Label just above the rectangle, or inside it when there is no room.
    fn rect_label(&self, r: Rect, text: &[u8]) {
        let (w, h, _) = self.text_size(text);
        let bh = h + 10;
        let s = self.win_rect;
        let y = if r.y - bh - 4 >= s.y {
            r.y - bh - 4
        } else {
            r.y + 6
        };
        let max_x = s.x + s.width as i32 - w - 16;
        self.label(r.x.min(max_x).max(s.x), y, text);
    }
    fn hint(&self, text: &str, avoid: Option<Rect>) {
        let t = latin1(text, 400);
        let (w, h, _) = self.text_size(&t);
        let a = super::clip(self.hint_area, self.win_rect).unwrap_or(self.win_rect);
        let x = a.x + (a.width as i32 - w - 16).max(0) / 2;
        let top = a.y + 16;
        let bottom = a.y + a.height as i32 - h - 10 - 16;
        let hit = |y: i32| {
            avoid.is_some_and(|r| {
                super::clip(
                    r,
                    Rect {
                        x,
                        y,
                        width: (w + 16) as u32,
                        height: (h + 10) as u32,
                    },
                )
                .is_some()
            })
        };
        self.label(x, if hit(top) { bottom } else { top }, &t);
    }
    fn present(&self) {
        let d = self.c.dpy();
        let s = self.win_rect;
        unsafe {
            XCopyArea(
                d, self.buf, self.win, self.gc, s.x, s.y, s.width, s.height, 0, 0,
            );
            XFlush(d);
        }
    }
    fn draw_crop(&self, sel: Option<Rect>) {
        let d = self.c.dpy();
        let s = self.screen;
        unsafe {
            XCopyArea(
                d, self.dark, self.buf, self.gc, 0, 0, s.width, s.height, 0, 0,
            )
        };
        if let Some(r) = sel {
            self.frame_rect(r, true);
            let u = self.view.to_layout(r);
            let t = format!("{} x {}   at {},{}", u.width, u.height, u.x, u.y);
            self.rect_label(r, t.as_bytes());
        }
        self.hint(CROP_HINT, sel);
        self.present();
    }
    fn draw_window(&self, hover: Option<&WindowInfo>) {
        let d = self.c.dpy();
        let s = self.screen;
        unsafe {
            XCopyArea(
                d, self.dark, self.buf, self.gc, 0, 0, s.width, s.height, 0, 0,
            )
        };
        let mut avoid = None;
        if let Some(r) = hover.and_then(|w| visible_rect(w, s).map(|r| (w, r))) {
            let (w, r) = r;
            self.frame_rect(r, false);
            let name = if w.title.is_empty() {
                &w.class
            } else {
                &w.title
            };
            let t = format!("{name}   {} x {}", r.width, r.height);
            self.rect_label(r, &latin1(&t, 90));
            avoid = Some(r);
        }
        self.hint(WINDOW_HINT, avoid);
        self.present();
    }
}
fn cursor_for(hit: Hit) -> c_uint {
    match hit {
        Hit::Outside => XC_CROSSHAIR,
        Hit::Inside => XC_FLEUR,
        Hit::Edge(true, true, _, _) => XC_TOP_LEFT_CORNER,
        Hit::Edge(_, true, true, _) => XC_TOP_RIGHT_CORNER,
        Hit::Edge(true, _, _, true) => XC_BOTTOM_LEFT_CORNER,
        Hit::Edge(_, _, true, true) => XC_BOTTOM_RIGHT_CORNER,
        Hit::Edge(true, _, _, _) => XC_LEFT_SIDE,
        Hit::Edge(_, _, true, _) => XC_RIGHT_SIDE,
        Hit::Edge(_, true, _, _) => XC_TOP_SIDE,
        Hit::Edge(..) => XC_BOTTOM_SIDE,
    }
}
fn input(ev: &XEvent) -> XInputEvent {
    unsafe { std::ptr::read((ev as *const XEvent).cast::<XInputEvent>()) }
}
/// Runs the overlay until the user confirms (Some) or cancels (None).
pub fn run(c: &Conn, mode: Mode, cursor: Option<Cursor>) -> io::Result<Option<Picked>> {
    run_in(c, mode, cursor, None)
}
/// Area selection over a frozen desktop image (Wayland). `initial` and the result are in
/// layout coordinates.
pub fn crop_frozen(c: &Conn, initial: Option<Rect>, bg: &Backdrop) -> io::Result<Option<Rect>> {
    let start = initial.and_then(|r| super::clip(bg.view.to_root(r), c.root_rect()));
    Ok(match run_in(c, Mode::Crop(start), None, Some(bg))? {
        Some(Picked::Crop(r)) => Some(bg.view.to_layout(r)),
        _ => None,
    })
}
fn run_in(
    c: &Conn,
    mode: Mode,
    cursor: Option<Cursor>,
    bg: Option<&Backdrop>,
) -> io::Result<Option<Picked>> {
    let root = c.root_rect();
    let hint_on = match bg {
        Some(b) => b
            .primary
            .and_then(|p| super::clip(b.view.to_root(p), root))
            .unwrap_or(root),
        None => c.primary().unwrap_or(root),
    };
    let mut o = Overlay::new(c, hint_on, bg)?;
    let d = c.dpy();
    let mut ev = XEvent::zeroed();
    let mut last_click: Option<(c_ulong, i32, i32)> = None;
    match mode {
        Mode::Crop(initial) => {
            let mut s = Selector::new(o.screen, initial);
            o.draw_crop(s.sel);
            loop {
                let mut dirty = false;
                let mut done = None;
                loop {
                    unsafe { XNextEvent(d, &mut ev) };
                    let e = input(&ev);
                    match ev.kind() {
                        EXPOSE => dirty = true,
                        CONFIGURE_NOTIFY if o.managed => {
                            o.locate();
                            dirty = true
                        }
                        BUTTON_PRESS if e.detail == 3 => done = Some(false),
                        BUTTON_PRESS if e.detail == 1 => {
                            let (x, y) = (e.x_root, e.y_root);
                            let double = last_click.is_some_and(|(t, lx, ly)| {
                                e.time.wrapping_sub(t) < 400
                                    && (lx - x).abs() <= 3
                                    && (ly - y).abs() <= 3
                            });
                            if double && s.sel.is_some_and(|r| r.contains(x, y)) {
                                done = Some(true)
                            } else {
                                s.press(x, y);
                                last_click = Some((e.time, x, y));
                            }
                        }
                        BUTTON_RELEASE if e.detail == 1 => {
                            s.release();
                            o.set_cursor(cursor_for(s.hit(e.x_root, e.y_root)));
                        }
                        MOTION_NOTIFY => {
                            if s.dragging() {
                                dirty |= s.motion(e.x_root, e.y_root);
                            } else {
                                o.set_cursor(cursor_for(s.hit(e.x_root, e.y_root)));
                            }
                        }
                        KEY_PRESS => {
                            let k = unsafe { XLookupKeysym(&mut ev, 0) };
                            let step = if e.state & SHIFT_MASK != 0 { 10 } else { 1 };
                            let resize = e.state & CONTROL_MASK != 0;
                            match k {
                                XK_ESCAPE | XK_Q => done = Some(false),
                                XK_RETURN | XK_KP_ENTER | XK_SPACE if s.sel.is_some() => {
                                    done = Some(true)
                                }
                                XK_LEFT => dirty |= s.nudge(-step, 0, resize),
                                XK_RIGHT => dirty |= s.nudge(step, 0, resize),
                                XK_UP => dirty |= s.nudge(0, -step, resize),
                                XK_DOWN => dirty |= s.nudge(0, step, resize),
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                    if done.is_some() || unsafe { XPending(d) } == 0 {
                        break;
                    }
                }
                match done {
                    Some(true) => return Ok(s.sel.map(Picked::Crop)),
                    Some(false) => return Ok(None),
                    None if dirty => o.draw_crop(s.sel),
                    None => {}
                }
            }
        }
        Mode::Window(list) => {
            let (mut root, mut child, mut px, mut py, mut wx, mut wy, mut m) =
                (0, 0, 0, 0, 0, 0, 0);
            unsafe {
                XQueryPointer(
                    d, c.root, &mut root, &mut child, &mut px, &mut py, &mut wx, &mut wy, &mut m,
                )
            };
            o.set_cursor(XC_HAND2);
            let mut hover = at(list, px, py).map(|w| w.id);
            let find = |id: Option<u64>| id.and_then(|id| list.iter().find(|w| w.id == id));
            o.draw_window(find(hover));
            loop {
                let mut dirty = false;
                let mut done = None;
                loop {
                    unsafe { XNextEvent(d, &mut ev) };
                    let e = input(&ev);
                    match ev.kind() {
                        EXPOSE => dirty = true,
                        BUTTON_PRESS if e.detail == 3 => done = Some(None),
                        BUTTON_PRESS if e.detail == 1 => {
                            if let Some(w) = at(list, e.x_root, e.y_root) {
                                done = Some(Some(w.id))
                            }
                        }
                        MOTION_NOTIFY => {
                            let h = at(list, e.x_root, e.y_root).map(|w| w.id);
                            if h != hover {
                                hover = h;
                                dirty = true;
                            }
                        }
                        KEY_PRESS => match unsafe { XLookupKeysym(&mut ev, 0) } {
                            XK_ESCAPE | XK_Q => done = Some(None),
                            XK_RETURN | XK_KP_ENTER | XK_SPACE if hover.is_some() => {
                                done = Some(hover)
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    if done.is_some() || unsafe { XPending(d) } == 0 {
                        break;
                    }
                }
                match done {
                    Some(None) => return Ok(None),
                    Some(Some(id)) => {
                        let w = find(Some(id))
                            .cloned()
                            .ok_or_else(|| io::Error::other("window vanished"))?;
                        let r = visible_rect(&w, o.screen)
                            .ok_or_else(|| io::Error::other("window is off screen"))?;
                        // Exactly what the user saw: read from the frozen screenshot.
                        let shot = c.grab_from(o.bright, r)?;
                        let frame = Frame::new(shot, r, cursor)?;
                        drop(o);
                        return Ok(Some(Picked::Window(w, Box::new(frame))));
                    }
                    None if dirty => o.draw_window(find(hover)),
                    None => {}
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn r(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    #[test]
    fn view_maps_layout_and_xwayland_root() {
        // Xwayland with native scaling: root in physical pixels, layout logical.
        let v = View::new(r(0, 0, 2304, 768), r(0, 0, 4608, 1536)).unwrap();
        assert_eq!(v.to_root(r(100, 100, 200, 100)), r(200, 200, 400, 200));
        assert_eq!(v.to_layout(r(200, 200, 400, 200)), r(100, 100, 200, 100));
        assert_eq!(v.to_layout(r(201, 201, 1, 1)), r(101, 101, 1, 1));
        // Layout starting left of zero (monitor at negative X).
        let v = View::new(r(-1024, 0, 2304, 768), r(0, 0, 2304, 768)).unwrap();
        assert_eq!(v.to_layout(r(0, 0, 10, 10)), r(-1024, 0, 10, 10));
        assert_eq!(v.to_root(r(-1000, 5, 10, 10)), r(24, 5, 10, 10));
        // Fractional: 1.5x.
        let v = View::new(r(0, 0, 1280, 720), r(0, 0, 1920, 1080)).unwrap();
        assert_eq!(
            v.to_layout(v.to_root(r(11, 13, 101, 77))),
            r(11, 13, 101, 77)
        );
        assert_eq!(
            View::identity(r(0, 0, 10, 10)).to_root(r(1, 2, 3, 4)),
            r(1, 2, 3, 4)
        );
        assert!(View::new(r(0, 0, 2304, 768), r(0, 0, 1920, 1080)).is_err());
    }
}
