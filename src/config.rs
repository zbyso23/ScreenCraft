use std::{
    env, fs, io,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub directory: PathBuf,
    pub cursor: bool,
    pub sound: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            directory: "~/Pictures/Screenshots".into(),
            cursor: false,
            sound: true,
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
        let (key, value) = line.split_once('=').ok_or_else(err)?;
        let value = value.trim();
        match key.trim() {
            "directory" if !value.is_empty() => c.directory = value.into(),
            "cursor" => c.cursor = value.parse().map_err(|_| err())?,
            "sound" => c.sound = value.parse().map_err(|_| err())?,
            _ => return Err(err()),
        }
    }
    Ok(c)
}
pub fn load() -> io::Result<Config> {
    let base = match env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        Some(p) => p,
        None => home()?.join(".config"),
    };
    match fs::read_to_string(base.join("screencraft/config.ini")) {
        Ok(s) => parse(&s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config() {
        assert_eq!(
            parse("# test\ncursor=true\nsound=false\ndirectory=/tmp/a=b\n").unwrap(),
            Config {
                directory: "/tmp/a=b".into(),
                cursor: true,
                sound: false
            }
        );
        assert!(parse("cursor=maybe").is_err());
        assert!(parse("directory=").is_err());
        assert_eq!(parse("").unwrap(), Config::default());
    }
}
