//! Whole frames against C's window images (`tests/golden/images/`): the app
//! state is set from each scene's dump (mode, camera, toggles, light), the
//! [`Renderer`] draws it, and the image must be C's, pixel for pixel: the
//! title screens of both modes, but for their line on `i` (the expression
//! editor is in the window, C's in the terminal), and every scene of 3D
//! mode, the axis labels included. Variant 4 draws the polyhedron C's dump
//! read, `tests/golden/data.txt`; variants 6 and 7 solve as the app does,
//! and their lines match C's but for the time the solve took.
//!
//! The images are not committed; `scripts/sync-goldens.sh` makes them.
//! Without them the test only says so.

use dgx_app::Renderer;
use dgx_app::state::{self, AppState, Command, Mode};
use dgx_app::title::EDIT_BASELINE;
use dgx_golden::image::{self, Image, Rect, Tolerance};
use dgx_math::{Camera, DMat3, DVec3};
use dgx_plot::Quality;
use dgx_render::Canvas;
use dgx_render::text::{ASCENT, HEIGHT};

/// The app state of a scene, from its numeric dump.
fn state(scene: &str) -> AppState {
    let g = dgx_golden::load(scene);
    let scalar = |name: &str| g.value(name).scalar();
    let flag = |name: &str| scalar(name) != 0.0;
    let r = g.value("camera.rotation");
    let rows: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| r.at(i, j)));
    let d = g.value("camera.distances");
    let c = g.value("camera.centre");
    let mut state = AppState {
        mode: if scalar("state.dim") == 2.0 {
            Mode::TwoD
        } else {
            Mode::ThreeD
        },
        variant: scalar("state.variant") as u8,
        camera: Camera::from_parts(
            DMat3::from_cols_array_2d(&rows).transpose(),
            d.at(0, 0),
            d.at(0, 1),
            DVec3::new(c.at(0, 0), c.at(0, 1), c.at(0, 2)),
        ),
        light_deg: scalar("state.light_iter") as i32,
        ..AppState::default()
    };
    state.flags.phong = flag("state.phong");
    state.flags.grid = flag("state.grid");
    state.flags.refine = flag("state.refine");
    state.flags.axes = flag("state.show_axes");
    state.flags.lit = flag("state.shaded");
    state.flags.plot = !flag("state.hide_plot");
    if state.mode == Mode::ThreeD && (4..=7).contains(&state.variant) {
        // Read the polyhedron or solve as the app does: select the variant,
        // then put back the camera C had.
        state.ngrid = scalar("state.ngrid") as usize;
        state.coefficient = scalar("state.coefficient") as u8;
        state.max_iter = scalar("state.max_iter") as usize;
        state.data_path = dgx_golden::dir().join("data.txt");
        let (camera, variant) = (state.camera.clone(), state.variant);
        state::update(&mut state, Command::SelectVariant(variant));
        state::prepare(&mut state);
        assert_eq!((state.variant, &state.notice), (variant, &None), "{scene}");
        state.camera = camera;
    }
    state
}

/// The scenes the renderer draws, with the quality C drew them at.
fn scenes() -> Vec<(String, Quality)> {
    let script = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    script
        .lines()
        .filter_map(|line| {
            let (kind, scene) = line.split_once(' ')?;
            let quality = match kind {
                "shot" | "raster" => Quality::Full,
                "coarse" => Quality::Coarse,
                _ => return None,
            };
            let scene = scene.trim();
            let g = dgx_golden::load(scene);
            let (dim, variant) = (
                g.value("state.dim").scalar(),
                g.value("state.variant").scalar(),
            );
            let drawn = variant == 0.0 || dim == 3.0;
            drawn.then(|| (scene.to_owned(), quality))
        })
        .collect()
}

#[test]
fn frames_match_c_images() {
    let scenes = scenes();
    assert!(scenes.len() >= 37, "scenes: {scenes:?}");
    for title in [
        "3d-0",
        "2d-0",
        "3d-2",
        "3d-2-coarse",
        "3d-3",
        "3d-3-coarse",
        "3d-4",
        "3d-4-coarse",
        "3d-4-height-axes",
        "3d-5",
        "3d-6-coarse",
        "3d-6-hidden",
        "3d-6-n20",
        "3d-7-n20",
    ] {
        assert!(
            scenes.iter().any(|(s, _)| s == title),
            "no {title} in {scenes:?}"
        );
    }
    if image::load(&scenes[0].0).is_none() {
        eprintln!("tests/golden/images not present; run scripts/sync-goldens.sh to compare frames");
        return;
    }
    let exact = Tolerance {
        levels: 0,
        max_fraction: 0.0,
    };
    let mut report = Vec::new();
    for (scene, quality) in &scenes {
        let expected = image::load(scene).expect("image present");
        let state = state(scene);
        let mut canvas = Canvas::new(expected.width, expected.height);
        // A renderer per scene: the states are not one sequence, and their
        // epochs repeat.
        Renderer::new().render(&state, *quality, 1.0, &mut canvas);
        let ours = Image {
            width: expected.width,
            height: expected.height,
            pixels: canvas.color().to_vec(),
        };
        // The title's line on `i`, from its start to the right edge.
        let masks = match state.variant {
            0 => vec![Rect {
                x: 100,
                y: EDIT_BASELINE as usize - ASCENT,
                w: expected.width - 100,
                h: HEIGHT,
            }],
            // The solver's time, from its start to the right edge.
            6 | 7 => vec![Rect {
                x: 20,
                y: 80 - ASCENT,
                w: expected.width - 20,
                h: HEIGHT,
            }],
            _ => vec![],
        };
        let c = image::compare(&ours, &expected, &masks, exact);
        if c.differing != 0 {
            report.push(format!(
                "{scene}: {} of {} pixels differ, by up to {}, in {:?}",
                c.differing, c.compared, c.max_delta, c.bbox
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}
