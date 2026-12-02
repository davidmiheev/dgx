//! 3D variant 1 against C (step 3.6): with C's camera and state, the surface
//! and its overlays must reproduce C's dumped world-space geometry
//! (`fb/<scene>.geom`) bit for bit, and rendering it must reproduce C's
//! colour and depth buffers (`fb/<scene>.ppm`, `.depth`) bit for bit.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them the tests only say so.

use dgx_expr::Slot;
use dgx_golden::fb::{self, GeomSegment, GeomTriangle, Geometry as CGeometry};
use dgx_plot::{Eye, Geometry, Projector, Segment, Style, Surface, Triangle};
use dgx_render::palette::{self, Mode, Spec, named::*};
use dgx_render::{Canvas, DrawList, Projection, Shader, Shading, Viewport};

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

fn eye(g: &CGeometry, light_deg: i32) -> Eye {
    Eye::new(&g.rotation, g.camera_pos, g.centre, light_deg)
}

fn surface() -> Surface {
    let u = Slot::U.compile(Slot::U.default_source()).unwrap();
    Surface::sample(|x, y| u.eval(&[x, y]), -5.0, 5.0)
}

fn projection(g: &CGeometry) -> Projection {
    Projection {
        rotation: g.rotation,
        camera_pos: g.camera_pos,
        screen_pos: g.screen_pos,
        centre: g.centre,
        viewport: Viewport {
            width: g.width,
            height: g.height,
            xc: g.scale[0],
            yc: g.scale[1],
            xmin: g.window[0],
            xmax: g.window[1],
            ymin: g.window[2],
            ymax: g.window[3],
        },
    }
}

/// The fields C's rasterizer reads, as bits.
fn triangle_bits(t: &Triangle) -> Vec<u64> {
    let mut bits: Vec<u64> = t.v.iter().flatten().map(|x| x.to_bits()).collect();
    bits.push(t.attr_count as u64);
    if t.attr_count > 0 {
        bits.push(t.shader as u64);
        for a in &t.attrs {
            bits.extend(a[..t.attr_count].iter().map(|x| u64::from(x.to_bits())));
        }
    } else {
        bits.push(u64::from(t.flat));
    }
    bits
}

fn c_triangle(t: &GeomTriangle) -> Triangle {
    Triangle {
        v: t.v,
        attrs: t.attrs,
        attr_count: t.attr_count,
        shader: match t.shader {
            fb::Shader::Height => Shader::Height,
            _ => Shader::Phong,
        },
        flat: t.flat_colour,
    }
}

fn segment_bits(s: &Segment) -> Vec<u64> {
    let mut bits: Vec<u64> = s.a.iter().chain(&s.b).map(|x| x.to_bits()).collect();
    bits.push(u64::from(s.colour));
    bits
}

fn c_segment(s: &GeomSegment) -> Segment {
    Segment {
        a: s.a,
        b: s.b,
        colour: s.colour,
    }
}

/// First difference between two lists, as a report line.
fn first_difference<T: std::fmt::Debug>(
    what: &str,
    ours: &[T],
    theirs: &[T],
    bits: impl Fn(&T) -> Vec<u64>,
) -> Option<String> {
    if ours.len() != theirs.len() {
        return Some(format!("{} {what}, C has {}", ours.len(), theirs.len()));
    }
    let differing: Vec<usize> = (0..ours.len())
        .filter(|&i| bits(&ours[i]) != bits(&theirs[i]))
        .collect();
    differing.first().map(|&i| {
        format!(
            "{} of {} {what} differ; first #{i}:\n  ours {:?}\n  C    {:?}",
            differing.len(),
            ours.len(),
            ours[i],
            theirs[i]
        )
    })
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
        let theirs_t: Vec<Triangle> = s.geometry.triangles.iter().map(c_triangle).collect();
        let theirs_s: Vec<Segment> = s.geometry.segments.iter().map(c_segment).collect();
        report.extend(
            first_difference("triangles", &ours.triangles, &theirs_t, triangle_bits)
                .map(|r| format!("{scene}: {r}")),
        );
        report.extend(
            first_difference("segments", &ours.segments, &theirs_s, segment_bits)
                .map(|r| format!("{scene}: {r}")),
        );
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
        let (frame, expected) = fb::load(scene).expect("dump present");
        let eye = eye(&s.geometry, s.light_deg);
        if eye.light_f32() != frame.light {
            report.push(format!(
                "{scene}: light {:?}, C has {:?}",
                eye.light_f32(),
                frame.light
            ));
        }
        let shading = Shading {
            light: eye.light_f32(),
            palette: palette::build(&palette_spec(s.style.lit)),
        };
        let mut projector = Projector::new(projection(&s.geometry));
        surface.draw(&s.style, &eye, &shading.palette, &mut projector);
        let list = DrawList {
            background: BLACK,
            commands: projector.into_commands(),
        };
        let mut canvas = Canvas::new(frame.width, frame.height);
        dgx_render::render(&list, &shading, &mut canvas);
        let colour = canvas
            .color()
            .iter()
            .zip(&expected.colour)
            .filter(|(a, b)| a != b)
            .count();
        let depth = canvas
            .depth()
            .iter()
            .zip(&expected.depth)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        if colour + depth > 0 {
            report.push(format!(
                "{scene}: {colour} colour and {depth} depth values differ"
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}
