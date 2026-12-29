#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn center_point(&self) -> (f32, f32) {
        (self.cx(), self.cy())
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn scale(&self, k: f32) -> Rect {
        rect(self.x * k, self.y * k, self.w * k, self.h * k)
    }
    /// Where this is when an area of that width is laid out from right to left.
    pub fn mirror(&self, w: f32) -> Rect {
        rect(w - self.right(), self.y, self.w, self.h)
    }
    /// Take a strip off one side; `self` keeps the rest.
    pub fn cut_top(&mut self, h: f32) -> Rect {
        let h = h.min(self.h);
        let r = rect(self.x, self.y, self.w, h);
        self.y += h;
        self.h -= h;
        r
    }
    pub fn cut_bottom(&mut self, h: f32) -> Rect {
        let h = h.min(self.h);
        self.h -= h;
        rect(self.x, self.y + self.h, self.w, h)
    }
    pub fn cut_left(&mut self, w: f32) -> Rect {
        let w = w.min(self.w);
        let r = rect(self.x, self.y, w, self.h);
        self.x += w;
        self.w -= w;
        r
    }
    pub fn cut_right(&mut self, w: f32) -> Rect {
        let w = w.min(self.w);
        self.w -= w;
        rect(self.x + self.w, self.y, w, self.h)
    }
    /// `n` equal columns with `gap` between them.
    pub fn columns(&self, n: usize, gap: f32) -> Vec<Rect> {
        let w = (self.w - gap * (n as f32 - 1.0)) / n as f32;
        (0..n).map(|i| rect(self.x + i as f32 * (w + gap), self.y, w, self.h)).collect()
    }
    pub fn center(&self, w: f32, h: f32) -> Rect {
        rect(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }
}

/// Points of a sine wave from `x0` to `x1` around `cy`, shifted by `phase` (radians) so it can travel.
/// The swing eases to zero over the last `taper` DIPs so the wave meets the thumb on the centre line.
pub fn wave_points(x0: f32, x1: f32, cy: f32, amp: f32, wavelength: f32, phase: f32, taper: f32) -> Vec<(f32, f32)> {
    const STEP: f32 = 1.5;
    if x1 <= x0 {
        return Vec::new();
    }
    let n = ((x1 - x0) / STEP).ceil() as usize;
    let k = std::f32::consts::TAU / wavelength.max(1.0);
    (0..=n)
        .map(|i| {
            let x = (x0 + i as f32 * STEP).min(x1);
            let ease = if taper <= 0.0 {
                1.0
            } else {
                let t = ((x1 - x) / taper).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let y = if amp == 0.0 { cy } else { cy - amp * ease * ((x - x0) * k - phase).sin() };
            (x, y)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrored_twice_is_where_it_was() {
        let r = rect(10.0, 5.0, 30.0, 20.0);
        assert_eq!(r.mirror(100.0), rect(60.0, 5.0, 30.0, 20.0));
        assert_eq!(r.mirror(100.0).mirror(100.0), r);
    }
    #[test]
    fn wave_moves_with_phase() {
        let a = wave_points(0.0, 100.0, 10.0, 3.0, 20.0, 0.0, 8.0);
        let b = wave_points(0.0, 100.0, 10.0, 3.0, 20.0, 1.0, 8.0);
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(&b).any(|(p, q)| (p.1 - q.1).abs() > 0.5));
    }
    #[test]
    fn wave_meets_centre_line_at_the_thumb() {
        for phase in [0.0, 0.7, 2.0, 4.5] {
            let pts = wave_points(0.0, 100.0, 10.0, 3.0, 20.0, phase, 8.0);
            let last = pts.last().unwrap();
            assert_eq!(last.0, 100.0);
            assert!((last.1 - 10.0).abs() < 1e-3, "phase {phase}: {}", last.1);
        }
    }
    #[test]
    fn flat_wave_when_amplitude_is_zero() {
        assert!(wave_points(0.0, 50.0, 7.0, 0.0, 20.0, 1.3, 8.0).iter().all(|p| p.1 == 7.0));
    }
    #[test]
    fn untapered_wave_is_periodic_across_wavelength() {
        let pts = wave_points(0.0, 34.0, 10.0, 3.2, 17.0, 0.0, 0.0);
        let first = pts.first().unwrap();
        let last = pts.last().unwrap();
        assert!((first.1 - 10.0).abs() < 1e-3);
        assert!((last.1 - 10.0).abs() < 1e-3);
    }
}
