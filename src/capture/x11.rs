//! X11 capture: one serialized Xlib connection per process, RAII for every X resource.
use super::{Image as Source, Monitor, Rect, primary, xlib::*};
use crate::{
    cursor::Cursor,
    pixel::{Converter, Format},
    png::Rgb,
};
use std::{
    ffi::{CString, c_int, c_ulong, c_void},
    io,
    ptr::NonNull,
    slice,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicI32, Ordering},
    },
};
/// One RGB8 color in a TrueColor pixel with the given channel masks.
pub(crate) fn pack(masks: [u32; 3], r: u8, g: u8, b: u8) -> u32 {
    let ch = |mask: u32, c: u8| {
        if mask == 0 {
            return 0;
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        ((u32::from(c) * max + 127) / 255) << shift
    };
    ch(masks[0], r) | ch(masks[1], g) | ch(masks[2], b)
}
static X_LOCK: Mutex<()> = Mutex::new(());
static ERR: AtomicI32 = AtomicI32::new(0);
unsafe extern "C" fn on_error(_: Dpy, e: *mut XErrorEvent) -> c_int {
    if !e.is_null() {
        ERR.store(unsafe { (*e).error_code }.into(), Ordering::Relaxed)
    }
    0
}
/// An open, local-only X11 connection. Holds the process-wide Xlib lock.
pub struct Conn {
    p: NonNull<c_void>,
    old: Handler,
    pub(crate) root: XID,
    root_rect: Rect,
    pub(crate) visual: *mut Visual,
    pub(crate) depth: c_int,
    _guard: MutexGuard<'static, ()>,
}
impl Drop for Conn {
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
/// Raw pixels of a rectangle (global root coordinates) in the server's native format.
pub struct Shot {
    image: Image,
    rect: Rect,
    converter: Converter,
    stride: usize,
    bpp: usize,
    big_endian: bool,
    masks: [u32; 3],
}
impl Shot {
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub(crate) fn ximage(&self) -> *mut XImage {
        self.image.0.as_ptr()
    }
    /// Fills the whole shot with `img` resampled to the shot's size (area average when
    /// shrinking, nearest when enlarging). Used for a frozen image from another source.
    pub(crate) fn paint(&mut self, img: &Rgb) -> io::Result<()> {
        let (w, h) = (self.rect.width as usize, self.rect.height as usize);
        let (iw, ih) = (img.width as usize, img.height as usize);
        if iw == 0 || ih == 0 || img.data.len() != iw * ih * 3 {
            return Err(io::Error::other("invalid backdrop image"));
        }
        let span = |i: usize, n: usize, m: usize| {
            let a = i * m / n;
            (a, ((i + 1) * m / n).max(a + 1).min(m))
        };
        let xs: Vec<(usize, usize)> = (0..w).map(|x| span(x, w, iw)).collect();
        let im = unsafe { self.image.0.as_ref() };
        let data = unsafe { slice::from_raw_parts_mut(im.data.cast::<u8>(), self.stride * h) };
        let (n, be, masks) = (self.bpp, self.big_endian, self.masks);
        let mut sum = vec![0u32; w * 3];
        for (y, row) in data.chunks_exact_mut(self.stride).enumerate() {
            let (y0, y1) = span(y, h, ih);
            sum.fill(0);
            for sy in y0..y1 {
                let src = &img.data[sy * iw * 3..(sy + 1) * iw * 3];
                for (x, &(x0, x1)) in xs.iter().enumerate() {
                    for p in src[x0 * 3..x1 * 3].chunks_exact(3) {
                        sum[x * 3] += u32::from(p[0]);
                        sum[x * 3 + 1] += u32::from(p[1]);
                        sum[x * 3 + 2] += u32::from(p[2]);
                    }
                }
            }
            for (x, (&(x0, x1), out)) in xs.iter().zip(row.chunks_exact_mut(n)).enumerate() {
                let cnt = ((x1 - x0) * (y1 - y0)) as u32;
                let c = |i: usize| ((sum[x * 3 + i] + cnt / 2) / cnt) as u8;
                let p = pack(masks, c(0), c(1), c(2));
                for (i, v) in out.iter_mut().enumerate() {
                    let s = if be { n - 1 - i } else { i };
                    *v = (p >> (8 * s)) as u8
                }
            }
        }
        Ok(())
    }
    /// Halve every color channel in place (dimmed overlay background).
    pub(crate) fn dim(&mut self) {
        let im = unsafe { self.image.0.as_ref() };
        let data = unsafe {
            slice::from_raw_parts_mut(
                im.data.cast::<u8>(),
                self.stride * self.rect.height as usize,
            )
        };
        let [r, g, b] = self.masks;
        let half = |p: u32| ((p & r) >> 1 & r) | ((p & g) >> 1 & g) | ((p & b) >> 1 & b);
        let n = self.bpp;
        let w = self.rect.width as usize;
        for row in data.chunks_exact_mut(self.stride) {
            for px in row[..w * n].chunks_exact_mut(n) {
                let mut p = 0u32;
                if self.big_endian {
                    for &v in px.iter() {
                        p = (p << 8) | u32::from(v)
                    }
                } else {
                    for (i, &v) in px.iter().enumerate() {
                        p |= u32::from(v) << (8 * i)
                    }
                }
                let q = half(p);
                for (i, v) in px.iter_mut().enumerate() {
                    let s = if self.big_endian { n - 1 - i } else { i };
                    *v = (q >> (8 * s)) as u8
                }
            }
        }
    }
}
/// A capture-ready rectangle: a sub-rectangle of a shot plus an optional cursor overlay.
pub struct Frame {
    shot: Shot,
    rect: Rect,
    cursor: Option<Cursor>,
}
impl Frame {
    pub fn new(shot: Shot, rect: Rect, cursor: Option<Cursor>) -> io::Result<Self> {
        if super::clip(rect, shot.rect) != Some(rect) {
            return Err(io::Error::other("frame outside captured image"));
        }
        Ok(Self { shot, rect, cursor })
    }
}
impl Source for Frame {
    fn rect(&self) -> Rect {
        self.rect
    }
    fn row(&self, y: u32, dst: &mut [u8]) -> io::Result<()> {
        if y >= self.rect.height || dst.len() != self.rect.width as usize * 3 {
            return Err(io::Error::other("invalid row"));
        }
        let s = &self.shot;
        let image = unsafe { s.image.0.as_ref() };
        let sy = (self.rect.y - s.rect.y) as usize + y as usize;
        let sx = (self.rect.x - s.rect.x) as usize * s.bpp;
        let src = unsafe {
            slice::from_raw_parts(
                image.data.cast::<u8>().add(sy * s.stride + sx),
                s.stride - sx,
            )
        };
        s.converter.row(src, dst)?;
        if let Some(c) = &self.cursor {
            c.overlay_row(dst, self.rect.x, self.rect.y + y as i32)
        }
        Ok(())
    }
}
impl Conn {
    /// Opens the local X display from $DISPLAY. Never connects over TCP.
    pub fn open() -> io::Result<Self> {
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
            let screen = XDefaultScreen(d);
            let conn = Conn {
                p,
                old,
                root: XRootWindow(d, screen),
                root_rect: Rect {
                    x: 0,
                    y: 0,
                    width: XDisplayWidth(d, screen).max(0) as u32,
                    height: XDisplayHeight(d, screen).max(0) as u32,
                },
                visual: XDefaultVisual(d, screen),
                depth: XDefaultDepth(d, screen),
                _guard: guard,
            };
            if conn.visual.is_null() || (*conn.visual).class != 4 {
                return Err(io::Error::other("X11 root visual is not TrueColor"));
            }
            Ok(conn)
        }
    }
    pub(crate) fn dpy(&self) -> Dpy {
        self.p.as_ptr()
    }
    /// Flushes requests and reports the first asynchronous X error, if any.
    pub(crate) fn check(&self) -> io::Result<()> {
        unsafe { XSync(self.dpy(), 0) };
        let e = ERR.swap(0, Ordering::Relaxed);
        if e != 0 {
            Err(io::Error::other(format!("X11 protocol error {e}")))
        } else {
            Ok(())
        }
    }
    /// Whole X screen (all monitors) in root coordinates.
    pub fn root_rect(&self) -> Rect {
        self.root_rect
    }
    pub fn monitors(&self) -> io::Result<Vec<Monitor>> {
        let d = self.dpy();
        unsafe {
            let (mut major, mut minor) = (0, 0);
            if XRRQueryVersion(d, &mut major, &mut minor) == 0 || (major, minor) < (1, 5) {
                return Err(io::Error::other(
                    "RandR 1.5 required for reliable monitor identification",
                ));
            }
            self.check()?;
            let mut n = 0;
            let list = Monitors(XRRGetMonitors(d, self.root, 1, &mut n));
            self.check()?;
            if list.0.is_null() || n <= 0 || n > 4096 {
                return Err(io::Error::other("no valid active XRandR monitors"));
            }
            Ok(slice::from_raw_parts(list.0, n as usize)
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
                .collect())
        }
    }
    /// Primary monitor rectangle, validated against the root framebuffer.
    pub fn primary(&self) -> io::Result<Rect> {
        let rect = primary(&self.monitors()?)?;
        if rect.width == 0 || super::clip(rect, self.root_rect) != Some(rect) {
            return Err(io::Error::other(
                "primary monitor outside X11 root framebuffer",
            ));
        }
        Ok(rect)
    }
    /// Reads `rect` from `drawable`, whose (0,0) lies at global (0,0) (root or a root-sized pixmap).
    pub(crate) fn grab_from(&self, drawable: XID, rect: Rect) -> io::Result<Shot> {
        if rect.width == 0 || super::clip(rect, self.root_rect) != Some(rect) {
            return Err(io::Error::other("capture area outside X11 screen"));
        }
        let d = self.dpy();
        unsafe {
            let img = Image(
                NonNull::new(XGetImage(
                    d,
                    drawable,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    c_ulong::MAX,
                    Z_PIXMAP,
                ))
                .ok_or_else(|| io::Error::other("XGetImage failed"))?,
            );
            self.check()?;
            let im = img.0.as_ref();
            if im.data.is_null()
                || im.width != rect.width as i32
                || im.height != rect.height as i32
                || im.xoffset != 0
                || im.format != Z_PIXMAP
                || !matches!(im.byte_order, 0 | 1)
                || im.bytes_per_line <= 0
            {
                return Err(io::Error::other("invalid XImage"));
            }
            let stride = im.bytes_per_line as usize;
            // Pixmaps carry no visual: XGetImage leaves the masks zero, use the screen's.
            let masks = if im.red_mask | im.green_mask | im.blue_mask == 0 {
                let v = &*self.visual;
                [v.red_mask as u32, v.green_mask as u32, v.blue_mask as u32]
            } else {
                [
                    im.red_mask as u32,
                    im.green_mask as u32,
                    im.blue_mask as u32,
                ]
            };
            let converter = Converter::new(Format {
                bits: u8::try_from(im.bits_per_pixel)
                    .map_err(|_| io::Error::other("invalid pixel depth"))?,
                big_endian: im.byte_order == 1,
                masks,
            })?;
            let bpp = im.bits_per_pixel as usize / 8;
            if stride < rect.width as usize * bpp
                || stride
                    .checked_mul(rect.height as usize)
                    .is_none_or(|v| v > isize::MAX as usize)
            {
                return Err(io::Error::other("invalid XImage stride"));
            }
            Ok(Shot {
                big_endian: im.byte_order == 1,
                image: img,
                rect,
                converter,
                stride,
                bpp,
                masks,
            })
        }
    }
    pub fn grab(&self, rect: Rect) -> io::Result<Shot> {
        self.grab_from(self.root, rect)
    }
    pub fn cursor(&self) -> io::Result<Cursor> {
        let d = self.dpy();
        unsafe {
            let (mut event, mut error) = (0, 0);
            if XFixesQueryExtension(d, &mut event, &mut error) == 0 {
                return Err(io::Error::other("XFixes cursor capture unavailable"));
            }
            let c = CursorGuard(XFixesGetCursorImage(d));
            self.check()?;
            if c.0.is_null() {
                return Err(io::Error::other("XFixes cursor capture failed"));
            }
            let c = &*c.0;
            let count = usize::from(c.width) * usize::from(c.height);
            if count == 0 || count > 16_777_216 || c.pixels.is_null() {
                return Err(io::Error::other("invalid XFixes cursor"));
            }
            Ok(Cursor {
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
        }
    }
    /// Grabs `rect` (already validated) and the cursor if requested.
    pub fn frame(&self, rect: Rect, with_cursor: bool) -> io::Result<Frame> {
        let shot = self.grab(rect)?;
        let cursor = if with_cursor {
            Some(self.cursor()?)
        } else {
            None
        };
        Frame::new(shot, rect, cursor)
    }
}
/// Primary monitor capture (the original one-shot behaviour).
pub fn capture(with_cursor: bool) -> io::Result<Frame> {
    let c = Conn::open()?;
    let rect = c.primary()?;
    c.frame(rect, with_cursor)
}
/// Capture of an arbitrary area in root coordinates, clipped to the X screen.
pub fn capture_rect(rect: Rect, with_cursor: bool) -> io::Result<Frame> {
    let c = Conn::open()?;
    let r = super::clip(rect, c.root_rect())
        .ok_or_else(|| io::Error::other("crop area lies outside the current X screen"))?;
    c.frame(r, with_cursor)
}
