//! 3D variant 1 against C (step 3.6): with C's camera and state, the surface
//! and its overlays must reproduce C's dumped world-space geometry
//! (`fb/<scene>.geom`) bit for bit, and rendering it must reproduce C's
//! colour and depth buffers (`fb/<scene>.ppm`, `.depth`) bit for bit.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them the tests only say so.

mod common;

use common::{eye, geometry_differences, render_differences};
use dgx_expr::Slot;
use dgx_golden::fb::{self, Geometry as CGeometry};
use dgx_plot::{Geometry, Style, Surface};
use dgx_render::palette::{self, Mode, Spec, named::*};

/// Variant 1's raster scenes.
const SCENES: [&str; 5] = [
    "3d-1",
    "3d-1-flat",
    "3d-1-height-flat",
    "3d-1-height",
    "3d-1-axes",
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
        (3.0, 1.0),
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

/// `SetShadingColor(GREEN); DrawGraph3DX(..., BLUE, GREEN, ..., key_8)`.
fn palette_spec(lit: bool) -> Spec {
    Spec {
        mode: if lit { Mode::Lit } else { Mode::Ramp },
        first: BLUE,
        second: GREEN,
        shading: GREEN,
        rows: 64,
    }
}

fn surface() -> Surface {
    let u = Slot::U.compile(Slot::U.default_source()).unwrap();
    Surface::sample(|x, y| u.eval(&[x, y]), -5.0, 5.0)
}

#[test]
fn surface_geometry_matches_c() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 1");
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
fn rendered_surface_matches_c_buffers() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check variant 1");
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
