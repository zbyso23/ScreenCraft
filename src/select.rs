//! Pure selection state machine for the interactive crop overlay (no X11 here, unit-testable).
use crate::capture::{Rect, clip};

/// Pixels around an edge that count as a resize handle.
pub const GRIP: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Outside,
    Inside,
    /// Which edges a drag moves: left, top, right, bottom.
    Edge(bool, bool, bool, bool),
}
#[derive(Clone, Copy, Debug)]
enum Drag {
    New {
        ax: i32,
        ay: i32,
        prev: Option<Rect>,
    },
    Move {
        ox: i32,
        oy: i32,
        orig: Rect,
    },
    Resize {
        ox: i32,
        oy: i32,
        orig: Rect,
        e: [bool; 4],
    },
}
#[derive(Debug)]
pub struct Selector {
    pub bounds: Rect,
    pub sel: Option<Rect>,
    drag: Option<Drag>,
}
fn span(a: i64, b: i64) -> (i64, i64) {
    (a.min(b), a.max(b))
}
impl Selector {
    pub fn new(bounds: Rect, initial: Option<Rect>) -> Self {
        Self {
            bounds,
            sel: initial.and_then(|r| clip(r, bounds)),
            drag: None,
        }
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        let Some(r) = self.sel else {
            return Hit::Outside;
        };
        let (l, t) = (r.x, r.y);
        let (rr, b) = (r.x + r.width as i32 - 1, r.y + r.height as i32 - 1);
        let in_x = x >= l - GRIP && x <= rr + GRIP;
        let in_y = y >= t - GRIP && y <= b + GRIP;
        if !(in_x && in_y) {
            return Hit::Outside;
        }
        let (dl, dr, dt, db) = ((x - l).abs(), (x - rr).abs(), (y - t).abs(), (y - b).abs());
        let mut e = [dl <= GRIP, dt <= GRIP, dr <= GRIP, db <= GRIP];
        // Tiny selection: pick the nearer of two opposite edges.
        if e[0] && e[2] {
            e[if dl <= dr { 2 } else { 0 }] = false
        }
        if e[1] && e[3] {
            e[if dt <= db { 3 } else { 1 }] = false
        }
        // Tiny selections: the interior moves, handles are reachable from outside.
        let inside = r.contains(x, y);
        let small = (r.width as i32) <= 3 * GRIP || (r.height as i32) <= 3 * GRIP;
        if inside && (small || !e.iter().any(|&v| v)) {
            Hit::Inside
        } else if e.iter().any(|&v| v) {
            Hit::Edge(e[0], e[1], e[2], e[3])
        } else {
            Hit::Outside
        }
    }
    pub fn press(&mut self, x: i32, y: i32) {
        self.drag = Some(match (self.hit(x, y), self.sel) {
            (Hit::Inside, Some(orig)) => Drag::Move { ox: x, oy: y, orig },
            (Hit::Edge(l, t, r, b), Some(orig)) => Drag::Resize {
                ox: x,
                oy: y,
                orig,
                e: [l, t, r, b],
            },
            _ => Drag::New {
                ax: x,
                ay: y,
                prev: self.sel,
            },
        })
    }
    /// Returns true when the selection changed.
    pub fn motion(&mut self, x: i32, y: i32) -> bool {
        let before = self.sel;
        match self.drag {
            None => return false,
            Some(Drag::New { ax, ay, prev }) => {
                if (x - ax).abs() < 2 && (y - ay).abs() < 2 {
                    self.sel = prev
                } else {
                    let (x0, x1) = span(ax.into(), x.into());
                    let (y0, y1) = span(ay.into(), y.into());
                    self.sel = clip(
                        Rect {
                            x: x0 as i32,
                            y: y0 as i32,
                            width: (x1 - x0 + 1) as u32,
                            height: (y1 - y0 + 1) as u32,
                        },
                        self.bounds,
                    );
                }
            }
            Some(Drag::Move { ox, oy, orig }) => self.sel = Some(self.moved(orig, x - ox, y - oy)),
            Some(Drag::Resize { ox, oy, orig, e }) => {
                let (dx, dy) = (i64::from(x - ox), i64::from(y - oy));
                let mut l = i64::from(orig.x);
                let mut t = i64::from(orig.y);
                let mut r = l + i64::from(orig.width) - 1;
                let mut b = t + i64::from(orig.height) - 1;
                if e[0] {
                    l += dx
                }
                if e[1] {
                    t += dy
                }
                if e[2] {
                    r += dx
                }
                if e[3] {
                    b += dy
                }
                let (l, r) = span(l, r);
                let (t, b) = span(t, b);
                self.sel = clip(
                    Rect {
                        x: l as i32,
                        y: t as i32,
                        width: (r - l + 1) as u32,
                        height: (b - t + 1) as u32,
                    },
                    self.bounds,
                )
                .or(Some(orig));
            }
        }
        self.sel != before
    }
    pub fn release(&mut self) {
        self.drag = None
    }
    fn moved(&self, r: Rect, dx: i32, dy: i32) -> Rect {
        let b = self.bounds;
        let max_x = i64::from(b.x) + i64::from(b.width) - i64::from(r.width);
        let max_y = i64::from(b.y) + i64::from(b.height) - i64::from(r.height);
        Rect {
            x: (i64::from(r.x) + i64::from(dx)).clamp(b.x.into(), max_x.max(b.x.into())) as i32,
            y: (i64::from(r.y) + i64::from(dy)).clamp(b.y.into(), max_y.max(b.y.into())) as i32,
            ..r
        }
    }
    /// Keyboard: move by (dx,dy), or with `resize` grow/shrink width/height.
    pub fn nudge(&mut self, dx: i32, dy: i32, resize: bool) -> bool {
        let Some(r) = self.sel else { return false };
        let n = if resize {
            let w = (i64::from(r.width) + i64::from(dx)).max(1);
            let h = (i64::from(r.height) + i64::from(dy)).max(1);
            clip(
                Rect {
                    width: w as u32,
                    height: h as u32,
                    ..r
                },
                self.bounds,
            )
            .unwrap_or(r)
        } else {
            self.moved(r, dx, dy)
        };
        self.sel = Some(n);
        n != r
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const B: Rect = Rect {
        x: 0,
        y: 0,
        width: 1000,
        height: 800,
    };
    fn r(x: i32, y: i32, w: u32, h: u32) -> Rect {
        Rect {
            x,
            y,
            width: w,
            height: h,
        }
    }
    #[test]
    fn new_selection_any_direction() {
        let mut s = Selector::new(B, None);
        s.press(300, 200);
        s.motion(100, 50);
        s.release();
        assert_eq!(s.sel, Some(r(100, 50, 201, 151)));
        // Click without drag outside keeps the previous selection.
        s.press(900, 700);
        s.motion(900, 700);
        s.release();
        assert_eq!(s.sel, Some(r(100, 50, 201, 151)));
        // Clamped to bounds.
        s.press(900, 700);
        s.motion(5000, 5000);
        assert_eq!(s.sel, Some(r(900, 700, 100, 100)));
    }
    #[test]
    fn move_and_resize() {
        let mut s = Selector::new(B, Some(r(100, 100, 200, 100)));
        assert_eq!(s.hit(200, 150), Hit::Inside);
        s.press(200, 150);
        s.motion(250, 170);
        s.release();
        assert_eq!(s.sel, Some(r(150, 120, 200, 100)));
        s.press(200, 150);
        s.motion(-5000, 150);
        s.release();
        assert_eq!(s.sel, Some(r(0, 120, 200, 100)));
        // Bottom-right corner.
        assert_eq!(s.hit(199, 219), Hit::Edge(false, false, true, true));
        s.press(199, 219);
        s.motion(299, 239);
        s.release();
        assert_eq!(s.sel, Some(r(0, 120, 300, 120)));
        // Dragging the left edge past the right edge flips.
        assert_eq!(s.hit(0, 180), Hit::Edge(true, false, false, false));
        s.press(0, 180);
        s.motion(400, 180);
        assert_eq!(s.sel, Some(r(299, 120, 102, 120)));
        assert_eq!(s.hit(990, 10), Hit::Outside);
    }
    #[test]
    fn keyboard() {
        let mut s = Selector::new(B, Some(r(10, 10, 50, 50)));
        assert!(s.nudge(-10, 0, false));
        assert!(!s.nudge(-10, 0, false));
        assert!(s.nudge(10, -5, true));
        assert_eq!(s.sel, Some(r(0, 10, 60, 45)));
        assert!(Selector::new(B, None).sel.is_none());
        assert_eq!(
            Selector::new(B, Some(r(900, 700, 500, 500))).sel,
            Some(r(900, 700, 100, 100))
        );
    }
}
