//! Time the renderer on the C rasterizer dumps (tests/golden/fb), serial
//! against banded and parallel, until the criterion benchmarks (step 2.8).
//!
//!   scripts/sync-goldens.sh ../DGraphX
//!   cargo run --release -p dgx-render --example replay

use std::time::{Duration, Instant};

use dgx_golden::fb::{self, Kind};
use dgx_render::{Canvas, Command, DrawList, Shader, Shading, Vertex, render, render_serial};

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
                    shader: if c.shader == fb::Shader::Phong {
                        Shader::Phong
                    } else {
                        Shader::Height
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

fn median(mut run: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..15)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[times.len() / 2]
}

fn main() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh first");
        std::process::exit(1);
    }
    let script = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    println!("| Scene | Commands | Serial ms | Banded ms | Speed-up |");
    println!("|---|---:|---:|---:|---:|");
    for scene in script
        .lines()
        .filter_map(|l| l.strip_prefix("raster "))
        .map(str::trim)
    {
        let (frame, _) = fb::load(scene).expect("dump present");
        let (list, shading) = draw_list(&frame);
        let mut canvas = Canvas::new(frame.width, frame.height);
        let serial = median(|| render_serial(&list, &shading, &mut canvas));
        let banded = median(|| render(&list, &shading, &mut canvas));
        println!(
            "| {scene} | {} | {:.2} | {:.2} | {:.1}x |",
            list.commands.len(),
            serial.as_secs_f64() * 1e3,
            banded.as_secs_f64() * 1e3,
            serial.as_secs_f64() / banded.as_secs_f64()
        );
    }
}
