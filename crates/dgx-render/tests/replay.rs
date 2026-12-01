//! Replay the C rasterizer's commands (`tests/golden/fb/`, the `raster`
//! scenes) through dgx-render: colour and depth must match bit for bit.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them (as in CI for now) the test only says so.

use dgx_golden::fb::{self, Kind};
use dgx_render::palette::{self, Mode, Spec, named::*};
use dgx_render::{Canvas, Command, DrawList, Shader, Shading, Vertex, render, render_serial};

/// The palette inputs of each raster scene, as the C draw functions set them
/// (`SetShadingColor`, then `pallette(first, second, modeColor, 64)`).
fn palette_spec(scene: &str) -> Spec {
    let spec = |mode, first, second, shading| Spec {
        mode,
        first,
        second,
        shading,
        rows: 64,
    };
    match scene {
        // Variant 1: SetShadingColor(GREEN); DrawGraph3DX(..., BLUE, GREEN, ..., key_8).
        "3d-1" | "3d-1-flat" | "3d-1-axes" => spec(Mode::Lit, BLUE, GREEN, GREEN),
        "3d-1-height" => spec(Mode::Ramp, BLUE, GREEN, GREEN),
        // Variant 2: ParametricCurve3D sets BLUE, then pallette(BLUE, BLACK, 1).
        "3d-2" => spec(Mode::Lit, BLUE, BLACK, BLUE),
        // Variant 3: ParametricGraph3D(..., RED, BLUE, ...) sets MAGENTA.
        "3d-3" => spec(Mode::Lit, RED, BLUE, MAGENTA),
        // Variant 4: DrawPolytope sets BLUE, then pallette(RED, BLUE, 1).
        "3d-4" => spec(Mode::Lit, RED, BLUE, BLUE),
        // Variant 6: SetShadingColor(BLUE); DrawLinear3D(..., BLUE) -> pallette(BLUE, BLACK, 1).
        "3d-6" => spec(Mode::Lit, BLUE, BLACK, BLUE),
        _ => panic!("no palette inputs recorded for raster scene {scene}"),
    }
}

fn mismatches(canvas: &Canvas, expected: &fb::Buffers) -> (usize, usize) {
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
    (colour, depth)
}

fn draw_list(frame: &fb::Frame) -> (DrawList, Shading) {
    let commands = frame
        .commands
        .iter()
        .map(|c| {
            let v = [0, 1, 2].map(|k| Vertex {
                x: c.x[k],
                y: c.y[k],
                q: c.q[k],
            });
            match c.kind {
                Kind::FlatTri => Command::Tri {
                    v,
                    colour: c.colour,
                },
                Kind::Segment => Command::Segment {
                    a: v[0],
                    b: v[1],
                    colour: c.colour,
                },
                Kind::ShadedTri => Command::ShadedTri {
                    v,
                    shader: match c.shader {
                        fb::Shader::Phong => Shader::Phong,
                        fb::Shader::Height => Shader::Height,
                        fb::Shader::None => unreachable!("checked by the reader"),
                    },
                    attrs: c.attrs,
                    attr_count: c.attr_count,
                },
            }
        })
        .collect();
    let palette = Box::new(frame.palette.clone().try_into().expect("2048 entries"));
    (
        DrawList {
            background: frame.background,
            commands,
        },
        Shading {
            light: frame.light,
            palette,
        },
    )
}

#[test]
fn every_raster_dump_replays_bit_for_bit() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check the replay");
        return;
    }
    let script = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    let scenes: Vec<&str> = script
        .lines()
        .filter_map(|l| l.strip_prefix("raster "))
        .map(str::trim)
        .collect();
    assert!(!scenes.is_empty());
    let mut report = Vec::new();
    for scene in scenes {
        let (frame, expected) = fb::load(scene).expect("dump present");
        let (list, shading) = draw_list(&frame);

        let built = palette::build(&palette_spec(scene));
        let wrong = built
            .iter()
            .zip(&frame.palette)
            .filter(|(a, b)| a != b)
            .count();
        if wrong > 0 {
            report.push(format!("{scene}: {wrong} palette entries differ"));
        }

        for (how, f) in [
            ("banded", render as fn(&_, &_, &mut _)),
            ("serial", render_serial),
        ] {
            let mut canvas = Canvas::new(frame.width, frame.height);
            f(&list, &shading, &mut canvas);
            let (colour, depth) = mismatches(&canvas, &expected);
            if colour + depth > 0 {
                report.push(format!(
                    "{scene} ({how}): {colour} colour and {depth} depth mismatches ({} commands)",
                    list.commands.len()
                ));
            }
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}
