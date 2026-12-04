//! Keys, mouse and state against the C version (steps 3.3 and 3.4 in
//! `docs/STEPS.md`).
//!
//! Replays `tests/golden/scenes.txt` from the start, as C's headless dump
//! does, through [`script::replay`]: keys through the keymap, drags and wheel
//! clicks through the mouse map, as the window delivers them, with a frame
//! prepared after each (`state::prepare`). Left-drags turn the view with
//! C's trackball (`t`; the port starts with a turntable, decision 0003). At
//! each scene, the state must match C's dump:
//!
//! - every `state.*` value the port has, exactly;
//! - the 2D view, `view.*`, bit for bit, in both modes, and the level of the
//!   2D grid and the window it was set at, `view.grid`, in 2D;
//! - in 3D, the camera rotation, to 1e-9 (C's degree constant is truncated;
//!   see `dgx-math/tests/golden_camera.rs`), and the camera distances and
//!   centre exactly. In 2D C keeps the 3D rotation, unused, where the port
//!   resets it; it is not compared;
//! - in 3D variants 6 and 7, the solver's sweeps exactly, and its grid and
//!   error to 1e-9 (C's π is truncated; see `dgx-math/tests/golden_numerics.rs`):
//!   the replay solves when C does.
//!
//! The polyhedron of 3D variant 4 is read from the file C's dump read,
//! `tests/golden/data.txt`.

use dgx_app::script::{self, Step};
use dgx_app::state::{AppState, ArrowTarget, CameraMode, Mode, Spacing};
use dgx_golden::Golden;
use dgx_math::Axis;

const ROTATION_TOL: f64 = 1e-9;

/// The solvers' grids against C's: C's π is 3.14159265358.
const SOLVER_TOL: f64 = 1e-9;

#[test]
fn every_scene_matches_c() {
    let text = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    let steps = script::parse(&text).unwrap_or_else(|e| panic!("scenes.txt: {e}"));
    let mut state = AppState {
        camera_mode: CameraMode::Trackball,
        data_path: dgx_golden::dir().join("data.txt"),
        ..AppState::default()
    };
    let mut errors = Vec::new();
    let mut scenes = 0;
    for step in &steps {
        match step {
            Step::Shot(scene) => {
                errors.extend(compare(scene, &dgx_golden::load(scene), &state));
                scenes += 1;
            }
            step => script::replay(&mut state, step),
        }
    }
    assert_eq!(scenes, dgx_golden::scene_names(&text).len());
    assert_eq!(state.notice, None, "the replay read data.txt");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// Differences from C, one line each.
struct Diff<'a> {
    scene: &'a str,
    errors: Vec<String>,
}

impl Diff<'_> {
    fn exact(&mut self, name: &str, actual: f64, expected: f64) {
        if actual.to_bits() != expected.to_bits() {
            self.push(name, actual, expected);
        }
    }

    fn close(&mut self, name: &str, actual: f64, expected: f64, tol: f64) {
        if !dgx_golden::close(actual, expected, tol) {
            self.push(name, actual, expected);
        }
    }

    fn push(&mut self, name: &str, actual: f64, expected: f64) {
        let scene = self.scene;
        self.errors
            .push(format!("{scene}: {name} is {actual}, C has {expected}"));
    }
}

/// How `state` differs from C's dump of `scene`.
fn compare(scene: &str, golden: &Golden, state: &AppState) -> Vec<String> {
    let mut diff = Diff {
        scene,
        errors: Vec::new(),
    };
    let scalar = |name: &str| golden.value(name).scalar();
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    let three_d = state.mode == Mode::ThreeD;
    let values = [
        ("state.dim", if three_d { 3.0 } else { 2.0 }),
        ("state.variant", state.variant.into()),
        ("state.show_axes", flag(state.flags.axes)),
        ("state.hide_plot", flag(!state.flags.plot)),
        ("state.shaded", flag(state.flags.lit)),
        ("state.light_mode", flag(state.light_mode)),
        ("state.coefficient", state.coefficient.into()),
        (
            "state.arrow_target",
            match state.arrow_target {
                ArrowTarget::Camera => 1.0,
                ArrowTarget::Screen => 2.0,
            },
        ),
        ("state.light_iter", state.light_deg.into()),
        (
            "state.node_mode",
            match state.spacing {
                Spacing::Uniform => 1.0,
                Spacing::Chebyshev => 3.0,
                Spacing::Given => 2.0,
            },
        ),
        ("state.nodes", state.nodes as f64),
        ("state.ngrid", state.ngrid as f64),
        ("state.phong", flag(state.flags.phong)),
        ("state.grid", flag(state.flags.grid)),
        ("state.refine", flag(state.flags.refine)),
        ("state.max_iter", state.max_iter as f64),
    ];
    for (name, actual) in values {
        diff.exact(name, actual, scalar(name));
    }
    // key_7: the rotation axis in 3D; in 2D, 1 shows the grid lines.
    let key_7 = scalar("state.rotation_axis");
    if three_d {
        let axis = match state.rotation_axis {
            Axis::X => 1.0,
            Axis::Y => 2.0,
            Axis::Z => 3.0,
        };
        diff.exact("state.rotation_axis", axis, key_7);
    } else {
        let grid = flag(key_7 == 1.0);
        diff.exact(
            "grid lines (state.rotation_axis == 1)",
            flag(state.plane_grid),
            grid,
        );
    }

    let view = [
        ("view.window", state.plane.window().to_vec()),
        ("view.scale", state.plane.scale().to_vec()),
    ];
    for (name, actual) in view {
        for (k, (a, e)) in actual.iter().zip(&golden.value(name).data).enumerate() {
            diff.exact(&format!("{name}[{k}]"), *a, *e);
        }
    }
    if !three_d {
        // C keeps the level in 3D, and across Ctrl, where the port resets it.
        let plane = &state.plane;
        let grid = [&[f64::from(plane.level())][..], &plane.grid()].concat();
        for (k, (a, e)) in grid.iter().zip(&golden.value("view.grid").data).enumerate() {
            diff.exact(&format!("view.grid[{k}]"), *a, *e);
        }
    }

    if three_d {
        let rows = state.camera.rotation_rows();
        let expected = &golden.value("camera.rotation").data;
        for (k, (a, e)) in rows.as_flattened().iter().zip(expected).enumerate() {
            diff.close(&format!("camera.rotation[{k}]"), *a, *e, ROTATION_TOL);
        }
        let camera = &state.camera;
        let distances = [camera.camera_pos(), camera.screen_pos()];
        let parts = [
            ("camera.distances", distances.to_vec()),
            ("camera.centre", camera.centre().to_array().to_vec()),
        ];
        for (name, actual) in parts {
            for (k, (a, e)) in actual.iter().zip(&golden.value(name).data).enumerate() {
                diff.exact(&format!("{name}[{k}]"), *a, *e);
            }
        }
    }

    if three_d && matches!(state.variant, 6 | 7) {
        match &state.solve {
            None => diff.errors.push(format!("{scene}: no solve")),
            Some(solve) => {
                let iterations = solve.iterations as f64;
                diff.exact("solver.iterations", iterations, scalar("solver.iterations"));
                diff.close(
                    "solver.error",
                    solve.error,
                    scalar("solver.error"),
                    SOLVER_TOL,
                );
                let expected = &golden.value("solver.grid").data;
                diff.exact(
                    "solver.grid size",
                    solve.grid.values().len() as f64,
                    expected.len() as f64,
                );
                for (k, (a, e)) in solve.grid.values().iter().zip(expected).enumerate() {
                    diff.close(&format!("solver.grid[{k}]"), *a, *e, SOLVER_TOL);
                }
            }
        }
    }
    diff.errors
}
