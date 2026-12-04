//! Frame times of the scenes of a bench script, measured as the C version's
//! headless dump measures them (`bench` in DGraphX's `dump.c`), so the two
//! can be compared on one machine:
//!
//! ```text
//! cargo run --release -p dgx-app --example bench -- <DGraphX>/bench-scenes.txt
//! ```
//!
//! The script is a scene script ([`dgx_app::script`]) with one more command,
//! `bench <scene> [frames]`: draw `frames` (30 if not given) full-quality
//! frames of the state the script has reached, then as many coarse ones, each
//! after one frame not timed, and print the median and the fastest of each, in
//! milliseconds, in the format of C's `bench.txt`. A frame is what the window
//! does for one: [`state::prepare`] and [`Renderer::render`] at 800x700,
//! without handing the pixels to the display. Run it in DGraphX's checkout,
//! where variant 4 finds `data.txt`; `scripts/bench.sh` runs both versions.

use std::process::ExitCode;
use std::time::Instant;

use dgx_app::Renderer;
use dgx_app::script;
use dgx_app::state::{self, AppState, Command};
use dgx_plot::Quality;
use dgx_render::Canvas;

/// The window's size at start-up, in C and here.
const SIZE: (usize, usize) = (800, 700);

/// Most frames a `bench` line may ask for (`BENCH_MAX` in C).
const MAX_FRAMES: usize = 1000;

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: bench <bench-scenes.txt>");
        return ExitCode::from(2);
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("bench: {path}: {err}");
            return ExitCode::FAILURE;
        }
    };
    match run(&text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("bench: {path}: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(text: &str) -> Result<(), String> {
    let (width, height) = SIZE;
    let mut app = AppState::default();
    state::update(
        &mut app,
        Command::Resize {
            width: width as f64,
            height: height as f64,
        },
    );
    let mut frame = Frame {
        renderer: Renderer::new(),
        canvas: Canvas::new(width, height),
    };
    println!(
        "# dgx frame times in ms, {width}x{height}, {} processors: the median and the\n\
         # fastest of the frames timed at each quality\n\
         # scene frames full-median full-min coarse-median coarse-min",
        std::thread::available_parallelism().map_or(1, |n| n.get())
    );
    for (i, line) in text.lines().enumerate() {
        let fail = |message: String| format!("line {}: {message}", i + 1);
        let words: Vec<&str> = line
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        match words.as_slice() {
            ["bench", name, rest @ ..] => {
                let frames = match rest {
                    [] => 30,
                    [n] => match n.parse::<usize>() {
                        Ok(n) if (1..=MAX_FRAMES).contains(&n) => n,
                        _ => return Err(fail(format!("bad frame count '{n}'"))),
                    },
                    _ => return Err(fail("bench takes a scene and a frame count".into())),
                };
                let full = frame.time(&mut app, Quality::Full, frames);
                let coarse = frame.time(&mut app, Quality::Coarse, frames);
                println!(
                    "{name} {frames} {:.3} {:.3} {:.3} {:.3}",
                    full[frames / 2],
                    full[0],
                    coarse[frames / 2],
                    coarse[0]
                );
            }
            ["bench"] => return Err(fail("missing scene name".into())),
            _ => {
                // C's dump draws a frame after each event; so does replay.
                let steps = script::parse(line).map_err(|err| fail(err.message))?;
                for step in &steps {
                    script::replay(&mut app, step);
                    frame.draw(&mut app, Quality::Full);
                }
            }
        }
    }
    Ok(())
}

struct Frame {
    renderer: Renderer,
    canvas: Canvas,
}

impl Frame {
    fn draw(&mut self, app: &mut AppState, quality: Quality) {
        state::prepare(app);
        self.renderer.render(app, quality, 1.0, &mut self.canvas);
    }

    /// Milliseconds for each of `frames` frames at `quality`, after one not
    /// timed, sorted.
    fn time(&mut self, app: &mut AppState, quality: Quality, frames: usize) -> Vec<f64> {
        self.draw(app, quality);
        let mut times: Vec<f64> = (0..frames)
            .map(|_| {
                let start = Instant::now();
                self.draw(app, quality);
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        times.sort_by(f64::total_cmp);
        times
    }
}
