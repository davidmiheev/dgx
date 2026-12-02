//! From world space to draw-list commands (step 2.2): near-plane clipping and
//! perspective projection, ported from `rasterTriA`, `ProjectW` and
//! `drawAxisSegs` in `DX.c`.
//!
//! Camera space: x = right, **y = depth**, z = up; `w = camera_pos - y`. A
//! triangle is clipped against `w = near_w` (just in front of the screen
//! plane), fan-triangulated, projected with `(x, z) * focal / w`, mapped to
//! pixels, and given depth `q = 1/w`. A segment is not clipped: it is dropped
//! when either end is not in front of the near plane, and its depths are
//! rounded to `f32` first (they are stored in a `float` array in C).
//!
//! The arithmetic follows C in order and precision, so projecting the
//! dumped geometry reproduces C's commands exactly (`tests/projection.rs`).

use dgx_math::Camera;

use crate::canvas::Rgb;
use crate::draw::{Command, MAX_ATTRS, Shader, Vertex};

/// Distance of the near plane in front of the screen plane (`NEAR_EPS`).
pub const NEAR_EPS: f64 = 0.1;

/// How scene coordinates map to pixels (`mapX`, `mapY` in C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Canvas width in pixels.
    pub width: usize,
    /// Canvas height in pixels.
    pub height: usize,
    /// Scene units per pixel, horizontally (`xc`).
    pub xc: f64,
    /// Scene units per pixel, vertically (`yc`).
    pub yc: f64,
    /// Scene window: left edge.
    pub xmin: f64,
    /// Scene window: right edge.
    pub xmax: f64,
    /// Scene window: bottom edge.
    pub ymin: f64,
    /// Scene window: top edge.
    pub ymax: f64,
}

impl Viewport {
    /// The 3D viewport: `units_per_px` scene units per pixel both ways,
    /// centred on the origin (`SetSize` in C after `xc = yc = INIT_SCALE`).
    pub fn centred(width: usize, height: usize, units_per_px: f64) -> Self {
        let (half_w, half_h) = (
            width as f64 * units_per_px / 2.0,
            height as f64 * units_per_px / 2.0,
        );
        Self {
            width,
            height,
            xc: units_per_px,
            yc: units_per_px,
            xmin: 0.0 - half_w,
            xmax: 0.0 + half_w,
            ymin: 0.0 - half_h,
            ymax: 0.0 + half_h,
        }
    }

    fn map_x(&self, x: f64) -> f64 {
        x / self.xc + self.width as f64 * ((-self.xmin) / (self.xmax - self.xmin))
    }

    fn map_y(&self, y: f64) -> f64 {
        -y / self.yc + self.height as f64 * (self.ymax / (self.ymax - self.ymin))
    }
}

/// Everything projection needs: the camera as plain numbers, and the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    /// World-to-camera rotation `M`, row-major.
    pub rotation: [[f64; 3]; 3],
    /// Eye distance (`cameraPos`).
    pub camera_pos: f64,
    /// Screen distance (`screenPos`).
    pub screen_pos: f64,
    /// Centre of the plotted object.
    pub centre: [f64; 3],
    /// Mapping to pixels.
    pub viewport: Viewport,
}

impl Projection {
    /// The projection of `camera` onto `viewport`.
    pub fn new(camera: &Camera, viewport: Viewport) -> Self {
        Self {
            rotation: camera.rotation_rows(),
            camera_pos: camera.camera_pos(),
            screen_pos: camera.screen_pos(),
            centre: camera.centre().to_array(),
            viewport,
        }
    }

    /// Smallest drawable `w` (`nearW` in C).
    pub fn near_w(&self) -> f64 {
        self.camera_pos - self.screen_pos + NEAR_EPS
    }

    fn focal(&self) -> f64 {
        self.camera_pos - self.screen_pos
    }

    /// `M (p - centre)`, summed in C's order (`MxV`).
    fn camera_space(&self, p: &[f64; 3]) -> [f64; 3] {
        let t = [
            p[0] - self.centre[0],
            p[1] - self.centre[1],
            p[2] - self.centre[2],
        ];
        self.rotation
            .map(|m| m[0] * t[0] + m[1] * t[1] + m[2] * t[2])
    }

    /// Where `p` lands on the canvas, in pixels (`Projection`, then
    /// `invmap`, before C stores it in whole pixels). Unlike [`segment`], a
    /// point behind the near plane is not dropped: C places the axis labels
    /// this way.
    ///
    /// [`segment`]: Self::segment
    pub fn point(&self, p: &[f64; 3]) -> [f64; 2] {
        let t = self.camera_space(p);
        let w = self.camera_pos - t[1];
        let focal = self.focal();
        let vp = &self.viewport;
        [vp.map_x(t[0] * focal / w), vp.map_y(t[2] * focal / w)]
    }

    /// Clip, project and append a triangle (`rasterTriA`): up to two
    /// commands. With `attr_count == 0` it is drawn in `flat`; otherwise its
    /// attributes are carried through the clip and shaded by `shader`.
    pub fn triangle(
        &self,
        v: &[[f64; 3]; 3],
        attrs: &[[f32; MAX_ATTRS]; 3],
        attr_count: usize,
        shader: Shader,
        flat: Rgb,
        out: &mut Vec<Command>,
    ) {
        let na = attr_count.min(MAX_ATTRS);
        let nw = self.near_w();
        let cv = v.map(|p| self.camera_space(&p));
        let w = cv.map(|c| self.camera_pos - c[1]);

        // Clip against w = near_w: at most 4 vertices.
        let (mut px, mut py, mut pw) = ([0.0; 4], [0.0; 4], [0.0; 4]);
        let mut pa = [[0.0f32; MAX_ATTRS]; 4];
        let mut np = 0;
        for i in 0..3 {
            let j = (i + 1) % 3;
            let (fi, fj) = (w[i] - nw, w[j] - nw);
            if fi > 0.0 {
                (px[np], py[np], pw[np]) = (cv[i][0], cv[i][2], w[i]);
                pa[np][..na].copy_from_slice(&attrs[i][..na]);
                np += 1;
            }
            if (fi > 0.0) != (fj > 0.0) {
                let t = fi / (fi - fj);
                px[np] = cv[i][0] + (cv[j][0] - cv[i][0]) * t;
                py[np] = cv[i][2] + (cv[j][2] - cv[i][2]) * t;
                pw[np] = w[i] + (w[j] - w[i]) * t;
                for k in 0..na {
                    // float - float, then in double, then rounded to float.
                    let d = attrs[j][k] - attrs[i][k];
                    pa[np][k] = (f64::from(attrs[i][k]) + f64::from(d) * t) as f32;
                }
                np += 1;
            }
        }
        if np < 3 {
            return;
        }

        let focal = self.focal();
        let vp = &self.viewport;
        let s: [Vertex; 4] = std::array::from_fn(|i| Vertex {
            x: vp.map_x(px[i] * focal / pw[i]),
            y: vp.map_y(py[i] * focal / pw[i]),
            q: 1.0 / pw[i],
        });
        for i in 1..np - 1 {
            let corners = [s[0], s[i], s[i + 1]];
            out.push(if na > 0 {
                let mut a = [[0.0f32; MAX_ATTRS]; 3];
                for (dst, src) in a.iter_mut().zip([0, i, i + 1]) {
                    dst[..na].copy_from_slice(&pa[src][..na]);
                }
                Command::ShadedTri {
                    v: corners,
                    shader,
                    attrs: a,
                    attr_count: na,
                }
            } else {
                Command::Tri {
                    v: corners,
                    colour: flat,
                }
            });
        }
    }

    /// Project and append a segment (`ProjectW` and `drawAxisSegs`), or
    /// nothing when either end is not in front of the near plane.
    pub fn segment(&self, a: &[f64; 3], b: &[f64; 3], colour: Rgb, out: &mut Vec<Command>) {
        let nw = self.near_w();
        let end = |p: &[f64; 3]| {
            let t = self.camera_space(p);
            let w = self.camera_pos - t[1];
            let focal = self.focal();
            // C keeps the depth in a float, or -1 when behind the near plane.
            let q = if w > nw { (1.0 / w) as f32 } else { -1.0 };
            (t[0] * focal / w, t[2] * focal / w, q)
        };
        let ((ax, ay, aq), (bx, by, bq)) = (end(a), end(b));
        if aq < 0.0 || bq < 0.0 {
            return;
        }
        let vp = &self.viewport;
        out.push(Command::Segment {
            a: Vertex {
                x: vp.map_x(ax),
                y: vp.map_y(ay),
                q: f64::from(aq),
            },
            b: Vertex {
                x: vp.map_x(bx),
                y: vp.map_y(by),
                q: f64::from(bq),
            },
            colour,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projection() -> Projection {
        Projection {
            rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            camera_pos: 20.0,
            screen_pos: 10.0,
            centre: [0.0; 3],
            viewport: Viewport {
                width: 800,
                height: 700,
                xc: 0.01,
                yc: 0.01,
                xmin: -4.0,
                xmax: 4.0,
                ymin: -3.5,
                ymax: 3.5,
            },
        }
    }

    fn flat(v: [[f64; 3]; 3]) -> Vec<Command> {
        let mut out = Vec::new();
        projection().triangle(&v, &[[0.0; MAX_ATTRS]; 3], 0, Shader::Phong, 7, &mut out);
        out
    }

    #[test]
    fn maps_the_centre_to_the_middle_of_the_canvas() {
        let mut out = Vec::new();
        projection().segment(&[0.0; 3], &[1.0, 0.0, 2.0], 1, &mut out);
        let Command::Segment { a, b, .. } = out[0] else {
            panic!()
        };
        // The centre is at w = camera_pos = 20: depth 1/20, as an f32.
        assert_eq!((a.x, a.y, a.q), (400.0, 350.0, f64::from(0.05f32)));
        // Scale focal / w = 0.5, then 100 px per unit: (1, 2) -> (+50, -100).
        assert_eq!((b.x, b.y), (450.0, 250.0));
    }

    #[test]
    fn a_point_lands_where_a_segment_end_does() {
        let p = projection();
        assert_eq!(p.point(&[0.0; 3]), [400.0, 350.0]);
        assert_eq!(p.point(&[1.0, 0.0, 2.0]), [450.0, 250.0]);
        // Behind the eye, it is still placed (mirrored), not dropped.
        let behind = p.point(&[1.0, 30.0, 0.0]);
        assert!(behind[0] < 400.0, "{behind:?}");
    }

    #[test]
    fn the_screen_plane_is_behind_the_near_plane() {
        // w = focal exactly: closer than near_w = focal + 0.1, so dropped.
        let mut out = Vec::new();
        projection().segment(&[0.0; 3], &[1.0, 10.0, 2.0], 1, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn clipping_keeps_whole_triangles_and_drops_hidden_ones() {
        // In front: one command, unchanged corners.
        assert_eq!(
            flat([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]).len(),
            1
        );
        // Behind the near plane (y >= screen_pos - eps): nothing.
        assert!(flat([[0.0, 15.0, 0.0], [1.0, 15.0, 0.0], [0.0, 16.0, 1.0]]).is_empty());
    }

    #[test]
    fn clipped_vertices_lie_on_the_near_plane() {
        // One corner behind: a quadrilateral, two commands.
        let out = flat([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 15.0, 1.0]]);
        assert_eq!(out.len(), 2);
        let near_q = 1.0 / projection().near_w();
        for c in &out {
            let Command::Tri { v, .. } = c else { panic!() };
            for vertex in v {
                assert!(
                    vertex.q <= near_q * (1.0 + 1e-12),
                    "q {} beyond the near plane",
                    vertex.q
                );
            }
        }
    }

    #[test]
    fn attributes_are_interpolated_through_the_clip() {
        let mut attrs = [[0.0f32; MAX_ATTRS]; 3];
        attrs[0][0] = 0.0;
        attrs[1][0] = 1.0;
        attrs[2][0] = 2.0;
        let mut out = Vec::new();
        projection().triangle(
            &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 15.0, 1.0]],
            &attrs,
            1,
            Shader::Height,
            0,
            &mut out,
        );
        for c in &out {
            let Command::ShadedTri {
                attrs, attr_count, ..
            } = c
            else {
                panic!()
            };
            assert_eq!(*attr_count, 1);
            assert!(attrs.iter().all(|a| (0.0..=2.0).contains(&a[0])));
        }
    }

    #[test]
    fn a_segment_with_an_end_behind_is_dropped() {
        let mut out = Vec::new();
        projection().segment(&[0.0; 3], &[0.0, 12.0, 0.0], 1, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn from_camera_matches_the_camera() {
        let camera = Camera::initial();
        let p = Projection::new(&camera, projection().viewport);
        let world = [1.0, -2.0, 3.0];
        let expected = camera.to_camera(world.into()).to_array();
        let got = p.camera_space(&world);
        for k in 0..3 {
            assert!((got[k] - expected[k]).abs() < 1e-12);
        }
    }
}
