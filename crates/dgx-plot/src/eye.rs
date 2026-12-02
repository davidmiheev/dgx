//! The view and light directions in world space (`VectorSight` and
//! `VectorLight` in `DX.c`), which shading attributes and flat colours use.

use dgx_math::Camera;
use dgx_math::c::{self, Mat3, Vec3};
use dgx_render::{PALETTE_LEN, Rgb};

use crate::overlay::shade_level;

/// What the plots need of the camera and the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    /// World direction of the camera's depth axis (`view`): `M⁻¹ (0, 1, 0)`.
    pub view: Vec3,
    /// Unit light direction in world space (`light`).
    pub light: Vec3,
    /// Eye distance (`cameraPos`).
    pub camera_pos: f64,
    /// Centre of the plotted object.
    pub centre: Vec3,
}

impl Eye {
    /// The eye of a camera with rotation `rotation` (row-major), with the
    /// light at `light_deg` degrees in the camera's x-z plane, as C computes
    /// both. C takes them back to world space with `InvMatrix`, not the
    /// transpose, and so does this.
    pub fn new(rotation: &Mat3, camera_pos: f64, centre: Vec3, light_deg: i32) -> Self {
        let deg = c::DEG * f64::from(light_deg);
        let inverse = c::invert(rotation).unwrap_or_else(|| {
            // Unreachable for rotations; C would leave its result half-made.
            std::array::from_fn(|i| std::array::from_fn(|j| rotation[j][i]))
        });
        let light = c::normalize([5.0 * deg.cos(), 0.0, 5.0 * deg.sin()]);
        Self {
            view: c::mul_vec(&inverse, [0.0, 1.0, 0.0]),
            light: c::mul_vec(&inverse, light),
            camera_pos,
            centre,
        }
    }

    /// The eye of `camera`.
    pub fn of(camera: &Camera, light_deg: i32) -> Self {
        Self::new(
            &camera.rotation_rows(),
            camera.camera_pos(),
            camera.centre().to_array(),
            light_deg,
        )
    }

    /// The light as the per-pixel shader reads it (`lightf`).
    pub fn light_f32(&self) -> [f32; 3] {
        self.light.map(|x| x as f32)
    }

    /// The vector from `p` towards the eye, unnormalized:
    /// `cameraPos * view - p + centre`.
    pub fn to_eye(&self, p: Vec3) -> Vec3 {
        std::array::from_fn(|k| self.camera_pos * self.view[k] - p[k] + self.centre[k])
    }

    /// The colour of a face lit by the light, from `palette` (`flatShade`):
    /// the face normal turned towards `to_eye` (a unit vector), then its
    /// diffuse and specular levels.
    pub(crate) fn flat_lit(
        &self,
        t: &[Vec3; 3],
        to_eye: Vec3,
        palette: &[Rgb; PALETTE_LEN],
    ) -> Rgb {
        let e1 = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let e2 = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let mut n = c::normalize(c::cross(e1, e2));
        if c::dot(n, to_eye) < 0.0 {
            n = n.map(|x| -x);
        }
        let (r, n) = c::reflect(self.light, n);
        palette[shade_level(c::dot(n, self.light), 64) * 32 + shade_level(c::dot(r, to_eye), 32)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_camera_looks_along_y_with_the_light_on_x() {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let eye = Eye::new(&id, 30.0, [0.0; 3], 0);
        assert_eq!(eye.view, [0.0, 1.0, 0.0]);
        assert_eq!(eye.light, [1.0, 0.0, 0.0]);
        assert_eq!(eye.to_eye([1.0, 2.0, 3.0]), [-1.0, 28.0, -3.0]);
        let up = Eye::new(&id, 30.0, [0.0; 3], 90);
        // C's degree factor is π/180 truncated: 90° is off by about 1e-9.
        assert!((up.light[2] - 1.0).abs() < 1e-12 && up.light[0].abs() < 1e-8);
    }
}
