use crate::config::Config;
use std::{ffi::OsString, path::PathBuf};
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub directory: Option<PathBuf>,
    pub cursor: Option<bool>,
    pub silent: bool,
    pub help: bool,
    pub version: bool,
}
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    let mut a = args.into_iter();
    let mut o = Options::default();
    while let Some(v) = a.next() {
        match v.to_str() {
            Some("--dir") => {
                let p = a.next().ok_or("--dir needs a path")?;
                if p.is_empty() || p.to_string_lossy().starts_with("--") {
                    return Err("--dir needs a path".into());
                }
                o.directory = Some(p.into())
            }
            Some("--cursor") => o.cursor = Some(true),
            Some("--no-cursor") => o.cursor = Some(false),
            Some("--silent") => o.silent = true,
            Some("--help" | "-h") => o.help = true,
            Some("--version" | "-V") => o.version = true,
            _ => return Err(format!("unknown argument: {:?}", v)),
        }
    }
    Ok(o)
}
impl Options {
    pub fn apply(self, mut c: Config) -> Config {
        if let Some(d) = self.directory {
            c.directory = d
        }
        if let Some(b) = self.cursor {
            c.cursor = b
        }
        if self.silent {
            c.sound = false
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
}
