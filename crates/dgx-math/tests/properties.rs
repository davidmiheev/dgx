//! Property tests (step 1.6 in `docs/STEPS.md`): camera rotations and
//! interpolation under random input.

use dgx_math::interp::Piecewise;
use dgx_math::{Axis, Camera, DMat3, DVec2, DVec3};
use proptest::prelude::*;
use std::f64::consts::PI;

#[derive(Clone, Debug)]
enum Move {
    World(Axis, f64),
    Screen(Axis, f64),
    Drag(f64, f64),
    Turntable(f64, f64),
    Distance(f64),
    Zoom(f64),
}

fn axis() -> impl Strategy<Value = Axis> {
    prop_oneof![Just(Axis::X), Just(Axis::Y), Just(Axis::Z)]
}

fn a_move() -> impl Strategy<Value = Move> {
    prop_oneof![
        (axis(), -PI..PI).prop_map(|(a, t)| Move::World(a, t)),
        (axis(), -PI..PI).prop_map(|(a, t)| Move::Screen(a, t)),
        (-500.0..500.0, -500.0..500.0).prop_map(|(x, y)| Move::Drag(x, y)),
        (-500.0..500.0, -500.0..500.0).prop_map(|(x, y)| Move::Turntable(x, y)),
        (-1.0..1.0).prop_map(Move::Distance),
        (-1.0..1.0).prop_map(Move::Zoom),
    ]
}

/// A camera after a random history of inputs.
fn camera() -> impl Strategy<Value = Camera> {
    (prop::collection::vec(a_move(), 0..400), vec3()).prop_map(|(moves, centre)| {
        let mut camera = Camera::initial();
        camera.set_centre(centre);
        for m in moves {
            match m {
                Move::World(a, t) => camera.rotate_world(a, t),
                Move::Screen(a, t) => camera.rotate_screen(a, t),
                Move::Drag(x, y) => camera.trackball(x, y),
                Move::Turntable(x, y) => camera.turntable(x, y),
                Move::Distance(d) => camera.change_camera_pos(d),
                Move::Zoom(d) => camera.change_screen_pos(d),
            }
        }
        camera
    })
}

fn vec3() -> impl Strategy<Value = DVec3> {
    (-100.0..100.0, -100.0..100.0, -100.0..100.0).prop_map(|(x, y, z)| DVec3::new(x, y, z))
}

fn assert_orthonormal(m: DMat3) {
    assert!(
        (m.transpose() * m).abs_diff_eq(DMat3::IDENTITY, 1e-12),
        "{m}"
    );
    assert!(
        (m.determinant() - 1.0).abs() < 1e-12,
        "det {}",
        m.determinant()
    );
}

proptest! {
    #[test]
    fn rotation_stays_orthonormal(camera in camera()) {
        assert_orthonormal(camera.rotation());
    }

    #[test]
    fn a_rotation_is_undone_by_its_inverse(mut camera in camera(), axis in axis(), t in -PI..PI, world: bool) {
        let before = camera.rotation();
        if world {
            camera.rotate_world(axis, t);
            camera.rotate_world(axis, -t);
        } else {
            camera.rotate_screen(axis, t);
            camera.rotate_screen(axis, -t);
        }
        prop_assert!(camera.rotation().abs_diff_eq(before, 1e-12));
    }

    #[test]
    fn the_turntable_keeps_the_plot_upright(
        drags in prop::collection::vec((-500.0..500.0, -500.0..500.0), 0..200)
    ) {
        let mut camera = Camera::initial();
        for (dx, dy) in drags {
            camera.turntable(dx, dy);
            prop_assert!(camera.roll().abs() < 1e-9, "roll {}", camera.roll());
            prop_assert!(camera.tilt().abs() <= dgx_math::camera::TILT_LIMIT + 1e-9);
        }
    }

    #[test]
    fn rotations_preserve_distances(camera in camera(), p in vec3(), q in vec3()) {
        let d = camera.to_camera(p).distance(camera.to_camera(q));
        prop_assert!((d - p.distance(q)).abs() <= 1e-10 * p.distance(q).max(1.0));
    }

    #[test]
    fn screen_plane_points_project_unscaled(camera in camera(), a in -50.0..50.0, b in -50.0..50.0) {
        // A point whose camera-space depth is the screen distance lies on the
        // screen: w equals the focal length and the projection scale is 1.
        let t = DVec3::new(a, camera.screen_pos(), b);
        let p = camera.rotation().transpose() * t + camera.centre();
        let projected = camera.project(p);
        prop_assert!((projected.w - camera.focal()).abs() < 1e-9);
        prop_assert!(projected.xy.abs_diff_eq(DVec2::new(a, b), 1e-9 * a.abs().max(b.abs()).max(1.0)));
    }

    #[test]
    fn interpolants_reproduce_any_cubic_on_any_nodes(
        start in -10.0..10.0,
        gaps in prop::collection::vec(0.05..2.0, 1..12),
        c in (-3.0f64..3.0, -3.0f64..3.0, -3.0f64..3.0, -3.0f64..3.0),
        samples in prop::collection::vec(0.0f64..1.0, 20),
    ) {
        let mut nodes = vec![start];
        for g in gaps {
            nodes.push(nodes.last().unwrap() + g);
        }
        let f = |x: f64| c.0 + c.1 * x + c.2 * x * x + c.3 * x * x * x;
        let df = |x: f64| c.1 + 2.0 * c.2 * x + 3.0 * c.3 * x * x;
        let (lo, hi) = (nodes[0], *nodes.last().unwrap());
        for p in [
            Piecewise::hermite(nodes.clone(), f, df),
            Piecewise::spline(nodes.clone(), f, df),
        ] {
            for s in &samples {
                let x = lo + s * (hi - lo);
                let scale = 1.0 + c.0.abs() + (c.1 * x).abs() + (c.2 * x * x).abs() + (c.3 * x * x * x).abs();
                prop_assert!((p.eval(x) - f(x)).abs() <= 1e-9 * scale, "x = {x}: {} != {}", p.eval(x), f(x));
            }
        }
    }
}
