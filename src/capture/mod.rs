pub mod x11;
use std::{ffi::OsStr, io};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}
#[derive(Clone, Copy, Debug)]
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
