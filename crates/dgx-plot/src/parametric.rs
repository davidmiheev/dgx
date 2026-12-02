//! The parametric surface `(px, py, pz)(t, s)` of 3D variant 3, ported from
//! `ParametricGraph3D` in `DX.c`.
//!
//! [`ParametricSurface::sample`] evaluates the three functions on a
//! [`T_CELLS`] x [`S_CELLS`] grid of cells once per geometry epoch (C's `pgv`
//! cache); [`ParametricSurface::draw`] turns the samples into two triangles
//! per cell, and the overlays, for the current camera, every frame. Lit, the
//! corners carry a normal from differences across their neighbours and the
//! vector to the eye; coloured by height, their z. Nothing is culled: the
//! surface may show either side. Where a sample is not finite, the
//! projection drops its triangles: the surface has a hole. The arithmetic
//! follows C, so the output matches C's dumped geometry exactly
//! (`tests/golden_parametric.rs`).

use dgx_math::c::{self, Vec3};
use dgx_render::{MAX_ATTRS, PALETTE_LEN, Rgb, Shader};

use crate::eye::Eye;
use crate::overlay;
use crate::scene::{Sink, Triangle};
use crate::surface::{Style, height_level};

/// Cells along `t` (`PGT`).
pub const T_CELLS: usize = 150;

/// Cells along `s` (`PGS`).
pub const S_CELLS: usize = 100;

/// The parameter range C draws, for both `t` and `s`: `[-π, π]`, with C's
/// `PI`.
pub const RANGE: (f64, f64) = (-c::PI, c::PI);

/// How far below the lowest sample the floor grid goes.
const FLOOR_DROP: f64 = 0.4;

/// Rows of cells (along `t`) per parallel task.
#[cfg(feature = "parallel")]
const ROWS_PER_TASK: usize = 8;

/// Samples per row: a row is one `t`, across all `s`.
const ROW: usize = S_CELLS + 1;

/// The surface's samples: the cache C keeps per epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct ParametricSurface {
    /// The points, `(T_CELLS + 1) x (S_CELLS + 1)`, row by row of `t`
    /// (`pgv`).
    points: Vec<Vec3>,
    /// The extent in y, largest first.
    y_range: (f64, f64),
    /// The samples' bounds in x and y, and their lowest z.
    x_bounds: (f64, f64),
    y_bounds: (f64, f64),
    z_min: f64,
}

/// The `t` and `s` of grid point `(i, j)`.
fn parameters(i: usize, j: usize, t: (f64, f64), s: (f64, f64)) -> (f64, f64) {
    let dt = (t.1 - t.0) / T_CELLS as f64;
    let ds = (s.1 - s.0) / S_CELLS as f64;
    (t.0 + i as f64 * dt, s.0 + j as f64 * ds)
}

/// The largest and smallest of `py` on the grid over `t x s`, as C scans it
/// (`nearY`, `farY`): the camera is placed from it. Without a usable range
/// (NaN at the first point, a constant `py`) it is `(5, -5)`.
pub fn y_range(py: impl Fn(f64, f64) -> f64, t: (f64, f64), s: (f64, f64)) -> (f64, f64) {
    let grid = (0..=T_CELLS).flat_map(|i| (0..=S_CELLS).map(move |j| (i, j)));
    crate::extent(grid.map(|(i, j)| {
        let (t, s) = parameters(i, j, t, s);
        py(t, s)
    }))
}

impl ParametricSurface {
    /// Sample over `t x s`; `f(k, t, s)` is the `k`-th coordinate of the
    /// surface at `(t, s)`.
    pub fn sample(f: impl Fn(usize, f64, f64) -> f64 + Sync, t: (f64, f64), s: (f64, f64)) -> Self {
        let mut points = vec![[0.0; 3]; (T_CELLS + 1) * ROW];
        let fill = |(i, row): (usize, &mut [Vec3])| {
            for (j, p) in row.iter_mut().enumerate() {
                let (t, s) = parameters(i, j, t, s);
                *p = std::array::from_fn(|k| f(k, t, s));
            }
        };
        #[cfg(feature = "parallel")]
        {
            use rayon::prelude::*;
            points.par_chunks_mut(ROW).enumerate().for_each(fill);
        }
        #[cfg(not(feature = "parallel"))]
        points.chunks_mut(ROW).enumerate().for_each(fill);

        let y_range = crate::extent(points.iter().map(|p| p[1]));
        // C's comparisons: NaN samples are skipped unless the first is NaN.
        let first = points[0];
        let (mut x_bounds, mut y_bounds, mut z_min) =
            ((first[0], first[0]), (first[1], first[1]), first[2]);
        for p in &points[1..] {
            if p[0] < x_bounds.0 {
                x_bounds.0 = p[0];
            }
            if p[0] > x_bounds.1 {
                x_bounds.1 = p[0];
            }
            if p[1] < y_bounds.0 {
                y_bounds.0 = p[1];
            }
            if p[1] > y_bounds.1 {
                y_bounds.1 = p[1];
            }
            if p[2] < z_min {
                z_min = p[2];
            }
        }
        Self {
            points,
            y_range,
            x_bounds,
            y_bounds,
            z_min,
        }
    }

    /// The extent in y, largest first (see [`y_range`]).
    pub fn y_range(&self) -> (f64, f64) {
        self.y_range
    }

    /// The sample at grid point `(i, j)`: `t` step `i`, `s` step `j`.
    pub fn point(&self, i: usize, j: usize) -> Vec3 {
        self.points[i * ROW + j]
    }

    /// Height of the floor grid: a little below the lowest sample.
    pub fn floor(&self) -> f64 {
        self.z_min - FLOOR_DROP
    }

    /// Emit the surface and its overlays for `eye` into `sink`, in C's
    /// order: axes, floor grid, then the triangles row by row. `palette` is
    /// the frame's shading palette.
    pub fn draw<S: Sink>(
        &self,
        style: &Style,
        eye: &Eye,
        palette: &[Rgb; PALETTE_LEN],
        sink: &mut S,
    ) {
        if style.axes {
            overlay::axes(sink);
        }
        if style.grid {
            overlay::floor_grid(sink, self.x_bounds, self.y_bounds, self.floor());
        }
        let stride = style.quality.stride();
        let rows: Vec<usize> = (0..T_CELLS).step_by(stride).collect();
        let cells = Cells {
            surface: self,
            style,
            eye,
            palette,
            stride,
        };
        #[cfg(feature = "parallel")]
        {
            use rayon::prelude::*;
            let parts: Vec<S> = rows
                .par_chunks(ROWS_PER_TASK)
                .map(|chunk| {
                    let mut part = sink.fork();
                    for &i in chunk {
                        cells.row(i, &mut part);
                    }
                    part
                })
                .collect();
            for part in parts {
                sink.join(part);
            }
        }
        #[cfg(not(feature = "parallel"))]
        for &i in &rows {
            cells.row(i, sink);
        }
    }
}

/// One frame's triangles.
struct Cells<'a> {
    surface: &'a ParametricSurface,
    style: &'a Style,
    eye: &'a Eye,
    palette: &'a [Rgb; PALETTE_LEN],
    stride: usize,
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Cells<'_> {
    /// The cells of row `i` (along `s`), two triangles each.
    fn row(&self, i: usize, sink: &mut impl Sink) {
        let surface = self.surface;
        let st = self.stride;
        let lit = self.style.lit;
        let shader = if lit { Shader::Phong } else { Shader::Height };
        for j in (0..S_CELLS).step_by(st) {
            let sx = if i + st <= T_CELLS { st } else { T_CELLS - i };
            let sy = if j + st <= S_CELLS { st } else { S_CELLS - j };
            // Corners: 0 (i, j), 1 (i + sx, j), 2 (i, j + sy), 3 (both).
            let corners = [(i, j), (i + sx, j), (i, j + sy), (i + sx, j + sy)];
            let mut attr = [[0.0f32; MAX_ATTRS]; 4];
            let count = if lit {
                for (at, &(ti, sj)) in attr.iter_mut().zip(&corners) {
                    // The normal across the neighbours, or the corner
                    // itself at the edges, unscaled.
                    let (tp, tn) = (ti.saturating_sub(1), (ti + 1).min(T_CELLS));
                    let (sp, sn) = (sj.saturating_sub(1), (sj + 1).min(S_CELLS));
                    let along_t = sub(surface.point(tn, sj), surface.point(tp, sj));
                    let along_s = sub(surface.point(ti, sn), surface.point(ti, sp));
                    let normal = c::cross(along_t, along_s);
                    let to_eye = self.eye.to_eye(surface.point(ti, sj));
                    for k in 0..3 {
                        at[k] = normal[k] as f32;
                        at[k + 3] = to_eye[k] as f32;
                    }
                }
                6
            } else {
                for (at, &(ti, sj)) in attr.iter_mut().zip(&corners) {
                    at[0] = surface.point(ti, sj)[2] as f32;
                }
                1
            };
            let [p00, p10, p01, p11] = corners.map(|(ti, sj)| surface.point(ti, sj));
            // C's ShadeCtx: the unit vector from corner 0 to the eye.
            let to_eye = c::normalize(self.eye.to_eye(p00));
            for (p, k) in [(p10, 1), (p01, 2)] {
                let v = [p00, p, p11];
                let flat = if self.style.phong {
                    0 // unused
                } else if lit {
                    self.eye.flat_lit(&v, to_eye, self.palette)
                } else {
                    self.palette[height_level(p00[2]) * 32]
                };
                sink.triangle(&Triangle {
                    v,
                    attrs: [attr[0], attr[k], attr[3]],
                    attr_count: if self.style.phong { count } else { 0 },
                    shader,
                    flat,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Quality;
    use crate::scene::Geometry;

    /// Cells drawn at `quality`.
    fn cells(quality: Quality) -> usize {
        T_CELLS.div_ceil(quality.stride()) * S_CELLS.div_ceil(quality.stride())
    }

    /// A sphere of radius 2: `t` the longitude, `s` the latitude / 2.
    fn sphere(k: usize, t: f64, s: f64) -> f64 {
        let lat = s / 2.0;
        match k {
            0 => 2.0 * lat.cos() * t.cos(),
            1 => 2.0 * lat.cos() * t.sin(),
            _ => 2.0 * lat.sin(),
        }
    }

    fn style(quality: Quality, lit: bool, phong: bool) -> Style {
        Style {
            lit,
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

    fn draw(surface: &ParametricSurface, style: &Style) -> Geometry {
        let mut g = Geometry::default();
        surface.draw(style, &eye(), &[0; PALETTE_LEN], &mut g);
        g
    }

    #[test]
    fn samples_the_c_grid() {
        let surface = ParametricSurface::sample(sphere, RANGE, RANGE);
        assert_eq!(surface.points.len(), 151 * 101);
        // The first point is (t, s) = (-π, -π), with C's π.
        assert_eq!(
            surface.point(0, 0),
            std::array::from_fn(|k| sphere(k, -c::PI, -c::PI))
        );
        let (t, s) = parameters(150, 100, RANGE, RANGE);
        assert!((t - c::PI).abs() < 1e-14 && (s - c::PI).abs() < 1e-14);
        assert_eq!(
            surface.point(150, 100),
            std::array::from_fn(|k| sphere(k, t, s))
        );
        let (near, far) = surface.y_range();
        assert!((1.99..=2.0).contains(&near) && (-2.0..-1.99).contains(&far));
        assert_eq!(
            y_range(|t, s| sphere(1, t, s), RANGE, RANGE),
            surface.y_range()
        );
        assert!(surface.floor() < -2.0 - 0.39);
    }

    #[test]
    fn two_triangles_per_cell_and_a_quarter_when_coarse() {
        let surface = ParametricSurface::sample(sphere, RANGE, RANGE);
        for (quality, lit, phong, count) in [
            (Quality::Full, true, true, 6),
            (Quality::Full, false, true, 1),
            (Quality::Coarse, true, false, 0),
            (Quality::Coarse, false, false, 0),
        ] {
            let g = draw(&surface, &style(quality, lit, phong));
            assert_eq!(g.triangles.len(), 2 * cells(quality));
            assert!(g.triangles.iter().all(|t| t.attr_count == count));
            assert!(g.segments.is_empty());
        }
        assert_eq!(cells(Quality::Full), 15_000);
        assert_eq!(cells(Quality::Coarse), 3_750);
    }

    #[test]
    fn lit_normals_are_across_the_surface() {
        let surface = ParametricSurface::sample(sphere, RANGE, RANGE);
        let g = draw(&surface, &style(Quality::Full, true, true));
        // Cell (75, 50) starts at (t, s) = (0, 0), on the equator: the
        // normal is along the radius. It points inwards, as C's cross
        // product is negated; the shaders turn normals to the eye.
        let cell = &g.triangles[2 * (75 * S_CELLS + 50)];
        let (n, p) = (cell.attrs[0], cell.v[0]);
        let dot: f64 = (0..3).map(|k| f64::from(n[k]) * p[k]).sum();
        let len = (0..3).map(|k| f64::from(n[k]).powi(2)).sum::<f64>().sqrt();
        let cos = dot / (len * 2.0);
        assert!(cos < -0.999_999, "{cos}");
    }

    #[test]
    fn height_colours_follow_the_first_corner() {
        let surface = ParametricSurface::sample(sphere, RANGE, RANGE);
        let mut palette = [0; PALETTE_LEN];
        for (row, entry) in palette.chunks_mut(32).enumerate() {
            entry[0] = row as Rgb;
        }
        let mut g = Geometry::default();
        surface.draw(
            &style(Quality::Full, false, false),
            &eye(),
            &palette,
            &mut g,
        );
        for t in &g.triangles {
            assert_eq!(t.flat, height_level(t.v[0][2]) as Rgb);
        }
    }

    #[test]
    fn nan_samples_leave_holes() {
        // No surface where t < 0.
        let half = |k: usize, t: f64, s: f64| if t < 0.0 { f64::NAN } else { sphere(k, t, s) };
        let surface = ParametricSurface::sample(half, RANGE, RANGE);
        // The first sample is NaN: C's fallback range and bounds.
        assert_eq!(surface.y_range(), (5.0, -5.0));
        assert!(surface.floor().is_nan());
        let g = draw(&surface, &style(Quality::Full, true, true));
        let finite = g
            .triangles
            .iter()
            .filter(|t| t.v.iter().flatten().all(|x| x.is_finite()))
            .count();
        assert!(finite > 0 && finite < g.triangles.len());
    }
}
