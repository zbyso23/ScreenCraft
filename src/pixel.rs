use std::io;
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub bits: u8,
    pub big_endian: bool,
    pub masks: [u32; 3],
}
#[derive(Clone, Copy)]
struct Channel {
    shift: u32,
    max: u32,
}
impl Channel {
    fn new(mask: u32) -> io::Result<Self> {
        let shift = mask.trailing_zeros();
        let max = mask.checked_shr(shift).unwrap_or(0);
        if max == 0 || max & (max.wrapping_add(1)) != 0 {
            return Err(io::Error::other("unsupported color mask"));
        }
        Ok(Self { shift, max })
    }
    fn get(self, p: u32) -> u8 {
        let v = (p >> self.shift) & self.max;
        if self.max == 255 {
            v as u8
        } else {
            ((u64::from(v) * 255 + u64::from(self.max) / 2) / u64::from(self.max)) as u8
        }
    }
}
pub struct Converter {
    format: Format,
    channels: [Channel; 3],
}
impl Converter {
    pub fn new(f: Format) -> io::Result<Self> {
        let [r, g, b] = f.masks;
        if !matches!(f.bits, 8 | 16 | 24 | 32)
            || r & g != 0
            || r & b != 0
            || g & b != 0
            || ((r | g | b).checked_shr(u32::from(f.bits)).unwrap_or(0) != 0)
        {
            return Err(io::Error::other("unsupported X11 pixel layout"));
        }
        Ok(Self {
            format: f,
            channels: [Channel::new(r)?, Channel::new(g)?, Channel::new(b)?],
        })
    }
    pub fn row(&self, src: &[u8], dst: &mut [u8]) -> io::Result<()> {
        let n = usize::from(self.format.bits / 8);
        if !dst.len().is_multiple_of(3) || src.len() < dst.len() / 3 * n {
            return Err(io::Error::other("short pixel row"));
        }
        let src = &src[..dst.len() / 3 * n];
        if self.format.bits == 32
            && !self.format.big_endian
            && self.format.masks == [0xff0000, 0xff00, 0xff]
        {
            for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(3)) {
                d.copy_from_slice(&[s[2], s[1], s[0]]);
            }
            return Ok(());
        }
        for (s, d) in src.chunks_exact(n).zip(dst.chunks_exact_mut(3)) {
            let mut p = 0u32;
            if self.format.big_endian {
                for &b in s {
                    p = (p << 8) | u32::from(b)
                }
            } else {
                for (i, &b) in s.iter().enumerate() {
                    p |= u32::from(b) << (8 * i)
                }
            }
            for (i, c) in self.channels.iter().enumerate() {
                d[i] = c.get(p)
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        for (bits, big, src) in [
            (32, false, vec![3, 2, 1, 0, 9]),
            (24, true, vec![1, 2, 3]),
            (24, false, vec![3, 2, 1]),
            (32, true, vec![0, 1, 2, 3]),
        ] {
            let c = Converter::new(Format {
                bits,
                big_endian: big,
                masks: [0xff0000, 0xff00, 0xff],
            })
            .unwrap();
            let mut d = [0; 3];
            c.row(&src, &mut d).unwrap();
            assert_eq!(d, [1, 2, 3]);
            assert!(c.row(&[], &mut d).is_err());
        }
        let c = Converter::new(Format {
            bits: 16,
            big_endian: false,
            masks: [0xf800, 0x7e0, 31],
        })
        .unwrap();
        let mut d = [0; 3];
        c.row(&[0xe0, 0x07], &mut d).unwrap();
        assert_eq!(d, [0, 255, 0]);
    }
    #[test]
    fn invalid() {
        assert!(
            Converter::new(Format {
                bits: 32,
                big_endian: false,
                masks: [0, 1, 2]
            })
            .is_err()
        );
    }
}
