//! Streaming PNG RGB8, one scanline + 64 KiB compressor buffer. zlib level 1.
use std::{
    ffi::{c_char, c_int, c_uint, c_ulong, c_void},
    io::{self, Write},
    ptr,
};
#[repr(C)]
struct ZStream {
    next_in: *mut u8,
    avail_in: c_uint,
    total_in: c_ulong,
    next_out: *mut u8,
    avail_out: c_uint,
    total_out: c_ulong,
    msg: *mut c_char,
    state: *mut c_void,
    zalloc: Option<unsafe extern "C" fn(*mut c_void, c_uint, c_uint) -> *mut c_void>,
    zfree: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    opaque: *mut c_void,
    data_type: c_int,
    adler: c_ulong,
    reserved: c_ulong,
}
#[link(name = "libz.so.1", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn zlibVersion() -> *const c_char;
    fn deflateInit_(s: *mut ZStream, level: c_int, version: *const c_char, size: c_int) -> c_int;
    fn deflate(s: *mut ZStream, flush: c_int) -> c_int;
    fn deflateEnd(s: *mut ZStream) -> c_int;
    fn crc32(crc: c_ulong, buf: *const u8, len: c_uint) -> c_ulong;
}
fn chunk(w: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let len = u32::try_from(data.len()).map_err(|_| io::Error::other("PNG chunk too large"))?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(kind)?;
    w.write_all(data)?;
    let crc = unsafe { crc32(crc32(0, kind.as_ptr(), 4), data.as_ptr(), len) } as u32;
    w.write_all(&crc.to_be_bytes())
}
struct Deflater {
    stream: Box<ZStream>,
    out: Box<[u8; 65536]>,
}
impl Drop for Deflater {
    fn drop(&mut self) {
        unsafe {
            deflateEnd(&mut *self.stream);
        }
    }
}
impl Deflater {
    fn new() -> io::Result<Self> {
        let mut s = Box::new(unsafe { std::mem::zeroed::<ZStream>() });
        let result = unsafe {
            deflateInit_(
                &mut *s,
                1,
                zlibVersion(),
                std::mem::size_of::<ZStream>() as c_int,
            )
        };
        if result != 0 {
            return Err(io::Error::other(format!("zlib init {result}")));
        }
        Ok(Self {
            stream: s,
            out: Box::new([0; 65536]),
        })
    }
    fn feed(&mut self, input: &[u8], finish: bool, w: &mut impl Write) -> io::Result<()> {
        self.stream.next_in = if input.is_empty() {
            ptr::null_mut()
        } else {
            input.as_ptr().cast_mut()
        };
        self.stream.avail_in =
            u32::try_from(input.len()).map_err(|_| io::Error::other("scanline too large"))?;
        loop {
            self.stream.next_out = self.out.as_mut_ptr();
            self.stream.avail_out = self.out.len() as u32;
            let r = unsafe { deflate(&mut *self.stream, if finish { 4 } else { 0 }) };
            let n = self.out.len() - self.stream.avail_out as usize;
            if n > 0 {
                chunk(w, b"IDAT", &self.out[..n])?
            }
            if r == 1 && finish {
                return Ok(());
            }
            if !finish && self.stream.avail_in == 0 && (r == 0 || r == -5) {
                return Ok(());
            }
            if r != 0 {
                return Err(io::Error::other(format!("zlib deflate {r}")));
            }
        }
    }
}
pub fn encode(
    w: &mut impl Write,
    width: u32,
    height: u32,
    mut row: impl FnMut(u32, &mut [u8]) -> io::Result<()>,
) -> io::Result<()> {
    if width == 0 || height == 0 || width > 0x7fff_ffff || height > 0x7fff_ffff {
        return Err(io::Error::other("invalid PNG dimensions"));
    }
    let len = width
        .checked_mul(3)
        .and_then(|v| v.checked_add(1))
        .ok_or_else(|| io::Error::other("PNG row too large"))? as usize;
    let mut scan = Vec::new();
    scan.try_reserve_exact(len).map_err(io::Error::other)?;
    scan.resize(len, 0);
    w.write_all(b"\x89PNG\r\n\x1a\n")?;
    let mut hdr = [0; 13];
    hdr[..4].copy_from_slice(&width.to_be_bytes());
    hdr[4..8].copy_from_slice(&height.to_be_bytes());
    hdr[8] = 8;
    hdr[9] = 2;
    chunk(w, b"IHDR", &hdr)?;
    let mut z = Deflater::new()?;
    for y in 0..height {
        row(y, &mut scan[1..])?; // Sub filter, in reverse so original left pixel remains available.
        for i in (4..scan.len()).rev() {
            scan[i] = scan[i].wrapping_sub(scan[i - 3]);
        }
        scan[0] = 1;
        z.feed(&scan, false, w)?;
    }
    z.feed(&[], true, w)?;
    chunk(w, b"IEND", &[])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic() {
        let mut v = vec![];
        encode(&mut v, 2, 2, |_, r| {
            r.copy_from_slice(&[255, 0, 0, 0, 255, 0]);
            Ok(())
        })
        .unwrap();
        assert_eq!(&v[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&v[16..24], &[0, 0, 0, 2, 0, 0, 0, 2]);
        assert_eq!(&v[v.len() - 8..v.len() - 4], b"IEND");
        assert!(encode(&mut v, 0, 2, |_, _| Ok(())).is_err());
        assert!(encode(&mut v, 2, 2, |_, _| Err(io::Error::other("test"))).is_err());
    }
}
