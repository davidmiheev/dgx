//! Perspective camera, ported from `DX.c`.
//!
//! Camera space: x = screen right, **y = depth**, z = screen vertical. A world
//! point `p` maps to `t = M (p - centre)` and `w = camera_pos - t.y`, and its
//! scene coordinates are `(t.x, t.z) * (camera_pos - screen_pos) / w`. A 3x3
//! rotation and a divide are all the C version uses; no 4x4 matrices.
//!
//! Unlike C, the rotation is re-orthonormalized after every update, so it does
//! not drift over many mouse drags.

use glam::{DMat3, DVec2, DVec3};

/// Angle of one keyboard rotation step, in degrees (`DPHI` in `DX.c`).
pub const KEY_STEP_DEG: f64 = 1.7;

/// Rotation per pixel of mouse drag, in radians (`RotateDrag` in `DX.c`).
pub const DRAG_RAD_PER_PX: f64 = 0.005;

/// Distance of the near plane in front of the screen plane (`NEAR_EPS` in `DX.c`).
pub const NEAR_EPS: f64 = 0.1;

/// A coordinate axis, of world space or of camera space depending on the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// The x axis.
    X,
    /// The y axis.
    Y,
    /// The z axis.
    Z,
}

/// A point after projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projected {
    /// Scene coordinates, before the viewport mapping to pixels.
    pub xy: DVec2,
    /// Camera-space depth. The point is drawable only if `w >= Camera::near_w()`.
    pub w: f64,
}

/// The 3D view: a rotation, the camera and screen distances, and the centre of
/// the plotted object.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    rotation: DMat3,
    camera_pos: f64,
    screen_pos: f64,
    centre: DVec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self::initial()
    }
}

impl Camera {
    /// A camera with the identity rotation, centred on the origin.
    pub fn new(camera_pos: f64, screen_pos: f64) -> Self {
        Self {
            rotation: DMat3::IDENTITY,
            camera_pos,
            screen_pos,
            centre: DVec3::ZERO,
        }
    }

    /// The start-up view of `InitialPosition()` in `DX.c`: 35° about world X,
    /// then -45° about world Z, with the initial distances of the C globals.
    pub fn initial() -> Self {
        let mut camera = Self::new(20.0, 10.0);
        camera.rotate_world(Axis::X, 35f64.to_radians());
        camera.rotate_world(Axis::Z, -(45f64.to_radians()));
        camera
    }

    /// The rotation `M` from world to camera space.
    pub fn rotation(&self) -> DMat3 {
        self.rotation
    }

    /// Distance of the eye (`cameraPos` in C).
    pub fn camera_pos(&self) -> f64 {
        self.camera_pos
    }

    /// Distance of the projection screen (`screenPos` in C).
    pub fn screen_pos(&self) -> f64 {
        self.screen_pos
    }

    /// The point the view is centred on.
    pub fn centre(&self) -> DVec3 {
        self.centre
    }

    /// Centre the view on `centre` (`SetCentre` in C).
    pub fn set_centre(&mut self, centre: DVec3) {
        self.centre = centre;
    }

    /// Place the screen at `pos` and the eye `focus` behind it
    /// (`InitCameraPosition` in C). A focus that is not positive, or is NaN,
    /// becomes 2 so a degenerate plot cannot collapse the projection.
    pub fn set_position(&mut self, pos: f64, focus: f64) {
        let focus = if focus > 0.0 { focus } else { 2.0 };
        self.camera_pos = pos + focus;
        self.screen_pos = pos;
    }

    /// Move the screen only: zoom (`ChangeScreenPosition` in C).
    pub fn change_screen_pos(&mut self, delta: f64) {
        self.screen_pos += delta;
    }

    /// Move eye and screen together: camera distance (`ChangeCameraPosition` in C).
    pub fn change_camera_pos(&mut self, delta: f64) {
        self.camera_pos += delta;
        self.screen_pos += delta;
    }

    /// Rotate about a **world** axis, `M = M * N` (`elemRotation` in C, keyboard).
    pub fn rotate_world(&mut self, axis: Axis, angle: f64) {
        self.rotation *= c_rotation(axis, angle);
        self.orthonormalize();
    }

    /// Rotate about a **camera** axis, `M = N * M` (`camRotation` in C).
    pub fn rotate_screen(&mut self, axis: Axis, angle: f64) {
        self.rotation = c_rotation(axis, angle) * self.rotation;
        self.orthonormalize();
    }

    /// Trackball drag by `(dx, dy)` pixels (`RotateDrag` in C): vertical drag
    /// about the screen-right axis, horizontal drag about the screen-vertical axis.
    pub fn drag(&mut self, dx: f64, dy: f64) {
        self.rotate_screen(Axis::X, dy * DRAG_RAD_PER_PX);
        self.rotate_screen(Axis::Z, -dx * DRAG_RAD_PER_PX);
    }

    /// Distance from the eye to the screen, the scale of the perspective divide.
    pub fn focal(&self) -> f64 {
        self.camera_pos - self.screen_pos
    }

    /// Smallest drawable `w`: triangles are clipped against it (`nearW` in C).
    pub fn near_w(&self) -> f64 {
        self.focal() + NEAR_EPS
    }

    /// World point to camera space.
    pub fn to_camera(&self, p: DVec3) -> DVec3 {
        self.rotation * (p - self.centre)
    }

    /// World point to scene coordinates and depth (`ProjectW` in C). The
    /// result is meaningless for `w <= 0`; clip against [`Camera::near_w`] first.
    pub fn project(&self, p: DVec3) -> Projected {
        let t = self.to_camera(p);
        let w = self.camera_pos - t.y;
        Projected {
            xy: DVec2::new(t.x, t.z) * (self.focal() / w),
            w,
        }
    }

    /// Gram-Schmidt on the columns; keeps the rotation proper (det = +1).
    fn orthonormalize(&mut self) {
        let x = self.rotation.x_axis.normalize();
        let y = (self.rotation.y_axis - x * x.dot(self.rotation.y_axis)).normalize();
        self.rotation = DMat3::from_cols(x, y, x.cross(y));
    }
}

/// An elementary rotation built exactly as `elemRotation` (with `mode = 1`) and
/// `camRotation` build it in C: for the coordinate plane `(i, j)`, `i < j`,
/// `N[i][i] = N[j][j] = cos`, `N[i][j] = sin`, `N[j][i] = -sin` (row-major).
fn c_rotation(axis: Axis, angle: f64) -> DMat3 {
    let (sin, cos) = angle.sin_cos();
    let (i, j) = match axis {
        Axis::X => (1, 2),
        Axis::Y => (0, 2),
        Axis::Z => (0, 1),
    };
    let mut rows = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    rows[i][i] = cos;
    rows[j][j] = cos;
    rows[i][j] = sin;
    rows[j][i] = -sin;
    // glam takes columns; transposing turns the C rows into rows.
    DMat3::from_cols_array_2d(&rows).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-12;

    fn assert_mat_eq(a: DMat3, b: DMat3, eps: f64) {
        assert!(a.abs_diff_eq(b, eps), "\n{a}\n!=\n{b}");
    }

    fn assert_orthonormal(m: DMat3, eps: f64) {
        assert_mat_eq(m.transpose() * m, DMat3::IDENTITY, eps);
        assert!(
            (m.determinant() - 1.0).abs() < eps,
            "det = {}",
            m.determinant()
        );
    }

    #[test]
    fn c_rotation_sign_convention() {
        // The C matrices rotate by -angle about X and Z but by +angle about Y in
        // the usual right-handed convention. Pin that down: it decides which way
        // every key and drag turns the plot.
        let a = 0.3;
        assert_mat_eq(c_rotation(Axis::X, a), DMat3::from_rotation_x(-a), EPS);
        assert_mat_eq(c_rotation(Axis::Y, a), DMat3::from_rotation_y(a), EPS);
        assert_mat_eq(c_rotation(Axis::Z, a), DMat3::from_rotation_z(-a), EPS);
    }

    #[test]
    fn world_rotation_keeps_world_axis_fixed_in_camera_space() {
        let mut camera = Camera::initial();
        let before = camera.to_camera(DVec3::Z);
        camera.rotate_world(Axis::Z, 0.7);
        assert!(camera.to_camera(DVec3::Z).abs_diff_eq(before, EPS));
    }

    #[test]
    fn screen_rotation_keeps_camera_axis_fixed() {
        let mut camera = Camera::initial();
        let p = DVec3::new(1.0, 2.0, 3.0);
        let before = camera.to_camera(p);
        camera.rotate_screen(Axis::Z, 0.7);
        assert!((camera.to_camera(p).z - before.z).abs() < EPS);
    }

    #[test]
    fn rotations_stay_orthonormal_after_many_drags() {
        let mut camera = Camera::initial();
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 2001) as f64 - 1000.0
        };
        for _ in 0..10_000 {
            camera.drag(next(), next());
            camera.rotate_world(Axis::Y, next() * 1e-3);
        }
        assert_orthonormal(camera.rotation(), 1e-12);
    }

    #[test]
    fn rotation_and_its_inverse_cancel() {
        let mut camera = Camera::initial();
        let start = camera.rotation();
        camera.rotate_world(Axis::X, 1.1);
        camera.rotate_world(Axis::X, -1.1);
        assert_mat_eq(camera.rotation(), start, EPS);
    }

    #[test]
    fn projection_scales_by_focal_over_depth() {
        let camera = Camera::new(20.0, 10.0);
        // On the screen plane (w = focal) the scale is 1.
        let on_screen = camera.project(DVec3::new(1.0, 10.0, 2.0));
        assert_eq!(on_screen.w, 10.0);
        assert!(on_screen.xy.abs_diff_eq(DVec2::new(1.0, 2.0), EPS));
        // At the centre plane (w = camera_pos) the scale is focal / camera_pos.
        let at_centre = camera.project(DVec3::new(1.0, 0.0, 2.0));
        assert_eq!(at_centre.w, 20.0);
        assert!(at_centre.xy.abs_diff_eq(DVec2::new(0.5, 1.0), EPS));
    }

    #[test]
    fn centre_projects_to_origin() {
        let mut camera = Camera::initial();
        camera.set_centre(DVec3::new(3.0, -1.0, 2.0));
        let p = camera.project(camera.centre());
        assert!(p.xy.abs_diff_eq(DVec2::ZERO, EPS));
        assert_eq!(p.w, camera.camera_pos());
    }

    #[test]
    fn degenerate_focus_falls_back_to_two() {
        let mut camera = Camera::initial();
        for focus in [0.0, -1.0, f64::NAN] {
            camera.set_position(5.0, focus);
            assert_eq!(camera.screen_pos(), 5.0);
            assert_eq!(camera.focal(), 2.0);
        }
    }

    #[test]
    fn distance_keeps_focal_and_zoom_changes_it() {
        let mut camera = Camera::new(20.0, 10.0);
        camera.change_camera_pos(3.0);
        assert_eq!(camera.focal(), 10.0);
        camera.change_screen_pos(1.0);
        assert_eq!(camera.focal(), 9.0);
        assert_eq!(camera.near_w(), 9.0 + NEAR_EPS);
    }
}
