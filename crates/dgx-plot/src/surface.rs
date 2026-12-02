//! The surface `z = f(x, y)` of 3D variant 1, ported from `DrawGraph3DX` in
//! `DX.c`.
//!
//! [`Surface::sample`] evaluates `f` on the grid once per geometry epoch (C's
//! `gv`/`gm` cache); [`Surface::draw`] turns the samples into triangles and
//! overlays for the current camera, every frame. Each grid cell is two
//! triangles, with either per-vertex attributes (normal and vector to the
//! eye, or height) for the per-pixel shaders or a flat colour. The arithmetic
//! follows C, so the output matches C's dumped geometry exactly
//! (`tests/golden_surface.rs`).

use dgx_math::c::{self, Vec3};
use dgx_render::{MAX_ATTRS, PALETTE_LEN, Rgb, Shader};

use crate::Quality;
use crate::eye::Eye;
use crate::overlay::{self, Samples, shade_level};
use crate::scene::{Sink, Triangle};

/// Grid spacing in x and y (`EPS_X`, `EPS_Y`).
pub const STEP: f64 = 5e-2;

/// Contour levels on the floor.
pub const CONTOUR_LEVELS: usize = 8;

/// How to draw a surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// Lit by the light (`L` on, `modeColor` 1) or coloured by height.
    pub lit: bool,
    /// Per-pixel shading (`P`); otherwise one colour per triangle.
    pub phong: bool,
    /// Floor grid, floor contours and iso-curves (`G`).
    pub grid: bool,
    /// Axes (`Enter`).
    pub axes: bool,
    /// Full or coarse tessellation.
    pub quality: Quality,
}

/// `f` sampled over `[a, b]²`: the cache C keeps per epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    a: f64,
    b: f64,
    /// Cells per row and per column.
    nxc: usize,
    nyc: usize,
    /// `f` at the grid points, `(nyc + 1) x (nxc + 1)`, row by row (`gv`).
    values: Vec<f64>,
    /// `f` at the cell centres, `nyc x nxc` (`gm`): the height colour of
    /// flat triangles.
    centres: Vec<f64>,
    /// Lowest finite sample (or 0 if there is none).
    zmin: f64,
}

/// Rows of cells per parallel task.
#[cfg(feature = "parallel")]
const ROWS_PER_TASK: usize = 4;

impl Surface {
    /// Sample `f` over `[a, b]²` every [`STEP`].
    pub fn sample(f: impl Fn(f64, f64) -> f64 + Sync, a: f64, b: f64) -> Self {
        let cells = |d: f64| c::int((b - a) / d + 0.5).max(1) as usize;
        let (nxc, nyc) = (cells(STEP), cells(STEP));
        let (dx, dy) = (STEP, STEP);
        let nxv = nxc + 1;
        let mut values = vec![0.0; nxv * (nyc + 1)];
        let mut centres = vec![0.0; nxc * nyc];
        let fill_values = |(iy, row): (usize, &mut [f64])| {
            for (ix, v) in row.iter_mut().enumerate() {
                *v = f(a + ix as f64 * dx, a + iy as f64 * dy);
            }
        };
        let fill_centres = |(iy, row): (usize, &mut [f64])| {
            for (ix, v) in row.iter_mut().enumerate() {
                *v = f(a + (ix as f64 + 0.5) * dx, a + (iy as f64 + 0.5) * dy);
            }
        };
        #[cfg(feature = "parallel")]
        {
            use rayon::prelude::*;
            values.par_chunks_mut(nxv).enumerate().for_each(fill_values);
            centres
                .par_chunks_mut(nxc)
                .enumerate()
                .for_each(fill_centres);
        }
        #[cfg(not(feature = "parallel"))]
        {
            values.chunks_mut(nxv).enumerate().for_each(fill_values);
            centres.chunks_mut(nxc).enumerate().for_each(fill_centres);
        }
        let zmin = values
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .reduce(f64::min)
            .unwrap_or(0.0);
        Self {
            a,
            b,
            nxc,
            nyc,
            values,
            centres,
            zmin,
        }
    }

    /// `f` at grid point `(ix, iy)`.
    pub fn value(&self, ix: usize, iy: usize) -> f64 {
        self.values[iy * (self.nxc + 1) + ix]
    }

    /// Cells per side.
    pub fn cells(&self) -> (usize, usize) {
        (self.nxc, self.nyc)
    }

    /// Height of the floor the grid and contours are drawn on: a twentieth
    /// of the domain below the lowest sample.
    pub fn floor(&self) -> f64 {
        self.zmin - (self.b - self.a) / 20.0
    }

    fn samples(&self) -> Samples<'_> {
        Samples {
            values: &self.values,
            nxv: self.nxc + 1,
            nyc: self.nyc,
            dx: STEP,
            dy: STEP,
            a: self.a,
        }
    }

    /// Emit the surface and its overlays for `eye` into `sink`, in C's
    /// order: axes, floor grid, the triangles row by row, then contours and
    /// iso-curves. `palette` is the frame's shading palette.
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
        let floor = self.floor();
        if style.grid {
            overlay::floor_grid(sink, (self.a, self.b), (self.a, self.b), floor);
        }

        let stride = style.quality.stride();
        let rows: Vec<usize> = (0..self.nyc).step_by(stride).collect();
        let quads = Quads {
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
                    for &iy in chunk {
                        quads.row(iy, &mut part);
                    }
                    part
                })
                .collect();
            for part in parts {
                sink.join(part);
            }
        }
        #[cfg(not(feature = "parallel"))]
        for &iy in &rows {
            quads.row(iy, sink);
        }

        if style.grid {
            // C's own range here: NaN samples are skipped by the comparisons,
            // unless the first sample is NaN; infinities count.
            let (mut min, mut max) = (self.values[0], self.values[0]);
            for &v in &self.values[1..] {
                if v < min {
                    min = v;
                }
                if v > max {
                    max = v;
                }
            }
            overlay::floor_contours(
                sink,
                self.samples(),
                CONTOUR_LEVELS,
                (min, max),
                floor,
                |i| palette[i * 32],
            );
            overlay::surface_curves(sink, self.samples(), self.b, (max - min) * 0.003 + 1e-5);
        }
    }
}

/// One frame's triangles.
struct Quads<'a> {
    surface: &'a Surface,
    style: &'a Style,
    eye: &'a Eye,
    palette: &'a [Rgb; PALETTE_LEN],
    stride: usize,
}

impl Quads<'_> {
    /// The cells of row `iy`, two triangles each.
    fn row(&self, iy: usize, sink: &mut impl Sink) {
        let s = self.surface;
        let (a, dx, dy) = (s.a, STEP, STEP);
        let (nxc, nyc, nxv) = (s.nxc, s.nyc, s.nxc + 1);
        let st = self.stride;
        let gv = &s.values;
        let shader = if self.style.lit {
            Shader::Phong
        } else {
            Shader::Height
        };
        for ix in (0..nxc).step_by(st) {
            let v = iy * nxv + ix;
            let sx = if ix + st <= nxc { st } else { nxc - ix };
            let sy = if iy + st <= nyc { st } else { nyc - iy };
            let (x, y) = (a + ix as f64 * dx, a + iy as f64 * dy);
            // Corners: 0 (ix, iy), 1 (ix + sx, iy), 2 (ix, iy + sy), 3 (both).
            let corner = [v, v + sx, v + sy * nxv, v + sx + sy * nxv];
            let mut attr = [[0.0f32; MAX_ATTRS]; 4];
            let na = if !self.style.phong {
                0
            } else if self.style.lit {
                for (vi, at) in attr.iter_mut().enumerate() {
                    let iix = if vi == 1 || vi == 3 { ix + sx } else { ix };
                    let iiy = if vi >= 2 { iy + sy } else { iy };
                    let vv = corner[vi];
                    let dfx = if iix > 0 && iix < nxc {
                        (gv[vv + 1] - gv[vv - 1]) / (2.0 * dx)
                    } else if iix < nxc {
                        (gv[vv + 1] - gv[vv]) / dx
                    } else {
                        (gv[vv] - gv[vv - 1]) / dx
                    };
                    let dfy = if iiy > 0 && iiy < nyc {
                        (gv[vv + nxv] - gv[vv - nxv]) / (2.0 * dy)
                    } else if iiy < nyc {
                        (gv[vv + nxv] - gv[vv]) / dy
                    } else {
                        (gv[vv] - gv[vv - nxv]) / dy
                    };
                    let to_eye =
                        self.eye
                            .to_eye([a + iix as f64 * dx, a + iiy as f64 * dy, gv[vv]]);
                    *at = [
                        -dfx as f32,
                        -dfy as f32,
                        1.0,
                        to_eye[0] as f32,
                        to_eye[1] as f32,
                        to_eye[2] as f32,
                        0.0,
                        0.0,
                    ];
                }
                6
            } else {
                for (at, &vv) in attr.iter_mut().zip(&corner) {
                    at[0] = gv[vv] as f32;
                }
                1
            };

            let p0 = [x, y, gv[v]];
            let p3 = [x + sx as f64 * dx, y + sy as f64 * dy, gv[corner[3]]];
            // C's ShadeCtx: the unit vector from corner 0 to the eye.
            let to_eye = c::normalize(self.eye.to_eye([x, y, gv[v]]));
            for (p, k) in [
                ([x + sx as f64 * dx, y, gv[corner[1]]], 1),
                ([x, y + sy as f64 * dy, gv[corner[2]]], 2),
            ] {
                let v3 = [p0, p, p3];
                let flat = if na > 0 {
                    0 // unused
                } else if self.style.lit {
                    self.flat_lit(&v3, to_eye)
                } else {
                    let h = s.centres[iy * nxc + ix];
                    self.palette[height_level(h) * 32]
                };
                sink.triangle(&Triangle {
                    v: v3,
                    attrs: [attr[0], attr[k], attr[3]],
                    attr_count: na,
                    shader,
                    flat,
                });
            }
        }
    }

    /// Per-face lighting (`flatShade`): the face normal turned towards the
    /// eye, then the diffuse and specular levels.
    fn flat_lit(&self, t: &[Vec3; 3], to_eye: Vec3) -> Rgb {
        let e1 = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let e2 = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let mut n = c::normalize(c::cross(e1, e2));
        if c::dot(n, to_eye) < 0.0 {
            n = n.map(|x| -x);
        }
        let light = self.eye.light;
        let (r, n) = c::reflect(light, n);
        self.palette[shade_level(c::dot(n, light), 64) * 32 + shade_level(c::dot(r, to_eye), 32)]
    }
}

/// Row of the height ramp for height `h` (`shadeHeight` on a cell centre).
/// C indexes without clamping, which is only defined for finite heights
/// below about 2e11; the port clamps.
fn height_level(h: f64) -> usize {
    c::int((0.5 + h.atan() / c::PI) * 64.0).clamp(0, 63) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Geometry;

    fn style(quality: Quality) -> Style {
        Style {
            lit: true,
            phong: true,
            grid: false,
            axes: false,
            quality,
        }
    }

    fn eye() -> Eye {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        Eye::new(&id, 30.0, [0.0; 3], 0)
    }

    #[test]
    fn samples_the_c_grid() {
        let s = Surface::sample(|x, y| x + 10.0 * y, -5.0, 5.0);
        assert_eq!(s.cells(), (200, 200));
        assert_eq!(s.value(0, 0), -55.0);
        assert_eq!(s.value(200, 200), 55.0);
        assert_eq!(s.floor(), -55.5);
    }

    #[test]
    fn two_triangles_per_cell_and_a_quarter_when_coarse() {
        let s = Surface::sample(|x, y| (x * y).sin(), -5.0, 5.0);
        let palette = [0; PALETTE_LEN];
        let mut full = Geometry::default();
        s.draw(&style(Quality::Full), &eye(), &palette, &mut full);
        assert_eq!(full.triangles.len(), 2 * 200 * 200);
        let mut coarse = Geometry::default();
        s.draw(&style(Quality::Coarse), &eye(), &palette, &mut coarse);
        assert_eq!(coarse.triangles.len(), 2 * 100 * 100);
        // Coarse cells span two fine ones and share the fine corners.
        assert_eq!(coarse.triangles[2].v[0], full.triangles[4].v[0]);
    }

    #[test]
    fn plane_normals_point_up_the_gradient() {
        // z = x: normal (-1, 0, 1) at every vertex.
        let s = Surface::sample(|x, _| x, -5.0, 5.0);
        let mut g = Geometry::default();
        s.draw(&style(Quality::Full), &eye(), &[0; PALETTE_LEN], &mut g);
        for t in &g.triangles[..400] {
            assert_eq!(t.attr_count, 6);
            for a in &t.attrs {
                assert_eq!(&a[..3], &[-1.0, 0.0, 1.0]);
            }
        }
    }

    #[test]
    fn height_levels_clamp() {
        assert_eq!(height_level(0.0), 32);
        assert_eq!(height_level(-1e300), 0);
        assert_eq!(height_level(f64::NAN), 0);
        assert_eq!(height_level(1e300), 63);
    }
}
