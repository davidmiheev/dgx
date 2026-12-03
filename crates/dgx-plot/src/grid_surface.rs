//! A surface over an `n` x `n` grid of heights, the solver grids of 3D
//! variants 5 to 7, ported from `DrawLinear3D` in `DX.c`.
//!
//! [`GridSurface::new`] takes the heights, row-major (row `i` at
//! `y = i h - 5`, column `j` at `x = j h - 5`, `h = 10 / (n - 1)`), scales
//! them to a height of 5 about their middle, and works out each corner's
//! normal from differences across its neighbours (one-sided at the edges);
//! [`GridSurface::draw`] emits two triangles per cell, the axes and the floor
//! grid half a unit under the lowest corner, for the current camera, every
//! frame. Always lit: the corners carry the normal and the vector to the
//! eye. Nothing is culled. Coarse frames take every second row and column,
//! and the last cell of each stretches to the edge; the normals still come
//! from the next corners. The arithmetic follows C, so the output matches
//! C's dumped geometry exactly (`tests/golden_grid_surface.rs`).

use dgx_math::c::{self, Vec3};
use dgx_render::{MAX_ATTRS, PALETTE_LEN, Rgb, Shader};

use crate::eye::Eye;
use crate::overlay;
use crate::scene::{Sink, Triangle};
use crate::surface::Style;

/// The square the grid spans, in x and in y.
pub const DOMAIN: (f64, f64) = (-5.0, 5.0);

/// The height the values are scaled to, from the lowest to the highest.
const HEIGHT: f64 = 5.0;

/// How far below the lowest corner the floor grid goes.
const FLOOR_DROP: f64 = 0.5;

/// A grid of heights, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct GridSurface {
    n: usize,
    /// Corners, row-major, scaled (`ZS` in C).
    points: Vec<Vec3>,
    /// Unnormalized normal of each corner, as C stores it (`attr[vi][0..3]`).
    normals: Vec<[f32; 3]>,
    /// Scaled height of the lowest corner.
    z_min: f64,
}

impl GridSurface {
    /// The surface of `values`, an `n` x `n` grid, row-major.
    ///
    /// # Panics
    ///
    /// If `n < 2` or `values` does not hold `n * n` heights.
    pub fn new(values: &[f64], n: usize) -> Self {
        assert!(n >= 2, "a grid needs at least 2 x 2 values, not {n} x {n}");
        assert_eq!(values.len(), n * n, "{n} x {n} grid");
        let h = (DOMAIN.1 - DOMAIN.0) / (n - 1) as f64;
        let (mut lo, mut hi) = (values[0], values[0]);
        for &v in values {
            if v < lo {
                lo = v;
            }
            if v > hi {
                hi = v;
            }
        }
        let mid = (lo + hi) / 2.0;
        let scale = if hi - lo > 1e-12 {
            HEIGHT / (hi - lo)
        } else {
            1.0
        };
        let zs = |v: f64| (v - mid) * scale;
        let at = |i: usize, j: usize| values[i * n + j];
        let mut points = Vec::with_capacity(n * n);
        let mut normals = Vec::with_capacity(n * n);
        for i in 0..n {
            for j in 0..n {
                let x = j as f64 * h + DOMAIN.0;
                let y = i as f64 * h + DOMAIN.0;
                points.push([x, y, zs(at(i, j))]);
                // Central differences inside, one-sided at the edges.
                let dfx = if j > 0 && j < n - 1 {
                    (at(i, j + 1) - at(i, j - 1)) / (2.0 * h)
                } else if j < n - 1 {
                    (at(i, j + 1) - at(i, j)) / h
                } else {
                    (at(i, j) - at(i, j - 1)) / h
                };
                let dfy = if i > 0 && i < n - 1 {
                    (at(i + 1, j) - at(i - 1, j)) / (2.0 * h)
                } else if i < n - 1 {
                    (at(i + 1, j) - at(i, j)) / h
                } else {
                    (at(i, j) - at(i - 1, j)) / h
                };
                normals.push([(-scale * dfx) as f32, (-scale * dfy) as f32, 1.0]);
            }
        }
        Self {
            n,
            points,
            normals,
            z_min: zs(lo),
        }
    }

    /// Values along each side.
    pub fn n(&self) -> usize {
        self.n
    }

    /// The corner in row `i`, column `j`, scaled.
    pub fn point(&self, i: usize, j: usize) -> Vec3 {
        self.points[i * self.n + j]
    }

    /// Height of the floor grid.
    pub fn floor(&self) -> f64 {
        self.z_min - FLOOR_DROP
    }

    /// Emit the surface and its overlays as seen from `eye`, flat triangles
    /// shaded with `palette` (`style.lit` does not apply: always lit).
    pub fn draw(
        &self,
        style: &Style,
        eye: &Eye,
        palette: &[Rgb; PALETTE_LEN],
        sink: &mut impl Sink,
    ) {
        if style.axes {
            overlay::axes(sink);
        }
        if style.grid {
            overlay::floor_grid(sink, DOMAIN, DOMAIN, self.floor());
        }
        let last = self.n - 1;
        let st = style.quality.stride();
        let attr_count = if style.phong { 6 } else { 0 };
        for i in (0..last).step_by(st) {
            let sy = if i + st <= last { st } else { last - i };
            for j in (0..last).step_by(st) {
                let sx = if j + st <= last { st } else { last - j };
                // Corners: 0 (i, j), 1 (i, j + sx), 2 (i + sy, j), 3 (both).
                let corners = [(i, j), (i, j + sx), (i + sy, j), (i + sy, j + sx)];
                let mut attr = [[0.0f32; MAX_ATTRS]; 4];
                for (at, &(ci, cj)) in attr.iter_mut().zip(&corners) {
                    let to_eye = eye.to_eye(self.point(ci, cj));
                    at[..3].copy_from_slice(&self.normals[ci * self.n + cj]);
                    for k in 0..3 {
                        at[k + 3] = to_eye[k] as f32;
                    }
                }
                let [p0, p1, p2, p3] = corners.map(|(ci, cj)| self.point(ci, cj));
                // C's ShadeCtx: the unit vector from corner 0 to the eye.
                let to_eye = c::normalize(eye.to_eye(p0));
                for (p, k) in [(p1, 1), (p2, 2)] {
                    let v = [p0, p, p3];
                    let flat = if style.phong {
                        0 // unused
                    } else {
                        eye.flat_lit(&v, to_eye, palette)
                    };
                    sink.triangle(&Triangle {
                        v,
                        attrs: [attr[0], attr[k], attr[3]],
                        attr_count,
                        shader: Shader::Phong,
                        flat,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Quality;
    use crate::scene::Geometry;

    fn style(quality: Quality, phong: bool) -> Style {
        Style {
            lit: true,
            phong,
            grid: false,
            axes: false,
            quality,
        }
    }

    fn eye() -> Eye {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        Eye::new(&id, 30.0, [0.0; 3], 0)
    }

    fn draw(surface: &GridSurface, style: &Style) -> Geometry {
        let mut g = Geometry::default();
        surface.draw(style, &eye(), &[0; PALETTE_LEN], &mut g);
        g
    }

    /// `z = x + 2y` on an `n` x `n` grid over the unit square.
    fn plane(n: usize) -> Vec<f64> {
        (0..n * n)
            .map(|k| (k % n) as f64 + 2.0 * (k / n) as f64)
            .collect()
    }

    #[test]
    fn heights_are_scaled_to_five_about_their_middle() {
        let s = GridSurface::new(&plane(4), 4);
        // From 0 to 9, scaled by 5/9 about 4.5.
        assert_eq!(s.point(0, 0), [-5.0, -5.0, -2.5]);
        assert_eq!(s.point(3, 3), [5.0, 5.0, 2.5]);
        assert_eq!(s.point(0, 3)[..2], [5.0, -5.0]);
        assert_eq!(s.floor(), -3.0);
        // A flat grid is not scaled: it sits at 0, the floor half a unit under.
        let flat = GridSurface::new(&[7.0; 9], 3);
        assert_eq!(flat.point(1, 1), [0.0, 0.0, 0.0]);
        assert_eq!(flat.floor(), -0.5);
    }

    #[test]
    fn a_plane_has_one_normal_everywhere() {
        let n = 5;
        let s = GridSurface::new(&plane(n), n);
        // dz/dx = 1 per column of 2.5, dz/dy = 2: scaled by 5/12.
        let scale = 5.0 / 12.0;
        let h = 2.5;
        let expected = [
            (-scale * (1.0 / h)) as f32,
            (-scale * (2.0 / h)) as f32,
            1.0,
        ];
        assert!(
            s.normals.iter().all(|nrm| *nrm == expected),
            "{:?}",
            s.normals
        );
    }

    #[test]
    fn every_cell_is_two_triangles_and_coarse_frames_reach_the_edges() {
        let n = 10;
        let s = GridSurface::new(&plane(n), n);
        let full = draw(&s, &style(Quality::Full, true));
        assert_eq!(full.triangles.len(), 2 * 9 * 9);
        assert!(
            full.triangles
                .iter()
                .all(|t| t.attr_count == 6 && t.shader == Shader::Phong)
        );
        // Stride 2 over 9 cells: 4 cells of 2 and one of 1 each way.
        let coarse = draw(&s, &style(Quality::Coarse, true));
        assert_eq!(coarse.triangles.len(), 2 * 5 * 5);
        let corner = coarse.triangles.last().unwrap().v[2];
        assert_eq!(corner, s.point(9, 9));
        // The first triangle: (0, 0), (0, 2), (2, 2); the second (0, 0), (2, 0), (2, 2).
        assert_eq!(
            coarse.triangles[0].v,
            [s.point(0, 0), s.point(0, 2), s.point(2, 2)]
        );
        assert_eq!(
            coarse.triangles[1].v,
            [s.point(0, 0), s.point(2, 0), s.point(2, 2)]
        );
    }

    #[test]
    fn flat_frames_carry_no_attributes() {
        let s = GridSurface::new(&plane(3), 3);
        let g = draw(&s, &style(Quality::Full, false));
        assert!(g.triangles.iter().all(|t| t.attr_count == 0));
    }

    #[test]
    fn the_overlays_follow_the_style() {
        let s = GridSurface::new(&plane(3), 3);
        let bare = draw(&s, &style(Quality::Full, true));
        assert!(bare.segments.is_empty());
        let with = Style {
            grid: true,
            axes: true,
            ..style(Quality::Full, true)
        };
        let mut axes = Geometry::default();
        overlay::axes(&mut axes);
        let g = draw(&s, &with);
        assert!(g.segments.len() > axes.segments.len());
        assert_eq!(g.segments[..axes.segments.len()], axes.segments[..]);
    }

    #[test]
    #[should_panic(expected = "3 x 3 grid")]
    fn the_values_must_fill_the_grid() {
        GridSurface::new(&[0.0; 8], 3);
    }
}
