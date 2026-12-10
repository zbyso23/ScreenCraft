//! Top-level window enumeration (EWMH with a plain X11 fallback) and activation.
use super::{Rect, x11::Conn, xlib::*};
use std::{
    ffi::{CString, c_int, c_long, c_uint, c_ulong},
    io, ptr, slice,
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub class: String,
    pub pid: Option<u32>,
    /// Outer rectangle including server-side decorations, excluding CSD shadows. Not clipped.
    pub rect: Rect,
    pub minimized: bool,
    /// Mapped, not minimized and on the current workspace.
    pub visible: bool,
    pub focused: bool,
    pub desktop: Option<i64>,
}
enum Prop {
    Bytes(Atom, Vec<u8>),
    Longs(Vec<i64>),
}
impl Conn {
    pub(crate) fn atom(&self, name: &str) -> Atom {
        let n = CString::new(name).unwrap_or_default();
        unsafe { XInternAtom(self.dpy(), n.as_ptr(), 0) }
    }
    fn prop(&self, w: XID, name: &str) -> Option<Prop> {
        let a = self.atom(name);
        let (mut kind, mut format, mut n, mut after) = (0, 0 as c_int, 0 as c_ulong, 0);
        let mut p: *mut u8 = ptr::null_mut();
        let ok = unsafe {
            XGetWindowProperty(
                self.dpy(),
                w,
                a,
                0,
                1 << 16,
                0,
                0,
                &mut kind,
                &mut format,
                &mut n,
                &mut after,
                &mut p,
            )
        } == 0;
        if !ok || p.is_null() {
            return None;
        }
        let out = unsafe {
            match format {
                8 => Some(Prop::Bytes(
                    kind,
                    slice::from_raw_parts(p, n as usize).to_vec(),
                )),
                // Xlib returns 32-bit items as C longs.
                32 => Some(Prop::Longs(
                    slice::from_raw_parts(p.cast::<c_long>(), n as usize).to_vec(),
                )),
                _ => None,
            }
        };
        unsafe { XFree(p.cast()) };
        out
    }
    fn longs(&self, w: XID, name: &str) -> Vec<i64> {
        match self.prop(w, name) {
            Some(Prop::Longs(v)) => v,
            _ => vec![],
        }
    }
    fn text(&self, w: XID, name: &str) -> Option<String> {
        match self.prop(w, name)? {
            Prop::Bytes(kind, b) if kind == self.atom("UTF8_STRING") => {
                Some(String::from_utf8_lossy(&b).into_owned())
            }
            // STRING is ISO-8859-1.
            Prop::Bytes(_, b) => Some(b.iter().map(|&c| c as char).collect()),
            _ => None,
        }
    }
    fn ewmh(&self) -> bool {
        !self.longs(self.root, "_NET_SUPPORTING_WM_CHECK").is_empty()
    }
    /// Swallows a pending asynchronous error (window vanished during the query).
    fn soft_ok(&self) -> bool {
        self.check().is_ok()
    }
    fn info(&self, w: XID, current_desktop: Option<i64>, active: i64) -> Option<WindowInfo> {
        let d = self.dpy();
        let mut a: XWindowAttributes = unsafe { std::mem::zeroed() };
        if unsafe { XGetWindowAttributes(d, w, &mut a) } == 0 || !self.soft_ok() {
            return None;
        }
        let (mut x, mut y, mut child) = (0, 0, 0);
        if unsafe { XTranslateCoordinates(d, w, self.root, 0, 0, &mut x, &mut y, &mut child) } == 0
            || !self.soft_ok()
        {
            return None;
        }
        let types = self.longs(w, "_NET_WM_WINDOW_TYPE");
        let skip = [
            self.atom("_NET_WM_WINDOW_TYPE_DESKTOP"),
            self.atom("_NET_WM_WINDOW_TYPE_DOCK"),
        ];
        if types.iter().any(|&t| skip.contains(&(t as Atom))) {
            return None;
        }
        // x/y from XTranslateCoordinates are the inside of the border.
        let (mut l, mut t) = (i64::from(x), i64::from(y));
        let mut r = l + i64::from(a.width);
        let mut b = t + i64::from(a.height);
        if let [fl, fr, ft, fb] = self.longs(w, "_NET_FRAME_EXTENTS")[..] {
            (l, r, t, b) = (l - fl, r + fr, t - ft, b + fb)
        }
        if let [gl, gr, gt, gb] = self.longs(w, "_GTK_FRAME_EXTENTS")[..] {
            (l, r, t, b) = (l + gl, r - gr, t + gt, b - gb)
        }
        if r <= l || b <= t {
            return None;
        }
        let state = self.longs(w, "_NET_WM_STATE");
        let minimized = state.contains(&(self.atom("_NET_WM_STATE_HIDDEN") as i64));
        let desktop = self.longs(w, "_NET_WM_DESKTOP").first().copied();
        let on_desktop = match (desktop, current_desktop) {
            (Some(dd), Some(c)) => dd == c || dd == 0xFFFF_FFFF || dd == -1,
            _ => true,
        };
        let class = match self.prop(w, "WM_CLASS") {
            Some(Prop::Bytes(_, b)) => b
                .split(|&c| c == 0)
                .filter(|s| !s.is_empty())
                .nth(1)
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let info = WindowInfo {
            id: u64::from(w as u32),
            title: self
                .text(w, "_NET_WM_NAME")
                .or_else(|| self.text(w, "WM_NAME"))
                .unwrap_or_default(),
            class,
            pid: self
                .longs(w, "_NET_WM_PID")
                .first()
                .and_then(|&p| u32::try_from(p).ok()),
            rect: Rect {
                x: l.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
                y: t.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
                width: (r - l).min(u32::MAX.into()) as u32,
                height: (b - t).min(u32::MAX.into()) as u32,
            },
            minimized,
            visible: a.map_state == IS_VIEWABLE && !minimized && on_desktop,
            focused: w as i64 == active,
            desktop,
        };
        self.soft_ok().then_some(info)
    }
    /// Top-level application windows, topmost first.
    pub fn windows(&self) -> io::Result<Vec<WindowInfo>> {
        let current = self
            .longs(self.root, "_NET_CURRENT_DESKTOP")
            .first()
            .copied();
        let active = self
            .longs(self.root, "_NET_ACTIVE_WINDOW")
            .first()
            .copied()
            .unwrap_or(0);
        let mut ids: Vec<XID> = self
            .longs(self.root, "_NET_CLIENT_LIST_STACKING")
            .iter()
            .map(|&v| v as XID)
            .collect();
        if ids.is_empty() {
            ids = self
                .longs(self.root, "_NET_CLIENT_LIST")
                .iter()
                .map(|&v| v as XID)
                .collect();
        }
        let ewmh = !ids.is_empty();
        if !ewmh {
            // No window manager: direct children of root in stacking order.
            let (mut r, mut parent, mut kids, mut n) = (0, 0, ptr::null_mut(), 0 as c_uint);
            if unsafe {
                XQueryTree(
                    self.dpy(),
                    self.root,
                    &mut r,
                    &mut parent,
                    &mut kids,
                    &mut n,
                )
            } != 0
                && !kids.is_null()
            {
                ids = unsafe { slice::from_raw_parts(kids, n as usize) }.to_vec();
                unsafe { XFree(kids.cast()) };
            }
        }
        self.check()?;
        let mut out = Vec::new();
        for &w in ids.iter().rev() {
            if !ewmh {
                let mut a: XWindowAttributes = unsafe { std::mem::zeroed() };
                if unsafe { XGetWindowAttributes(self.dpy(), w, &mut a) } == 0
                    || !self.soft_ok()
                    || a.override_redirect != 0
                    || a.map_state != IS_VIEWABLE
                    || a.width <= 1
                    || a.height <= 1
                {
                    continue;
                }
            }
            if let Some(i) = self.info(w, current, active) {
                out.push(i)
            }
        }
        Ok(out)
    }
    pub fn window(&self, id: u64) -> io::Result<WindowInfo> {
        self.windows()?
            .into_iter()
            .find(|w| w.id == id)
            .ok_or_else(|| io::Error::other(format!("window 0x{id:x} not found")))
    }
    /// Asks the window manager to raise and focus the window (or raises it without a WM).
    pub fn activate(&self, id: u64) -> io::Result<()> {
        let w = id as XID;
        unsafe {
            if self.ewmh() {
                let mut ev = XEvent::zeroed();
                let m = &mut *(&mut ev as *mut XEvent).cast::<XClientMessageEvent>();
                m.kind = 33; // ClientMessage
                m.send_event = 1;
                m.window = w;
                m.message_type = self.atom("_NET_ACTIVE_WINDOW");
                m.format = 32;
                m.data = [2, 0, 0, 0, 0]; // source: pager
                XSendEvent(
                    self.dpy(),
                    self.root,
                    0,
                    SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
                    &mut ev,
                );
            } else {
                XMapRaised(self.dpy(), w);
            }
        }
        self.check()
    }
}
/// Visible part of a window on screen.
pub fn visible_rect(w: &WindowInfo, screen: Rect) -> Option<Rect> {
    super::clip(w.rect, screen)
}
/// Topmost visible window containing a point (`list` is topmost first).
pub fn at(list: &[WindowInfo], x: i32, y: i32) -> Option<&WindowInfo> {
    list.iter().find(|w| w.visible && w.rect.contains(x, y))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn w(id: u64, x: i32, visible: bool) -> WindowInfo {
        WindowInfo {
            id,
            title: String::new(),
            class: String::new(),
            pid: None,
            rect: Rect {
                x,
                y: 0,
                width: 100,
                height: 100,
            },
            minimized: false,
            visible,
            focused: false,
            desktop: None,
        }
    }
    #[test]
    fn topmost() {
        let l = [w(3, 50, false), w(2, 50, true), w(1, 0, true)];
        assert_eq!(at(&l, 60, 10).map(|w| w.id), Some(2));
        assert_eq!(at(&l, 10, 10).map(|w| w.id), Some(1));
        assert_eq!(at(&l, 500, 10), None);
    }
}
