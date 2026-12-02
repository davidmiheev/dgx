//! 3D variant 3 against C (step 4.2): with C's camera and state, the
//! parametric surface of the default `(px, py, pz)` and its overlays must
//! reproduce C's dumped world-space geometry (`fb/<scene>.geom`) bit for
//! bit, and rendering it must reproduce C's colour and depth buffers bit for
//! bit: lit and coloured by height, per pixel and flat, with the axes.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them the tests only say so.

mod common;

use common::{eye, geometry_differences, render_differences};
use dgx_expr::Slot;
use dgx_golden::fb::{self, Geometry as CGeometry};
use dgx_plot::{Geometry, ParametricSurface, Style, parametric};
use dgx_render::palette::{self, Mode, Spec, named::*};

/// Variant 3's raster scenes.
const SCENES: [&str; 5] = [
    "3d-3",
    "3d-3-flat",
    "3d-3-height-flat",
    "3d-3-height",
    "3d-3-axes",
];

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
        (3.0, 3.0),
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

/// `SetShadingColor(MAGENTA); pallette(RED, BLUE, key_8, N_COLOR)`.
fn palette_spec(lit: bool) -> Spec {
    Spec {
        mode: if lit { Mode::Lit } else { Mode::Ramp },
        first: RED,
        second: BLUE,
        shading: MAGENTA,
        rows: 64,
    }
}

fn surface() -> ParametricSurface {
    let f = [Slot::Px, Slot::Py, Slot::Pz].map(|s| s.compile(s.default_source()).unwrap());
    let range = parametric::RANGE;
    ParametricSurface::sample(|k, t, s| f[k].eval(&[t, s]), range, range)
}

#[test]
fn parametric_geometry_matches_c() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 3");
        return;
    }
    let surface = surface();
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let palette = palette::build(&palette_spec(s.style.lit));
        let mut ours = Geometry::default();
        surface.draw(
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
fn rendered_parametric_surface_matches_c_buffers() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 3");
        return;
    }
    let surface = surface();
    let mut report = Vec::new();
    for scene in SCENES {
        let s = load(scene);
        let eye = eye(&s.geometry, s.light_deg);
        let palette = palette::build(&palette_spec(s.style.lit));
        report.extend(render_differences(
            scene,
            &s.geometry,
            &eye,
            palette.clone(),
            |projector| surface.draw(&s.style, &eye, &palette, projector),
        ));
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// C places the camera from the extent of `py` on the grid; the dump records
/// where.
#[test]
fn camera_placement_matches_c() {
    let (near, far) = surface().y_range();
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
