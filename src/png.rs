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
    fn inflateInit_(s: *mut ZStream, version: *const c_char, size: c_int) -> c_int;
    fn inflate(s: *mut ZStream, flush: c_int) -> c_int;
    fn inflateEnd(s: *mut ZStream) -> c_int;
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
/// Decoded 8-bit RGB image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
/// zlib-inflates exactly `expected` bytes (one extra byte of room detects excess data).
fn inflate_all(input: &[u8], expected: usize) -> io::Result<Vec<u8>> {
    let avail_in = u32::try_from(input.len()).map_err(|_| io::Error::other("PNG too large"))?;
    let room = u32::try_from(expected + 1).map_err(|_| io::Error::other("PNG too large"))?;
    let mut out = Vec::new();
    out.try_reserve_exact(expected + 1)
        .map_err(io::Error::other)?;
    out.resize(expected + 1, 0);
    let mut s = Box::new(unsafe { std::mem::zeroed::<ZStream>() });
    if unsafe {
        inflateInit_(
            &mut *s,
            zlibVersion(),
            std::mem::size_of::<ZStream>() as c_int,
        )
    } != 0
    {
        return Err(io::Error::other("zlib inflate init"));
    }
    s.next_in = input.as_ptr().cast_mut();
    s.avail_in = avail_in;
    s.next_out = out.as_mut_ptr();
    s.avail_out = room;
    let r = unsafe { inflate(&mut *s, 4) }; // Z_FINISH
    let produced = (room - s.avail_out) as usize;
    unsafe { inflateEnd(&mut *s) };
    match r {
        1 if produced == expected => {
            out.truncate(expected);
            Ok(out)
        }
        1 | 0 | -5 if produced > expected => {
            Err(io::Error::other("PNG image data larger than declared"))
        }
        1 | 0 | -5 => Err(io::Error::other("truncated PNG image data")),
        _ => Err(io::Error::other("corrupt PNG image data")),
    }
}
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
/// Decodes a non-interlaced 8/16-bit RGB, RGBA, gray or gray+alpha PNG to RGB8 (alpha dropped).
pub fn decode(b: &[u8]) -> io::Result<Rgb> {
    let bad = |m: &str| io::Error::other(format!("PNG: {m}"));
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(bad("not a PNG file"));
    }
    let mut off = 8;
    let mut hdr = None;
    let mut idat = Vec::new();
    loop {
        let head = b.get(off..off + 8).ok_or_else(|| bad("truncated"))?;
        let n = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = &head[4..8];
        let data = b
            .get(off + 8..off + 8 + n)
            .ok_or_else(|| bad("truncated chunk"))?;
        let crc = b
            .get(off + 8 + n..off + 12 + n)
            .ok_or_else(|| bad("truncated CRC"))?;
        let want = unsafe { crc32(crc32(0, kind.as_ptr(), 4), data.as_ptr(), n as c_uint) } as u32;
        if want != u32::from_be_bytes([crc[0], crc[1], crc[2], crc[3]]) {
            return Err(bad("CRC mismatch"));
        }
        off += 12 + n;
        match kind {
            b"IHDR" if data.len() == 13 => hdr = Some(data.to_vec()),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
    }
    let h = hdr.ok_or_else(|| bad("missing IHDR"))?;
    let width = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
    let height = u32::from_be_bytes([h[4], h[5], h[6], h[7]]);
    let (depth, color, interlace) = (h[8], h[9], h[12]);
    let channels = match color {
        0 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err(bad("unsupported color type (palette)")),
    };
    if !matches!(depth, 8 | 16) || h[10] != 0 || h[11] != 0 || interlace != 0 {
        return Err(bad(
            "unsupported bit depth, compression, filter or interlace",
        ));
    }
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 1 << 28 {
        return Err(bad("invalid dimensions"));
    }
    let bpp = channels * usize::from(depth / 8);
    let stride = width as usize * bpp;
    let raw = inflate_all(&idat, (stride + 1) * height as usize)?;
    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    let mut data = Vec::new();
    data.try_reserve_exact(width as usize * height as usize * 3)
        .map_err(io::Error::other)?;
    for y in 0..height as usize {
        let line = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let f = line[0];
        cur.copy_from_slice(&line[1..]);
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let up = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = cur[i].wrapping_add(match f {
                0 => 0,
                1 => a,
                2 => up,
                3 => ((u16::from(a) + u16::from(up)) / 2) as u8,
                4 => paeth(a, up, c),
                _ => return Err(bad("invalid filter")),
            });
        }
        let step = usize::from(depth / 8);
        for px in cur.chunks_exact(bpp) {
            let ch = |k: usize| px[k * step];
            match channels {
                1 | 2 => data.extend_from_slice(&[ch(0), ch(0), ch(0)]),
                _ => data.extend_from_slice(&[ch(0), ch(1), ch(2)]),
            }
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    Ok(Rgb {
        width,
        height,
        data,
    })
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
    fn deflate_raw(raw: &[u8]) -> Vec<u8> {
        let mut s = Box::new(unsafe { std::mem::zeroed::<ZStream>() });
        let mut out = vec![0u8; raw.len() * 2 + 64];
        unsafe {
            assert_eq!(
                deflateInit_(
                    &mut *s,
                    6,
                    zlibVersion(),
                    std::mem::size_of::<ZStream>() as c_int
                ),
                0
            );
            s.next_in = raw.as_ptr().cast_mut();
            s.avail_in = raw.len() as c_uint;
            s.next_out = out.as_mut_ptr();
            s.avail_out = out.len() as c_uint;
            assert_eq!(deflate(&mut *s, 4), 1);
            out.truncate(out.len() - s.avail_out as usize);
            deflateEnd(&mut *s);
        }
        out
    }
    fn png_from(w: u32, h: u32, color: u8, depth: u8, raw: &[u8]) -> Vec<u8> {
        let mut f = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut hdr = w.to_be_bytes().to_vec();
        hdr.extend_from_slice(&h.to_be_bytes());
        hdr.extend_from_slice(&[depth, color, 0, 0, 0]);
        chunk(&mut f, b"IHDR", &hdr).unwrap();
        let z = deflate_raw(raw);
        let (a, b) = z.split_at(z.len() / 2); // multiple IDAT chunks
        chunk(&mut f, b"IDAT", a).unwrap();
        chunk(&mut f, b"tEXt", b"k\0v").unwrap();
        chunk(&mut f, b"IDAT", b).unwrap();
        chunk(&mut f, b"IEND", &[]).unwrap();
        f
    }
    #[test]
    fn decode_all_filters_rgba() {
        // 5x5 RGBA, one row per filter type, encoded independently of the decoder.
        let (w, h, bpp) = (5usize, 5usize, 4usize);
        let px = |x: usize, y: usize| {
            [
                (x * 50 + y) as u8,
                (y * 40 + 7) as u8,
                (x * y * 9) as u8,
                255,
            ]
        };
        let mut raw = Vec::new();
        let mut prev = vec![0u8; w * bpp];
        for y in 0..h {
            let cur: Vec<u8> = (0..w).flat_map(|x| px(x, y)).collect();
            raw.push(y as u8);
            for i in 0..cur.len() {
                let a = if i >= bpp { cur[i - bpp] } else { 0 };
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                let pred = match y {
                    0 => 0,
                    1 => a,
                    2 => prev[i],
                    3 => ((u16::from(a) + u16::from(prev[i])) / 2) as u8,
                    _ => paeth(a, prev[i], c),
                };
                raw.push(cur[i].wrapping_sub(pred));
            }
            prev = cur;
        }
        let im = decode(&png_from(w as u32, h as u32, 6, 8, &raw)).unwrap();
        assert_eq!((im.width, im.height), (5, 5));
        for y in 0..h {
            for x in 0..w {
                let p = px(x, y);
                assert_eq!(&im.data[(y * w + x) * 3..][..3], &p[..3], "{x},{y}");
            }
        }
    }
    #[test]
    fn decode_roundtrip_and_errors() {
        let mut f = Vec::new();
        encode(&mut f, 3, 2, |y, row| {
            for (i, v) in row.iter_mut().enumerate() {
                *v = (i as u32 * 20 + y * 7) as u8
            }
            Ok(())
        })
        .unwrap();
        let im = decode(&f).unwrap();
        assert_eq!(
            im.data,
            (0..2u32)
                .flat_map(|y| (0..9u32).map(move |i| (i * 20 + y * 7) as u8))
                .collect::<Vec<_>>()
        );
        // 16-bit gray keeps the high byte.
        let g = decode(&png_from(2, 1, 0, 16, &[0, 0x12, 0x34, 0xab, 0xcd])).unwrap();
        assert_eq!(g.data, [0x12, 0x12, 0x12, 0xab, 0xab, 0xab]);
        assert!(decode(b"nope").is_err());
        let mut bad = f.clone();
        let n = bad.len();
        bad[n - 20] ^= 1;
        assert!(decode(&bad).is_err());
        assert!(decode(&png_from(2, 2, 2, 8, &[0; 7])).is_err()); // short data
        assert!(decode(&png_from(1, 1, 3, 8, &[0, 0])).is_err()); // palette
        assert!(decode(&png_from(1, 1, 2, 8, &[9, 0, 0, 0])).is_err()); // bad filter
    }
}
