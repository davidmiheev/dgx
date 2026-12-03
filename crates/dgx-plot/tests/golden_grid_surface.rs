//! 3D variants 5 to 7 against C (step 4.4): with C's camera and state, the
//! grid of heights C dumped (`solver.grid`: the exact solution, or what a
//! solver left) and its overlays must reproduce C's dumped world-space
//! geometry (`fb/<scene>.geom`) bit for bit, and rendering it must reproduce
//! C's colour and depth buffers bit for bit: each variant's shading colour,
//! per pixel and flat, with the axes and `L` pressed, which the grid
//! ignores, and after `Tab`.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them the tests only say so.

mod common;

use common::{eye, geometry_differences, render_differences};
use dgx_golden::fb::{self, Geometry as CGeometry};
use dgx_plot::{Geometry, GridSurface, Style};
use dgx_render::palette::{self, Mode, Spec, named::*};
use dgx_render::{PALETTE_LEN, Rgb};

/// Variants 5 to 7's raster scenes.
const SCENES: [&str; 6] = [
    "3d-5",
    "3d-6",
    "3d-6-flat",
    "3d-6-height-axes",
    "3d-6-tab",
    "3d-7",
];

struct Scene {
    style: Style,
    light_deg: i32,
    surface: GridSurface,
    palette: Box<[Rgb; PALETTE_LEN]>,
    geometry: CGeometry,
}

fn load(scene: &str) -> Scene {
    let state = dgx_golden::load(scene);
    let flag = |name: &str| state.value(name).scalar() != 0.0;
    let variant = state.value("state.variant").scalar();
    assert_eq!(state.value("state.dim").scalar(), 3.0, "{scene}");
    // SetShadingColor(GREEN, BLUE, RED); DrawLinear3D(..., BLUE) ->
    // pallette(BLUE, BLACK, 1): always lit.
    let shading = match variant {
        5.0 => GREEN,
        6.0 => BLUE,
        7.0 => RED,
        _ => panic!("{scene} is variant {variant}"),
    };
    let n = state.value("state.ngrid").scalar() as usize;
    let grid = state.value("solver.grid");
    assert_eq!(grid.data.len(), n * n, "{scene}");
    Scene {
        style: Style {
            lit: flag("state.shaded"),
            phong: flag("state.phong"),
            grid: flag("state.grid"),
            axes: flag("state.show_axes"),
            quality: dgx_plot::Quality::Full,
        },
        light_deg: state.value("state.light_iter").scalar() as i32,
        surface: GridSurface::new(&grid.data, n),
        palette: palette::build(&Spec {
            mode: Mode::Lit,
            first: BLUE,
            second: BLACK,
            shading,
            rows: 64,
        }),
        geometry: fb::load_geometry(scene).expect("geometry dump present"),
    }
}

#[test]
fn grid_geometry_matches_c() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variants 5-7");
        return;
    }
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let mut ours = Geometry::default();
        s.surface.draw(
            &s.style,
            &eye(&s.geometry, s.light_deg),
            &s.palette,
            &mut ours,
        );
        report.extend(geometry_differences(scene, &ours, &s.geometry));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn rendered_grid_matches_c_buffers() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variants 5-7");
        return;
    }
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let eye = eye(&s.geometry, s.light_deg);
        report.extend(render_differences(
            scene,
            &s.geometry,
            &eye,
            s.palette.clone(),
            |projector| s.surface.draw(&s.style, &eye, &s.palette, projector),
        ));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// C places the camera at a fixed spot for the solver grids:
/// `InitCameraPosition(10, 20)`.
#[test]
fn camera_placement_matches_c() {
    let script = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    let scenes: Vec<String> = dgx_golden::scene_names(&script)
        .into_iter()
        .filter(|scene| {
            let state = dgx_golden::load(scene);
            state.value("state.dim").scalar() == 3.0
                && (5.0..=7.0).contains(&state.value("state.variant").scalar())
        })
        .collect();
    assert!(scenes.len() >= 10, "{scenes:?}");
    for scene in &scenes {
        let state = dgx_golden::load(scene);
        let distances = &state.value("camera.distances").data;
        assert_eq!([30.0, 10.0], [distances[0], distances[1]], "{scene}");
    }
}
