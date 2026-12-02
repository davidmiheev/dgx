//! Whole frames against C's window images (`tests/golden/images/`): the app
//! state is set from each scene's dump (camera, toggles, light), the
//! [`Renderer`] draws it, and the image must match C's.
//!
//! C's window image is its framebuffer plus text, so where C draws no text
//! the frames must be identical; with text (the axis labels), within the
//! image tolerance until text is ported (step 3.7). The images are not
//! committed; `scripts/sync-goldens.sh` makes them. Without them the test
//! only says so.

use dgx_app::Renderer;
use dgx_app::state::{AppState, Mode};
use dgx_golden::image::{self, Image, Tolerance};
use dgx_math::{Camera, DMat3, DVec3};
use dgx_plot::Quality;
use dgx_render::Canvas;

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
        mode: Mode::ThreeD,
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
            let drawn = g.value("state.dim").scalar() == 3.0
                && g.value("state.variant").scalar() == 1.0
                && g.value("state.hide_plot").scalar() == 0.0;
            drawn.then(|| (scene.to_owned(), quality))
        })
        .collect()
}

#[test]
fn variant_1_frames_match_c_images() {
    let scenes = scenes();
    assert!(scenes.len() >= 10, "variant 1 scenes: {scenes:?}");
    if image::load(&scenes[0].0).is_none() {
        eprintln!("tests/golden/images not present; run scripts/sync-goldens.sh to compare frames");
        return;
    }
    let exact = Tolerance {
        levels: 0,
        max_fraction: 0.0,
    };
    let mut renderer = Renderer::new();
    let mut report = Vec::new();
    for (scene, quality) in &scenes {
        let expected = image::load(scene).expect("image present");
        let state = state(scene);
        let mut canvas = Canvas::new(expected.width, expected.height);
        renderer.render(&state, *quality, 1.0, &mut canvas);
        let ours = Image {
            width: expected.width,
            height: expected.height,
            pixels: canvas.color().to_vec(),
        };
        let c = image::compare(&ours, &expected, &[], exact);
        // Only the axes draw text over variant 1: their labels.
        let ok = if state.flags.axes {
            image::compare(&ours, &expected, &[], Tolerance::default()).passes()
        } else {
            c.differing == 0
        };
        if !ok {
            report.push(format!(
                "{scene}: {} of {} pixels differ, by up to {}, in {:?}",
                c.differing, c.compared, c.max_delta, c.bbox
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}
