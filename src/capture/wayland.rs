//! Wayland capture through xdg-desktop-portal (Screenshot) with the monitor layout from
//! GNOME Mutter (org.gnome.Mutter.DisplayConfig). The portal returns a PNG of the whole
//! desktop; it is decoded, the requested area is cut out and the portal's file is removed.
//!
//! Coordinates: crop areas and monitors are in the compositor's *layout* coordinates
//! (logical pixels with GNOME scaling). The output keeps the screenshot's full resolution.
use super::{Image, Monitor, Rect, clip, primary};
use crate::{
    dbus::{Arg, Bus, Val},
    png,
};
use std::{
    fs, io,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Application id registered with the portal (stable permission entry, name in dialogs).
pub const APP_ID: &str = "io.github.zbyso23.ScreenCraft";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
/// The user may need time to answer the first permission dialog.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Monitors in layout coordinates.
    pub monitors: Vec<Monitor>,
    /// `true`: layout in logical (scaled) pixels; `false`: physical pixels.
    pub logical: bool,
    /// Largest monitor scale.
    pub max_scale: f64,
}
impl Layout {
    /// Bounding box of all monitors.
    pub fn stage(&self) -> Option<Rect> {
        let mut it = self.monitors.iter().map(|m| m.rect);
        let first = it.next()?;
        let (mut x0, mut y0) = (i64::from(first.x), i64::from(first.y));
        let mut x1 = x0 + i64::from(first.width);
        let mut y1 = y0 + i64::from(first.height);
        for r in it {
            x0 = x0.min(r.x.into());
            y0 = y0.min(r.y.into());
            x1 = x1.max(i64::from(r.x) + i64::from(r.width));
            y1 = y1.max(i64::from(r.y) + i64::from(r.height));
        }
        Some(Rect {
            x: x0 as i32,
            y: y0 as i32,
            width: (x1 - x0) as u32,
            height: (y1 - y0) as u32,
        })
    }
}
fn bad(m: &str) -> io::Error {
    io::Error::other(format!("Mutter DisplayConfig: {m}"))
}
/// Parses the reply of org.gnome.Mutter.DisplayConfig.GetCurrentState.
pub fn parse_state(reply: &[Val]) -> io::Result<Layout> {
    let [_, monitors, logical, props] = reply else {
        return Err(bad("unexpected reply"));
    };
    // layout-mode: 1 = logical, 2 = physical. Absent: physical.
    let logical_mode = props.key("layout-mode").and_then(Val::int) == Some(1);
    let mut modes = Vec::new();
    for m in monitors.items() {
        let connector = m
            .at(0)
            .and_then(|s| s.at(0))
            .and_then(Val::str)
            .unwrap_or("");
        let current = m.at(1).map(Val::items).unwrap_or(&[]).iter().find(|mode| {
            mode.at(6)
                .and_then(|p| p.key("is-current"))
                .and_then(Val::bool)
                == Some(true)
        });
        if let Some(mode) = current {
            let w = mode
                .at(1)
                .and_then(Val::int)
                .ok_or_else(|| bad("mode width"))?;
            let h = mode
                .at(2)
                .and_then(Val::int)
                .ok_or_else(|| bad("mode height"))?;
            modes.push((connector.to_string(), w, h));
        }
    }
    let mut out = Vec::new();
    let mut max_scale: f64 = 1.0;
    for l in logical.items() {
        let x = l.at(0).and_then(Val::int).ok_or_else(|| bad("x"))?;
        let y = l.at(1).and_then(Val::int).ok_or_else(|| bad("y"))?;
        let scale = l
            .at(2)
            .and_then(Val::f64)
            .filter(|s| *s > 0.0 && s.is_finite())
            .ok_or_else(|| bad("scale"))?;
        let transform = l.at(3).and_then(Val::int).unwrap_or(0);
        let is_primary = l.at(4).and_then(Val::bool).unwrap_or(false);
        let connector = l
            .at(5)
            .and_then(|a| a.at(0))
            .and_then(|s| s.at(0))
            .and_then(Val::str)
            .ok_or_else(|| bad("logical monitor without monitor"))?;
        let &(_, mut w, mut h) = modes
            .iter()
            .find(|(c, _, _)| c == connector)
            .ok_or_else(|| bad("monitor without current mode"))?;
        if transform % 2 == 1 {
            std::mem::swap(&mut w, &mut h) // 90° / 270° (also flipped)
        }
        if logical_mode {
            w = (w as f64 / scale).round() as i64;
            h = (h as f64 / scale).round() as i64;
        }
        max_scale = max_scale.max(scale);
        out.push(Monitor {
            rect: Rect {
                x: i32::try_from(x).map_err(|_| bad("x"))?,
                y: i32::try_from(y).map_err(|_| bad("y"))?,
                width: u32::try_from(w)
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| bad("width"))?,
                height: u32::try_from(h)
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| bad("height"))?,
            },
            primary: is_primary,
        });
    }
    if out.is_empty() {
        return Err(bad("no logical monitors"));
    }
    Ok(Layout {
        monitors: out,
        logical: logical_mode,
        max_scale,
    })
}
pub fn display_layout(bus: &Bus) -> io::Result<Layout> {
    let r = bus.call(
        "org.gnome.Mutter.DisplayConfig",
        "/org/gnome/Mutter/DisplayConfig",
        "org.gnome.Mutter.DisplayConfig",
        "GetCurrentState",
        &[],
        CALL_TIMEOUT,
    )?;
    parse_state(&r)
}
/// Maps a layout rectangle to screenshot pixels. `stage` is the layout bounding box that the
/// image covers; the scale is derived from the image itself (robust to fractional scaling).
pub fn to_image(r: Rect, stage: Rect, img_w: u32, img_h: u32) -> io::Result<Option<Rect>> {
    let sx = f64::from(img_w) / f64::from(stage.width);
    let sy = f64::from(img_h) / f64::from(stage.height);
    if (sx - sy).abs() > 0.02 * sx.max(sy) {
        return Err(io::Error::other(format!(
            "screenshot {img_w}x{img_h} does not match the monitor layout {}x{}",
            stage.width, stage.height
        )));
    }
    let Some(r) = clip(r, stage) else {
        return Ok(None);
    };
    let ex = |v: i64, o: i32, s: f64| ((v - i64::from(o)) as f64 * s).round() as i64;
    let x0 = ex(r.x.into(), stage.x, sx);
    let y0 = ex(r.y.into(), stage.y, sy);
    let x1 = ex(i64::from(r.x) + i64::from(r.width), stage.x, sx).min(img_w.into());
    let y1 = ex(i64::from(r.y) + i64::from(r.height), stage.y, sy).min(img_h.into());
    Ok((x1 > x0 && y1 > y0).then(|| Rect {
        x: x0 as i32,
        y: y0 as i32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    }))
}
/// `file:///a%20b` → `/a b`.
pub fn file_uri(uri: &str) -> io::Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let rest = uri
        .strip_prefix("file://")
        .map(|r| r.strip_prefix("localhost").unwrap_or(r))
        .filter(|r| r.starts_with('/'))
        .ok_or_else(|| io::Error::other(format!("portal returned unsupported URI {uri:?}")))?;
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| io::Error::other("invalid URI escape"))?;
            out.push(h);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    if out.contains(&0) {
        return Err(io::Error::other("invalid URI"));
    }
    Ok(std::ffi::OsString::from_vec(out).into())
}
/// Names this host application to the portal (xdg-desktop-portal ≥ 1.19). Best effort.
pub fn register_app(bus: &Bus) {
    let _ = bus.call(
        PORTAL,
        PORTAL_PATH,
        "org.freedesktop.host.portal.Registry",
        "Register",
        &[Arg::Str(APP_ID), Arg::Dict(&[])],
        CALL_TIMEOUT,
    );
}
/// Asks the Screenshot portal for a full-desktop screenshot; returns the file it wrote.
pub fn portal_screenshot(bus: &Bus, interactive: bool) -> io::Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let token = format!("screencraft{}_{nanos}", std::process::id());
    let sender = bus.unique_name().trim_start_matches(':').replace('.', "_");
    let expected = format!("{PORTAL_PATH}/request/{sender}/{token}");
    let rule = |p: &str| {
        format!(
            "type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{p}'"
        )
    };
    // Subscribe before the call so a fast Response is not missed.
    bus.add_match(&rule(&expected))?;
    let reply = bus
        .call(
            PORTAL,
            PORTAL_PATH,
            "org.freedesktop.portal.Screenshot",
            "Screenshot",
            &[
                Arg::Str(""),
                Arg::Dict(&[
                    ("handle_token", Arg::Str(&token)),
                    ("interactive", Arg::Bool(interactive)),
                    ("modal", Arg::Bool(false)),
                ]),
            ],
            CALL_TIMEOUT,
        )
        .map_err(|e| io::Error::other(format!("Screenshot portal unavailable ({e})")))?;
    let handle = reply
        .first()
        .and_then(Val::str)
        .ok_or_else(|| io::Error::other("Screenshot portal: no request handle"))?
        .to_string();
    if handle != expected {
        bus.add_match(&rule(&handle))?; // portals older than 0.9
    }
    let resp = bus.wait_signal(
        "org.freedesktop.portal.Request",
        "Response",
        &handle,
        RESPONSE_TIMEOUT,
    )?;
    match resp.first().and_then(Val::int) {
        Some(0) => {}
        Some(1) if interactive => {
            return Err(io::Error::other("screenshot cancelled"));
        }
        Some(1) => {
            return Err(io::Error::other(
                "screenshot denied or cancelled (portal permission); allow ScreenCraft in Settings → Apps",
            ));
        }
        other => {
            return Err(io::Error::other(format!(
                "Screenshot portal failed ({other:?})"
            )));
        }
    }
    let uri = resp
        .get(1)
        .and_then(|r| r.key("uri"))
        .and_then(Val::str)
        .ok_or_else(|| io::Error::other("Screenshot portal: no uri in response"))?;
    file_uri(uri)
}
/// The decoded screenshot, cut to one rectangle of it.
pub struct Frame {
    img: png::Rgb,
    rect: Rect,
}
impl Image for Frame {
    fn rect(&self) -> Rect {
        self.rect
    }
    fn row(&self, y: u32, dst: &mut [u8]) -> io::Result<()> {
        if y >= self.rect.height || dst.len() != self.rect.width as usize * 3 {
            return Err(io::Error::other("invalid row"));
        }
        let start = ((self.rect.y as usize + y as usize) * self.img.width as usize
            + self.rect.x as usize)
            * 3;
        dst.copy_from_slice(&self.img.data[start..start + dst.len()]);
        Ok(())
    }
}
pub enum Area {
    /// The primary monitor (needs the Mutter layout).
    Primary,
    /// A rectangle in layout coordinates.
    Layout(Rect),
}
/// What was captured, for reporting.
pub struct Shot {
    pub frame: Frame,
    /// Requested area in layout coordinates (after clipping).
    pub layout: Rect,
    pub source: &'static str,
}
/// Reads the portal's file and removes it when it sits in a temporary location
/// (runtime dir, /tmp, cache). A file elsewhere (e.g. a desktop that also keeps its
/// own copy in ~/Pictures) is the user's and is left alone.
fn take_file(file: &std::path::Path) -> io::Result<Vec<u8>> {
    let bytes = fs::read(file);
    let temp_roots: Vec<PathBuf> = [
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| crate::config::home().ok().map(|h| h.join(".cache"))),
        Some(std::env::temp_dir()),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_absolute())
    .collect();
    if bytes.is_ok() && temp_roots.iter().any(|r| file.starts_with(r)) {
        if let Err(e) = fs::remove_file(file) {
            eprintln!(
                "screencraft: warning: cannot remove portal file {}: {e}",
                file.display()
            );
        }
    }
    bytes
}
/// Interactive portal screenshot: the compositor's own UI lets the user pick a window,
/// an area or a screen (GNOME, KDE, wlroots portals). The returned image is saved as is.
pub fn capture_interactive() -> io::Result<Shot> {
    let bus = Bus::session()?;
    register_app(&bus);
    let file = portal_screenshot(&bus, true)?;
    let img = png::decode(&take_file(&file)?)?;
    let rect = Rect {
        x: 0,
        y: 0,
        width: img.width,
        height: img.height,
    };
    Ok(Shot {
        frame: Frame { img, rect },
        layout: rect,
        source: "portal_interactive",
    })
}
/// The whole desktop from the portal, with the monitor layout it covers.
pub struct Desktop {
    pub img: png::Rgb,
    /// Layout rectangle the image covers (image pixels when Mutter is unavailable).
    pub stage: Rect,
    /// Monitors in layout coordinates; empty without Mutter.
    pub monitors: Vec<Monitor>,
    /// Why the layout is unknown (no Mutter).
    pub layout_error: Option<io::Error>,
}
/// Non-interactive portal screenshot of the whole desktop plus the Mutter layout.
pub fn desktop() -> io::Result<Desktop> {
    let bus = Bus::session()?;
    register_app(&bus);
    let layout = display_layout(&bus);
    let file = portal_screenshot(&bus, false)?;
    let img = png::decode(&take_file(&file)?)?;
    Ok(match layout {
        Ok(l) => Desktop {
            stage: l.stage().ok_or_else(|| bad("empty layout"))?,
            monitors: l.monitors,
            img,
            layout_error: None,
        },
        // Without Mutter (non-GNOME): image pixels are the coordinates; primary unknown.
        Err(e) => Desktop {
            stage: Rect {
                x: 0,
                y: 0,
                width: img.width,
                height: img.height,
            },
            monitors: vec![],
            img,
            layout_error: Some(e),
        },
    })
}
pub fn capture(area: Area) -> io::Result<Shot> {
    let Desktop {
        img,
        stage,
        monitors,
        layout_error,
    } = desktop()?;
    let (want, source) = match area {
        Area::Layout(r) => (r, "region"),
        Area::Primary => match primary(&monitors) {
            Ok(r) => (r, "primary_monitor"),
            Err(e) => {
                return Err(match layout_error {
                    Some(le) => io::Error::other(format!(
                        "cannot find the primary monitor ({le}); set a crop area instead"
                    )),
                    None => e,
                });
            }
        },
    };
    let layout_rect = clip(want, stage)
        .ok_or_else(|| io::Error::other("crop area lies outside the current screen"))?;
    let rect = to_image(layout_rect, stage, img.width, img.height)?
        .ok_or_else(|| io::Error::other("crop area lies outside the current screen"))?;
    Ok(Shot {
        frame: Frame { img, rect },
        layout: layout_rect,
        source,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &str) -> Val {
        Val::Str(v.into())
    }
    fn dict(items: Vec<(&str, Val)>) -> Val {
        Val::Array(
            items
                .into_iter()
                .map(|(k, v)| Val::Entry(Box::new(s(k)), Box::new(Val::Variant(Box::new(v)))))
                .collect(),
        )
    }
    fn mode(w: i64, h: i64, current: bool) -> Val {
        Val::Struct(vec![
            s("m"),
            Val::Int(w),
            Val::Int(h),
            Val::Double(60.0),
            Val::Double(1.0),
            Val::Array(vec![]),
            dict(vec![("is-current", Val::Bool(current))]),
        ])
    }
    fn mon(conn: &str, modes: Vec<Val>) -> Val {
        Val::Struct(vec![
            Val::Struct(vec![s(conn), s("v"), s("p"), s("s")]),
            Val::Array(modes),
            dict(vec![]),
        ])
    }
    fn logical(x: i64, y: i64, scale: f64, transform: u64, primary: bool, conn: &str) -> Val {
        Val::Struct(vec![
            Val::Int(x),
            Val::Int(y),
            Val::Double(scale),
            Val::UInt(transform),
            Val::Bool(primary),
            Val::Array(vec![Val::Struct(vec![s(conn), s("v"), s("p"), s("s")])]),
            dict(vec![]),
        ])
    }
    fn r(x: i32, y: i32, w: u32, h: u32) -> Rect {
        Rect {
            x,
            y,
            width: w,
            height: h,
        }
    }
    #[test]
    fn mutter_layout_logical_hidpi() {
        // Left 1024x768 @1, primary 2560x1440 @2 at logical x=1024 → 1280x720 logical.
        let reply = vec![
            Val::UInt(1),
            Val::Array(vec![
                mon("DP-1", vec![mode(1024, 768, true)]),
                mon(
                    "eDP-1",
                    vec![mode(1920, 1080, false), mode(2560, 1440, true)],
                ),
            ]),
            Val::Array(vec![
                logical(0, 0, 1.0, 0, false, "DP-1"),
                logical(1024, 0, 2.0, 0, true, "eDP-1"),
            ]),
            dict(vec![("layout-mode", Val::UInt(1))]),
        ];
        let l = parse_state(&reply).unwrap();
        assert!(l.logical && l.max_scale == 2.0);
        assert_eq!(l.monitors[1].rect, r(1024, 0, 1280, 720));
        let stage = l.stage().unwrap();
        assert_eq!(stage, r(0, 0, 2304, 768));
        let p = primary(&l.monitors).unwrap();
        // GNOME renders the full screenshot at the largest scale: 4608x1536.
        assert_eq!(
            to_image(p, stage, 4608, 1536).unwrap(),
            Some(r(2048, 0, 2560, 1440))
        );
        assert_eq!(
            to_image(r(0, 0, 1024, 768), stage, 4608, 1536).unwrap(),
            Some(r(0, 0, 2048, 1536))
        );
        // Physical-size image (scale 1) maps 1:1; outside is None; mismatched image errors.
        assert_eq!(
            to_image(r(10, 10, 5, 5), stage, 2304, 768).unwrap(),
            Some(r(10, 10, 5, 5))
        );
        assert_eq!(to_image(r(5000, 0, 5, 5), stage, 2304, 768).unwrap(), None);
        assert!(to_image(p, stage, 1000, 1000).is_err());
    }
    #[test]
    fn mutter_layout_physical_rotated() {
        let reply = vec![
            Val::UInt(1),
            Val::Array(vec![mon("HDMI-1", vec![mode(1920, 1080, true)])]),
            Val::Array(vec![logical(0, 0, 1.5, 1, false, "HDMI-1")]),
            dict(vec![("layout-mode", Val::UInt(2))]),
        ];
        let l = parse_state(&reply).unwrap();
        assert!(!l.logical);
        assert_eq!(l.monitors[0].rect, r(0, 0, 1080, 1920));
        assert_eq!(primary(&l.monitors).unwrap(), r(0, 0, 1080, 1920)); // single monitor
        assert!(parse_state(&[]).is_err());
        assert!(parse_state(&reply[..3]).is_err());
    }
    #[test]
    fn uris() {
        assert_eq!(
            file_uri("file:///tmp/a%20b.png").unwrap(),
            PathBuf::from("/tmp/a b.png")
        );
        assert_eq!(file_uri("file://localhost/x").unwrap(), PathBuf::from("/x"));
        assert!(file_uri("https://x/y").is_err());
        assert!(file_uri("file:///a%2").is_err());
        assert!(file_uri("file:///a%00").is_err());
    }
}
