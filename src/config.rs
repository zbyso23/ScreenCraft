use crate::capture::Rect;
use std::{
    env, fs, io,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub directory: PathBuf,
    pub cursor: bool,
    pub sound: bool,
    /// Saved crop area in X screen (root) coordinates; `None` = whole primary monitor.
    pub crop: Option<Rect>,
    pub shortcuts: [String; 4],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            directory: "~/Pictures/Screenshots".into(),
            cursor: false,
            sound: true,
            crop: None,
            shortcuts: [
                "Ctrl+Shift+F9",
                "Ctrl+Shift+F10",
                "Ctrl+Shift+F11",
                "Ctrl+Shift+F12",
            ]
            .map(str::to_owned),
        }
    }
}
pub fn home() -> io::Result<PathBuf> {
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("HOME is not set"))
}
pub fn expand(p: &Path) -> io::Result<PathBuf> {
    if p == Path::new("~") {
        home()
    } else if let Ok(rest) = p.strip_prefix("~") {
        Ok(home()?.join(rest))
    } else {
        Ok(p.into())
    }
}
pub fn parse(text: &str) -> io::Result<Config> {
    let mut c = Config::default();
    let mut shortcuts = false;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let err = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid config line {}", i + 1),
            )
        };
        if line == "[shortcuts]" {
            shortcuts = true;
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(err)?;
        let value = value.trim();
        if shortcuts {
            let index = ["capture", "full", "crop", "window"]
                .iter()
                .position(|k| *k == key.trim())
                .ok_or_else(err)?;
            c.shortcuts[index] = value.to_owned();
            continue;
        }
        match key.trim() {
            "directory" if !value.is_empty() => c.directory = value.into(),
            "cursor" => c.cursor = value.parse().map_err(|_| err())?,
            "sound" => c.sound = value.parse().map_err(|_| err())?,
            "crop" if value.is_empty() || value == "none" => c.crop = None,
            "crop" => c.crop = Some(value.parse().map_err(|_| err())?),
            _ => return Err(err()),
        }
    }
    Ok(c)
}
pub fn path() -> io::Result<PathBuf> {
    let base = match env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        Some(p) => p,
        None => home()?.join(".config"),
    };
    Ok(base.join("screencraft/config.ini"))
}
pub fn load() -> io::Result<Config> {
    match fs::read_to_string(path()?) {
        Ok(s) => parse(&s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e),
    }
}
/// Sets (`Some`) or removes (`None`) one key, keeping comments and other lines.
pub fn set_line(text: &str, key: &str, value: Option<&str>) -> String {
    let mut out = String::new();
    let mut done = false;
    let mut section = false;
    for line in text.lines() {
        if line.trim().starts_with('[') {
            if !section && !done {
                if let Some(v) = value {
                    out.push_str(&format!("{key}={v}\n"));
                }
                done = true;
            }
            section = true;
        }
        let is_key = !section
            && line
                .trim()
                .split_once('=')
                .is_some_and(|(k, _)| k.trim() == key);
        if is_key {
            if let (Some(v), false) = (value, done) {
                out.push_str(&format!("{key}={v}\n"));
            }
            done = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if let (Some(v), false) = (value, done) {
        out.push_str(&format!("{key}={v}\n"));
    }
    out
}
/// Atomically rewrites one key of the user config file (created when missing).
pub fn update(key: &str, value: Option<&str>) -> io::Result<PathBuf> {
    if value.is_some_and(|v| v.contains('\n')) {
        return Err(io::Error::other("config value must be a single line"));
    }
    let p = path()?;
    let old = match fs::read_to_string(&p) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let new = set_line(&old, key, value);
    parse(&new)?;
    let dir = p
        .parent()
        .ok_or_else(|| io::Error::other("bad config path"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".config.ini.{}.tmp", std::process::id()));
    let r = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(new.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, &p)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r.map(|_| p)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config() {
        assert_eq!(
            parse("# test\ncursor=true\nsound=false\ndirectory=/tmp/a=b\ncrop=1,2,30,40\n")
                .unwrap(),
            Config {
                directory: "/tmp/a=b".into(),
                cursor: true,
                sound: false,
                crop: Some(Rect {
                    x: 1,
                    y: 2,
                    width: 30,
                    height: 40
                }),
                ..Config::default()
            }
        );
        assert!(parse("cursor=maybe").is_err());
        assert!(parse("directory=").is_err());
        assert!(parse("crop=1,2,3").is_err());
        assert_eq!(parse("crop=none").unwrap().crop, None);
        assert_eq!(parse("").unwrap(), Config::default());
    }
    #[test]
    fn shortcuts_section_and_legacy_updates() {
        let t = "# keep\nsound=false\n[shortcuts]\ncapture=Ctrl+Shift+F8\ncrop=Ctrl+Shift+F7\n";
        let cfg = parse(t).unwrap();
        assert_eq!(cfg.shortcuts[0], "Ctrl+Shift+F8");
        assert_eq!(cfg.shortcuts[2], "Ctrl+Shift+F7");
        let u = set_line(t, "crop", Some("1,2,3,4"));
        assert_eq!(parse(&u).unwrap().crop, Some("1,2,3,4".parse().unwrap()));
        assert_eq!(parse(&u).unwrap().shortcuts, cfg.shortcuts);
        assert_eq!(set_line(&u, "crop", None), t);
        assert!(parse("[shortcuts]\nunknown=F9").is_err());
    }
    #[test]
    fn update_lines() {
        let t = "# keep\ncursor=true\ncrop=1,1,5,5\n";
        assert_eq!(
            set_line(t, "crop", Some("2,2,9,9")),
            "# keep\ncursor=true\ncrop=2,2,9,9\n"
        );
        assert_eq!(set_line(t, "crop", None), "# keep\ncursor=true\n");
        assert_eq!(set_line("", "directory", Some("~/x")), "directory=~/x\n");
    }
}
