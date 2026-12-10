use crate::{capture::Rect, config::Config};
use std::{ffi::OsString, path::PathBuf};
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Action {
    /// Saved crop (if any), otherwise the primary monitor.
    #[default]
    Capture,
    /// Interactive area selection, saved to the config.
    SetCrop,
    ClearCrop,
    /// Interactive window pick, then capture of that window.
    Window,
    /// Save the output directory to the config (created right away).
    SetDir(PathBuf),
    Listen,
    Daemon,
    Stop,
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub action: Action,
    pub directory: Option<PathBuf>,
    pub cursor: Option<bool>,
    /// One-off area for this capture; overrides the saved crop.
    pub crop: Option<Rect>,
    /// Ignore the saved crop: whole primary monitor.
    pub full: bool,
    pub silent: bool,
    pub help: bool,
    pub version: bool,
}
pub const HELP: &str = "ScreenCraft — screenshot to PNG (X11, Wayland)
Usage:
  screencraft [--cursor|--no-cursor] [--dir PATH] [--silent] [--crop X,Y,W,H | --full]
  screencraft --window [--cursor|--no-cursor] [--dir PATH] [--silent]
  screencraft --set-crop | --clear-crop
  screencraft --set-dir PATH
  screencraft --listen | --daemon | --stop
  screencraft --help | --version

Capture:       saved crop area if set, otherwise the primary monitor.
  --crop X,Y,W,H   this area once (X screen coordinates; also WxH+X+Y)
  --full           ignore the saved crop, whole primary monitor
  --window         pick a window with the mouse and capture it
                   (Wayland: the desktop's own screenshot picker, saved crop ignored)
Settings (saved to config.ini, nothing is captured):
  --set-crop       select the crop area with the mouse: drag a new area, drag inside
                   to move, drag edges/corners to resize, arrows nudge (Shift x10,
                   Ctrl resizes), Enter or double-click confirms, Esc cancels
  --clear-crop     forget the saved crop (back to the whole primary monitor)
  --set-dir PATH   save the output directory (created if it does not exist)
Resident: --listen foreground (Ctrl+C), --daemon background, --stop stop resident.
  X11 shortcuts: Ctrl+Shift+F9 capture, F10 full, F11 crop, F12 window.
  Configure [shortcuts] in config.ini; system Print Screen is untouched.
  Global shortcuts on Wayland are not implemented.
Output:  --dir PATH (created if missing), --cursor/--no-cursor, --silent
Config:  $XDG_CONFIG_HOME/screencraft/config.ini (default ~/.config)
Wayland: capture via xdg-desktop-portal; --set-crop needs Xwayland; no cursor.";
fn path_arg(a: &mut impl Iterator<Item = OsString>, name: &str) -> Result<PathBuf, String> {
    let p = a.next().ok_or(format!("{name} needs a path"))?;
    if p.is_empty() || p.to_string_lossy().starts_with("--") {
        return Err(format!("{name} needs a path"));
    }
    Ok(p.into())
}
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    let mut a = args.into_iter();
    let mut o = Options::default();
    let action = |o: &mut Options, act: Action| {
        if o.action != Action::Capture {
            return Err("only one action may be specified".to_string());
        }
        o.action = act;
        Ok(())
    };
    while let Some(v) = a.next() {
        match v.to_str() {
            Some("--dir") => o.directory = Some(path_arg(&mut a, "--dir")?),
            Some("--set-dir") => {
                let p = path_arg(&mut a, "--set-dir")?;
                action(&mut o, Action::SetDir(p))?
            }
            Some("--cursor") => o.cursor = Some(true),
            Some("--no-cursor") => o.cursor = Some(false),
            Some("--silent") => o.silent = true,
            Some("--crop") => {
                let r = a.next().ok_or("--crop needs X,Y,WIDTH,HEIGHT")?;
                o.crop = Some(r.to_string_lossy().parse()?)
            }
            Some("--full") => o.full = true,
            Some("--set-crop") => action(&mut o, Action::SetCrop)?,
            Some("--clear-crop") => action(&mut o, Action::ClearCrop)?,
            Some("--window") => action(&mut o, Action::Window)?,
            Some("--listen") => action(&mut o, Action::Listen)?,
            Some("--daemon") => action(&mut o, Action::Daemon)?,
            Some("--stop") => action(&mut o, Action::Stop)?,
            Some("--help" | "-h") => o.help = true,
            Some("--version" | "-V") => o.version = true,
            _ => return Err(format!("unknown argument: {:?}", v)),
        }
    }
    if o.crop.is_some() && o.full {
        return Err("--crop and --full exclude each other".into());
    }
    if o.action != Action::Capture && (o.crop.is_some() || o.full) {
        return Err("--crop/--full only apply to a normal capture".into());
    }
    if matches!(o.action, Action::Listen | Action::Daemon | Action::Stop)
        && (o.directory.is_some() || o.cursor.is_some() || o.silent || o.help || o.version)
    {
        return Err(
            "resident actions use config.ini and cannot be combined with capture options".into(),
        );
    }
    Ok(o)
}
impl Options {
    pub fn apply(&self, mut c: Config) -> Config {
        if let Some(d) = &self.directory {
            c.directory = d.clone()
        }
        if let Some(b) = self.cursor {
            c.cursor = b
        }
        if self.silent {
            c.sound = false
        }
        if self.full {
            c.crop = None
        }
        if let Some(r) = self.crop {
            c.crop = Some(r)
        }
        c
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(a: &[&str]) -> Result<Options, String> {
        parse(a.iter().map(OsString::from))
    }
    #[test]
    fn parser() {
        assert!(p(&["--bad"]).is_err());
        assert!(p(&["--dir"]).is_err());
        assert!(p(&["--dir", "--silent"]).is_err());
        let c = p(&["--cursor", "--no-cursor", "--dir", "/tmp/a", "--silent"])
            .unwrap()
            .apply(Config::default());
        assert!(!c.cursor && !c.sound);
        assert_eq!(c.directory, PathBuf::from("/tmp/a"));
        assert!(p(&["--help"]).unwrap().help);
    }
    #[test]
    fn resident_actions() {
        for (arg, action) in [
            ("--listen", Action::Listen),
            ("--daemon", Action::Daemon),
            ("--stop", Action::Stop),
        ] {
            assert_eq!(p(&[arg]).unwrap().action, action);
            for other in [
                "--listen", "--daemon", "--stop", "--window", "--full", "--silent", "--cursor",
            ] {
                assert!(p(&[arg, other]).is_err());
            }
        }
    }
    #[test]
    fn crop_and_actions() {
        let saved = Config {
            crop: Some("1,1,10,10".parse().unwrap()),
            ..Config::default()
        };
        assert_eq!(p(&["--full"]).unwrap().apply(saved.clone()).crop, None);
        assert_eq!(
            p(&["--crop", "5,6,7,8"]).unwrap().apply(saved.clone()).crop,
            Some("5,6,7,8".parse().unwrap())
        );
        assert_eq!(p(&[]).unwrap().apply(saved.clone()).crop, saved.crop);
        assert!(p(&["--crop", "5,6,0,8"]).is_err());
        assert!(p(&["--crop", "1,1,2,2", "--full"]).is_err());
        assert!(p(&["--set-crop", "--window"]).is_err());
        assert!(p(&["--window", "--full"]).is_err());
        assert_eq!(p(&["--set-crop"]).unwrap().action, Action::SetCrop);
        assert_eq!(
            p(&["--set-dir", "~/x"]).unwrap().action,
            Action::SetDir("~/x".into())
        );
        assert!(p(&["--set-dir"]).is_err());
    }
}
