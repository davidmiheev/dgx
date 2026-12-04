//! The `dgraphx` binary. `dgraphx --help` lists its flags; `clap` parses
//! them (step 5.1).
//!
//! `dgraphx` opens the window; `--dump frame.png` (or `.ppm`) renders the
//! same frame headless instead. Without a display, the window fails with exit
//! status 1; bad flags exit with status 2.
//!
//! The start flags apply in this order, wherever they are: `--set` (what `i`
//! edits: `--set "u=sin(x*y)"`, `--set iters=200`), `--data`, `--2d`,
//! `--nodes`, `--spacing`, `--variant`; then `--keys` (X keysym names, as in
//! C's scene scripts and `xdotool`: `--keys "x Right Right L"`) and
//! `--script <file>` (keys, drags and wheel clicks; see `dgx_app::script`),
//! in the order given. `--2d`, `--nodes` and `--spacing` stand for C's
//! start-up prompts, which never ran (decision 0004); `Ctrl` keeps the node
//! count and resets the spacing, as in C.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};
use dgx_app::Renderer;
use dgx_app::editor::{self, Target};
use dgx_app::keymap::Key;
use dgx_app::script::{self, Step};
use dgx_app::state::{self, AppState, Command, Spacing};
use dgx_plot::Quality;
use dgx_render::Canvas;

/// The C version's window size, and the frame size of the benchmarks in the
/// migration plan.
const DEFAULT_SIZE: (usize, usize) = (state::WINDOW_SIZE.0 as usize, state::WINDOW_SIZE.1 as usize);

const MAX_SIDE: usize = 16_384;

const EXAMPLES: &str = "Examples:
  dgraphx --variant 1                           the window, on 3D variant 1
  dgraphx --dump frame.png --variant 1          the same frame, headless
  dgraphx --variant 1 --set \"u=sin(x)*cos(y)\"   another surface
  dgraphx --variant 1 --keys \"x Right Right L\"  after some keys
  dgraphx --2d --variant 2 --nodes 20 --spacing chebyshev
                                                a spline on 20 Chebyshev nodes";

/// DGraphX: surfaces, curves, polyhedra and solvers in 3D, graphs and
/// interpolation in 2D, drawn in software.
#[derive(Debug, Parser)]
#[command(name = "dgraphx", version, after_help = EXAMPLES)]
struct Args {
    /// Render the first frame to FILE (.png or .ppm) instead of opening the
    /// window
    #[arg(long, value_name = "FILE")]
    dump: Option<PathBuf>,
    /// The window's size, or the frame's, in logical pixels [default: 800x700]
    #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = parse_size)]
    size: Option<(usize, usize)>,
    /// The display scale of --dump's frame, 0.25 to 8 [default: 1]; the
    /// window takes the display's
    #[arg(long, value_name = "FACTOR", requires = "dump", value_parser = parse_scale)]
    scale: Option<f64>,
    /// Start in 2D mode
    #[arg(long = "2d")]
    two_d: bool,
    /// Start on variant N: 1 to 7 in 3D, 1 to 5 in 2D, 0 for the title screen
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    variant: Option<u8>,
    /// Start with N interpolation nodes, 2 to 100 [default: 6]
    #[arg(long, value_name = "N", allow_negative_numbers = true, value_parser = parse_nodes)]
    nodes: Option<usize>,
    /// Start with the nodes spaced so; needs --2d, as Ctrl resets the spacing
    #[arg(long, value_name = "SPACING", requires = "two_d")]
    spacing: Option<SpacingArg>,
    /// Set what i edits: an expression (f, u, v, w, cx, cy, cz, px, py, pz) or
    /// iters, the solvers' sweep cap. Repeatable
    #[arg(long = "set", value_name = "NAME=TEXT", value_parser = parse_set)]
    sets: Vec<(Target, String)>,
    /// Press keys first, by X keysym name: "x Right Right L". Repeatable, in
    /// order with --script
    #[arg(long, value_name = "KEYS", value_parser = parse_keys)]
    keys: Vec<Steps>,
    /// Play a scene script first (keys, drags, wheel clicks). Repeatable, in
    /// order with --keys
    #[arg(long, value_name = "FILE", value_parser = parse_script)]
    script: Vec<Steps>,
    /// Read the polyhedron of 3D variant 4 from FILE [default: data.txt]
    #[arg(long, value_name = "FILE")]
    data: Option<PathBuf>,
}

/// `--spacing`'s values.
#[derive(Clone, Copy, Debug, ValueEnum)]
enum SpacingArg {
    /// Evenly spaced, the ends included (8)
    Uniform,
    /// Chebyshev nodes (9)
    Chebyshev,
}

/// The steps of one `--keys` or `--script`.
#[derive(Clone, Debug)]
struct Steps(Vec<Step>);

#[derive(Debug, PartialEq)]
enum Cli {
    /// Size in logical pixels.
    Window { size: (usize, usize), start: Start },
    /// Size in logical pixels; the image is `scale` times larger.
    Dump {
        path: PathBuf,
        size: (usize, usize),
        start: Start,
        scale: f64,
    },
}

/// Where the app starts: with the values of `sets`, on `variant` (0: the
/// title screen) of 3D mode, or of 2D mode if `two_d`, with `nodes`
/// interpolation nodes and their `spacing` if given, then after `steps`
/// (keys, drags, wheel clicks), with the polyhedron's file `data` if given.
#[derive(Debug, Default, PartialEq)]
struct Start {
    sets: Vec<(Target, String)>,
    two_d: bool,
    variant: u8,
    nodes: Option<usize>,
    spacing: Option<Spacing>,
    steps: Vec<Step>,
    data: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = match parse_args(std::env::args_os()) {
        Ok(cli) => cli,
        Err(err) => {
            // --help and --version print to stdout with status 0, bad flags
            // to stderr with status 2.
            let _ = err.print();
            return ExitCode::from(err.exit_code() as u8);
        }
    };
    match cli {
        Cli::Window { size, start } => window(size, &start),
        Cli::Dump {
            path,
            size,
            start,
            scale,
        } => match dump(&path, size, &start, scale) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("dgraphx: cannot write {}: {err}", path.display());
                ExitCode::FAILURE
            }
        },
    }
}

/// The start-up state of a window of `size` logical pixels. A `q` among the
/// keys does nothing. Why the polyhedron is not shown, if it is not, goes to
/// stderr.
fn initial_state((width, height): (usize, usize), start: &Start) -> AppState {
    let mut app = AppState::default();
    for (target, text) in &start.sets {
        editor::set(&mut app, *target, text).expect("--set values are checked when parsed");
    }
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

/// The command line `argv` (the program's name first) as what to do. The
/// error is clap's, for its usage text and exit status; `--help` and
/// `--version` come back as errors too.
fn parse_args<I>(argv: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator,
    I::Item: Into<OsString> + Clone,
{
    let mut command = Args::command();
    let matches = command.try_get_matches_from_mut(argv)?;
    let args = Args::from_arg_matches(&matches)?;
    let mut invalid = |message: String| command.error(ErrorKind::ValueValidation, message);
    // Checked once the mode is known, wherever --2d is.
    let mode = if args.two_d {
        state::Mode::TwoD
    } else {
        state::Mode::ThreeD
    };
    let variant = args.variant.unwrap_or(0);
    let max = mode.max_variant();
    if variant > max {
        let mode = if args.two_d { "2D" } else { "3D" };
        return Err(invalid(format!(
            "invalid value '{variant}' for '--variant <N>': expected 0 to {max} in {mode}"
        )));
    }
    // --keys and --script, in the order given.
    let mut steps: Vec<(usize, Steps)> = Vec::new();
    for (id, values) in [("keys", args.keys), ("script", args.script)] {
        let at = matches.indices_of(id).into_iter().flatten();
        steps.extend(at.zip(values));
    }
    steps.sort_by_key(|&(at, _)| at);
    let start = Start {
        sets: args.sets,
        two_d: args.two_d,
        variant,
        nodes: args.nodes,
        spacing: args.spacing.map(|spacing| match spacing {
            SpacingArg::Uniform => Spacing::Uniform,
            SpacingArg::Chebyshev => Spacing::Chebyshev,
        }),
        steps: steps.into_iter().flat_map(|(_, steps)| steps.0).collect(),
        data: args.data,
    };
    let size = args.size.unwrap_or(DEFAULT_SIZE);
    Ok(match args.dump {
        Some(path) => {
            let scale = args.scale.unwrap_or(1.0);
            let (w, h) = physical(size, scale);
            if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
                return Err(invalid(format!(
                    "{w}x{h} pixels at scale {scale} is too large (at most {MAX_SIDE} a side)"
                )));
            }
            Cli::Dump {
                path,
                size,
                start,
                scale,
            }
        }
        None => Cli::Window { size, start },
    })
}

fn parse_size(value: &str) -> Result<(usize, usize), String> {
    let bad = || format!("expected <width>x<height>, each 1 to {MAX_SIDE}");
    let (w, h) = value.split_once('x').ok_or_else(bad)?;
    let side = |s: &str| match s.parse::<usize>() {
        Ok(n) if (1..=MAX_SIDE).contains(&n) => Ok(n),
        _ => Err(bad()),
    };
    Ok((side(w)?, side(h)?))
}

fn parse_scale(value: &str) -> Result<f64, String> {
    match value.parse::<f64>() {
        Ok(s) if (0.25..=8.0).contains(&s) => Ok(s),
        _ => Err("expected 0.25 to 8".into()),
    }
}

fn parse_nodes(value: &str) -> Result<usize, String> {
    let (lo, hi) = state::NODE_RANGE;
    match value.parse::<usize>() {
        Ok(n) if (lo..=hi).contains(&n) => Ok(n),
        _ => Err(format!("expected {lo} to {hi}")),
    }
}

/// `<name>=<text>`: a target of the editor and text it takes.
fn parse_set(value: &str) -> Result<(Target, String), String> {
    let names = || {
        let names: Vec<&str> = Target::ALL.iter().map(|t| t.name()).collect();
        names.join(", ")
    };
    let Some((name, text)) = value.split_once('=') else {
        return Err(format!(
            "expected <name>=<text>, a name being one of {}",
            names()
        ));
    };
    let target = Target::from_name(name.trim())
        .ok_or_else(|| format!("no '{}' to set; expected one of {}", name.trim(), names()))?;
    if text.trim().is_empty() {
        return Err(format!("{} is empty", target.label()));
    }
    editor::check(target, text).map_err(|err| format!("{}: {err}", target.label()))?;
    Ok((target, text.to_owned()))
}

fn parse_keys(value: &str) -> Result<Steps, String> {
    let step = |name: &str| {
        let key = Key::from_keysym(name).ok_or_else(|| {
            format!(
                "unknown key '{name}'; use X keysym names such as Right, Return, BackSpace, \
                 Control_L, plus or x"
            )
        })?;
        Ok(Step::Key { key, count: 1 })
    };
    value
        .split_whitespace()
        .map(step)
        .collect::<Result<_, _>>()
        .map(Steps)
}

fn parse_script(value: &str) -> Result<Steps, String> {
    let text = std::fs::read_to_string(value).map_err(|err| format!("cannot read it: {err}"))?;
    script::parse(&text)
        .map(Steps)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dgx_expr::Slot;

    fn parse(list: &[&str]) -> Result<Cli, clap::Error> {
        parse_args(std::iter::once("dgraphx").chain(list.iter().copied()))
    }

    /// The message of a bad command line, which exits with status 2.
    fn error(list: &[&str]) -> String {
        let err = parse(list).unwrap_err();
        assert_eq!(err.exit_code(), 2, "{list:?}: {err}");
        err.to_string()
    }

    fn variant(variant: u8) -> Start {
        Start {
            variant,
            ..Start::default()
        }
    }

    #[test]
    fn the_flags_are_well_formed() {
        Args::command().debug_assert();
    }

    #[test]
    fn dump_with_default_size() {
        assert_eq!(
            parse(&["--dump", "a.ppm"]).unwrap(),
            Cli::Dump {
                path: "a.ppm".into(),
                size: (800, 700),
                start: Start::default(),
                scale: 1.0
            }
        );
    }

    #[test]
    fn dump_with_size_and_variant() {
        assert_eq!(
            parse(&["--size", "64x48", "--dump", "a.ppm", "--variant", "1"]).unwrap(),
            Cli::Dump {
                path: "a.ppm".into(),
                size: (64, 48),
                start: variant(1),
                scale: 1.0
            }
        );
    }

    #[test]
    fn dump_at_a_scale() {
        assert_eq!(
            parse(&["--dump", "a.ppm", "--size", "400x350", "--scale", "2"]).unwrap(),
            Cli::Dump {
                path: "a.ppm".into(),
                size: (400, 350),
                start: Start::default(),
                scale: 2.0
            }
        );
        assert_eq!(physical((400, 350), 1.5), (600, 525));
        let window = error(&["--scale", "2"]);
        assert!(
            window.contains("required arguments were not provided"),
            "{window}"
        );
        assert!(window.contains("--dump <FILE>"), "{window}");
        assert!(error(&["--dump", "a.ppm", "--scale", "0"]).contains("expected 0.25 to 8"));
        let large = error(&["--dump", "a.ppm", "--size", "9000x10", "--scale", "2"]);
        assert!(
            large.contains("18000x20 pixels at scale 2 is too large"),
            "{large}"
        );
    }

    #[test]
    fn no_dump_opens_the_window() {
        assert_eq!(
            parse(&[]).unwrap(),
            Cli::Window {
                size: (800, 700),
                start: Start::default()
            }
        );
        assert_eq!(
            parse(&["--variant", "1", "--size", "640x480"]).unwrap(),
            Cli::Window {
                size: (640, 480),
                start: variant(1)
            }
        );
    }

    #[test]
    fn keys_are_keysym_names() {
        let Ok(Cli::Window { start, .. }) = parse(&["--keys", " x  Right\tplus ", "--keys", "L"])
        else {
            panic!("window")
        };
        let keys = [Key::Char('x'), Key::Right, Key::Char('+'), Key::Char('L')];
        assert_eq!(start.steps, keys.map(|key| Step::Key { key, count: 1 }));
        let err = error(&["--keys", "x Rigth"]);
        assert!(
            err.contains("for '--keys <KEYS>': unknown key 'Rigth'"),
            "{err}"
        );
    }

    #[test]
    fn the_polyhedron_can_come_from_another_file() {
        let Ok(Cli::Window { start, .. }) = parse(&["--data", "cube.txt", "--variant", "4"]) else {
            panic!("window")
        };
        assert_eq!(start.data, Some(PathBuf::from("cube.txt")));
        assert!(error(&["--data"]).contains("a value is required for '--data <FILE>'"));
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
        let parsed = parse(&[
            "--keys", "t", "--script", file, "--keys", "x", "--keys", "y", "--script", file,
        ]);
        let Ok(Cli::Window { start, .. }) = parsed else {
            panic!("window")
        };
        let key = |c| Step::Key {
            key: Key::Char(c),
            count: 1,
        };
        let script = script::parse("key 1\ndrag 1 0 0 10 0 1\nshot here").unwrap();
        let mut expected = vec![key('t')];
        expected.extend(script.iter().cloned());
        expected.extend([key('x'), key('y')]);
        expected.extend(script);
        assert_eq!(start.steps, expected);
        let app = initial_state((800, 700), &start);
        assert_eq!(app.camera_mode, dgx_app::state::CameraMode::Trackball);
        assert_ne!(
            app.camera.rotation(),
            dgx_math::Camera::initial().rotation()
        );

        std::fs::write(dir.join("bad.txt"), "key 1\nscroll sideways\n").unwrap();
        let bad = dir.join("bad.txt");
        let err = error(&["--script", bad.to_str().unwrap()]);
        assert!(
            err.contains(
                "bad.txt' for '--script <FILE>': line 2: scroll goes up or down, not 'sideways'"
            ),
            "{err}"
        );
        let missing = dir.join("missing.txt");
        let err = error(&["--script", missing.to_str().unwrap()]);
        assert!(err.contains("cannot read it: "), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn start(list: &[&str]) -> Start {
        match parse(list).unwrap() {
            Cli::Window { start, .. } | Cli::Dump { start, .. } => start,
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
        assert_eq!(start(&flags), expected);
        let uniform = start(&["--2d", "--spacing", "uniform"]);
        assert_eq!(uniform.spacing, Some(Spacing::Uniform));
        // The node count is kept across Ctrl, so it needs no --2d.
        assert_eq!(start(&["--nodes", "2"]).nodes, Some(2));
    }

    #[test]
    fn two_d_flags_are_checked() {
        let err = error(&["--variant", "6", "--2d"]);
        assert!(
            err.contains("invalid value '6' for '--variant <N>': expected 0 to 5 in 2D"),
            "{err}"
        );
        assert_eq!(start(&["--variant", "6"]).variant, 6);
        let err = error(&["--variant", "8"]);
        assert!(err.contains("expected 0 to 7 in 3D"), "{err}");
        for nodes in ["1", "101", "-3", "six"] {
            let err = error(&["--nodes", nodes]);
            let message = format!("invalid value '{nodes}' for '--nodes <N>': expected 2 to 100");
            assert!(err.contains(&message), "{err}");
        }
        let err = error(&["--2d", "--spacing", "even"]);
        assert!(
            err.contains("invalid value 'even' for '--spacing <SPACING>'"),
            "{err}"
        );
        assert!(
            err.contains("[possible values: uniform, chebyshev]"),
            "{err}"
        );
        let err = error(&["--spacing", "chebyshev"]);
        assert!(
            err.contains("required arguments were not provided:\n  --2d"),
            "{err}"
        );
        assert!(error(&["--2d", "--nodes"]).contains("a value is required for '--nodes <N>'"));
        assert!(error(&["--2d", "--spacing"]).contains("a value is required for '--spacing"));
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
        ]);
        let app = initial_state((320, 240), &flags);
        assert_eq!((app.mode, app.variant), (state::Mode::TwoD, 1));
        assert_eq!((app.nodes, app.spacing), (10, Spacing::Chebyshev));
        let pressed = Start {
            steps: keys("Control_L 1 9 n n n n"),
            ..Start::default()
        };
        assert_eq!(frame(&flags), frame(&pressed));
        // The title screen of 2D mode.
        let title = start(&["--2d"]);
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
        let mut two_d = start(&["--2d", "--spacing", "chebyshev"]);
        two_d.steps = keys("Control_L Control_L");
        let app = initial_state((320, 240), &two_d);
        assert_eq!(
            (app.mode, app.spacing),
            (state::Mode::TwoD, Spacing::Uniform)
        );
    }

    #[test]
    fn set_takes_what_the_editor_takes() {
        let sets = start(&[
            "--set",
            "u=x*y",
            "--set",
            " cx = cos(t)",
            "--set",
            "iters=50",
            "--set",
            "u=sin(x)*cos(y)",
        ])
        .sets;
        let expected = [
            (Target::Expr(Slot::U), "x*y"),
            (Target::Expr(Slot::Cx), " cos(t)"),
            (Target::Iters, "50"),
            (Target::Expr(Slot::U), "sin(x)*cos(y)"),
        ];
        assert_eq!(sets, expected.map(|(t, text)| (t, text.to_owned())));
        // The last of a name wins.
        let app = initial_state((320, 240), &Start { sets, ..variant(1) });
        assert_eq!(app.exprs.source(Slot::U), "sin(x)*cos(y)");
        assert_eq!(app.exprs.get(Slot::Cx).eval(&[0.0]), 1.0);
        assert_eq!(app.max_iter, 50);

        for (set, message) in [
            (
                "u",
                "expected <name>=<text>, a name being one of f, u, v, w, cx, cy, cz, px, py, pz, iters",
            ),
            ("z=1", "no 'z' to set; expected one of f, u,"),
            ("u= ", "u(x, y) is empty"),
            ("u=x*z", "u(x, y): unknown name 'z' at position 2"),
            ("f=sin(x", "f(x): "),
            ("iters=0", "iters: expected a number above 0 at position 0"),
            (
                "iters=12abc",
                "iters: expected a whole number at position 2",
            ),
        ] {
            let err = error(&["--set", set]);
            let value = format!("invalid value '{set}' for '--set <NAME=TEXT>': {message}");
            assert!(err.contains(&value), "{err}");
        }
    }

    #[test]
    fn set_renders_the_frame_the_editor_gives() {
        let flags = start(&["--variant", "1", "--set", "u=sin(x)*cos(y)"]);
        let typed =
            script::parse("key 1\nkey i\nkey BackSpace 60\ntype sin(x)*cos(y)\nkey Return\n")
                .unwrap();
        let typed = Start {
            steps: typed,
            ..Start::default()
        };
        assert_eq!(frame(&flags), frame(&typed));
        assert_ne!(frame(&flags), frame(&variant(1)));
        // In 2D, before Ctrl: the graph of f in variant 1.
        let flags = start(&["--2d", "--variant", "1", "--set", "f=x*x/4"]);
        let typed = Start {
            steps: script::parse(
                "key Control_L\nkey 1\nkey i\nkey BackSpace 20\ntype x*x/4\nkey Return",
            )
            .unwrap(),
            ..Start::default()
        };
        assert_eq!(frame(&flags), frame(&typed));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(error(&["--dump"]).contains("a value is required for '--dump <FILE>'"));
        assert!(error(&["--keys"]).contains("a value is required"));
        assert!(error(&["--script"]).contains("a value is required"));
        assert!(error(&["--frobnicate"]).contains("unexpected argument '--frobnicate'"));
        assert!(error(&["--varient", "1"]).contains("a similar argument exists: '--variant'"));
        assert!(error(&["--dump", "a.ppm", "--variant", "8"]).contains("expected 0 to 7 in 3D"));
        for size in ["64", "0x10", "10x", "x10", "-1x5", "99999x10"] {
            assert!(parse_size(size).is_err(), "{size}");
        }
        let err = error(&["--size", "64"]);
        assert!(
            err.contains("expected <width>x<height>, each 1 to 16384"),
            "{err}"
        );
    }

    #[test]
    fn help_and_version_stop_parsing() {
        let kind = |list: &[&str]| parse(list).unwrap_err().kind();
        assert_eq!(kind(&["--bogus", "-h"]), ErrorKind::UnknownArgument);
        assert_eq!(kind(&["-h", "--bogus"]), ErrorKind::DisplayHelp);
        assert_eq!(kind(&["--help"]), ErrorKind::DisplayHelp);
        let version = parse(&["--version", "--bogus"]).unwrap_err();
        assert_eq!(version.kind(), ErrorKind::DisplayVersion);
        assert_eq!(version.exit_code(), 0);
        let expected = format!("dgraphx {}\n", env!("CARGO_PKG_VERSION"));
        assert_eq!(version.to_string(), expected);
        let help = parse(&["-h"]).unwrap_err();
        assert_eq!(help.exit_code(), 0);
        let help = help.to_string();
        for flag in [
            "--dump",
            "--size",
            "--scale",
            "--2d",
            "--variant",
            "--nodes",
            "--spacing",
            "--set",
            "--keys",
            "--script",
            "--data",
            "--version",
        ] {
            assert!(
                help.contains(&format!("{flag} ")),
                "{flag} missing:\n{help}"
            );
        }
    }
}
