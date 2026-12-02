//! The camera against the C version (step 1.1 in `docs/STEPS.md`).
//!
//! Each test replays the inputs of `tests/golden/scenes.txt` up to a scene,
//! through the camera calls the C key and mouse handlers make, and compares
//! with that scene's `camera.*` values.
//!
//! Tolerance: C converts degrees with `K = 0.01745329251`, π/180 truncated
//! (relative error about 6e-10), so rotations differ from the port by a few
//! 1e-10. They pass at the default 1e-9 but not at 1e-10. Distances are exact.

use dgx_golden::Golden;
use dgx_math::camera::KEY_STEP_DEG;
use dgx_math::{Axis, Camera};

const ROTATION_TOL: f64 = 1e-9;

fn assert_rotation(scene: &str, golden: &Golden, camera: &Camera) {
    let expected = golden.value("camera.rotation");
    // glam is column-major; the golden is row-major.
    let actual = camera.rotation().transpose().to_cols_array();
    for (i, (&a, &e)) in actual.iter().zip(&expected.data).enumerate() {
        assert!(
            dgx_golden::close(a, e, ROTATION_TOL),
            "{scene}: rotation[{}][{}] = {a}, C has {e}",
            i / 3,
            i % 3
        );
    }
}

fn assert_camera(scene: &str, camera: &Camera) {
    let golden = dgx_golden::load(scene);
    assert_rotation(scene, &golden, camera);

    let distances = golden.value("camera.distances");
    assert_eq!(
        [camera.camera_pos(), camera.screen_pos()],
        [distances.at(0, 0), distances.at(0, 1)],
        "{scene}: distances"
    );
    let centre = golden.value("camera.centre");
    assert_eq!(
        camera.centre().to_array().as_slice(),
        centre.data,
        "{scene}: centre"
    );
}

/// Variant 1 places the camera with `InitCameraPosition(10, 20)` on its first frame.
fn variant_1() -> Camera {
    let mut camera = Camera::initial();
    camera.set_position(10.0, 20.0);
    camera
}

/// `x`, `Right` x10, `y`, `Left` x5, `z`, `Right` x20: `elemRotation` about
/// world axes, +1.7° for `Right` and -1.7° for `Left`.
fn key_rotations(camera: &mut Camera) {
    let step = KEY_STEP_DEG.to_radians();
    for (axis, angle, count) in [
        (Axis::X, step, 10),
        (Axis::Y, -step, 5),
        (Axis::Z, step, 20),
    ] {
        for _ in 0..count {
            camera.rotate_world(axis, angle);
        }
    }
}

/// `drag 1 400 350 60 -24 3`: three motion events of (20, -8) pixels.
fn trackball_drag(camera: &mut Camera) {
    for _ in 0..3 {
        camera.trackball(20.0, -8.0);
    }
}

#[test]
fn start_up_view() {
    assert_camera("3d-0", &Camera::initial());
}

#[test]
fn render_toggles_leave_the_camera_alone() {
    for scene in [
        "3d-1",
        "3d-1-coarse",
        "3d-1-flat",
        "3d-1-height",
        "3d-1-nogrid",
        "3d-1-axes",
    ] {
        assert_camera(scene, &variant_1());
    }
}

#[test]
fn keyboard_rotation_about_world_axes() {
    let mut camera = variant_1();
    key_rotations(&mut camera);
    assert_camera("3d-1-keyrot", &camera);
}

#[test]
fn trackball_drag_about_screen_axes() {
    let mut camera = variant_1();
    key_rotations(&mut camera);
    trackball_drag(&mut camera);
    assert_camera("3d-1-drag", &camera);
}

#[test]
fn distance_and_zoom_inputs() {
    let mut camera = variant_1();
    key_rotations(&mut camera);
    trackball_drag(&mut camera);

    // `drag 3 400 350 0 20 2`: right-drag, ChangeCameraPosition(dy * 0.1) twice.
    camera.change_camera_pos(1.0);
    camera.change_camera_pos(1.0);
    // `scroll up 3`: ChangeCameraPosition(-0.5) per wheel step.
    for _ in 0..3 {
        camera.change_camera_pos(-0.5);
    }
    assert_camera("3d-1-distance", &camera);

    // `key c 3`: in 3D, C and V move the camera (ChangeCameraPosition(∓0.5)),
    // not the screen.
    for _ in 0..3 {
        camera.change_camera_pos(-0.5);
    }
    // `key Up 2` with the camera as the arrow target: ChangeCameraPosition(-0.5).
    camera.change_camera_pos(-0.5);
    camera.change_camera_pos(-0.5);
    // `key f`, `key Down 1`: the screen is the target, ChangeScreenPosition(+0.5).
    camera.change_screen_pos(0.5);
    assert_camera("3d-1-zoom", &camera);
}

#[test]
fn mode_switch_resets_the_rotation() {
    // `key Control_L 2` goes to 2D and back, which calls InitialPosition().
    // Variant 2 then places the camera from its own extent, which needs the
    // tube tessellation (Phase 4), so only the rotation is checked here.
    let golden = dgx_golden::load("3d-2");
    assert_rotation("3d-2", &golden, &Camera::initial());
}
