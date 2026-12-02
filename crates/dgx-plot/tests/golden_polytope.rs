//! 3D variant 4 against C (step 4.3): with C's camera and state, the
//! polyhedron of `tests/golden/data.txt` (the file C's dump read) and its
//! floor grid must reproduce C's dumped world-space geometry
//! (`fb/<scene>.geom`) bit for bit, and rendering it must reproduce C's
//! colour and depth buffers bit for bit, per pixel and flat, and with `L` and
//! `Return` pressed, which the polyhedron ignores.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them the tests only say so.

mod common;

use common::{eye, geometry_differences, render_differences};
use dgx_golden::fb::{self, Geometry as CGeometry};
use dgx_plot::{Geometry, Polytope, Style, polytope};
use dgx_render::palette::{self, Mode, Spec, named::*};

/// Variant 4's raster scenes.
const SCENES: [&str; 3] = ["3d-4", "3d-4-flat", "3d-4-height-axes"];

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
        (3.0, 4.0),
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

/// `SetShadingColor(BLUE); pallette(RED, BLUE, 1, N_COLOR)`: always lit.
const PALETTE: Spec = Spec {
    mode: Mode::Lit,
    first: RED,
    second: BLUE,
    shading: BLUE,
    rows: 64,
};

fn polytope() -> Polytope {
    let text = std::fs::read_to_string(dgx_golden::dir().join("data.txt"))
        .expect("tests/golden/data.txt is committed");
    Polytope::new(&polytope::parse(&text).expect("C's data.txt parses"))
}

#[test]
fn c_data_file_parses() {
    let text = std::fs::read_to_string(dgx_golden::dir().join("data.txt")).unwrap();
    let faces = polytope::parse(&text).unwrap();
    // A dodecahedron: 12 pentagons on 20 corners.
    assert_eq!(faces.len(), 12);
    assert!(faces.iter().all(|f| f.vertices.len() == 5));
    assert_eq!(Polytope::new(&faces).vertex_count(), 20);
}

#[test]
fn polytope_geometry_matches_c() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 4");
        return;
    }
    let polytope = polytope();
    let palette = palette::build(&PALETTE);
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let mut ours = Geometry::default();
        polytope.draw(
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
fn rendered_polytope_matches_c_buffers() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 4");
        return;
    }
    let polytope = polytope();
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
            |projector| polytope.draw(&s.style, &eye, &palette, projector),
        ));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// C places the camera at a fixed spot for the polyhedron:
/// `InitCameraPosition(5, 2)`.
#[test]
fn camera_placement_matches_c() {
    for scene in SCENES.iter().copied().chain(["3d-4-coarse"]) {
        let state = dgx_golden::load(scene);
        let distances = &state.value("camera.distances").data;
        assert_eq!([7.0, 5.0], [distances[0], distances[1]], "{scene}");
    }
}
