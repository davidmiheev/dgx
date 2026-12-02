//! 3D variant 2 against C (step 4.1): with C's camera and state, the tube
//! along the default curve and its overlays must reproduce C's dumped
//! world-space geometry (`fb/<scene>.geom`) bit for bit, and rendering it
//! must reproduce C's colour and depth buffers bit for bit.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them the tests only say so.

mod common;

use common::{eye, geometry_differences, render_differences};
use dgx_expr::Slot;
use dgx_golden::fb::{self, Geometry as CGeometry};
use dgx_plot::{Geometry, Style, Tube, tube};
use dgx_render::palette::{self, Mode, Spec, named::*};

/// Variant 2's raster scenes.
const SCENES: [&str; 3] = ["3d-2", "3d-2-flat", "3d-2-axes"];

struct Scene {
    style: Style,
    light_deg: i32,
    geometry: CGeometry,
}

fn load(scene: &str) -> Scene {
    let state = dgx_golden::load(scene);
    let flag = |name: &str| state.value(name).scalar() != 0.0;
    assert_eq!(
        (
            state.value("state.dim").scalar(),
            state.value("state.variant").scalar()
        ),
        (3.0, 2.0),
        "{scene}"
    );
    Scene {
        style: Style {
            lit: flag("state.shaded"),
            phong: flag("state.phong"),
            grid: flag("state.grid"),
            axes: flag("state.show_axes"),
            quality: dgx_plot::Quality::Full,
        },
        light_deg: state.value("state.light_iter").scalar() as i32,
        geometry: fb::load_geometry(scene).expect("geometry dump present"),
    }
}

/// `SetShadingColor(BLUE); pallette(BLUE, BLACK, 1, N_COLOR)`.
const PALETTE: Spec = Spec {
    mode: Mode::Lit,
    first: BLUE,
    second: BLACK,
    shading: BLUE,
    rows: 64,
};

fn tube() -> Tube {
    let curve = [Slot::Cx, Slot::Cy, Slot::Cz].map(|s| s.compile(s.default_source()).unwrap());
    Tube::sample(|k, t| curve[k].eval(&[t]), tube::RANGE)
}

#[test]
fn tube_geometry_matches_c() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 2");
        return;
    }
    let tube = tube();
    let palette = palette::build(&PALETTE);
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let mut ours = Geometry::default();
        tube.draw(
            &s.style,
            &eye(&s.geometry, s.light_deg),
            &palette,
            &mut ours,
        );
        report.extend(geometry_differences(scene, &ours, &s.geometry));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn rendered_tube_matches_c_buffers() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 2");
        return;
    }
    let tube = tube();
    let palette = palette::build(&PALETTE);
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let eye = eye(&s.geometry, s.light_deg);
        report.extend(render_differences(
            scene,
            &s.geometry,
            &eye,
            palette.clone(),
            |projector| tube.draw(&s.style, &eye, &palette, projector),
        ));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// C places the camera from the curve's extent in y; the dump records where.
#[test]
fn camera_placement_matches_c() {
    let (near, far) = tube().y_range();
    for scene in SCENES {
        let state = dgx_golden::load(scene);
        let distances = &state.value("camera.distances").data;
        // InitCameraPosition(nearY + 5, 2 (nearY - farY)).
        let focus = 2.0 * (near - far);
        assert_eq!(
            [near + 5.0 + focus, near + 5.0],
            [distances[0], distances[1]],
            "{scene}"
        );
    }
}
