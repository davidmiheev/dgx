//! The `dgraphx` binary. `dgraphx --help` lists its flags; `clap` parses
//! them (step 5.1).
//!
//! `dgraphx` opens the window; `--dump frame.png` (or `.ppm`) renders the
//! same frame headless instead. Without a display, the window fails with exit
//! status 1; bad flags, or a bad config file, exit with status 2.
//!
//! The start options come from the flags and from the config file
//! ([`dgx_app::config`]: `dgraphx/config.toml` in the user's config
//! directory, or `--config <file>`; `--no-config` reads none). A flag
//! replaces the file's value for its key, with these rules (decision 0005):
//!
//! - `--set` values, keys and scripts add to the file's, after them.
//! - The nodes are a count with a spacing, or nodes given by hand: `--nodes`
//!   or `--spacing` drop the file's `nodes-at`, `--nodes-at` its `nodes` and
//!   `spacing`.
//! - `--3d` starts in 3D whatever the file's `2d`, without its `spacing` and
//!   `nodes-at`, which only a start in 2D takes (`Ctrl` resets them).
//!
//! They apply in this order, wherever they are: `--set` (what `i` edits:
//! `--set "u=sin(x*y)"`, `--set iters=200`), `--data`, `--segment`, `--2d`,
//! `--nodes`, `--spacing` or `--nodes-at`, `--variant`; then `--keys` (X
//! keysym names, as in C's scene scripts and `xdotool`: `--keys "x Right
//! Right L"`) and `--script <file>` (keys, drags and wheel clicks; see
//! `dgx_app::script`), the file's first, then the flags' in the order given.
//! `--2d`, `--nodes`, `--spacing`, `--nodes-at` and `--segment` stand for C's
//! start-up prompts, which never ran (decisions 0004 and 0006); `Ctrl` keeps
//! the node count and the segment, and resets the spacing, as in C.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};
use dgx_app::config::{self, Config};
use dgx_app::editor::{self, Target};
use dgx_app::options::{self, MAX_SIDE};
use dgx_app::script::{self, Step};
use dgx_app::state::{self, AppState, Command, Mode, Spacing};
use dgx_app::{Renderer, SEGMENT};
use dgx_plot::Quality;
use dgx_render::Canvas;

/// The C version's window size, and the frame size of the benchmarks in the
/// migration plan.
const DEFAULT_SIZE: (usize, usize) = (state::WINDOW_SIZE.0 as usize, state::WINDOW_SIZE.1 as usize);

const EXAMPLES: &str = "Examples:
  dgraphx --variant 1                           the window, on 3D variant 1
  dgraphx --dump frame.png --variant 1          the same frame, headless
  dgraphx --variant 1 --set \"u=sin(x)*cos(y)\"   another surface
  dgraphx --variant 1 --keys \"x Right Right L\"  after some keys
  dgraphx --2d --variant 2 --nodes 20 --spacing chebyshev
                                                a spline on 20 Chebyshev nodes
  dgraphx --2d --variant 1 --segment 0,10 --nodes-at 1,2,6
                                                Hermite on 0, 1, 2, 6 and 10

The start options can also be set in dgraphx/config.toml in the config
directory ($XDG_CONFIG_HOME or ~/.config, ~/Library/Application Support on
macOS, %APPDATA% on Windows), by the flags' names: variant = 1, 2d = true,
[set] u = \"x*y\". Flags override it.";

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
    #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = options::size)]
    size: Option<(usize, usize)>,
    /// The display scale of --dump's frame, 0.25 to 8 [default: 1]; the
    /// window takes the display's
    #[arg(long, value_name = "FACTOR", requires = "dump", value_parser = parse_scale)]
    scale: Option<f64>,
    /// Start in 2D mode
    #[arg(long = "2d")]
    two_d: bool,
    /// Start in 3D mode, the default, whatever the config file says
    #[arg(long = "3d", conflicts_with = "two_d")]
    three_d: bool,
    /// Start on variant N: 1 to 7 in 3D, 1 to 5 in 2D, 0 for the title screen
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    variant: Option<u8>,
    /// Start with N interpolation nodes, 2 to 100 [default: 6]
    #[arg(long, value_name = "N", allow_negative_numbers = true, value_parser = options::parse_nodes)]
    nodes: Option<usize>,
    /// Start with the nodes spaced so; in 2D only, as Ctrl resets the spacing
    #[arg(long, value_name = "SPACING")]
    spacing: Option<SpacingArg>,
    /// Start with these nodes between the segment's ends, given by hand:
    /// "-2,0.5,3"; in 2D only. n and b add and remove one, 8 and 9 place
    /// as many again
    #[arg(
        long,
        value_name = "X,...",
        allow_hyphen_values = true,
        value_parser = parse_numbers,
        conflicts_with_all = ["nodes", "spacing"]
    )]
    nodes_at: Option<Numbers>,
    /// Interpolate on the segment from A to B, with the view centred on it
    /// [default: -5,5]
    #[arg(long, value_name = "A,B", allow_hyphen_values = true, value_parser = parse_segment)]
    segment: Option<(f64, f64)>,
    /// Set what i edits: an expression (f, u, v, w, cx, cy, cz, px, py, pz) or
    /// iters, the solvers' sweep cap. Repeatable
    #[arg(long = "set", value_name = "NAME=TEXT", value_parser = options::parse_set)]
    sets: Vec<(Target, String)>,
    /// Press keys first, by X keysym name: "x Right Right L". Repeatable, in
    /// order with --script; q and e (quit, save) do nothing there
    #[arg(long, value_name = "KEYS", value_parser = parse_keys)]
    keys: Vec<Steps>,
    /// Play a scene script first (keys, drags, wheel clicks). Repeatable, in
    /// order with --keys
    #[arg(long, value_name = "FILE", value_parser = parse_script)]
    script: Vec<Steps>,
    /// Read the polyhedron of 3D variant 4 from FILE [default: data.txt]
    #[arg(long, value_name = "FILE")]
    data: Option<PathBuf>,
    /// Read the start options from FILE instead of the config directory's
    /// dgraphx/config.toml
    #[arg(long, value_name = "FILE", conflicts_with = "no_config")]
    config: Option<PathBuf>,
    /// Read no config file
    #[arg(long)]
    no_config: bool,
}

/// `--spacing`'s values.
#[derive(Clone, Copy, Debug, ValueEnum)]
enum SpacingArg {
    /// Evenly spaced, the ends included (8)
    Uniform,
    /// Chebyshev nodes (9)
    Chebyshev,
}

impl From<SpacingArg> for Spacing {
    fn from(spacing: SpacingArg) -> Spacing {
        match spacing {
            SpacingArg::Uniform => Spacing::Uniform,
            SpacingArg::Chebyshev => Spacing::Chebyshev,
        }
    }
}

/// The steps of one `--keys` or `--script`.
#[derive(Clone, Debug)]
struct Steps(Vec<Step>);

/// The numbers of `--nodes-at`.
#[derive(Clone, Debug)]
struct Numbers(Vec<f64>);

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
/// title screen) of 3D mode, or of 2D mode if `two_d`, with the `segment`,
/// `nodes` interpolation nodes and their `spacing`, or the nodes `given`
/// between the segment's ends, if given, then after `steps` (keys, drags,
/// wheel clicks), with the polyhedron's file `data` if given.
#[derive(Debug, Default, PartialEq)]
struct Start {
    sets: Vec<(Target, String)>,
    two_d: bool,
    variant: u8,
    segment: Option<(f64, f64)>,
    nodes: Option<usize>,
    spacing: Option<Spacing>,
    given: Option<Vec<f64>>,
    steps: Vec<Step>,
    data: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = match parse_args(std::env::args_os(), config::default_path()) {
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

/// The start-up state of a window of `size` logical pixels. A `q` or an `e`
/// among the keys does nothing: the window is not there yet to close, or to
/// save a frame of. Why the polyhedron is not shown, if it is not, goes to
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
    if let Some((a, b)) = start.segment {
        state::update(&mut app, Command::SetSegment { a, b });
    }
    if start.two_d {
        state::update(&mut app, Command::ToggleMode);
    }
    if let Some(nodes) = start.nodes {
        app.nodes = nodes;
    }
    if let Some(spacing) = start.spacing {
        state::update(&mut app, Command::SetSpacing(spacing));
    }
    if let Some(given) = &start.given {
        state::update(&mut app, Command::GiveNodes(given.clone()));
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

/// The command line `argv` (the program's name first) as what to do, with
/// the config file at `default_config` unless the flags name another or
/// none; a missing default file is no error. The error is clap's, for its
/// usage text and exit status; `--help` and `--version` come back as errors
/// too.
fn parse_args<I>(argv: I, default_config: Option<PathBuf>) -> Result<Cli, clap::Error>
where
    I: IntoIterator,
    I::Item: Into<OsString> + Clone,
{
    let mut command = Args::command();
    let matches = command.try_get_matches_from_mut(argv)?;
    let args = Args::from_arg_matches(&matches)?;
    let mut invalid = |message: String| command.error(ErrorKind::ValueValidation, message);

    let path = match (&args.config, args.no_config) {
        (Some(path), _) => Some(path.clone()),
        (None, true) => None,
        (None, false) => default_config.filter(|path| path.is_file()),
    };
    let file = path.as_ref().map(|path| path.display().to_string());
    let c = match &path {
        Some(path) => config::load(path)
            .map_err(|err| invalid(format!("config file {}: {err}", path.display())))?,
        None => Config::default(),
    };
    // Names a value of the config file in an error.
    let in_file = |key: &str| format!("{key} in {}", file.as_deref().unwrap_or("?"));

    let two_d = !args.three_d && (args.two_d || c.two_d.unwrap_or(false));
    let mode = if two_d { Mode::TwoD } else { Mode::ThreeD };
    let variant = match (args.variant, c.variant) {
        (Some(n), _) => options::variant(n.into(), mode)
            .map_err(|err| invalid(format!("invalid value '{n}' for '--variant <N>': {err}")))?,
        (None, Some(n)) => options::variant(n, mode)
            .map_err(|err| invalid(format!("{}: {err}", in_file(&format!("variant = {n}")))))?,
        (None, None) => 0,
    };

    // The nodes: a count with a spacing, or given by hand; the flags' kind
    // replaces the file's.
    let (mut nodes, mut spacing, mut nodes_at) = (c.nodes, c.spacing, c.nodes_at);
    let flag_given = args.nodes_at.is_some();
    if let Some(Numbers(at)) = args.nodes_at {
        (nodes, spacing, nodes_at) = (None, None, Some(at));
    } else if args.nodes.is_some() || args.spacing.is_some() {
        nodes = args.nodes.or(nodes);
        spacing = args.spacing.map(Spacing::from).or(spacing);
        nodes_at = None;
    }
    if args.three_d {
        // The file's start in 2D gives way.
        spacing = args.spacing.map(Spacing::from);
        if !flag_given {
            nodes_at = None;
        }
    }
    if !two_d {
        let why = "a start in 2D only (--2d, or 2d = true in the config file): Ctrl resets it";
        if spacing.is_some() {
            let what = match args.spacing {
                Some(_) => "--spacing".to_owned(),
                None => in_file("spacing"),
            };
            return Err(invalid(format!("{what} needs {why}")));
        }
        if nodes_at.is_some() {
            let what = match flag_given {
                true => "--nodes-at".to_owned(),
                false => in_file("nodes-at"),
            };
            return Err(invalid(format!("{what} needs {why}")));
        }
    }
    let segment = args.segment.or(c.segment);
    let given = match nodes_at {
        Some(at) => Some(
            options::given(segment.unwrap_or(SEGMENT), &at).map_err(|err| {
                let what = match flag_given {
                    true => "--nodes-at".to_owned(),
                    false => in_file("nodes-at"),
                };
                invalid(format!("{what}: {err}"))
            })?,
        ),
        None => None,
    };

    // The file's keys and script, then --keys and --script in the order
    // given.
    let mut steps: Vec<(usize, Steps)> = Vec::new();
    for (id, values) in [("keys", args.keys), ("script", args.script)] {
        let at = matches.indices_of(id).into_iter().flatten();
        steps.extend(at.zip(values));
    }
    steps.sort_by_key(|&(at, _)| at);
    let start = Start {
        sets: c.sets.into_iter().chain(args.sets).collect(),
        two_d,
        variant,
        segment,
        nodes,
        spacing,
        given,
        steps: c
            .steps
            .into_iter()
            .chain(steps.into_iter().flat_map(|(_, steps)| steps.0))
            .collect(),
        data: args.data.or(c.data),
    };
    let size = args.size.or(c.size).unwrap_or(DEFAULT_SIZE);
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

fn parse_scale(value: &str) -> Result<f64, String> {
    match value.parse::<f64>() {
        Ok(s) if (0.25..=8.0).contains(&s) => Ok(s),
        _ => Err("expected 0.25 to 8".into()),
    }
}

fn parse_numbers(value: &str) -> Result<Numbers, String> {
    options::numbers(value).map(Numbers)
}

fn parse_segment(value: &str) -> Result<(f64, f64), String> {
    options::segment(&options::numbers(value)?)
}

fn parse_keys(value: &str) -> Result<Steps, String> {
    options::keys(value).map(Steps)
}

fn parse_script(value: &str) -> Result<Steps, String> {
    options::script(Path::new(value)).map(Steps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dgx_app::keymap::Key;
    use dgx_expr::Slot;

    /// The command line `list`, with no config file unless it names one.
    fn parse(list: &[&str]) -> Result<Cli, clap::Error> {
        parse_args(std::iter::once("dgraphx").chain(list.iter().copied()), None)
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
            steps: [
                "q",
                "c",
                "Control_L",
                "Control_L",
                "1",
                "x",
                "e",
                "Right",
                "L",
            ]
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
        assert!(err.contains("--spacing needs a start in 2D only"), "{err}");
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

    /// A temporary directory, removed when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("dgraphx-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }

        fn file(&self, name: &str, text: &str) -> String {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path.to_str().unwrap().to_owned()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The command line `list`, with `default` as the default config file.
    fn with_config(list: &[&str], default: &str) -> Result<Cli, clap::Error> {
        let argv = std::iter::once("dgraphx").chain(list.iter().copied());
        parse_args(argv, Some(PathBuf::from(default)))
    }

    fn start_with(list: &[&str], default: &str) -> Start {
        match with_config(list, default).unwrap() {
            Cli::Window { start, .. } | Cli::Dump { start, .. } => start,
        }
    }

    #[test]
    fn a_config_file_stands_for_its_flags() {
        let dir = Dir::new("config-flags");
        dir.file("scene.txt", "drag 1 300 200 60 -24 1\n");
        let config = dir.file(
            "config.toml",
            r#"
            size = "320x240"
            variant = 1
            keys = "x Right"
            script = "scene.txt"
            [set]
            u = "sin(x)*cos(y)"
            "#,
        );
        let script = dir.0.join("scene.txt");
        let flags = [
            "--size",
            "320x240",
            "--variant",
            "1",
            "--set",
            "u=sin(x)*cos(y)",
            "--keys",
            "x Right",
            "--script",
            script.to_str().unwrap(),
        ];
        let from_flags = parse(&flags).unwrap();
        // Read as the default file, or named with --config.
        assert_eq!(with_config(&[], &config).unwrap(), from_flags);
        assert_eq!(parse(&["--config", &config]).unwrap(), from_flags);
        let Cli::Window { size, start } = from_flags else {
            panic!("window")
        };
        assert_eq!(size, (320, 240));
        let mut canvas = Canvas::new(320, 240);
        let app = initial_state(size, &start);
        Renderer::new().render(&app, Quality::Full, 1.0, &mut canvas);
        assert!(canvas.color().iter().any(|&c| c != dgx_app::BACKGROUND));
        // --no-config, and a default file that is not there.
        assert_eq!(start_with(&["--no-config"], &config), Start::default());
        let missing = dir.0.join("none.toml");
        assert_eq!(start_with(&[], missing.to_str().unwrap()), Start::default());
        let err = error(&["--config", missing.to_str().unwrap()]);
        assert!(err.contains("none.toml: cannot read it: "), "{err}");
        let err = error(&["--config", &config, "--no-config"]);
        assert!(err.contains("cannot be used with"), "{err}");
    }

    #[test]
    fn flags_override_the_config_file() {
        let dir = Dir::new("config-override");
        let config = dir.file(
            "config.toml",
            "2d = true\nvariant = 2\nnodes = 12\nspacing = 'chebyshev'\nsegment = [0, 10]\n\
             keys = 'x'\n[set]\nf = 'x'\niters = 9\n",
        );
        let file = start_with(&[], &config);
        assert_eq!(
            (file.two_d, file.variant, file.nodes, file.spacing),
            (true, 2, Some(12), Some(Spacing::Chebyshev))
        );
        let flags = start_with(
            &[
                "--variant",
                "3",
                "--nodes",
                "7",
                "--set",
                "f=x*x",
                "--keys",
                "y",
            ],
            &config,
        );
        assert_eq!((flags.variant, flags.nodes), (3, Some(7)));
        assert_eq!(
            flags.spacing,
            Some(Spacing::Chebyshev),
            "a count keeps the spacing"
        );
        assert_eq!(flags.segment, Some((0.0, 10.0)));
        let f = |text: &str| (Target::Expr(Slot::F), text.to_owned());
        assert_eq!(flags.sets, [f("x"), (Target::Iters, "9".into()), f("x*x")]);
        assert_eq!(flags.steps, keys("x y"), "the file's keys first");
        // Nodes given by hand replace the file's count and spacing.
        let given = start_with(&["--nodes-at", "4,1"], &config);
        assert_eq!((given.nodes, given.spacing), (None, None));
        assert_eq!(given.given, Some(vec![1.0, 4.0]));
        let err = with_config(&["--nodes-at", "-1"], &config)
            .unwrap_err()
            .to_string();
        let between = "--nodes-at: -1 is not strictly between the segment's ends, 0 and 10";
        assert!(err.contains(between), "{err}");
        // --3d leaves the file's start in 2D, but not its count.
        let three_d = start_with(&["--3d", "--variant", "6"], &config);
        assert_eq!((three_d.two_d, three_d.variant), (false, 6));
        assert_eq!((three_d.nodes, three_d.spacing), (Some(12), None));
        assert_eq!(start_with(&["--3d"], &config).variant, 2);
    }

    #[test]
    fn the_config_file_is_checked() {
        let dir = Dir::new("config-checked");
        let bad = dir.file("bad.toml", "2d = true\nnodes = 101\n");
        let err = with_config(&[], &bad).unwrap_err();
        assert_eq!(err.exit_code(), 2);
        let err = err.to_string();
        assert!(err.contains("config file "), "{err}");
        let line = "bad.toml: line 2, column 9: nodes: expected 2 to 100";
        assert!(err.contains(line), "{err}");
        // A flag does not excuse a bad value in the file.
        assert!(with_config(&["--nodes", "5"], &bad).is_err());
        let spacing = dir.file("spacing.toml", "spacing = 'chebyshev'\n");
        let err = with_config(&[], &spacing).unwrap_err().to_string();
        assert!(err.contains("spacing in "), "{err}");
        assert!(
            err.contains("spacing.toml needs a start in 2D only"),
            "{err}"
        );
        assert_eq!(
            start_with(&["--2d"], &spacing).spacing,
            Some(Spacing::Chebyshev)
        );
        let variant = dir.file("variant.toml", "variant = 7\n");
        let err = with_config(&["--2d"], &variant).unwrap_err().to_string();
        assert!(err.contains("variant = 7 in "), "{err}");
        assert!(err.contains("variant.toml: expected 0 to 5 in 2D"), "{err}");
    }

    #[test]
    fn nodes_given_by_hand() {
        let given = start(&["--2d", "--variant", "1", "--nodes-at", "2.5, -2.5,0"]);
        assert_eq!(given.given, Some(vec![-2.5, 0.0, 2.5]));
        let app = initial_state((800, 700), &given);
        assert_eq!((app.nodes, app.spacing), (5, Spacing::Given));
        assert_eq!(app.given, [-5.0, -2.5, 0.0, 2.5, 5.0]);
        // Five evenly spaced nodes, given by hand, or reached with n.
        let five = start(&["--2d", "--variant", "1", "--nodes", "5"]);
        assert_eq!(frame(&given), frame(&five));
        let mut inserted = start(&["--2d", "--variant", "1", "--nodes-at", "0"]);
        inserted.steps = keys("n n");
        assert_eq!(frame(&inserted), frame(&five));
        // 8 places as many evenly: 3 nodes by hand, 2 more, then 8.
        let mut placed = start(&["--2d", "--variant", "1", "--nodes-at", "1"]);
        placed.steps = keys("n n 8");
        assert_eq!(frame(&placed), frame(&five));
        // b removes the inner node closest to its neighbours, the first of
        // -4 and 4.5.
        let mut removed = start(&["--2d", "--variant", "2", "--nodes-at", "-4,0,4.5"]);
        removed.steps = keys("b");
        let app = initial_state((800, 700), &removed);
        assert_eq!(app.given, [-5.0, 0.0, 4.5, 5.0]);

        for (flags, message) in [
            (
                &["--nodes-at", "1"][..],
                "--nodes-at needs a start in 2D only",
            ),
            (
                &["--2d", "--nodes-at", "5"],
                "--nodes-at: 5 is not strictly between",
            ),
            (
                &["--2d", "--nodes-at", "1,1"],
                "--nodes-at: 1 is given twice",
            ),
            (&["--2d", "--nodes-at", "1,x"], "'x' is not a number"),
            (
                &["--2d", "--nodes-at", "1", "--nodes", "4"],
                "cannot be used with",
            ),
            (
                &["--2d", "--nodes-at", "1", "--spacing", "uniform"],
                "cannot be used with",
            ),
        ] {
            let err = error(flags);
            assert!(err.contains(message), "{flags:?}: {err}");
        }
    }

    #[test]
    fn another_segment() {
        let default = start(&["--2d", "--variant", "1"]);
        let same = start(&["--2d", "--variant", "1", "--segment", "-5,5"]);
        assert_eq!(frame(&default), frame(&same));
        let moved = start(&["--2d", "--variant", "1", "--segment", "0, 10"]);
        let app = initial_state((800, 700), &moved);
        assert_eq!(app.segment, (0.0, 10.0));
        assert_eq!(app.plane.window(), [1.0, 9.0, -3.5, 3.5], "centred on 5");
        assert_eq!(state::nodes(&app), [0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        assert_ne!(frame(&moved), frame(&default));
        // Ctrl twice keeps the segment and centres the view on it again; v
        // zooms out about its middle.
        let mut again = start(&["--segment", "0,10", "--nodes", "3"]);
        again.steps = keys("Control_L 1 Right Control_L Control_L 1 v");
        let app = initial_state((800, 700), &again);
        let [x0, x1, ..] = app.plane.window();
        assert!(((x0 + x1) / 2.0 - 5.0).abs() < 1e-12, "{x0} {x1}");
        assert_eq!(state::nodes(&app), [0.0, 5.0, 10.0]);
        // Nodes given by hand go between its ends.
        let given = start(&["--2d", "--segment", "-1,1", "--nodes-at", "0.5"]);
        let app = initial_state((800, 700), &given);
        assert_eq!(app.given, [-1.0, 0.5, 1.0]);

        for (value, message) in [
            ("5,-5", "expected a < b, not 5 and -5"),
            ("1", "expected two ends, a and b, not 1"),
            ("0,1e9", "expected ends within 1e6 of 0"),
            ("0,inf", "expected ends within"),
        ] {
            let err = error(&["--segment", value]);
            let expected = format!("invalid value '{value}' for '--segment <A,B>': {message}");
            assert!(err.contains(&expected), "{err}");
        }
    }

    #[test]
    fn rejects_bad_input() {
        assert!(error(&["--dump"]).contains("a value is required for '--dump <FILE>'"));
        assert!(error(&["--keys"]).contains("a value is required"));
        assert!(error(&["--script"]).contains("a value is required"));
        assert!(error(&["--frobnicate"]).contains("unexpected argument '--frobnicate'"));
        assert!(error(&["--varient", "1"]).contains("a similar argument exists: '--variant'"));
        assert!(error(&["--dump", "a.ppm", "--variant", "8"]).contains("expected 0 to 7 in 3D"));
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
            "--3d",
            "--variant",
            "--nodes",
            "--spacing",
            "--nodes-at",
            "--segment",
            "--set",
            "--keys",
            "--script",
            "--data",
            "--config",
            "--no-config",
            "--version",
        ] {
            assert!(
                help.contains(&format!("{flag} ")),
                "{flag} missing:\n{help}"
            );
        }
    }
}
