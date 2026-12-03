//! The `dgraphx` binary.
//!
//! `dgraphx` opens the window; `--variant <n>` starts on variant `n` of 3D
//! mode instead of the title screen, `--keys` presses keys first (X keysym
//! names, as in C's scene scripts and `xdotool`: `--keys "x Right Right L"`),
//! and `--script <file>` plays a scene script first (keys, drags and wheel
//! clicks; see `dgx_app::script`), in the order given. `--data <file>` reads
//! the polyhedron of 3D variant 4 from `file` instead of `data.txt` in the
//! working directory. `dgraphx --dump frame.png` (or `.ppm`) renders the same
//! frame headless instead. Without a display, the window fails with exit
//! status 1.
//!
//! `--2d` starts in 2D mode (`--variant` then picks a 2D variant, 0 to 5),
//! `--nodes <n>` with `n` interpolation nodes (2 to 100), and, with `--2d`,
//! `--spacing chebyshev` with Chebyshev nodes (`uniform` is the default):
//! what C's start-up prompts were for, which never ran (decision 0004).
//! `Ctrl` keeps the node count and resets the spacing, as in C.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dgx_app::Renderer;
use dgx_app::keymap::Key;
use dgx_app::script::{self, Step};
use dgx_app::state::{self, AppState, Command, Spacing};
use dgx_plot::Quality;
use dgx_render::Canvas;

const USAGE: &str = "usage: dgraphx [<start>] [--size <width>x<height>]
       dgraphx --dump <file.png|file.ppm> [<start>] [--size <width>x<height>] [--scale <factor>]
start: [--2d] [--variant <n>] [--nodes <n>] [--spacing uniform|chebyshev] [--keys \"<key> ...\"] [--script <file>] [--data <file>]";

/// The C version's window size, and the frame size of the benchmarks in the
/// migration plan.
const DEFAULT_SIZE: (usize, usize) = (state::WINDOW_SIZE.0 as usize, state::WINDOW_SIZE.1 as usize);

const MAX_SIDE: usize = 16_384;

#[derive(Debug, PartialEq)]
enum Cli {
    Help,
    /// Size in logical pixels.
    Window {
        size: (usize, usize),
        start: Start,
    },
    /// Size in logical pixels; the image is `scale` times larger.
    Dump {
        path: PathBuf,
        size: (usize, usize),
        start: Start,
        scale: f64,
    },
}

/// Where the app starts: on `variant` (0: the title screen) of 3D mode, or of
/// 2D mode if `two_d`, with `nodes` interpolation nodes and their `spacing`
/// if given, then after `steps` (keys, drags, wheel clicks), with the
/// polyhedron's file `data` if given.
#[derive(Debug, Default, PartialEq)]
struct Start {
    two_d: bool,
    variant: u8,
    nodes: Option<usize>,
    spacing: Option<Spacing>,
    steps: Vec<Step>,
    data: Option<PathBuf>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(Cli::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Window { size, start }) => window(size, &start),
        Ok(Cli::Dump {
            path,
            size,
            start,
            scale,
        }) => match dump(&path, size, &start, scale) {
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

/// The start-up state of a window of `size` logical pixels. A `q` among the
/// keys does nothing. Why the polyhedron is not shown, if it is not, goes to
/// stderr.
fn initial_state((width, height): (usize, usize), start: &Start) -> AppState {
    let mut app = AppState::default();
    if let Some(data) = &start.data {
        app.data_path = data.clone();
    }
    let resize = Command::Resize {
        width: width as f64,
        height: height as f64,
    };
    state::update(&mut app, resize);
    if start.two_d {
        state::update(&mut app, Command::ToggleMode);
    }
    if let Some(nodes) = start.nodes {
        app.nodes = nodes;
    }
    if let Some(spacing) = start.spacing {
        state::update(&mut app, Command::SetSpacing(spacing));
    }
    if start.variant > 0 {
        state::update(&mut app, Command::SelectVariant(start.variant));
    }
    for step in &start.steps {
        script::replay(&mut app, step);
    }
    state::prepare(&mut app);
    if let Some(notice) = &app.notice {
        eprintln!("dgraphx: {notice}");
    }
    app
}

#[cfg(feature = "window")]
fn window((width, height): (usize, usize), start: &Start) -> ExitCode {
    let state = initial_state((width, height), start);
    // parse_size bounds the sides, so they fit in u32.
    match dgx_app::window::run(state, (width as u32, height as u32)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dgraphx: {err}\n(--dump renders a frame without a window)");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(feature = "window"))]
fn window(_: (usize, usize), _: &Start) -> ExitCode {
    eprintln!("dgraphx: this build has no window (the window feature is off); use --dump");
    ExitCode::FAILURE
}

/// Render a frame of `size` logical pixels at display scale `scale`, as the
/// window would, and write it to `path`.
fn dump(path: &Path, size: (usize, usize), start: &Start, scale: f64) -> std::io::Result<()> {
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
    let state = initial_state(size, start);
    Renderer::new().render(&state, Quality::Full, scale, &mut canvas);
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
    let mut start = Start::default();
    let mut scale = None;
    let mut variant = None;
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
            "--2d" => start.two_d = true,
            "--variant" => {
                let value = args.next().ok_or("--variant needs a number")?;
                variant = Some(value);
            }
            "--nodes" => {
                let value = args.next().ok_or("--nodes needs a number")?;
                let (lo, hi) = state::NODE_RANGE;
                start.nodes = match value.parse::<usize>() {
                    Ok(n) if (lo..=hi).contains(&n) => Some(n),
                    _ => return Err(format!("bad node count '{value}', expected {lo} to {hi}")),
                };
            }
            "--spacing" => {
                let value = args.next().ok_or("--spacing needs uniform or chebyshev")?;
                start.spacing = Some(match value.as_str() {
                    "uniform" => Spacing::Uniform,
                    "chebyshev" => Spacing::Chebyshev,
                    _ => {
                        return Err(format!(
                            "bad spacing '{value}', expected uniform or chebyshev"
                        ));
                    }
                });
            }
            "--keys" => {
                let value = args.next().ok_or("--keys needs key names")?;
                for name in value.split_whitespace() {
                    let key = Key::from_keysym(name).ok_or_else(|| {
                        format!(
                            "unknown key '{name}' in --keys; use X keysym names such as \
                             Right, Return, BackSpace, Control_L, plus or x"
                        )
                    })?;
                    start.steps.push(Step::Key { key, count: 1 });
                }
            }
            "--script" => {
                let value = args.next().ok_or("--script needs a file name")?;
                let text = std::fs::read_to_string(value)
                    .map_err(|e| format!("cannot read {value}: {e}"))?;
                let steps = script::parse(&text).map_err(|e| format!("{value}: {e}"))?;
                start.steps.extend(steps);
            }
            "--data" => {
                let value = args.next().ok_or("--data needs a file name")?;
                start.data = Some(PathBuf::from(value));
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    // Checked once the mode is known, wherever --2d is.
    let mode = if start.two_d {
        state::Mode::TwoD
    } else {
        state::Mode::ThreeD
    };
    if let Some(value) = variant {
        let max = mode.max_variant();
        start.variant = match value.parse::<u8>() {
            Ok(n) if n <= max => n,
            _ => {
                let mode = if start.two_d { "2D" } else { "3D" };
                return Err(format!(
                    "bad variant '{value}', expected 0 to {max} in {mode}"
                ));
            }
        };
    }
    if start.spacing.is_some() && !start.two_d {
        return Err("--spacing needs --2d: Ctrl resets the spacing on the way to 2D".into());
    }
    Ok(match path {
        Some(path) => {
            let scale = scale.unwrap_or(1.0);
            let (w, h) = physical(size, scale);
            if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
                return Err(format!("{w}x{h} pixels at scale {scale} is too large"));
            }
            Cli::Dump {
                path,
                size,
                start,
                scale,
            }
        }
        None if scale.is_some() => {
            return Err("--scale needs --dump; the window takes the display's scale".into());
        }
        None => Cli::Window { size, start },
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

    fn variant(variant: u8) -> Start {
        Start {
            variant,
            ..Start::default()
        }
    }

    #[test]
    fn dump_with_default_size() {
        assert_eq!(
            parse_args(&args(&["--dump", "a.ppm"])),
            Ok(Cli::Dump {
                path: "a.ppm".into(),
                size: (800, 700),
                start: Start::default(),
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
                size: (64, 48),
                start: variant(1),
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
                size: (400, 350),
                start: Start::default(),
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
                size: (800, 700),
                start: Start::default()
            })
        );
        assert_eq!(
            parse_args(&args(&["--variant", "1", "--size", "640x480"])),
            Ok(Cli::Window {
                size: (640, 480),
                start: variant(1)
            })
        );
    }

    #[test]
    fn keys_are_keysym_names() {
        let Ok(Cli::Window { start, .. }) =
            parse_args(&args(&["--keys", " x  Right\tplus ", "--keys", "L"]))
        else {
            panic!("window")
        };
        let keys = [Key::Char('x'), Key::Right, Key::Char('+'), Key::Char('L')];
        assert_eq!(start.steps, keys.map(|key| Step::Key { key, count: 1 }));
        let err = parse_args(&args(&["--keys", "x Rigth"])).unwrap_err();
        assert!(err.starts_with("unknown key 'Rigth'"), "{err}");
    }

    #[test]
    fn the_polyhedron_can_come_from_another_file() {
        let Ok(Cli::Window { start, .. }) =
            parse_args(&args(&["--data", "cube.txt", "--variant", "4"]))
        else {
            panic!("window")
        };
        assert_eq!(start.data, Some(PathBuf::from("cube.txt")));
        assert!(parse_args(&args(&["--data"])).is_err());
        let golden = Start {
            variant: 4,
            data: Some(dgx_golden::dir().join("data.txt")),
            ..Start::default()
        };
        let app = initial_state((800, 700), &golden);
        assert_eq!((app.variant, app.faces.len()), (4, 12));
        let missing = Start {
            data: Some(std::env::temp_dir().join("dgraphx-no-such-data.txt")),
            ..golden
        };
        let app = initial_state((800, 700), &missing);
        assert_eq!(app.variant, 0);
        assert!(app.notice.unwrap().ends_with("not found"));
    }

    #[test]
    fn the_start_state_follows_the_keys() {
        let start = Start {
            variant: 1,
            steps: ["q", "c", "Control_L", "Control_L", "1", "x", "Right", "L"]
                .map(|name| Step::Key {
                    key: Key::from_keysym(name).unwrap(),
                    count: 1,
                })
                .to_vec(),
            ..Start::default()
        };
        let app = initial_state((640, 480), &start);
        assert_eq!(app.plane.size(), (640.0, 480.0));
        assert_eq!((app.variant, app.rotation_axis), (1, dgx_math::Axis::X));
        assert!(!app.flags.lit);
        // `c` moved the camera, then `1` placed it again: only the rotation is left.
        assert_eq!(app.camera.camera_pos(), 30.0);
        assert_ne!(
            app.camera.rotation(),
            dgx_math::Camera::initial().rotation()
        );
    }

    #[test]
    fn scripts_and_keys_play_in_order() {
        let dir = std::env::temp_dir().join(format!("dgraphx-main-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "key 1 # variant 1\ndrag 1 0 0 10 0 1\nshot here\n").unwrap();
        let file = file.to_str().unwrap();
        let parsed = parse_args(&args(&["--keys", "t", "--script", file, "--keys", "x"]));
        let Ok(Cli::Window { start, .. }) = parsed else {
            panic!("window")
        };
        let mut expected = vec![Step::Key {
            key: Key::Char('t'),
            count: 1,
        }];
        expected.extend(script::parse("key 1\ndrag 1 0 0 10 0 1\nshot here").unwrap());
        expected.push(Step::Key {
            key: Key::Char('x'),
            count: 1,
        });
        assert_eq!(start.steps, expected);
        let app = initial_state((800, 700), &start);
        assert_eq!(app.camera_mode, dgx_app::state::CameraMode::Trackball);
        assert_ne!(
            app.camera.rotation(),
            dgx_math::Camera::initial().rotation()
        );

        std::fs::write(dir.join("bad.txt"), "key 1\nscroll sideways\n").unwrap();
        let bad = dir.join("bad.txt");
        let err = parse_args(&args(&["--script", bad.to_str().unwrap()])).unwrap_err();
        assert!(
            err.ends_with("bad.txt: line 2: scroll goes up or down, not 'sideways'"),
            "{err}"
        );
        let missing = dir.join("missing.txt");
        let err = parse_args(&args(&["--script", missing.to_str().unwrap()])).unwrap_err();
        assert!(err.starts_with("cannot read "), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn start(list: &[&str]) -> Result<Start, String> {
        match parse_args(&args(list))? {
            Cli::Window { start, .. } | Cli::Dump { start, .. } => Ok(start),
            Cli::Help => Err("help".into()),
        }
    }

    #[test]
    fn two_d_flags_parse_in_any_order() {
        let expected = Start {
            two_d: true,
            variant: 5,
            nodes: Some(20),
            spacing: Some(Spacing::Chebyshev),
            ..Start::default()
        };
        let flags = [
            "--variant",
            "5",
            "--spacing",
            "chebyshev",
            "--nodes",
            "20",
            "--2d",
        ];
        assert_eq!(start(&flags), Ok(expected));
        let uniform = start(&["--2d", "--spacing", "uniform"]).unwrap();
        assert_eq!(uniform.spacing, Some(Spacing::Uniform));
        // The node count is kept across Ctrl, so it needs no --2d.
        assert_eq!(start(&["--nodes", "2"]).unwrap().nodes, Some(2));
    }

    #[test]
    fn two_d_flags_are_checked() {
        let err = |list: &[&str]| start(list).unwrap_err();
        assert_eq!(
            err(&["--variant", "6", "--2d"]),
            "bad variant '6', expected 0 to 5 in 2D"
        );
        assert_eq!(start(&["--variant", "6"]).unwrap().variant, 6);
        assert_eq!(
            err(&["--variant", "8"]),
            "bad variant '8', expected 0 to 7 in 3D"
        );
        for nodes in ["1", "101", "-3", "six"] {
            assert_eq!(
                err(&["--nodes", nodes]),
                format!("bad node count '{nodes}', expected 2 to 100")
            );
        }
        assert_eq!(
            err(&["--2d", "--spacing", "even"]),
            "bad spacing 'even', expected uniform or chebyshev"
        );
        assert!(err(&["--spacing", "chebyshev"]).starts_with("--spacing needs --2d"));
        assert!(err(&["--2d", "--nodes"]).ends_with("needs a number"));
        assert!(err(&["--2d", "--spacing"]).starts_with("--spacing needs uniform"));
    }

    /// A frame of `start` at C's size, as `--dump` renders it (the title
    /// screens differ only in their help, from row 489 down).
    fn frame(start: &Start) -> Vec<u32> {
        let mut canvas = Canvas::new(800, 700);
        let state = initial_state((800, 700), start);
        Renderer::new().render(&state, Quality::Full, 1.0, &mut canvas);
        canvas.color().to_vec()
    }

    fn keys(names: &str) -> Vec<Step> {
        names
            .split_whitespace()
            .map(|name| Step::Key {
                key: Key::from_keysym(name).unwrap(),
                count: 1,
            })
            .collect()
    }

    #[test]
    fn two_d_flags_start_where_the_keys_go() {
        let flags = start(&[
            "--2d",
            "--variant",
            "1",
            "--nodes",
            "10",
            "--spacing",
            "chebyshev",
        ])
        .unwrap();
        let app = initial_state((320, 240), &flags);
        assert_eq!((app.mode, app.variant), (state::Mode::TwoD, 1));
        assert_eq!((app.nodes, app.spacing), (10, Spacing::Chebyshev));
        let pressed = Start {
            steps: keys("Control_L 1 9 n n n n"),
            ..Start::default()
        };
        assert_eq!(frame(&flags), frame(&pressed));
        // The title screen of 2D mode.
        let title = start(&["--2d"]).unwrap();
        let ctrl = Start {
            steps: keys("Control_L"),
            ..Start::default()
        };
        assert_eq!(frame(&title), frame(&ctrl));
        assert_ne!(frame(&title), frame(&Start::default()));
    }

    #[test]
    fn ctrl_keeps_the_node_count_and_resets_the_spacing() {
        let three_d = Start {
            nodes: Some(20),
            steps: keys("Control_L 5"),
            ..Start::default()
        };
        assert_eq!(initial_state((320, 240), &three_d).nodes, 20);
        let mut two_d = start(&["--2d", "--spacing", "chebyshev"]).unwrap();
        two_d.steps = keys("Control_L Control_L");
        let app = initial_state((320, 240), &two_d);
        assert_eq!(
            (app.mode, app.spacing),
            (state::Mode::TwoD, Spacing::Uniform)
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_args(&args(&["--dump"])).is_err());
        assert!(parse_args(&args(&["--keys"])).is_err());
        assert!(parse_args(&args(&["--script"])).is_err());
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
