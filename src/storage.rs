use std::{
    ffi::{CString, c_char, c_int, c_long, c_uint},
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
#[repr(C)]
struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}
unsafe extern "C" {
    fn time(t: *mut c_long) -> c_long;
    fn localtime_r(t: *const c_long, result: *mut Tm) -> *mut Tm;
    fn renameat2(
        olddir: c_int,
        old: *const c_char,
        newdir: c_int,
        new: *const c_char,
        flags: c_uint,
    ) -> c_int;
}
pub fn timestamp() -> io::Result<String> {
    unsafe {
        let t = time(std::ptr::null_mut());
        let mut tm: Tm = std::mem::zeroed();
        if t == -1 || localtime_r(&t, &mut tm).is_null() {
            return Err(io::Error::other("local time unavailable"));
        }
        Ok(format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}",
            tm.year + 1900,
            tm.mon + 1,
            tm.mday,
            tm.hour,
            tm.min,
            tm.sec
        ))
    }
}
pub fn filename(ts: &str, n: u32) -> String {
    if n == 0 {
        format!("Screenshot_{ts}.png")
    } else {
        format!("Screenshot_{n:03}_{ts}.png")
    }
}
static SEQ: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn publish(src: &Path, dst: &Path) -> io::Result<()> {
    let s = CString::new(src.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let d = CString::new(dst.as_os_str().as_bytes()).map_err(io::Error::other)?;
    if unsafe { renameat2(-100, s.as_ptr(), -100, d.as_ptr(), 1) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if matches!(e.raw_os_error(), Some(38 | 22 | 95)) {
        fs::hard_link(src, dst)?;
        return Ok(());
    }
    Err(e)
}
pub fn save(
    dir: &Path,
    ts: &str,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<PathBuf> {
    if ts.len() != 14 || !ts.bytes().all(|b| b.is_ascii_digit()) {
        return Err(io::Error::other("invalid timestamp"));
    }
    fs::create_dir_all(dir)?;
    let (temp, file) = loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = dir.join(format!(".screencraft-{}-{ts}-{n}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p)
        {
            Ok(f) => break (Temp(p), f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let mut w = BufWriter::with_capacity(65536, file);
    write(&mut w)?;
    w.flush()?;
    w.get_ref().sync_all()?;
    drop(w);
    for n in 0..100_000 {
        let p = dir.join(filename(ts, n));
        match publish(&temp.0, &p) {
            Ok(()) => {
                drop(temp); // Best effort directory durability: file is already complete and visible.
                if let Err(e) = File::open(dir).and_then(|d| d.sync_all()) {
                    eprintln!("screencraft: warning: saved PNG but directory sync failed: {e}");
                }
                return Ok(p);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many screenshot name collisions"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(
            filename("20261210140132", 0),
            "Screenshot_20261210140132.png"
        );
        assert_eq!(
            filename("20261210140132", 2),
            "Screenshot_002_20261210140132.png"
        );
        assert_eq!(timestamp().unwrap().len(), 14);
    }
}
