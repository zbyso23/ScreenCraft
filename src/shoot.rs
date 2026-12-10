//! Shared "frame → PNG file" path used by the CLI and the MCP server.
use crate::{capture::Image, png, storage};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Debug, Default, Clone, Copy)]
pub struct Timings {
    pub conversion: Duration,
    pub encoding: Duration,
    pub buffered_write: Duration,
    pub save: Duration,
}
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
/// Encodes the frame as PNG into `dir` (created when missing) under a no-clobber name.
pub fn save(
    frame: &impl Image,
    dir: &Path,
    ts: &str,
    bench: bool,
) -> io::Result<(PathBuf, Timings)> {
    let mut t = Timings::default();
    let start = Instant::now();
    let path = storage::save(dir, ts, |w| {
        let a = Instant::now();
        let mut writer = TimedWriter {
            inner: w,
            elapsed: &mut t.buffered_write,
            enabled: bench,
        };
        let conversion = &mut t.conversion;
        let result = png::encode(
            &mut writer,
            frame.rect().width,
            frame.rect().height,
            |y, row| {
                if bench {
                    let s = Instant::now();
                    let r = frame.row(y, row);
                    *conversion += s.elapsed();
                    r
                } else {
                    frame.row(y, row)
                }
            },
        );
        t.encoding = a.elapsed();
        result
    })?;
    t.save = start.elapsed();
    Ok((path, t))
}
