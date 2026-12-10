use screencraft::{
    capture::{
        self,
        ui::{self, Mode, Picked},
        wayland::{self, Area},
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
fn is_wayland() -> bool {
    capture::is_wayland(
        env::var_os("XDG_SESSION_TYPE").as_deref(),
        env::var_os("WAYLAND_DISPLAY").as_deref(),
    )
}
/// Wayland: freeze the desktop through the portal, select on it in an Xwayland window.
/// The result is in GNOME layout coordinates, like `crop=` on Wayland.
fn set_crop_wayland(initial: Option<capture::Rect>) -> io::Result<Option<capture::Rect>> {
    if env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        return Err(io::Error::other(
            "--set-crop on Wayland needs Xwayland (DISPLAY is not set); use --crop/crop= instead",
        ));
    }
    let desk = wayland::desktop()?;
    let conn = Conn::open()?;
    let view = ui::View::new(desk.stage, conn.root_rect())?;
    let bg = ui::Backdrop {
        img: &desk.img,
        view,
        primary: capture::primary(&desk.monitors).ok(),
    };
    ui::crop_frozen(&conn, initial, &bg)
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
    match opts.action {
        Action::Listen => return Ok(screencraft::resident::listen()?),
        Action::Daemon => return Ok(screencraft::resident::daemon()?),
        Action::Stop => return Ok(screencraft::resident::stop()?),
        _ => {}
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
            let picked = if is_wayland() {
                set_crop_wayland(c.crop)?
            } else {
                let conn = Conn::open()?;
                match ui::run(&conn, Mode::Crop(c.crop), None)? {
                    Some(Picked::Crop(r)) => Some(r),
                    _ => None,
                }
            };
            let Some(r) = picked else {
                return Err(io::Error::other("selection cancelled; crop unchanged").into());
            };
            let cfg = config::update("crop", Some(&r.to_string()))?;
            eprintln!("screencraft: crop saved to {}", cfg.display());
            println!("crop={r}");
            return Ok(());
        }
        Action::Window | Action::Capture => {}
        Action::Listen | Action::Daemon | Action::Stop => unreachable!(),
    }
    let dir = config::expand(&c.directory)?;
    let ts = storage::timestamp()?;
    let t = Instant::now();
    let bench = env::var_os("SCREENCRAFT_BENCH").is_some_and(|v| v == "1");
    if is_wayland() {
        if c.cursor {
            eprintln!(
                "screencraft: warning: the mouse cursor is not available through the Wayland portal"
            );
        }
        // --window: the compositor's own picker chooses the window/area; saved crop does not apply.
        let shot = match opts.action {
            Action::Window => wayland::capture_interactive()?,
            _ => wayland::capture(c.crop.map_or(Area::Primary, Area::Layout))?,
        };
        let cap = t.elapsed();
        let (path, tm) = shoot::save(&shot.frame, &dir, &ts, bench)?;
        drop(shot);
        return finish(c.sound, bench, start, cap, tm, path);
    }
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
    let (path, tm) = shoot::save(&frame, &dir, &ts, bench)?;
    drop(frame);
    finish(c.sound, bench, start, cap, tm, path)
}
fn finish(
    sound_on: bool,
    bench: bool,
    start: Instant,
    cap: std::time::Duration,
    tm: shoot::Timings,
    path: PathBuf,
) -> Res<()> {
    if sound_on {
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
