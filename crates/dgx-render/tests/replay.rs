//! Replay the C rasterizer's commands (`tests/golden/fb/`, the `raster`
//! scenes) through dgx-render: colour and depth must match bit for bit.
//!
//! The dumps are not committed; `scripts/sync-goldens.sh` makes them. Without
//! them (as in CI for now) the test only says so.

mod common;

use dgx_golden::fb;
use dgx_render::palette::{self, Mode, Spec, named::*};
use dgx_render::{Canvas, render, render_serial};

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
        "3d-1-height" | "3d-1-height-flat" => spec(Mode::Ramp, BLUE, GREEN, GREEN),
        // Variant 2: ParametricCurve3D sets BLUE, then pallette(BLUE, BLACK, 1).
        "3d-2" | "3d-2-flat" | "3d-2-axes" => spec(Mode::Lit, BLUE, BLACK, BLUE),
        // Variant 3: ParametricGraph3D(..., RED, BLUE, ..., key_8) sets MAGENTA.
        "3d-3" | "3d-3-flat" | "3d-3-axes" => spec(Mode::Lit, RED, BLUE, MAGENTA),
        "3d-3-height" | "3d-3-height-flat" => spec(Mode::Ramp, RED, BLUE, MAGENTA),
        // Variant 4: DrawPolytope sets BLUE, then pallette(RED, BLUE, 1).
        "3d-4" | "3d-4-flat" | "3d-4-height-axes" => spec(Mode::Lit, RED, BLUE, BLUE),
        // Variants 5-7: SetShadingColor(GREEN, BLUE, RED); DrawLinear3D(..., BLUE)
        // -> pallette(BLUE, BLACK, 1).
        "3d-5" => spec(Mode::Lit, BLUE, BLACK, GREEN),
        "3d-6" | "3d-6-flat" | "3d-6-height-axes" | "3d-6-tab" => {
            spec(Mode::Lit, BLUE, BLACK, BLUE)
        }
        "3d-7" => spec(Mode::Lit, BLUE, BLACK, RED),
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
        let (list, shading) = common::draw_list(&frame);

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
