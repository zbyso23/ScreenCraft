//! Original two-operator FM chime, 24 kHz mono. No audio assets or subprocesses.
use std::{
    f64::consts::TAU,
    ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void},
    io, ptr,
    time::{Duration, Instant},
};
const RATE: u32 = 24000;
pub fn synth() -> Vec<i16> {
    let mut out = Vec::with_capacity((RATE as usize * 120) / 1000);
    for i in 0..RATE * 120 / 1000 {
        let t = f64::from(i) / f64::from(RATE);
        let mut sum = 0.0;
        for (start, freq, gain) in [(0.0, 880.0, 0.65), (0.035, 1318.51, 0.5)] {
            let s = t - start;
            if s < 0.0 {
                continue;
            }
            let envelope =
                (s / 0.004).min(1.0) * (-s * 36.0).exp() * ((0.120 - t) / 0.015).clamp(0.0, 1.0);
            let phase = TAU * freq * s;
            sum += gain * envelope * (phase + 0.9 * (-s * 30.0).exp() * (phase * 2.0).sin()).sin()
        }
        out.push((sum * 6500.0).clamp(-32767.0, 32767.0) as i16)
    }
    out
}
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}
struct Lib(*mut c_void);
impl Drop for Lib {
    fn drop(&mut self) {
        unsafe {
            dlclose(self.0);
        }
    }
}
impl Lib {
    fn open() -> io::Result<Self> {
        let p = unsafe { dlopen(c"libasound.so.2".as_ptr(), 2) };
        if p.is_null() {
            Err(io::Error::other("ALSA runtime unavailable"))
        } else {
            Ok(Self(p))
        }
    }
    fn symbol(&self, name: &std::ffi::CStr) -> io::Result<*mut c_void> {
        let p = unsafe { dlsym(self.0, name.as_ptr()) };
        if p.is_null() {
            Err(io::Error::other(format!("missing ALSA symbol {name:?}")))
        } else {
            Ok(p)
        }
    }
}
type Open = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type Set = unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> c_long;
type Simple = unsafe extern "C" fn(*mut c_void) -> c_int;
struct Pcm {
    p: *mut c_void,
    close: Simple,
}
impl Drop for Pcm {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.p);
        }
    }
}
fn play() -> io::Result<()> {
    let l = Lib::open()?;
    unsafe {
        let open: Open = std::mem::transmute(l.symbol(c"snd_pcm_open")?);
        let set: Set = std::mem::transmute(l.symbol(c"snd_pcm_set_params")?);
        let write: Write = std::mem::transmute(l.symbol(c"snd_pcm_writei")?);
        let drain: Simple = std::mem::transmute(l.symbol(c"snd_pcm_drain")?);
        let close: Simple = std::mem::transmute(l.symbol(c"snd_pcm_close")?);
        let mut p = ptr::null_mut();
        let r = open(&mut p, c"default".as_ptr(), 0, 1);
        if r < 0 || p.is_null() {
            return Err(io::Error::other(format!("ALSA open failed ({r})")));
        }
        let pcm = Pcm { p, close };
        let r = set(pcm.p, 2, 3, 1, RATE, 1, 40000);
        if r < 0 {
            return Err(io::Error::other(format!("ALSA setup failed ({r})")));
        }
        let samples = synth();
        let end = Instant::now() + Duration::from_millis(300);
        let mut offset = 0;
        while offset < samples.len() {
            if Instant::now() >= end {
                return Err(io::Error::other("audio write timed out"));
            }
            let r = write(
                pcm.p,
                samples[offset..].as_ptr().cast(),
                (samples.len() - offset) as c_ulong,
            );
            if r == -11 || r == 0 {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            if r < 0 || r as usize > samples.len() - offset {
                return Err(io::Error::other(format!("ALSA write failed ({r})")));
            }
            offset += r as usize;
        }
        loop {
            let r = drain(pcm.p);
            if r == 0 {
                return Ok(());
            }
            if r != -11 || Instant::now() >= end {
                return Err(io::Error::other(format!("ALSA drain failed ({r})")));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
/// Bound audio overhead even for a blocked system backend. Process exit terminates the worker.
pub fn confirm() -> io::Result<()> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("screencraft-audio".into())
        .spawn(move || {
            let _ = tx.send(play());
        })?;
    match rx.recv_timeout(Duration::from_millis(450)) {
        Ok(r) => {
            let _ = worker.join();
            r
        }
        Err(_) => Err(io::Error::other("audio confirmation timed out")),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chime() {
        let s = synth();
        assert_eq!(s.len(), 2880);
        assert_eq!(s[0], 0);
        assert!(s.iter().any(|&v| v > 1000));
        assert!(s.iter().all(|&v| v.abs() < 10000));
        assert!(s.last().unwrap().abs() < 10);
    }
}
