//! Time the renderer on the C rasterizer dumps (tests/golden/fb), serial
//! against banded and parallel, until the criterion benchmarks (step 2.8).
//!
//!   scripts/sync-goldens.sh ../DGraphX
//!   cargo run --release -p dgx-render --example replay

use std::time::{Duration, Instant};

#[path = "../tests/common/mod.rs"]
mod common;

use dgx_golden::fb;
use dgx_render::{Canvas, render, render_serial};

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
        let (list, shading) = common::draw_list(&frame);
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
