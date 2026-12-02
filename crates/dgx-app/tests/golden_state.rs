//! Keys and state against the C version (step 3.3 in `docs/STEPS.md`).
//!
//! Replays `tests/golden/scenes.txt` from the start, as C's headless dump
//! does: each `key` line through [`keymap::command`] and [`state::update`],
//! as the window does. At each scene, the state must match C's dump:
//!
//! - every `state.*` value the port has (`state.max_iter` comes with the
//!   expression editor, step 3.8), exactly;
//! - the 2D view, `view.*`, bit for bit, in both modes;
//! - in 3D, the camera rotation, to 1e-9 (C's degree constant is truncated;
//!   see `dgx-math/tests/golden_camera.rs`), and the camera distances and
//!   centre exactly where the variant's camera placement is ported (the title
//!   screen and variant 1). In 2D C keeps the 3D rotation, unused, where the
//!   port resets it; it is not compared.
//!
//! `drag` and `scroll` lines go through the commands C's mouse handler gives
//! for them, until the mouse map (step 3.4).

use dgx_app::keymap::{self, Key};
use dgx_app::state::{self, AppState, ArrowTarget, Command, Mode, Spacing};
use dgx_golden::Golden;
use dgx_math::Axis;

const ROTATION_TOL: f64 = 1e-9;

#[test]
fn every_scene_matches_c() {
    let script = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    let mut state = AppState::default();
    let mut errors = Vec::new();
    let mut scenes = 0;
    for (i, line) in script.lines().enumerate() {
        let words: Vec<&str> = line.split('#').next().unwrap().split_whitespace().collect();
        let at = || format!("scenes.txt:{}: {}", i + 1, line.trim());
        let number = |s: &str| s.parse::<i32>().unwrap_or_else(|_| panic!("{}", at()));
        match words[..] {
            [] => {}
            ["key", name, ref count @ ..] => {
                let key = Key::from_keysym(name).unwrap_or_else(|| panic!("{}", at()));
                for _ in 0..count.first().map_or(1, |c| number(c)) {
                    if let Some(command) = keymap::command(&state, key) {
                        state::update(&mut state, command);
                    }
                }
            }
            ["drag", ref args @ ..] => {
                let args: Vec<i32> = args.iter().map(|a| number(a)).collect();
                let [button, x, y, dx, dy, steps] = args[..] else {
                    panic!("{}", at())
                };
                // Motion to (x + dx i / steps, y + dy i / steps), as dump.c.
                let mut last = (x, y);
                for i in 1..=steps {
                    let to = (x + dx * i / steps, y + dy * i / steps);
                    for command in motion(&state, button, to.0 - last.0, to.1 - last.1) {
                        state::update(&mut state, command);
                    }
                    last = to;
                }
            }
            ["scroll", dir, ref count @ ..] => {
                for _ in 0..count.first().map_or(1, |c| number(c)) {
                    let command = wheel(&state, dir == "up");
                    state::update(&mut state, command);
                }
            }
            ["shot" | "coarse" | "raster", scene] => {
                errors.extend(compare(scene, &dgx_golden::load(scene), &state));
                scenes += 1;
            }
            _ => panic!("unknown line {}", at()),
        }
    }
    assert_eq!(scenes, dgx_golden::scene_names(&script).len());
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// The commands C's mouse handler gives for a motion of `(dx, dy)` pixels
/// with `button` held.
fn motion(state: &AppState, button: i32, dx: i32, dy: i32) -> Vec<Command> {
    match (state.mode, button) {
        // RotateDrag(dx, dy).
        (Mode::ThreeD, 1) => vec![Command::Drag {
            dx: dx.into(),
            dy: dy.into(),
        }],
        // ChangeCameraPosition(dy * 0.1).
        (Mode::ThreeD, 3) => vec![Command::Distance(f64::from(dy) * 0.1)],
        // xshift(dx > 0 ? -1 : 1, 0.002 |dx|), yshift(dy > 0 ? 1 : -1, 0.002 |dy|).
        (Mode::TwoD, 1) => {
            let by = |d: i32| f64::from(d.signum()) * (0.002 * f64::from(d.abs()));
            vec![Command::PanPlane {
                x: -by(dx),
                y: by(dy),
            }]
        }
        // scale(dy > 0 ? -1 : 1, cx, cx, 1 + |dy| 0.01) about the middle.
        (Mode::TwoD, 3) => vec![Command::ZoomPlane {
            dir: if dy > 0 { -1 } else { 1 },
            centre: middle(state),
            factor: 1.0 + f64::from(dy.abs()) * 0.01,
        }],
        _ => vec![],
    }
}

/// The command C's mouse handler gives for a wheel click.
fn wheel(state: &AppState, up: bool) -> Command {
    let dir = if up { -1 } else { 1 };
    match state.mode {
        Mode::ThreeD => Command::Distance(f64::from(dir) * 0.5),
        Mode::TwoD => Command::ZoomPlane {
            dir,
            centre: middle(state),
            factor: 1.1,
        },
    }
}

fn middle(state: &AppState) -> f64 {
    let [xmin, xmax, ..] = state.plane.window();
    (xmin + xmax) / 2.0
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
            },
        ),
        ("state.nodes", state.nodes as f64),
        ("state.ngrid", state.ngrid as f64),
        ("state.phong", flag(state.flags.phong)),
        ("state.grid", flag(state.flags.grid)),
        ("state.refine", flag(state.flags.refine)),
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

    if three_d {
        let rows = state.camera.rotation_rows();
        let expected = &golden.value("camera.rotation").data;
        for (k, (a, e)) in rows.as_flattened().iter().zip(expected).enumerate() {
            diff.close(&format!("camera.rotation[{k}]"), *a, *e, ROTATION_TOL);
        }
        if state.variant <= 1 {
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
    }
    diff.errors
}
