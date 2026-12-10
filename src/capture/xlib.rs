//! Raw Xlib / XRandR / XFixes ABI for Linux x86_64 (LP64). Only what ScreenCraft uses.
#![allow(clippy::upper_case_acronyms)]
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub type Dpy = *mut c_void;
pub type XID = c_ulong;
pub type Atom = c_ulong;

#[repr(C)]
pub struct XImage {
    pub width: c_int,
    pub height: c_int,
    pub xoffset: c_int,
    pub format: c_int,
    pub data: *mut c_char,
    pub byte_order: c_int,
    pub bitmap_unit: c_int,
    pub bitmap_bit_order: c_int,
    pub bitmap_pad: c_int,
    pub depth: c_int,
    pub bytes_per_line: c_int,
    pub bits_per_pixel: c_int,
    pub red_mask: c_ulong,
    pub green_mask: c_ulong,
    pub blue_mask: c_ulong,
}
#[repr(C)]
pub struct Visual {
    pub ext_data: *mut c_void,
    pub visualid: c_ulong,
    pub class: c_int,
    pub red_mask: c_ulong,
    pub green_mask: c_ulong,
    pub blue_mask: c_ulong,
    pub bits_per_rgb: c_int,
    pub map_entries: c_int,
}
#[repr(C)]
pub struct MonitorInfo {
    pub name: c_ulong,
    pub primary: c_int,
    pub automatic: c_int,
    pub noutput: c_int,
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
    pub mwidth: c_int,
    pub mheight: c_int,
    pub outputs: *mut c_ulong,
}
#[repr(C)]
pub struct CursorImage {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub xhot: u16,
    pub yhot: u16,
    pub cursor_serial: c_ulong,
    pub pixels: *mut c_ulong,
}
#[repr(C)]
pub struct XErrorEvent {
    pub kind: c_int,
    pub display: *mut c_void,
    pub resourceid: c_ulong,
    pub serial: c_ulong,
    pub error_code: u8,
    pub request_code: u8,
    pub minor_code: u8,
}
#[repr(C)]
pub struct XWindowAttributes {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
    pub border_width: c_int,
    pub depth: c_int,
    pub visual: *mut Visual,
    pub root: XID,
    pub class: c_int,
    pub bit_gravity: c_int,
    pub win_gravity: c_int,
    pub backing_store: c_int,
    pub backing_planes: c_ulong,
    pub backing_pixel: c_ulong,
    pub save_under: c_int,
    pub colormap: XID,
    pub map_installed: c_int,
    pub map_state: c_int,
    pub all_event_masks: c_long,
    pub your_event_mask: c_long,
    pub do_not_propagate_mask: c_long,
    pub override_redirect: c_int,
    pub screen: *mut c_void,
}
#[repr(C)]
pub struct XSetWindowAttributes {
    pub background_pixmap: XID,
    pub background_pixel: c_ulong,
    pub border_pixmap: XID,
    pub border_pixel: c_ulong,
    pub bit_gravity: c_int,
    pub win_gravity: c_int,
    pub backing_store: c_int,
    pub backing_planes: c_ulong,
    pub backing_pixel: c_ulong,
    pub save_under: c_int,
    pub event_mask: c_long,
    pub do_not_propagate_mask: c_long,
    pub override_redirect: c_int,
    pub colormap: XID,
    pub cursor: XID,
}
/// XEvent is a union of 24 longs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct XEvent {
    pub pad: [c_long; 24],
}
impl XEvent {
    pub fn zeroed() -> Self {
        Self { pad: [0; 24] }
    }
    pub fn kind(&self) -> c_int {
        self.pad[0] as c_int
    }
}
/// Common prefix of XKeyEvent / XButtonEvent / XMotionEvent.
#[repr(C)]
pub struct XInputEvent {
    pub kind: c_int,
    pub serial: c_ulong,
    pub send_event: c_int,
    pub display: Dpy,
    pub window: XID,
    pub root: XID,
    pub subwindow: XID,
    pub time: c_ulong,
    pub x: c_int,
    pub y: c_int,
    pub x_root: c_int,
    pub y_root: c_int,
    pub state: c_uint,
    pub detail: c_uint,
    pub same_screen: c_int,
}
#[repr(C)]
pub struct XClientMessageEvent {
    pub kind: c_int,
    pub serial: c_ulong,
    pub send_event: c_int,
    pub display: Dpy,
    pub window: XID,
    pub message_type: Atom,
    pub format: c_int,
    pub data: [c_long; 5],
}
#[repr(C)]
pub struct XCharStruct {
    pub lbearing: i16,
    pub rbearing: i16,
    pub width: i16,
    pub ascent: i16,
    pub descent: i16,
    pub attributes: u16,
}
#[repr(C)]
pub struct XFontStruct {
    pub ext_data: *mut c_void,
    pub fid: XID,
    pub direction: c_uint,
    pub min_char_or_byte2: c_uint,
    pub max_char_or_byte2: c_uint,
    pub min_byte1: c_uint,
    pub max_byte1: c_uint,
    pub all_chars_exist: c_int,
    pub default_char: c_uint,
    pub n_properties: c_int,
    pub properties: *mut c_void,
    pub min_bounds: XCharStruct,
    pub max_bounds: XCharStruct,
    pub per_char: *mut XCharStruct,
    pub ascent: c_int,
    pub descent: c_int,
}

pub type Handler = Option<unsafe extern "C" fn(Dpy, *mut XErrorEvent) -> c_int>;

// Event types and masks.
pub const KEY_PRESS: c_int = 2;
pub const BUTTON_PRESS: c_int = 4;
pub const BUTTON_RELEASE: c_int = 5;
pub const MOTION_NOTIFY: c_int = 6;
pub const EXPOSE: c_int = 12;
pub const MAP_NOTIFY: c_int = 19;
pub const CONFIGURE_NOTIFY: c_int = 22;
pub const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;
pub const XA_ATOM: Atom = 4;
pub const KEY_PRESS_MASK: c_long = 1;
pub const BUTTON_PRESS_MASK: c_long = 1 << 2;
pub const BUTTON_RELEASE_MASK: c_long = 1 << 3;
pub const POINTER_MOTION_MASK: c_long = 1 << 6;
pub const EXPOSURE_MASK: c_long = 1 << 15;
pub const SUBSTRUCTURE_NOTIFY_MASK: c_long = 1 << 19;
pub const SUBSTRUCTURE_REDIRECT_MASK: c_long = 1 << 20;
pub const CW_BACK_PIXMAP: c_ulong = 1;
pub const CW_OVERRIDE_REDIRECT: c_ulong = 1 << 9;
pub const CW_SAVE_UNDER: c_ulong = 1 << 10;
pub const CW_EVENT_MASK: c_ulong = 1 << 11;
pub const CW_CURSOR: c_ulong = 1 << 14;
pub const Z_PIXMAP: c_int = 2;
pub const IS_VIEWABLE: c_int = 2;
pub const SHIFT_MASK: c_uint = 1;
pub const CONTROL_MASK: c_uint = 4;

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub fn XOpenDisplay(name: *const c_char) -> Dpy;
    pub fn XCloseDisplay(d: Dpy) -> c_int;
    pub fn XDefaultScreen(d: Dpy) -> c_int;
    pub fn XRootWindow(d: Dpy, s: c_int) -> XID;
    pub fn XDisplayWidth(d: Dpy, s: c_int) -> c_int;
    pub fn XDisplayHeight(d: Dpy, s: c_int) -> c_int;
    pub fn XDefaultVisual(d: Dpy, s: c_int) -> *mut Visual;
    pub fn XDefaultDepth(d: Dpy, s: c_int) -> c_int;
    pub fn XGetImage(
        d: Dpy,
        drawable: XID,
        x: c_int,
        y: c_int,
        w: c_uint,
        h: c_uint,
        planes: c_ulong,
        format: c_int,
    ) -> *mut XImage;
    pub fn XDestroyImage(image: *mut XImage) -> c_int;
    pub fn XFree(p: *mut c_void) -> c_int;
    pub fn XSetErrorHandler(h: Handler) -> Handler;
    pub fn XSync(d: Dpy, discard: c_int) -> c_int;
    pub fn XFlush(d: Dpy) -> c_int;
    pub fn XInternAtom(d: Dpy, name: *const c_char, only_if_exists: c_int) -> Atom;
    pub fn XGetWindowProperty(
        d: Dpy,
        w: XID,
        property: Atom,
        offset: c_long,
        length: c_long,
        delete: c_int,
        req_type: Atom,
        actual_type: *mut Atom,
        actual_format: *mut c_int,
        nitems: *mut c_ulong,
        bytes_after: *mut c_ulong,
        prop: *mut *mut u8,
    ) -> c_int;
    pub fn XQueryTree(
        d: Dpy,
        w: XID,
        root: *mut XID,
        parent: *mut XID,
        children: *mut *mut XID,
        n: *mut c_uint,
    ) -> c_int;
    pub fn XGetWindowAttributes(d: Dpy, w: XID, attrs: *mut XWindowAttributes) -> c_int;
    pub fn XTranslateCoordinates(
        d: Dpy,
        src: XID,
        dst: XID,
        x: c_int,
        y: c_int,
        dx: *mut c_int,
        dy: *mut c_int,
        child: *mut XID,
    ) -> c_int;
    pub fn XSendEvent(d: Dpy, w: XID, propagate: c_int, mask: c_long, ev: *mut XEvent) -> c_int;
    pub fn XMapRaised(d: Dpy, w: XID) -> c_int;
    pub fn XChangeProperty(
        d: Dpy,
        w: XID,
        property: Atom,
        kind: Atom,
        format: c_int,
        mode: c_int,
        data: *const u8,
        n: c_int,
    ) -> c_int;
    // Overlay UI.
    pub fn XCreateWindow(
        d: Dpy,
        parent: XID,
        x: c_int,
        y: c_int,
        w: c_uint,
        h: c_uint,
        border: c_uint,
        depth: c_int,
        class: c_uint,
        visual: *mut Visual,
        valuemask: c_ulong,
        attrs: *mut XSetWindowAttributes,
    ) -> XID;
    pub fn XDestroyWindow(d: Dpy, w: XID) -> c_int;
    pub fn XMapWindow(d: Dpy, w: XID) -> c_int;
    pub fn XStoreName(d: Dpy, w: XID, name: *const c_char) -> c_int;
    pub fn XCreatePixmap(d: Dpy, w: XID, width: c_uint, height: c_uint, depth: c_uint) -> XID;
    pub fn XFreePixmap(d: Dpy, p: XID) -> c_int;
    pub fn XCreateGC(d: Dpy, drawable: XID, mask: c_ulong, values: *mut c_void) -> *mut c_void;
    pub fn XFreeGC(d: Dpy, gc: *mut c_void) -> c_int;
    pub fn XSetForeground(d: Dpy, gc: *mut c_void, pixel: c_ulong) -> c_int;
    pub fn XSetFont(d: Dpy, gc: *mut c_void, font: XID) -> c_int;
    pub fn XSetLineAttributes(
        d: Dpy,
        gc: *mut c_void,
        width: c_uint,
        style: c_int,
        cap: c_int,
        join: c_int,
    ) -> c_int;
    pub fn XPutImage(
        d: Dpy,
        drawable: XID,
        gc: *mut c_void,
        image: *mut XImage,
        sx: c_int,
        sy: c_int,
        dx: c_int,
        dy: c_int,
        w: c_uint,
        h: c_uint,
    ) -> c_int;
    pub fn XCopyArea(
        d: Dpy,
        src: XID,
        dst: XID,
        gc: *mut c_void,
        sx: c_int,
        sy: c_int,
        w: c_uint,
        h: c_uint,
        dx: c_int,
        dy: c_int,
    ) -> c_int;
    pub fn XFillRectangle(
        d: Dpy,
        drawable: XID,
        gc: *mut c_void,
        x: c_int,
        y: c_int,
        w: c_uint,
        h: c_uint,
    ) -> c_int;
    pub fn XDrawRectangle(
        d: Dpy,
        drawable: XID,
        gc: *mut c_void,
        x: c_int,
        y: c_int,
        w: c_uint,
        h: c_uint,
    ) -> c_int;
    pub fn XDrawString(
        d: Dpy,
        drawable: XID,
        gc: *mut c_void,
        x: c_int,
        y: c_int,
        s: *const c_char,
        len: c_int,
    ) -> c_int;
    pub fn XLoadQueryFont(d: Dpy, name: *const c_char) -> *mut XFontStruct;
    pub fn XFreeFont(d: Dpy, f: *mut XFontStruct) -> c_int;
    pub fn XTextWidth(f: *mut XFontStruct, s: *const c_char, len: c_int) -> c_int;
    pub fn XCreateFontCursor(d: Dpy, shape: c_uint) -> XID;
    pub fn XFreeCursor(d: Dpy, c: XID) -> c_int;
    pub fn XDefineCursor(d: Dpy, w: XID, c: XID) -> c_int;
    pub fn XGrabPointer(
        d: Dpy,
        w: XID,
        owner_events: c_int,
        mask: c_uint,
        pointer_mode: c_int,
        keyboard_mode: c_int,
        confine_to: XID,
        cursor: XID,
        time: c_ulong,
    ) -> c_int;
    pub fn XUngrabPointer(d: Dpy, time: c_ulong) -> c_int;
    pub fn XGrabKeyboard(
        d: Dpy,
        w: XID,
        owner_events: c_int,
        pointer_mode: c_int,
        keyboard_mode: c_int,
        time: c_ulong,
    ) -> c_int;
    pub fn XUngrabKeyboard(d: Dpy, time: c_ulong) -> c_int;
    pub fn XSetInputFocus(d: Dpy, w: XID, revert: c_int, time: c_ulong) -> c_int;
    pub fn XNextEvent(d: Dpy, ev: *mut XEvent) -> c_int;
    pub fn XPending(d: Dpy) -> c_int;
    pub fn XLookupKeysym(ev: *mut XEvent, index: c_int) -> c_ulong;
    pub fn XQueryPointer(
        d: Dpy,
        w: XID,
        root: *mut XID,
        child: *mut XID,
        rx: *mut c_int,
        ry: *mut c_int,
        wx: *mut c_int,
        wy: *mut c_int,
        mask: *mut c_uint,
    ) -> c_int;
}
#[link(name = "libXrandr.so.2", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub fn XRRQueryVersion(d: Dpy, major: *mut c_int, minor: *mut c_int) -> c_int;
    pub fn XRRGetMonitors(d: Dpy, w: XID, active: c_int, n: *mut c_int) -> *mut MonitorInfo;
    pub fn XRRFreeMonitors(m: *mut MonitorInfo);
}
#[link(name = "libXfixes.so.3", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub fn XFixesQueryExtension(d: Dpy, event: *mut c_int, error: *mut c_int) -> c_int;
    pub fn XFixesGetCursorImage(d: Dpy) -> *mut CursorImage;
}
