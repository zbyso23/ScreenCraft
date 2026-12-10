use screencraft::{
    capture::{
        self,
        ui::{self, Mode, Picked},
        x11::{self, Conn, Frame},
    },
    cli::{self, Action},
    config, shoot, sound, storage,
};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::Instant,
};
type Res<T> = Result<T, Box<dyn std::error::Error>>;
fn require_x11() -> io::Result<()> {
    if capture::is_wayland(
        env::var_os("XDG_SESSION_TYPE").as_deref(),
        env::var_os("WAYLAND_DISPLAY").as_deref(),
    ) {
        return Err(io::Error::other(
            "Wayland session: capture is not supported; use an Xorg session",
        ));
    }
    Ok(())
}
/// Absolute (or ~-relative) form of a directory given on the command line.
fn stable_dir(p: &Path) -> io::Result<PathBuf> {
    if p.is_absolute() || p.starts_with("~") {
        Ok(p.into())
    } else {
        Ok(env::current_dir()?.join(p))
    }
}
fn run() -> Res<()> {
    let start = Instant::now();
    let opts = cli::parse(env::args_os().skip(1)).map_err(io::Error::other)?;
    if opts.help {
        println!("{}", cli::HELP);
        return Ok(());
    }
    if opts.version {
        println!("screencraft {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let c = opts.apply(config::load()?);
    match &opts.action {
        Action::SetDir(p) => {
            let p = stable_dir(p)?;
            let text = p
                .to_str()
                .ok_or_else(|| io::Error::other("directory path must be valid UTF-8"))?;
            let expanded = config::expand(&p)?;
            fs::create_dir_all(&expanded)?;
            let cfg = config::update("directory", Some(text))?;
            eprintln!("screencraft: directory saved to {}", cfg.display());
            println!("{}", expanded.display());
            return Ok(());
        }
        Action::ClearCrop => {
            config::update("crop", None)?;
            println!("crop=none");
            return Ok(());
        }
        Action::SetCrop => {
            require_x11()?;
            let conn = Conn::open()?;
            let picked = ui::run(&conn, Mode::Crop(c.crop), None)?;
            drop(conn);
            let Some(Picked::Crop(r)) = picked else {
                return Err(io::Error::other("selection cancelled; crop unchanged").into());
            };
            let cfg = config::update("crop", Some(&r.to_string()))?;
            eprintln!("screencraft: crop saved to {}", cfg.display());
            println!("crop={r}");
            return Ok(());
        }
        Action::Window | Action::Capture => require_x11()?,
    }
    let dir = config::expand(&c.directory)?;
    let ts = storage::timestamp()?;
    let t = Instant::now();
    let frame: Frame = match opts.action {
        Action::Window => {
            let conn = Conn::open()?;
            let cursor = if c.cursor { Some(conn.cursor()?) } else { None };
            let list = conn.windows()?;
            match ui::run(&conn, Mode::Window(&list), cursor)? {
                Some(Picked::Window(_, f)) => *f,
                _ => return Err(io::Error::other("window selection cancelled").into()),
            }
        }
        _ => match c.crop {
            Some(r) => x11::capture_rect(r, c.cursor)?,
            None => x11::capture(c.cursor)?,
        },
    };
    let cap = t.elapsed();
    let bench = env::var_os("SCREENCRAFT_BENCH").is_some_and(|v| v == "1");
    let (path, tm) = shoot::save(&frame, &dir, &ts, bench)?;
    drop(frame);
    if c.sound {
        if let Err(e) = sound::confirm() {
            eprintln!("screencraft: warning: screenshot saved; audio: {e}")
        }
    }
    if bench {
        eprintln!(
            "BENCH capture_ms={:.3} conversion_ms={:.3} encode_ms={:.3} buffered_write_ms={:.3} save_overhead_ms={:.3} total_ms={:.3}",
            cap.as_secs_f64() * 1000.0,
            tm.conversion.as_secs_f64() * 1000.0,
            tm.encoding
                .saturating_sub(tm.conversion)
                .saturating_sub(tm.buffered_write)
                .as_secs_f64()
                * 1000.0,
            tm.buffered_write.as_secs_f64() * 1000.0,
            tm.save.saturating_sub(tm.encoding).as_secs_f64() * 1000.0,
            start.elapsed().as_secs_f64() * 1000.0
        )
    }
    println!("{}", path.display());
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("screencraft: {e}");
        std::process::exit(1)
    }
}
