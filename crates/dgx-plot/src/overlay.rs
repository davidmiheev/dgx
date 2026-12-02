//! Lines drawn with the 3D plots, ported from `DX.c`: the axes (`DrawAxes`),
//! the floor grid (`DrawFloorGrid`), marching-squares contours on the floor
//! (`DrawFloorContours`) and iso-parametric curves on a surface
//! (`DrawSurfaceCurves`). All are depth-tested segments.
//!
//! The loops are C's, floating-point counters included: the axis arrowheads'
//! `t` runs 0.3, 0.25, ... and once more at about 3e-17, because repeated
//! subtraction of 0.05 never reaches 0 exactly. The output must match C's
//! segment for segment.

use dgx_math::c::{self, DEG};
use dgx_render::Rgb;
use dgx_render::palette::named::{BLACK, DARK_GRAY, LIGHT_GREEN};

use crate::scene::{Segment, Sink};

/// Divisions of the floor grid and of the iso-curves (`GRID_NDIV`).
pub const GRID_DIVISIONS: usize = 10;

fn segment(sink: &mut impl Sink, a: [f64; 3], b: [f64; 3], colour: Rgb) {
    sink.segment(&Segment { a, b, colour });
}

/// The axis labels and where they go, just past each arrowhead (`axlbl` in
/// `DrawAxes`). They are text, so the caller draws them, over the finished
/// frame, in [`LIGHT_GREEN`] (`DrawAxisLabels`).
pub const AXIS_LABELS: [(&str, [f64; 3]); 3] = [
    ("X", [5.3, 0.0, 0.0]),
    ("Y", [0.0, 5.3, 0.0]),
    ("Z", [0.0, 0.0, 5.3]),
];

/// The three axes from -5 to 5, dashed, with a cone of rings at each
/// positive end (`DrawAxes`). Their labels are [`AXIS_LABELS`].
pub fn axes(sink: &mut impl Sink) {
    let ring = |t: f64, phi: f64| ((t * (DEG * phi).cos()) / 2.0, (t * (DEG * phi).sin()) / 2.0);
    // The arrowheads: rings of shrinking radius, for x, then y, then z.
    for axis in 0..3 {
        let mut t = 0.3;
        while t > 0.0 {
            let mut phi = 0.0;
            while phi < 360.0 {
                let (c0, s0) = ring(t, phi);
                let (c1, s1) = ring(t, phi + 2.0);
                let tip = 5.0 - t;
                let (a, b) = match axis {
                    0 => ([tip, c0, s0], [tip, c1, s1]),
                    1 => ([c0, tip, s0], [c1, tip, s1]),
                    _ => ([c0, s0, tip], [c1, s1, tip]),
                };
                segment(sink, a, b, LIGHT_GREEN);
                phi += 2.0;
            }
            t -= 0.05;
        }
    }
    // The axes, in 0.3-long dashes.
    for axis in 0..3 {
        let mut t = 0.0;
        while t < 1.0 - 0.03 {
            let (p, q) = (-5.0 + 10.0 * t, -5.0 + 10.0 * (t + 0.03));
            let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
            a[axis] = p;
            b[axis] = q;
            segment(sink, a, b, LIGHT_GREEN);
            t += 0.03;
        }
    }
}

/// Lines at constant x and y on the plane `z`, over `[x0, x1] x [y0, y1]`
/// (`DrawFloorGrid`).
pub fn floor_grid(sink: &mut impl Sink, (x0, x1): (f64, f64), (y0, y1): (f64, f64), z: f64) {
    let n = GRID_DIVISIONS as f64;
    for i in 0..=GRID_DIVISIONS {
        let i = i as f64;
        let gx = x0 + (x1 - x0) * i / n;
        segment(sink, [gx, y0, z], [gx, y1, z], DARK_GRAY);
        let gy = y0 + (y1 - y0) * i / n;
        segment(sink, [x0, gy, z], [x1, gy, z], DARK_GRAY);
    }
}

/// A function sampled on a square grid: `values[iy * nxv + ix] = f(a + ix dx, a + iy dy)`.
#[derive(Clone, Copy, Debug)]
pub struct Samples<'a> {
    /// The samples, row by row.
    pub values: &'a [f64],
    /// Samples per row.
    pub nxv: usize,
    /// Cells per column (rows of samples minus one).
    pub nyc: usize,
    /// Sample spacing in x.
    pub dx: f64,
    /// Sample spacing in y.
    pub dy: f64,
    /// The domain's lower corner, in both x and y.
    pub a: f64,
}

/// Marching-squares level curves of `s` at `levels` heights evenly spaced
/// strictly between `min` and `max`, drawn on the plane `z`, each coloured by
/// its height along `ramp` (`DrawFloorContours`). `ramp(i)` is the colour at
/// palette level `i` of 64. With the `parallel` feature, levels are traced
/// on all cores and joined in order.
pub fn floor_contours<S: Sink>(
    sink: &mut S,
    s: Samples<'_>,
    levels: usize,
    range: (f64, f64),
    z: f64,
    ramp: impl Fn(usize) -> Rgb + Sync,
) {
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        let parts: Vec<S> = (1..=levels)
            .into_par_iter()
            .map(|l| {
                let mut part = sink.fork();
                contour(&mut part, s, l, levels, range, z, &ramp);
                part
            })
            .collect();
        for part in parts {
            sink.join(part);
        }
    }
    #[cfg(not(feature = "parallel"))]
    for l in 1..=levels {
        contour(sink, s, l, levels, range, z, &ramp);
    }
}

/// Level `l` of [`floor_contours`].
fn contour(
    sink: &mut impl Sink,
    s: Samples<'_>,
    l: usize,
    levels: usize,
    (min, max): (f64, f64),
    z: f64,
    ramp: &impl Fn(usize) -> Rgb,
) {
    let v = s.values;
    let n = (levels + 1) as f64;
    let lf = l as f64;
    let lev = min + (max - min) * lf / n;
    let colour = ramp(shade_level(2.0 * lf / n - 1.0, 64));
    for iy in 0..s.nyc {
        for ix in 0..s.nxv - 1 {
            let (x0, x1) = (s.a + ix as f64 * s.dx, s.a + (ix + 1) as f64 * s.dx);
            let (y0, y1) = (s.a + iy as f64 * s.dy, s.a + (iy + 1) as f64 * s.dy);
            let hx = [x0, x1, x1, x0];
            let hy = [y0, y0, y1, y1];
            let hv = [
                v[iy * s.nxv + ix],
                v[iy * s.nxv + ix + 1],
                v[(iy + 1) * s.nxv + ix + 1],
                v[(iy + 1) * s.nxv + ix],
            ];
            let (mut px, mut py, mut np) = ([0.0; 4], [0.0; 4], 0);
            for e in 0..4 {
                let e2 = (e + 1) % 4;
                if (hv[e] - lev) * (hv[e2] - lev) < 0.0 {
                    let t = (lev - hv[e]) / (hv[e2] - hv[e]);
                    px[np] = hx[e] + (hx[e2] - hx[e]) * t;
                    py[np] = hy[e] + (hy[e2] - hy[e]) * t;
                    np += 1;
                }
            }
            for q in (0..np.saturating_sub(1)).step_by(2) {
                segment(sink, [px[q], py[q], z], [px[q + 1], py[q + 1], z], colour);
            }
        }
    }
}

/// Iso-parametric curves on the surface over `[a, b]²` at each floor-grid
/// division, from bilinear interpolation of `s` (`DrawSurfaceCurves`). Each
/// curve is drawn twice, `eps` above and below the surface, so the copy
/// facing the viewer wins the depth test against the surface's triangles.
pub fn surface_curves(sink: &mut impl Sink, s: Samples<'_>, b: f64, eps: f64) {
    let (v, nxv, nyc, a) = (s.values, s.nxv, s.nyc, s.a);
    for g in 0..=GRID_DIVISIONS {
        let xt = a + (b - a) * g as f64 / GRID_DIVISIONS as f64;
        // x = xt, along y.
        let fx = (xt - a) / s.dx;
        let ix = c::int(fx).clamp(0, nxv as i32 - 2) as usize;
        let t = fx - ix as f64;
        let (mut y0, mut z0) = (a, v[ix] * (1.0 - t) + v[ix + 1] * t);
        for iy in 1..nyc {
            let y1 = a + iy as f64 * s.dy;
            let z1 = v[iy * nxv + ix] * (1.0 - t) + v[iy * nxv + ix + 1] * t;
            segment(sink, [xt, y0, z0 + eps], [xt, y1, z1 + eps], BLACK);
            segment(sink, [xt, y0, z0 - eps], [xt, y1, z1 - eps], BLACK);
            (y0, z0) = (y1, z1);
        }
        // y = xt, along x.
        let fy = (xt - a) / s.dy;
        let iy = c::int(fy).clamp(0, nyc as i32 - 1) as usize;
        let t = fy - iy as f64;
        let (mut x0, mut w0) = (a, v[iy * nxv] * (1.0 - t) + v[(iy + 1) * nxv] * t);
        for jx in 1..nxv {
            let x1 = a + jx as f64 * s.dx;
            let w1 = v[iy * nxv + jx] * (1.0 - t) + v[(iy + 1) * nxv + jx] * t;
            segment(sink, [x0, xt, w0 + eps], [x1, xt, w1 + eps], BLACK);
            segment(sink, [x0, xt, w0 - eps], [x1, xt, w1 - eps], BLACK);
            (x0, w0) = (x1, w1);
        }
    }
}

/// Palette level of `t` in [-1, 1] among `n` levels (`shadeIdx`).
pub(crate) fn shade_level(t: f64, n: i32) -> usize {
    c::int((t / 2.0 + 0.5) * f64::from(n)).clamp(0, n - 1) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Geometry;

    #[test]
    fn axes_have_seven_rings_per_arrowhead() {
        // t = 0.3, 0.25, ..., 0.05 and once more just above 0; 180 segments
        // per ring; 33 dashes per axis. C dumps 3879 axis segments.
        let mut g = Geometry::default();
        axes(&mut g);
        assert_eq!(g.segments.len(), 3 * 7 * 180 + 3 * 33);
        assert!(g.segments.iter().all(|s| s.colour == LIGHT_GREEN));
    }

    #[test]
    fn floor_grid_spans_the_square() {
        let mut g = Geometry::default();
        floor_grid(&mut g, (-5.0, 5.0), (-5.0, 5.0), -2.0);
        assert_eq!(g.segments.len(), 22);
        assert_eq!(g.segments[0].a, [-5.0, -5.0, -2.0]);
        assert_eq!(g.segments[21].b, [5.0, 5.0, -2.0]);
    }

    #[test]
    fn a_plane_has_straight_contours() {
        // f = x on a 3x3 grid over [0, 2]: the level 1 crosses each row's cells once.
        let values = [0.0, 1.0, 2.0, 0.0, 1.0, 2.0, 0.0, 1.0, 2.0];
        let s = Samples {
            values: &values,
            nxv: 3,
            nyc: 2,
            dx: 1.0,
            dy: 1.0,
            a: 0.0,
        };
        let mut g = Geometry::default();
        floor_contours(&mut g, s, 1, (0.0, 2.0), -1.0, |i| i as Rgb);
        // Level 1 runs through the samples themselves: no strict sign change.
        assert!(g.segments.is_empty());
        floor_contours(&mut g, s, 3, (0.0, 2.0), -1.0, |i| i as Rgb);
        // Levels 0.5 and 1.5, one segment per cell row each.
        assert_eq!(g.segments.len(), 4);
        assert_eq!(g.segments[0].a, [0.5, 0.0, -1.0]);
        assert_eq!(g.segments[0].b, [0.5, 1.0, -1.0]);
        assert_eq!(g.segments[0].colour, 16);
    }
}
