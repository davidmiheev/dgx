//! The `dgraphx` binary.
//!
//! There is no window yet: `dgraphx --dump frame.png` (or `.ppm`) renders the
//! start-up state headless. The interactive shell lands in Phase 3 (`docs/STEPS.md`).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dgx_app::render;
use dgx_app::state::AppState;
use dgx_plot::Quality;
use dgx_render::Canvas;

const USAGE: &str = "usage: dgraphx --dump <file.png|file.ppm> [--size <width>x<height>]";

/// Frame size of the benchmarks in the migration plan.
const DEFAULT_SIZE: (usize, usize) = (800, 700);

const MAX_SIDE: usize = 16_384;

#[derive(Debug, PartialEq)]
enum Cli {
    Help,
    Dump {
        path: PathBuf,
        width: usize,
        height: usize,
    },
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(Cli::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Dump {
            path,
            width,
            height,
        }) => match dump(&path, width, height) {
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

fn dump(path: &Path, width: usize, height: usize) -> std::io::Result<()> {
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
    let mut canvas = Canvas::new(width, height);
    render(&AppState::default(), Quality::Full, &mut canvas);
    let mut out = BufWriter::new(File::create(path)?);
    if png {
        #[cfg(feature = "export")]
        canvas.write_png(&mut out)?;
    } else {
        canvas.write_ppm(&mut out)?;
    }
    out.flush()
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut path = None;
    let mut size = DEFAULT_SIZE;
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
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    let path = path.ok_or("there is no interactive window yet; use --dump")?;
    Ok(Cli::Dump {
        path,
        width: size.0,
        height: size.1,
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
                height: 700
            })
        );
    }

    #[test]
    fn dump_with_size() {
        assert_eq!(
            parse_args(&args(&["--size", "64x48", "--dump", "a.ppm"])),
            Ok(Cli::Dump {
                path: "a.ppm".into(),
                width: 64,
                height: 48
            })
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_args(&args(&[])).is_err());
        assert!(parse_args(&args(&["--dump"])).is_err());
        assert!(parse_args(&args(&["--frobnicate"])).is_err());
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
