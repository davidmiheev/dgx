//! The `dgraphx` binary.
//!
//! `dgraphx` opens the window; `--variant <n>` starts on variant `n` of 3D
//! mode instead of the title screen. `dgraphx --dump frame.png` (or `.ppm`)
//! renders the same frame headless instead. Without a display, the window
//! fails with exit status 1.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dgx_app::Renderer;
use dgx_app::state::{self, AppState, Command};
use dgx_plot::Quality;
use dgx_render::Canvas;

const USAGE: &str = "usage: dgraphx [--size <width>x<height>] [--variant <n>]
       dgraphx --dump <file.png|file.ppm> [--size <width>x<height>] [--variant <n>] [--scale <factor>]";

/// The C version's window size (`WND_WDT`, `WND_HGT`), and the frame size of
/// the benchmarks in the migration plan.
const DEFAULT_SIZE: (usize, usize) = (800, 700);

const MAX_SIDE: usize = 16_384;

#[derive(Debug, PartialEq)]
enum Cli {
    Help,
    /// Size in logical pixels.
    Window {
        width: usize,
        height: usize,
        variant: u8,
    },
    /// Size in logical pixels; the image is `scale` times larger.
    Dump {
        path: PathBuf,
        width: usize,
        height: usize,
        variant: u8,
        scale: f64,
    },
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(Cli::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Window {
            width,
            height,
            variant,
        }) => window(width, height, variant),
        Ok(Cli::Dump {
            path,
            width,
            height,
            variant,
            scale,
        }) => match dump(&path, (width, height), variant, scale) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("dgraphx: cannot write {}: {err}", path.display());
                ExitCode::FAILURE
            }
        },
        Err(msg) => {
            eprintln!("dgraphx: {msg}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The start-up state, on `variant` of 3D mode (0: the title screen).
fn initial_state(variant: u8) -> AppState {
    let mut app = AppState::default();
    if variant > 0 {
        state::update(&mut app, Command::SelectVariant(variant));
    }
    app
}

#[cfg(feature = "window")]
fn window(width: usize, height: usize, variant: u8) -> ExitCode {
    // parse_size bounds the sides, so they fit in u32.
    let size = (width as u32, height as u32);
    match dgx_app::window::run(initial_state(variant), size) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dgraphx: {err}\n(--dump renders a frame without a window)");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(feature = "window"))]
fn window(_: usize, _: usize, _: u8) -> ExitCode {
    eprintln!("dgraphx: this build has no window (the window feature is off); use --dump");
    ExitCode::FAILURE
}

/// Render a frame of `size` logical pixels at display scale `scale`, as the
/// window would, and write it to `path`.
fn dump(path: &Path, size: (usize, usize), variant: u8, scale: f64) -> std::io::Result<()> {
    // Check the format before creating the file, so a bad name leaves nothing behind.
    let png = match path.extension().and_then(|e| e.to_str()) {
        Some("ppm") => false,
        Some("png") if cfg!(feature = "export") => true,
        _ => {
            return Err(std::io::Error::other(if cfg!(feature = "export") {
                "the file name must end in .png or .ppm"
            } else {
                "the file name must end in .ppm (PNG needs the export feature)"
            }));
        }
    };
    let (width, height) = physical(size, scale);
    let mut canvas = Canvas::new(width, height);
    Renderer::new().render(&initial_state(variant), Quality::Full, scale, &mut canvas);
    let mut out = BufWriter::new(File::create(path)?);
    if png {
        #[cfg(feature = "export")]
        canvas.write_png(&mut out)?;
    } else {
        canvas.write_ppm(&mut out)?;
    }
    out.flush()
}

/// Physical pixels of `size` logical pixels at `scale` (as winit rounds).
fn physical((width, height): (usize, usize), scale: f64) -> (usize, usize) {
    let side = |n: usize| (n as f64 * scale).round() as usize;
    (side(width), side(height))
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut path = None;
    let mut size = DEFAULT_SIZE;
    let mut variant = 0;
    let mut scale = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Cli::Help),
            "--dump" => {
                let value = args.next().ok_or("--dump needs a file name")?;
                path = Some(PathBuf::from(value));
            }
            "--size" => {
                let value = args.next().ok_or("--size needs <width>x<height>")?;
                size = parse_size(value)?;
            }
            "--scale" => {
                let value = args.next().ok_or("--scale needs a factor")?;
                scale = match value.parse::<f64>() {
                    Ok(s) if (0.25..=8.0).contains(&s) => Some(s),
                    _ => return Err(format!("bad scale '{value}', expected 0.25 to 8")),
                };
            }
            "--variant" => {
                let value = args.next().ok_or("--variant needs a number")?;
                variant = match value.parse::<u8>() {
                    Ok(n) if n <= state::Mode::ThreeD.max_variant() => n,
                    _ => return Err(format!("bad variant '{value}', expected 0 to 7")),
                };
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    let (width, height) = size;
    Ok(match path {
        Some(path) => {
            let scale = scale.unwrap_or(1.0);
            let (w, h) = physical(size, scale);
            if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
                return Err(format!("{w}x{h} pixels at scale {scale} is too large"));
            }
            Cli::Dump {
                path,
                width,
                height,
                variant,
                scale,
            }
        }
        None if scale.is_some() => {
            return Err("--scale needs --dump; the window takes the display's scale".into());
        }
        None => Cli::Window {
            width,
            height,
            variant,
        },
    })
}

fn parse_size(value: &str) -> Result<(usize, usize), String> {
    let bad = || format!("bad size '{value}', expected <width>x<height>");
    let (w, h) = value.split_once('x').ok_or_else(bad)?;
    let side = |s: &str| match s.parse::<usize>() {
        Ok(n) if (1..=MAX_SIDE).contains(&n) => Ok(n),
        _ => Err(bad()),
    };
    Ok((side(w)?, side(h)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn dump_with_default_size() {
        assert_eq!(
            parse_args(&args(&["--dump", "a.ppm"])),
            Ok(Cli::Dump {
                path: "a.ppm".into(),
                width: 800,
                height: 700,
                variant: 0,
                scale: 1.0
            })
        );
    }

    #[test]
    fn dump_with_size_and_variant() {
        assert_eq!(
            parse_args(&args(&[
                "--size",
                "64x48",
                "--dump",
                "a.ppm",
                "--variant",
                "1"
            ])),
            Ok(Cli::Dump {
                path: "a.ppm".into(),
                width: 64,
                height: 48,
                variant: 1,
                scale: 1.0
            })
        );
    }

    #[test]
    fn dump_at_a_scale() {
        assert_eq!(
            parse_args(&args(&[
                "--dump", "a.ppm", "--size", "400x350", "--scale", "2"
            ])),
            Ok(Cli::Dump {
                path: "a.ppm".into(),
                width: 400,
                height: 350,
                variant: 0,
                scale: 2.0
            })
        );
        assert_eq!(physical((400, 350), 1.5), (600, 525));
        assert!(parse_args(&args(&["--scale", "2"])).is_err(), "window");
        assert!(parse_args(&args(&["--dump", "a.ppm", "--scale", "0"])).is_err());
        assert!(
            parse_args(&args(&[
                "--dump", "a.ppm", "--size", "9000x10", "--scale", "2"
            ]))
            .is_err()
        );
    }

    #[test]
    fn no_dump_opens_the_window() {
        assert_eq!(
            parse_args(&args(&[])),
            Ok(Cli::Window {
                width: 800,
                height: 700,
                variant: 0
            })
        );
        assert_eq!(
            parse_args(&args(&["--variant", "1", "--size", "640x480"])),
            Ok(Cli::Window {
                width: 640,
                height: 480,
                variant: 1
            })
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_args(&args(&["--dump"])).is_err());
        assert!(parse_args(&args(&["--frobnicate"])).is_err());
        assert!(parse_args(&args(&["--dump", "a.ppm", "--variant", "8"])).is_err());
        for size in ["64", "0x10", "10x", "x10", "-1x5", "99999x10"] {
            assert!(parse_size(size).is_err(), "{size}");
        }
    }

    #[test]
    fn help_stops_parsing() {
        assert_eq!(
            parse_args(&args(&["--bogus", "-h"])),
            Err("unknown argument '--bogus'".into())
        );
        assert_eq!(parse_args(&args(&["-h", "--bogus"])), Ok(Cli::Help));
    }
}
