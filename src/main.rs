use screencraft::{capture, cli, config, png, sound, storage};
use std::{
    env,
    io::{self, Write},
    time::{Duration, Instant},
};
struct TimedWriter<'a, W> {
    inner: &'a mut W,
    elapsed: &'a mut Duration,
    enabled: bool,
}
impl<W: Write> Write for TimedWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.enabled {
            return self.inner.write(buf);
        }
        let t = Instant::now();
        let r = self.inner.write(buf);
        *self.elapsed += t.elapsed();
        r
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let opts = cli::parse(env::args_os().skip(1)).map_err(io::Error::other)?;
    if opts.help {
        println!(
            "ScreenCraft 0.1.0 — primary monitor screenshot\nUsage: screencraft [--cursor|--no-cursor] [--dir PATH] [--silent]\n       screencraft --help | --version\nX11: supported. Wayland: not supported in 0.1 (no silent primary-monitor API).\nConfig: $XDG_CONFIG_HOME/screencraft/config.ini (default ~/.config)"
        );
        return Ok(());
    }
    if opts.version {
        println!("screencraft {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let c = opts.apply(config::load()?);
    let dir = config::expand(&c.directory)?;
    if capture::is_wayland(
        env::var_os("XDG_SESSION_TYPE").as_deref(),
        env::var_os("WAYLAND_DISPLAY").as_deref(),
    ) {
        return Err(io::Error::other("Wayland session: silent primary-monitor capture not supported in 0.1; use an Xorg session").into());
    }
    let ts = storage::timestamp()?;
    let t = Instant::now();
    let frame = capture::x11::capture(c.cursor)?;
    let cap = t.elapsed();
    let mut conversion = Duration::ZERO;
    let mut encoding = Duration::ZERO;
    let mut buffered_write = Duration::ZERO;
    let bench = env::var_os("SCREENCRAFT_BENCH").is_some_and(|v| v == "1");
    let t = Instant::now();
    let path = storage::save(&dir, &ts, |w| {
        let a = Instant::now();
        let mut writer = TimedWriter {
            inner: w,
            elapsed: &mut buffered_write,
            enabled: bench,
        };
        let result = png::encode(
            &mut writer,
            frame.rect().width,
            frame.rect().height,
            |y, row| {
                if bench {
                    let t = Instant::now();
                    let r = frame.row(y, row);
                    conversion += t.elapsed();
                    r
                } else {
                    frame.row(y, row)
                }
            },
        );
        encoding = a.elapsed();
        result
    })?;
    let save = t.elapsed();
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
            conversion.as_secs_f64() * 1000.0,
            encoding
                .saturating_sub(conversion)
                .saturating_sub(buffered_write)
                .as_secs_f64()
                * 1000.0,
            buffered_write.as_secs_f64() * 1000.0,
            save.saturating_sub(encoding).as_secs_f64() * 1000.0,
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
