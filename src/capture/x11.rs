//! Xlib ABI for Linux x86_64; XImage prefix and XRandR 1.5 monitor ABI.
use super::{Monitor, Rect, primary};
use crate::{
    cursor::Cursor,
    pixel::{Converter, Format},
};
use std::{
    ffi::{CString, c_char, c_int, c_uint, c_ulong, c_void},
    io,
    ptr::NonNull,
    slice,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicI32, Ordering},
    },
};
#[repr(C)]
struct XImage {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *mut c_char,
    byte_order: c_int,
    bitmap_unit: c_int,
    bitmap_bit_order: c_int,
    bitmap_pad: c_int,
    depth: c_int,
    bytes_per_line: c_int,
    bits_per_pixel: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
}
#[repr(C)]
struct Visual {
    ext_data: *mut c_void,
    visualid: c_ulong,
    class: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    bits_per_rgb: c_int,
    map_entries: c_int,
}
#[repr(C)]
struct MonitorInfo {
    name: c_ulong,
    primary: c_int,
    automatic: c_int,
    noutput: c_int,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    mwidth: c_int,
    mheight: c_int,
    outputs: *mut c_ulong,
}
#[repr(C)]
struct CursorImage {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    xhot: u16,
    yhot: u16,
    cursor_serial: c_ulong,
    pixels: *mut c_ulong,
}
#[repr(C)]
struct XErrorEvent {
    kind: c_int,
    display: *mut c_void,
    resourceid: c_ulong,
    serial: c_ulong,
    error_code: u8,
    request_code: u8,
    minor_code: u8,
}
type Handler = Option<unsafe extern "C" fn(*mut c_void, *mut XErrorEvent) -> c_int>;
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XOpenDisplay(name: *const c_char) -> *mut c_void;
    fn XCloseDisplay(d: *mut c_void) -> c_int;
    fn XDefaultScreen(d: *mut c_void) -> c_int;
    fn XRootWindow(d: *mut c_void, s: c_int) -> c_ulong;
    fn XDisplayWidth(d: *mut c_void, s: c_int) -> c_int;
    fn XDisplayHeight(d: *mut c_void, s: c_int) -> c_int;
    fn XDefaultVisual(d: *mut c_void, s: c_int) -> *mut Visual;
    fn XGetImage(
        d: *mut c_void,
        drawable: c_ulong,
        x: c_int,
        y: c_int,
        w: c_uint,
        h: c_uint,
        planes: c_ulong,
        format: c_int,
    ) -> *mut XImage;
    fn XDestroyImage(image: *mut XImage) -> c_int;
    fn XFree(p: *mut c_void) -> c_int;
    fn XSetErrorHandler(h: Handler) -> Handler;
    fn XSync(d: *mut c_void, discard: c_int) -> c_int;
}
#[link(name = "libXrandr.so.2", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XRRQueryVersion(d: *mut c_void, major: *mut c_int, minor: *mut c_int) -> c_int;
    fn XRRGetMonitors(d: *mut c_void, w: c_ulong, active: c_int, n: *mut c_int)
    -> *mut MonitorInfo;
    fn XRRFreeMonitors(m: *mut MonitorInfo);
}
#[link(name = "libXfixes.so.3", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XFixesQueryExtension(d: *mut c_void, event: *mut c_int, error: *mut c_int) -> c_int;
    fn XFixesGetCursorImage(d: *mut c_void) -> *mut CursorImage;
}
static X_LOCK: Mutex<()> = Mutex::new(());
static ERR: AtomicI32 = AtomicI32::new(0);
unsafe extern "C" fn on_error(_: *mut c_void, e: *mut XErrorEvent) -> c_int {
    if !e.is_null() {
        ERR.store(unsafe { (*e).error_code }.into(), Ordering::Relaxed)
    }
    0
}
struct Display {
    p: NonNull<c_void>,
    old: Handler,
    _guard: MutexGuard<'static, ()>,
}
impl Drop for Display {
    fn drop(&mut self) {
        unsafe {
            XCloseDisplay(self.p.as_ptr());
            XSetErrorHandler(self.old);
        }
    }
}
struct Image(NonNull<XImage>);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            XDestroyImage(self.0.as_ptr());
        }
    }
}
struct Monitors(*mut MonitorInfo);
impl Drop for Monitors {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { XRRFreeMonitors(self.0) }
        }
    }
}
struct CursorGuard(*mut CursorImage);
impl Drop for CursorGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                XFree(self.0.cast());
            }
        }
    }
}
pub struct Frame {
    image: Image,
    _display: Display,
    rect: Rect,
    converter: Converter,
    stride: usize,
    cursor: Option<Cursor>,
}
impl Frame {
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn row(&self, y: u32, dst: &mut [u8]) -> io::Result<()> {
        if y >= self.rect.height || dst.len() != self.rect.width as usize * 3 {
            return Err(io::Error::other("invalid row"));
        }
        let image = unsafe { self.image.0.as_ref() };
        let src = unsafe {
            slice::from_raw_parts(
                image.data.cast::<u8>().add(y as usize * self.stride),
                self.stride,
            )
        };
        self.converter.row(src, dst)?;
        if let Some(c) = &self.cursor {
            c.overlay_row(dst, self.rect.x, self.rect.y + y as i32)
        }
        Ok(())
    }
}
fn check(d: *mut c_void) -> io::Result<()> {
    unsafe { XSync(d, 0) };
    let e = ERR.swap(0, Ordering::Relaxed);
    if e != 0 {
        Err(io::Error::other(format!("X11 protocol error {e}")))
    } else {
        Ok(())
    }
}
/// Single-threaded Xlib use. The CLI has exactly one capture per process.
pub fn capture(with_cursor: bool) -> io::Result<Frame> {
    let display_name =
        std::env::var("DISPLAY").map_err(|_| io::Error::other("DISPLAY is not set"))?;
    if !super::local_display(&display_name) {
        return Err(io::Error::other(
            "remote or invalid X11 DISPLAY is not supported",
        ));
    }
    // Explicit unix transport; never fall back to TCP for a local display.
    let display_name = if let Some(rest) = display_name.strip_prefix(":") {
        format!("unix/:{rest}")
    } else if let Some(rest) = display_name.strip_prefix("unix:") {
        format!("unix/:{rest}")
    } else {
        display_name
    };
    let display_name = CString::new(display_name).map_err(io::Error::other)?;
    let guard = X_LOCK
        .lock()
        .map_err(|_| io::Error::other("X11 lock poisoned"))?;
    unsafe {
        let p = NonNull::new(XOpenDisplay(display_name.as_ptr()))
            .ok_or_else(|| io::Error::other("cannot open X11 DISPLAY"))?;
        let d = p.as_ptr();
        let old = XSetErrorHandler(Some(on_error));
        ERR.store(0, Ordering::Relaxed);
        let display = Display {
            p,
            old,
            _guard: guard,
        };
        let screen = XDefaultScreen(d);
        let root = XRootWindow(d, screen);
        let rw = XDisplayWidth(d, screen);
        let rh = XDisplayHeight(d, screen);
        let vis = XDefaultVisual(d, screen);
        if vis.is_null() || (*vis).class != 4 {
            return Err(io::Error::other("X11 root visual is not TrueColor"));
        }
        let (mut major, mut minor) = (0, 0);
        if XRRQueryVersion(d, &mut major, &mut minor) == 0 || (major, minor) < (1, 5) {
            return Err(io::Error::other(
                "RandR 1.5 required for reliable monitor identification",
            ));
        }
        check(d)?;
        let mut n = 0;
        let list = Monitors(XRRGetMonitors(d, root, 1, &mut n));
        check(d)?;
        if list.0.is_null() || n <= 0 || n > 4096 {
            return Err(io::Error::other("no valid active XRandR monitors"));
        }
        let mons = slice::from_raw_parts(list.0, n as usize)
            .iter()
            .map(|m| Monitor {
                rect: Rect {
                    x: m.x,
                    y: m.y,
                    width: m.width.max(0) as u32,
                    height: m.height.max(0) as u32,
                },
                primary: m.primary != 0,
            })
            .collect::<Vec<_>>();
        let rect = primary(&mons)?;
        if rect.x < 0
            || rect.y < 0
            || rect.width == 0
            || rect.height == 0
            || i64::from(rect.x) + i64::from(rect.width) > i64::from(rw)
            || i64::from(rect.y) + i64::from(rect.height) > i64::from(rh)
        {
            return Err(io::Error::other(
                "primary monitor outside X11 root framebuffer",
            ));
        }
        let img = Image(
            NonNull::new(XGetImage(
                d,
                root,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                c_ulong::MAX,
                2,
            ))
            .ok_or_else(|| io::Error::other("XGetImage failed"))?,
        );
        check(d)?;
        let im = img.0.as_ref();
        if im.data.is_null()
            || im.width != rect.width as i32
            || im.height != rect.height as i32
            || im.xoffset != 0
            || im.format != 2
            || !matches!(im.byte_order, 0 | 1)
            || im.bytes_per_line <= 0
        {
            return Err(io::Error::other("invalid XImage"));
        }
        let stride = im.bytes_per_line as usize;
        let converter = Converter::new(Format {
            bits: u8::try_from(im.bits_per_pixel)
                .map_err(|_| io::Error::other("invalid pixel depth"))?,
            big_endian: im.byte_order == 1,
            masks: [
                im.red_mask as u32,
                im.green_mask as u32,
                im.blue_mask as u32,
            ],
        })?;
        if stride < rect.width as usize * (im.bits_per_pixel as usize / 8)
            || stride
                .checked_mul(rect.height as usize)
                .is_none_or(|v| v > isize::MAX as usize)
        {
            return Err(io::Error::other("invalid XImage stride"));
        }
        let cursor = if with_cursor {
            let (mut event, mut error) = (0, 0);
            if XFixesQueryExtension(d, &mut event, &mut error) == 0 {
                return Err(io::Error::other("XFixes cursor capture unavailable"));
            }
            let c = CursorGuard(XFixesGetCursorImage(d));
            check(d)?;
            if c.0.is_null() {
                return Err(io::Error::other("XFixes cursor capture failed"));
            }
            let c = &*c.0;
            let count = usize::from(c.width) * usize::from(c.height);
            if count == 0 || count > 16_777_216 || c.pixels.is_null() {
                return Err(io::Error::other("invalid XFixes cursor"));
            }
            Some(Cursor {
                x: i32::from(c.x),
                y: i32::from(c.y),
                hot_x: c.xhot,
                hot_y: c.yhot,
                width: c.width,
                height: c.height,
                pixels: slice::from_raw_parts(c.pixels, count)
                    .iter()
                    .map(|v| *v as u32)
                    .collect(),
            })
        } else {
            None
        };
        Ok(Frame {
            image: img,
            _display: display,
            rect,
            converter,
            stride,
            cursor,
        })
    }
}
