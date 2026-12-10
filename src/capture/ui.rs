//! Full-screen overlay over a frozen screenshot: area selection and window picking.
//! Plain Xlib, override-redirect window, server-side pixmaps (no compositor needed).
use super::{
    Rect,
    windows::{WindowInfo, at, visible_rect},
    x11::{Conn, Frame},
    xlib::*,
};
use crate::{
    cursor::Cursor,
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
    fn new(c: &'a Conn, hint_on: Rect) -> io::Result<Self> {
        let d = c.dpy();
        let s = c.root_rect();
        let depth = c.depth as c_uint;
        unsafe {
            let mut shot = c.grab(s)?;
            let gc = XCreateGC(d, c.root, 0, std::ptr::null_mut());
            let mk = || XCreatePixmap(d, c.root, s.width, s.height, depth);
            let (bright, dark, buf) = (mk(), mk(), mk());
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
                CW_BACK_PIXMAP | CW_OVERRIDE_REDIRECT | CW_SAVE_UNDER | CW_EVENT_MASK | CW_CURSOR,
                &mut attrs,
            );
            let v = &*c.visual;
            let o = Overlay {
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
                hint_area: hint_on,
                accent: rgb(v, 0xff, 0x8c, 0x1a),
                white: rgb(v, 0xff, 0xff, 0xff),
                panel: rgb(v, 0x1e, 0x1e, 0x1e),
            };
            let title = CString::new("ScreenCraft").unwrap_or_default();
            XStoreName(d, win, title.as_ptr());
            XMapWindow(d, win);
            c.check()?;
            o.grab()?;
            Ok(o)
        }
    }
    /// Exclusive pointer + keyboard; retries while a hotkey still holds the keyboard.
    fn grab(&self) -> io::Result<()> {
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
        let y = if r.y - bh - 4 >= self.screen.y {
            r.y - bh - 4
        } else {
            r.y + 6
        };
        let max_x = self.screen.x + self.screen.width as i32 - w - 16;
        self.label(r.x.min(max_x).max(self.screen.x), y, text);
    }
    fn hint(&self, text: &str, avoid: Option<Rect>) {
        let t = latin1(text, 400);
        let (w, h, _) = self.text_size(&t);
        let a = self.hint_area;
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
        let s = self.screen;
        unsafe {
            XCopyArea(
                d, self.buf, self.win, self.gc, 0, 0, s.width, s.height, 0, 0,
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
            let t = format!("{} x {}   at {},{}", r.width, r.height, r.x, r.y);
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
    let hint_on = c.primary().unwrap_or(c.root_rect());
    let mut o = Overlay::new(c, hint_on)?;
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
