pub mod ui;
pub mod wayland;
pub mod windows;
pub mod x11;
pub(crate) mod xlib;
use std::{ffi::OsStr, fmt, io};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}
/// A captured area, read row by row as RGB8 (both backends).
pub trait Image {
    /// Area in the backend's pixel space (also the output size).
    fn rect(&self) -> Rect;
    fn row(&self, y: u32, dst: &mut [u8]) -> io::Result<()>;
}
impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        i64::from(x) >= i64::from(self.x)
            && i64::from(y) >= i64::from(self.y)
            && i64::from(x) < i64::from(self.x) + i64::from(self.width)
            && i64::from(y) < i64::from(self.y) + i64::from(self.height)
    }
}
/// `X,Y,W,H` (also accepts `WxH+X+Y`).
impl std::str::FromStr for Rect {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let err = || format!("invalid area {s:?}; expected X,Y,WIDTH,HEIGHT");
        let s = s.trim();
        let (x, y, w, h) = if let Some((wh, xy)) = s.split_once('+') {
            let (w, h) = wh.split_once('x').ok_or_else(err)?;
            let (x, y) = xy.split_once('+').ok_or_else(err)?;
            (x, y, w, h)
        } else {
            let v: Vec<&str> = s.split(',').collect();
            let [x, y, w, h] = v[..] else {
                return Err(err());
            };
            (x, y, w, h)
        };
        let r = Rect {
            x: x.trim().parse().map_err(|_| err())?,
            y: y.trim().parse().map_err(|_| err())?,
            width: w.trim().parse().map_err(|_| err())?,
            height: h.trim().parse().map_err(|_| err())?,
        };
        if r.width == 0 || r.height == 0 || r.width > 65535 || r.height > 65535 {
            return Err(err());
        }
        Ok(r)
    }
}
impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{},{},{},{}", self.x, self.y, self.width, self.height)
    }
}
/// Intersection of `r` with `bounds`; `None` when empty.
pub fn clip(r: Rect, bounds: Rect) -> Option<Rect> {
    let x0 = i64::from(r.x).max(i64::from(bounds.x));
    let y0 = i64::from(r.y).max(i64::from(bounds.y));
    let x1 =
        (i64::from(r.x) + i64::from(r.width)).min(i64::from(bounds.x) + i64::from(bounds.width));
    let y1 =
        (i64::from(r.y) + i64::from(r.height)).min(i64::from(bounds.y) + i64::from(bounds.height));
    (x1 > x0 && y1 > y0).then(|| Rect {
        x: x0 as i32,
        y: y0 as i32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub rect: Rect,
    pub primary: bool,
}
pub fn primary(monitors: &[Monitor]) -> io::Result<Rect> {
    let mut p = monitors.iter().filter(|m| m.primary);
    if let Some(m) = p.next() {
        if p.next().is_some() {
            return Err(io::Error::other("multiple primary monitors"));
        }
        return Ok(m.rect);
    }
    if monitors.len() == 1 {
        return Ok(monitors[0].rect);
    }
    Err(io::Error::other(
        "no unambiguous primary monitor; configure primary in display settings",
    ))
}
pub fn is_wayland(session: Option<&OsStr>, wayland: Option<&OsStr>) -> bool {
    session.is_some_and(|s| s.eq_ignore_ascii_case("wayland"))
        || wayland.is_some_and(|s| !s.is_empty())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection() {
        let a = Rect {
            x: 0,
            y: 0,
            width: 800,
            height: 600,
        };
        let b = Rect {
            x: 800,
            y: 200,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            primary(&[
                Monitor {
                    rect: a,
                    primary: false
                },
                Monitor {
                    rect: b,
                    primary: true
                }
            ])
            .unwrap(),
            b
        );
        assert!(
            primary(&[
                Monitor {
                    rect: a,
                    primary: false
                },
                Monitor {
                    rect: b,
                    primary: false
                }
            ])
            .is_err()
        );
        assert_eq!(
            primary(&[Monitor {
                rect: a,
                primary: false
            }])
            .unwrap(),
            a
        );
    }
    #[test]
    fn rects() {
        let r: Rect = "10,20,300,200".parse().unwrap();
        assert_eq!(
            r,
            Rect {
                x: 10,
                y: 20,
                width: 300,
                height: 200
            }
        );
        assert_eq!("300x200+10+20".parse::<Rect>().unwrap(), r);
        assert_eq!(r.to_string().parse::<Rect>().unwrap(), r);
        assert!("1,2,0,4".parse::<Rect>().is_err());
        assert!("1,2,3".parse::<Rect>().is_err());
        let b = Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        assert_eq!(
            clip(
                Rect {
                    x: -10,
                    y: 90,
                    width: 50,
                    height: 50
                },
                b
            ),
            Some(Rect {
                x: 0,
                y: 90,
                width: 40,
                height: 10
            })
        );
        assert_eq!(
            clip(
                Rect {
                    x: 100,
                    y: 0,
                    width: 5,
                    height: 5
                },
                b
            ),
            None
        );
        assert!(r.contains(10, 20) && !r.contains(310, 20));
    }
    #[test]
    fn session() {
        assert!(is_wayland(Some(OsStr::new("wayland")), None));
        assert!(is_wayland(
            Some(OsStr::new("x11")),
            Some(OsStr::new("wayland-0"))
        ));
        assert!(!is_wayland(Some(OsStr::new("x11")), None));
    }
}

/// Only Unix-domain display addresses; never connect to a remote X server.
pub fn local_display(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(":")
        .or_else(|| name.strip_prefix("unix:"))
        .or_else(|| name.strip_prefix("unix/:"))
    else {
        return false;
    };
    let mut parts = rest.split('.');
    let valid = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    parts.next().is_some_and(valid) && parts.next().is_none_or(valid) && parts.next().is_none()
}
#[cfg(test)]
mod display_tests {
    use super::*;
    #[test]
    fn local_only() {
        for s in [":0", ":0.0", "unix:42", "unix/:0"] {
            assert!(local_display(s));
        }
        for s in ["localhost:0", "tcp/localhost:0", "remote:0", ":", ":0.0.1"] {
            assert!(!local_display(s));
        }
    }
}
