//! The tube along the curve `(cx, cy, cz)(t)` of 3D variant 2, ported from
//! `ParametricCurve3D` in `DX.c`.
//!
//! [`Tube::sample`] walks the curve once per geometry epoch (C's `rings`
//! cache): at each of [`RINGS`] + 1 points it takes the tangent by central
//! differences (one-sided where a neighbour is not finite: a domain edge),
//! carries a normal along by parallel transport, so the tube does not twist,
//! and puts a ring of [`SIDES`] vertices around the point. [`Tube::draw`]
//! joins the rings into triangles for the current camera, every frame, and
//! culls those facing away from the eye.
//!
//! Where the curve is not finite (`sqrt(t - 5)` before 5, say), the rings are
//! not either, and the projection drops their triangles: the tube has a gap.
//! The arithmetic follows C, so the output matches C's dumped geometry
//! exactly (`tests/golden_tube.rs`), quirks included: a single NaN on the
//! curve makes the winding sum NaN, and then the culling keeps the faces it
//! would otherwise drop (the inside of the tube).

use dgx_math::c::{self, Vec3};
use dgx_render::{MAX_ATTRS, PALETTE_LEN, Rgb, Shader};

use crate::eye::Eye;
use crate::overlay;
use crate::scene::{Sink, Triangle};
use crate::surface::Style;

/// Segments along the curve (`NT`): rings are `RINGS + 1`.
pub const RINGS: usize = 400;

/// Vertices per ring (`TUBE_NR`).
pub const SIDES: usize = 10;

/// The parameter range C draws: `t` in `[0, 10π]`, with C's `PI`.
pub const RANGE: (f64, f64) = (0.0, 10.0 * c::PI);

/// Steps of the scan for the curve's extent in y.
const Y_STEPS: f64 = 2000.0;

/// Rings per parallel task.
#[cfg(feature = "parallel")]
const RINGS_PER_TASK: usize = 25;

/// The tube's geometry: the cache C keeps per epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct Tube {
    /// The rings, along the curve (`rings`).
    rings: Vec<[Vec3; SIDES]>,
    /// The curve point at the centre of each ring (`ringsC`).
    centres: Vec<Vec3>,
    /// Tube radius.
    radius: f64,
    /// The curve's extent in y, largest first.
    y_range: (f64, f64),
    /// The rings' bounds in x and y, and their lowest z.
    x_bounds: (f64, f64),
    y_bounds: (f64, f64),
    z_min: f64,
    /// Whether the triangles wind with outward normals (`svs > 0`).
    outward: bool,
}

/// The largest and smallest of `cy` over `[t0, t1)`, scanned in 2000 steps
/// (`nearY`, `farY`). Without a usable range (NaN at `t0`, a constant `cy`)
/// it is `(5, -5)`. The camera is placed from it.
pub fn y_range(cy: impl Fn(f64) -> f64, (t0, t1): (f64, f64)) -> (f64, f64) {
    let first = cy(t0);
    let (mut near, mut far) = (first, first);
    let mut t = t0;
    while t < t1 {
        let y = cy(t);
        if y > near {
            near = y;
        }
        if y < far {
            far = y;
        }
        t += (t1 - t0) / Y_STEPS;
    }
    if near > far { (near, far) } else { (5.0, -5.0) }
}

/// The curve point at `t` and the unit tangent there (`tubeTangent`), from
/// differences `h` either side of `t`, falling back to `t` itself where a
/// side is not finite. A zero or NaN tangent becomes `(1, 0, 0)`.
fn tangent(curve: &impl Fn(usize, f64) -> f64, t: f64, h: f64) -> (Vec3, Vec3) {
    let p: Vec3 = std::array::from_fn(|k| curve(k, t));
    let d: Vec3 = std::array::from_fn(|k| {
        let (minus, plus) = (curve(k, t - h), curve(k, t + h));
        let minus = if minus.is_finite() { minus } else { p[k] };
        let plus = if plus.is_finite() { plus } else { p[k] };
        plus - minus
    });
    let d = if c::dot(d, d) > 1e-18 {
        d
    } else {
        [1.0, 0.0, 0.0]
    };
    (p, c::normalize(d))
}

/// `v` turned by the rotation taking unit tangent `a` to unit tangent `b`
/// (`transportFrame`, Rodrigues' formula); unchanged if either is not finite
/// or they are parallel.
fn transport(a: Vec3, b: Vec3, v: Vec3) -> Vec3 {
    if !a.iter().chain(&b).all(|x| x.is_finite()) {
        return v;
    }
    let axis = c::cross(a, b);
    let s2 = c::dot(axis, axis);
    if s2 < 1e-18 {
        return v;
    }
    let (sn, cs) = (s2.sqrt(), c::dot(a, b));
    let axis = axis.map(|x| (1.0 / sn) * x);
    let cr = c::cross(axis, v);
    let d = c::dot(axis, v);
    std::array::from_fn(|k| v[k] * cs + cr[k] * sn + axis[k] * d * (1.0 - cs))
}

/// A ring of radius `r` around `p` in the plane of `n1` and `n2`
/// (`tubeRingAt`).
fn ring(p: Vec3, n1: Vec3, n2: Vec3, r: f64) -> [Vec3; SIDES] {
    std::array::from_fn(|j| {
        let angle = 2.0 * c::PI * j as f64 / SIDES as f64;
        let (cs, sn) = (angle.cos(), angle.sin());
        std::array::from_fn(|k| p[k] + r * (cs * n1[k] + sn * n2[k]))
    })
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Tube {
    /// Sample the curve over `(t0, t1)`; `curve(k, t)` is its `k`-th
    /// coordinate at `t`.
    pub fn sample(curve: impl Fn(usize, f64) -> f64, (t0, t1): (f64, f64)) -> Self {
        let dt = (t1 - t0) / RINGS as f64;
        let h = dt * 0.5;
        let y_range = y_range(|t| curve(1, t), (t0, t1));
        let radius = (y_range.0 - y_range.1) / 40.0;
        let radius = if radius < 0.05 { 0.05 } else { radius };

        // The first frame: a normal across the tangent and the y axis (the x
        // axis if they are parallel), and the binormal.
        let (p, mut prev) = tangent(&curve, t0, h);
        let mut n1 = c::cross(prev, [0.0, 1.0, 0.0]);
        if c::dot(n1, n1) < 1e-12 {
            n1 = c::cross(prev, [1.0, 0.0, 0.0]);
        }
        n1 = c::normalize(n1);
        let n2 = c::normalize(c::cross(prev, n1));
        let mut rings = Vec::with_capacity(RINGS + 1);
        let mut centres = Vec::with_capacity(RINGS + 1);
        rings.push(ring(p, n1, n2, radius));
        centres.push(p);
        for i in 1..=RINGS {
            let (p, t) = tangent(&curve, t0 + i as f64 * dt, h);
            n1 = c::normalize(transport(prev, t, n1));
            let n2 = c::normalize(c::cross(t, n1));
            rings.push(ring(p, n1, n2, radius));
            centres.push(p);
            prev = t;
        }

        // Centroid and bounds, with C's comparisons: NaN vertices are
        // skipped unless the very first is NaN.
        let first = rings[0][0];
        let (mut x_bounds, mut y_bounds, mut z_min) =
            ((first[0], first[0]), (first[1], first[1]), first[2]);
        let mut centroid = [0.0; 3];
        for v in rings.iter().flatten() {
            centroid = std::array::from_fn(|k| centroid[k] + v[k]);
            if v[0] < x_bounds.0 {
                x_bounds.0 = v[0];
            }
            if v[0] > x_bounds.1 {
                x_bounds.1 = v[0];
            }
            if v[1] < y_bounds.0 {
                y_bounds.0 = v[1];
            }
            if v[1] > y_bounds.1 {
                y_bounds.1 = v[1];
            }
            if v[2] < z_min {
                z_min = v[2];
            }
        }
        let scale = 1.0 / ((RINGS + 1) * SIDES) as f64;
        let centroid = centroid.map(|x| scale * x);

        // Signed volume of the triangles about the centroid: its sign says
        // which way they wind.
        let mut volume = 0.0;
        for i in 1..=RINGS {
            for j in 0..SIDES {
                let jn = (j + 1) % SIDES;
                let (a, d) = (rings[i - 1][j], rings[i - 1][jn]);
                let (b, cc) = (rings[i][j], rings[i][jn]);
                for [p0, p1, p2] in [[a, d, b], [b, d, cc]] {
                    let cr = c::cross(sub(p1, centroid), sub(p2, centroid));
                    volume += c::dot(sub(p0, centroid), cr);
                }
            }
        }

        Self {
            rings,
            centres,
            radius,
            y_range,
            x_bounds,
            y_bounds,
            z_min,
            outward: volume > 0.0,
        }
    }

    /// The curve's extent in y, largest first (see [`y_range`]).
    pub fn y_range(&self) -> (f64, f64) {
        self.y_range
    }

    /// Tube radius: a fortieth of the extent in y, at least 0.05.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Height of the floor grid: two radii below the lowest vertex.
    pub fn floor(&self) -> f64 {
        self.z_min - 2.0 * self.radius
    }

    /// Emit the tube and its overlays for `eye` into `sink`, in C's order:
    /// axes, floor grid under the tube, then the triangles ring by ring.
    /// `palette` is the frame's shading palette. The tube is always lit:
    /// `style.lit` does not apply.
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
        let rings: Vec<usize> = (stride..=RINGS).step_by(stride).collect();
        let sections = Sections {
            tube: self,
            phong: style.phong,
            eye,
            palette,
            stride,
        };
        #[cfg(feature = "parallel")]
        {
            use rayon::prelude::*;
            let parts: Vec<S> = rings
                .par_chunks(RINGS_PER_TASK)
                .map(|chunk| {
                    let mut part = sink.fork();
                    for &i in chunk {
                        sections.section(i, &mut part);
                    }
                    part
                })
                .collect();
            for part in parts {
                sink.join(part);
            }
        }
        #[cfg(not(feature = "parallel"))]
        for &i in &rings {
            sections.section(i, sink);
        }
    }
}

/// One frame's triangles.
struct Sections<'a> {
    tube: &'a Tube,
    phong: bool,
    eye: &'a Eye,
    palette: &'a [Rgb; PALETTE_LEN],
    stride: usize,
}

impl Sections<'_> {
    /// The section between rings `i - stride` and `i`: two triangles per
    /// side, those facing the eye.
    fn section(&self, i: usize, sink: &mut impl Sink) {
        let tube = self.tube;
        let back = i - self.stride;
        let (rear, front) = (&tube.rings[back], &tube.rings[i]);
        for j in 0..SIDES {
            let jn = (j + 1) % SIDES;
            let (a, d, b, cc) = (rear[j], rear[jn], front[j], front[jn]);
            // Corners with the ring each lies on.
            for [(v0, r0), (v1, r1), (v2, r2)] in
                [[(a, back), (d, back), (b, i)], [(b, i), (d, back), (cc, i)]]
            {
                let v = [v0, v1, v2];
                let normal = c::cross(sub(v1, v0), sub(v2, v0));
                let to_eye = c::normalize(self.eye.to_eye(v0));
                if tube.outward == (c::dot(to_eye, normal) < 0.0) {
                    continue;
                }
                let attr = |p: Vec3, r: usize| {
                    let radial = sub(p, tube.centres[r]);
                    let e = self.eye.to_eye(p);
                    let mut at = [0.0f32; MAX_ATTRS];
                    for k in 0..3 {
                        at[k] = radial[k] as f32;
                        at[k + 3] = e[k] as f32;
                    }
                    at
                };
                sink.triangle(&Triangle {
                    v,
                    attrs: [attr(v0, r0), attr(v1, r1), attr(v2, r2)],
                    attr_count: if self.phong { 6 } else { 0 },
                    shader: Shader::Phong,
                    flat: if self.phong {
                        0 // unused
                    } else {
                        self.eye.flat_lit(&v, to_eye, self.palette)
                    },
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

    /// C's default curve: `20 cos²t, 5 sin t, 10 sin 2t`.
    fn default_curve(k: usize, t: f64) -> f64 {
        match k {
            0 => 20.0 * t.cos().powi(2),
            1 => 5.0 * t.sin(),
            _ => 10.0 * (2.0 * t).sin(),
        }
    }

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

    fn draw(tube: &Tube, style: &Style) -> Geometry {
        let mut g = Geometry::default();
        tube.draw(style, &eye(), &[0; PALETTE_LEN], &mut g);
        g
    }

    #[test]
    fn rings_are_round_and_across_the_curve() {
        let tube = Tube::sample(default_curve, RANGE);
        assert_eq!(tube.rings.len(), RINGS + 1);
        assert_eq!(tube.y_range(), (5.0, -5.0));
        assert_eq!(tube.radius(), 0.25);
        let dt = (RANGE.1 - RANGE.0) / RINGS as f64;
        for i in [0, 1, 200, RINGS] {
            let (centre, along) = tangent(&default_curve, RANGE.0 + i as f64 * dt, dt * 0.5);
            assert_eq!(centre, tube.centres[i]);
            for v in tube.rings[i] {
                let radial = sub(v, centre);
                assert!((c::dot(radial, radial).sqrt() - 0.25).abs() < 1e-12);
                assert!(c::dot(radial, along).abs() < 1e-12, "ring {i}");
            }
        }
    }

    #[test]
    fn transport_keeps_the_normal_across_the_tangent() {
        let a = c::normalize([1.0, 0.0, 0.0]);
        let b = c::normalize([1.0, 1.0, 0.0]);
        let v = transport(a, b, [0.0, 1.0, 0.0]);
        assert!(c::dot(v, b).abs() < 1e-15);
        assert!((c::dot(v, v) - 1.0).abs() < 1e-15);
        // Parallel or non-finite tangents leave it.
        assert_eq!(transport(a, a, [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
        assert_eq!(
            transport(a, [f64::NAN; 3], [0.0, 0.0, 1.0]),
            [0.0, 0.0, 1.0]
        );
    }

    #[test]
    fn one_sided_differences_at_a_domain_edge() {
        // sqrt(t) has no left neighbour at 0: the tangent there comes from
        // f(h) - f(0), not NaN.
        let curve = |k: usize, t: f64| if k == 0 { t.sqrt() } else { t };
        let (p, d) = tangent(&curve, 0.0, 0.01);
        assert_eq!(p, [0.0; 3]);
        assert!(d.iter().all(|x| x.is_finite()));
        // x one-sided, y and z central.
        assert_eq!(d, c::normalize([0.01f64.sqrt(), 0.02, 0.02]));
        // A constant curve has a zero tangent: (1, 0, 0) instead.
        assert_eq!(tangent(&|_, _| 1.0, 3.0, 0.01).1, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn about_half_the_faces_face_the_eye() {
        let tube = Tube::sample(default_curve, RANGE);
        let all = 2 * SIDES * RINGS;
        let full = draw(&tube, &style(Quality::Full, true));
        let n = full.triangles.len();
        assert!(n > all / 3 && n < 2 * all / 3, "{n} of {all}");
        assert!(full.segments.is_empty());
        assert!(full.triangles.iter().all(|t| t.attr_count == 6));
        let coarse = draw(&tube, &style(Quality::Coarse, false));
        let m = coarse.triangles.len();
        assert!(m > n / 3 && m < 2 * n / 3, "{m} of {n}");
        assert!(coarse.triangles.iter().all(|t| t.attr_count == 0));
    }

    #[test]
    fn nan_spans_leave_gaps_not_garbage() {
        // x = sqrt(t - 5): no curve before t = 5.
        let curve = |k: usize, t: f64| match k {
            0 => (t - 5.0).sqrt(),
            _ => default_curve(k, t),
        };
        let tube = Tube::sample(curve, RANGE);
        let finite = |r: &[Vec3; SIDES]| r.iter().flatten().all(|x| x.is_finite());
        let first = tube.rings.iter().position(finite).unwrap();
        // Only x is NaN there; y and z are not.
        assert!(
            tube.rings[..first]
                .iter()
                .flatten()
                .all(|v| v[0].is_nan() && v[1].is_finite())
        );
        assert!(tube.rings[first..].iter().all(finite));
        // 5 / (10π / 400) = 63.66: the first finite ring is 64.
        assert_eq!(first, 64);
        // The finite part still has round rings across the curve.
        let i = first + 10;
        for v in tube.rings[i] {
            let radial = sub(v, tube.centres[i]);
            assert!((c::dot(radial, radial).sqrt() - tube.radius()).abs() < 1e-12);
        }
        // C's quirk: the winding sum is NaN, so the culling flips.
        assert!(!tube.outward);
        let g = draw(&tube, &style(Quality::Full, true));
        assert!(!g.triangles.is_empty());
    }

    #[test]
    fn extent_in_y_falls_back_without_a_range() {
        assert_eq!(y_range(|_| 3.0, RANGE), (5.0, -5.0));
        assert_eq!(y_range(|_| f64::NAN, RANGE), (5.0, -5.0));
        // A NaN at the start poisons the scan, as in C.
        assert_eq!(
            y_range(|t| if t == 0.0 { f64::NAN } else { t }, RANGE),
            (5.0, -5.0)
        );
        let (near, far) = y_range(|t| t, (0.0, 1.0));
        assert_eq!(far, 0.0);
        assert!(near < 1.0 && near > 0.999);
    }

    #[test]
    fn the_floor_grid_goes_under_the_tube() {
        let tube = Tube::sample(default_curve, RANGE);
        let mut s = style(Quality::Full, true);
        s.grid = true;
        let g = draw(&tube, &s);
        assert_eq!(g.segments.len(), 2 * (overlay::GRID_DIVISIONS + 1));
        let z = g.segments[0].a[2];
        assert_eq!(z, tube.floor());
        assert!(z < -10.0 - 0.25);
    }
}
