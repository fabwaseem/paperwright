// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Plane geometry in PDF user space (points, y up).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const ID: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// `self` applied first, then `o` (PDF's row-vector convention: self x o).
    pub fn then(&self, o: &Matrix) -> Matrix {
        let (a, b) = (&self.0, &o.0);
        Matrix([
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ])
    }
    pub fn translate(x: f64, y: f64) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.0;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }
    pub fn invert(&self) -> Option<Matrix> {
        let m = &self.0;
        let det = m[0] * m[3] - m[1] * m[2];
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        Some(Matrix([
            m[3] / det,
            -m[1] / det,
            -m[2] / det,
            m[0] / det,
            (m[2] * m[5] - m[3] * m[4]) / det,
            (m[1] * m[4] - m[0] * m[5]) / det,
        ]))
    }
    pub fn quad(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Quad {
        Quad([
            self.apply(x0, y0),
            self.apply(x1, y0),
            self.apply(x1, y1),
            self.apply(x0, y1),
        ])
    }
    /// Mean scale factor, for turning line widths into user space.
    pub fn scale(&self) -> f64 {
        let m = &self.0;
        (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub const EMPTY: Rect = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };

    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
        Rect {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
        }
    }
    pub fn is_finite(&self) -> bool {
        [self.x0, self.y0, self.x1, self.y1]
            .iter()
            .all(|v| v.is_finite())
    }
    pub fn w(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> f64 {
        self.y1 - self.y0
    }
    pub fn add(&mut self, x: f64, y: f64) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
    pub fn grow(&self, d: f64) -> Rect {
        Rect {
            x0: self.x0 - d,
            y0: self.y0 - d,
            x1: self.x1 + d,
            y1: self.y1 + d,
        }
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
    pub fn contains(&self, o: &Rect) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }
    pub fn has_point(&self, x: f64, y: f64) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
    /// Does the segment a-b pass through this rectangle?
    pub fn hits_segment(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q) in [
            (-dx, a.0 - self.x0),
            (dx, self.x1 - a.0),
            (-dy, a.1 - self.y0),
            (dy, self.y1 - a.1),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r)
                } else {
                    t1 = t1.min(r)
                }
            }
        }
        t0 <= t1
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad(pub [(f64, f64); 4]);

impl Quad {
    pub fn bbox(&self) -> Rect {
        let mut r = Rect::EMPTY;
        for (x, y) in self.0 {
            r.add(x, y);
        }
        r
    }
    pub fn area(&self) -> f64 {
        poly_area(&self.0)
    }
    /// Area shared with an axis-aligned rectangle (Sutherland-Hodgman).
    pub fn overlap(&self, r: &Rect) -> f64 {
        if !self.bbox().intersects(r) {
            return 0.0;
        }
        let mut poly: Vec<(f64, f64)> = self.0.to_vec();
        for side in 0..4 {
            let inside = |p: &(f64, f64)| match side {
                0 => p.0 >= r.x0,
                1 => p.0 <= r.x1,
                2 => p.1 >= r.y0,
                _ => p.1 <= r.y1,
            };
            let cut = |a: (f64, f64), b: (f64, f64)| -> (f64, f64) {
                if side < 2 {
                    let x = if side == 0 { r.x0 } else { r.x1 };
                    (x, a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0))
                } else {
                    let y = if side == 2 { r.y0 } else { r.y1 };
                    (a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1), y)
                }
            };
            let mut out = Vec::with_capacity(8);
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                match (inside(&a), inside(&b)) {
                    (true, true) => out.push(b),
                    (true, false) => out.push(cut(a, b)),
                    (false, true) => {
                        out.push(cut(a, b));
                        out.push(b);
                    }
                    _ => {}
                }
            }
            poly = out;
            if poly.is_empty() {
                return 0.0;
            }
        }
        poly_area(&poly)
    }
}

fn poly_area(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum::<f64>()
        .abs()
        / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_round_trips() {
        let m = Matrix([2.0, 0.5, -1.0, 3.0, 10.0, -4.0]);
        let i = m.invert().unwrap();
        let (x, y) = m.apply(3.0, 7.0);
        let (x, y) = i.apply(x, y);
        assert!((x - 3.0).abs() < 1e-9 && (y - 7.0).abs() < 1e-9);
    }
    #[test]
    fn overlap_of_half_covered_square() {
        let q = Matrix::ID.quad(0.0, 0.0, 10.0, 10.0);
        assert!((q.overlap(&Rect::new(5.0, -5.0, 50.0, 50.0)) - 50.0).abs() < 1e-9);
        assert_eq!(q.overlap(&Rect::new(11.0, 0.0, 12.0, 1.0)), 0.0);
    }
    #[test]
    fn segment_through_rect() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(r.hits_segment((-5.0, 5.0), (15.0, 5.0)));
        assert!(!r.hits_segment((-5.0, 15.0), (15.0, 15.0)));
    }
}
