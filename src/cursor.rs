/// XFixes ARGB pixels use premultiplied RGB components.
#[derive(Debug, Clone)]
pub struct Cursor {
    pub x: i32,
    pub y: i32,
    pub hot_x: u16,
    pub hot_y: u16,
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u32>,
}
pub fn blend(dst: &mut [u8], p: u32) {
    let a = p >> 24;
    for (i, d) in dst.iter_mut().take(3).enumerate() {
        let src = (p >> (16 - 8 * i)) & 255;
        *d = (src + (u32::from(*d) * (255 - a) + 127) / 255).min(255) as u8;
    }
}
impl Cursor {
    pub fn overlay_row(&self, row: &mut [u8], global_x: i32, global_y: i32) {
        let left = i64::from(self.x) - i64::from(self.hot_x);
        let top = i64::from(self.y) - i64::from(self.hot_y);
        let cy = i64::from(global_y) - top;
        if cy < 0 || cy >= i64::from(self.height) {
            return;
        }
        let start = left.max(i64::from(global_x));
        let end = (left + i64::from(self.width)).min(i64::from(global_x) + (row.len() / 3) as i64);
        for x in start..end {
            let ci = cy as usize * usize::from(self.width) + (x - left) as usize;
            let di = (x - i64::from(global_x)) as usize * 3;
            if let Some(&p) = self.pixels.get(ci) {
                blend(&mut row[di..di + 3], p)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alpha() {
        let mut d = [10, 20, 30];
        blend(&mut d, 0);
        assert_eq!(d, [10, 20, 30]);
        blend(&mut d, 0xffff0000);
        assert_eq!(d, [255, 0, 0]);
        let mut d = [0, 0, 255];
        blend(&mut d, 0x80800000);
        assert_eq!(d, [128, 0, 127]);
    }
    #[test]
    fn clip() {
        let c = Cursor {
            x: 10,
            y: 20,
            hot_x: 1,
            hot_y: 1,
            width: 3,
            height: 2,
            pixels: vec![0xffff0000; 6],
        };
        let mut row = [0; 6];
        c.overlay_row(&mut row, 10, 20);
        assert_eq!(row, [255, 0, 0, 255, 0, 0]);
        let mut r = [0; 6];
        c.overlay_row(&mut r, 12, 20);
        assert_eq!(r, [0; 6]);
        c.overlay_row(&mut r, 10, 21);
        assert_eq!(r, [0; 6]);
    }
}
