//! Application state and the commands that change it.
//!
//! `update` is pure, so the keymap and mode logic are unit-tested without a
//! window, and `tests/golden_state.rs` replays C's scene script through them.
//! What C does when it draws a frame, is [`prepare`], run before each frame:
//! after `key_11` is set ([`AppState::recompute`]), reading the polyhedron's
//! file for 3D variant 4 and timing a solve for variants 6 and 7; in 2D, a
//! step of the grid level towards the view ([`Plane::follow_grid`]). As in
//! C, any number of commands between two frames make one.
//! The fields mirror C's globals (named in each doc), with C's start-up
//! values; [`Command::ToggleMode`] resets the ones C's `Ctrl` resets.

use std::io;
use std::path::{Path, PathBuf};

use dgx_expr::{Exprs, Slot};
use dgx_math::camera::KEY_STEP_DEG;
use dgx_math::interp::{self, NodeMode};
use dgx_math::solvers::DEFAULT_MAX_ITER;
use dgx_math::{Axis, Camera, Plane};
use dgx_plot::polytope::{self, Face};

use crate::SEGMENT;
use crate::editor::{self, Edit, Editor, Target};
use crate::solve::{self, Solve};

/// The window size in logical pixels until the window says otherwise
/// (`WND_WDT`, `WND_HGT` in C), and the size of the golden frames.
pub const WINDOW_SIZE: (u32, u32) = (800, 700);

/// Interpolation nodes at start-up (`N` in C).
pub const NODES: usize = 6;

/// Fewest and most interpolation nodes (`n` and `b` stop there; `NMAX` in C).
pub const NODE_RANGE: (usize, usize) = (2, 100);

/// Smallest and largest solver grid, `ngrid` x `ngrid` (`-` and `+` stop there).
pub const NGRID_RANGE: (usize, usize) = (10, 100);

/// 2D or 3D (`dim` in C). The C version starts in 3D.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Graphs, interpolation, parametric curves and the BVP solution.
    TwoD,
    /// Surfaces, curves, polyhedra and the solver demos.
    #[default]
    ThreeD,
}

impl Mode {
    /// Highest selectable variant (0 is the title screen).
    pub fn max_variant(self) -> u8 {
        match self {
            Mode::TwoD => 5,
            Mode::ThreeD => 7,
        }
    }
}

/// What `Up` and `Down` move in 3D (`key_12` in C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowTarget {
    /// The camera, as `C`/`V` do (`s`).
    #[default]
    Camera,
    /// The screen: a zoom with the camera fixed (`f`).
    Screen,
}

/// How a left-drag turns the 3D view (decision 0003 in `docs/decisions/`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraMode {
    /// Spin about the plot's vertical, tilt between the top and bottom views;
    /// the plot stays upright ([`Camera::turntable`]). The default.
    #[default]
    Turntable,
    /// Turn about the screen axes, as C does ([`Camera::trackball`]).
    Trackball,
}

/// Where the 2D interpolation nodes go (`mode` in C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spacing {
    /// Evenly spaced (`8`).
    #[default]
    Uniform,
    /// Chebyshev nodes (`9`).
    Chebyshev,
    /// Given by hand ([`Command::GiveNodes`], `--nodes-at`; C's node mode 2):
    /// [`AppState::given`]. `8`, `9` and `Ctrl` leave them.
    Given,
}

/// Render toggles, with C's start-up values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    /// Per-pixel (Phong) instead of per-face shading (`P`). On.
    pub phong: bool,
    /// Floor grid under 3D plots (`G`). On.
    pub grid: bool,
    /// Coarse frames while interacting (`R`). On.
    pub refine: bool,
    /// 3D axes, 2D node markers (`Enter`, `key_5`). Off; `Ctrl` resets it.
    pub axes: bool,
    /// Lit surfaces instead of colour by height (`L`, `key_8`). On in 3D;
    /// `Ctrl` resets it, off in 2D, where it does nothing.
    pub lit: bool,
    /// The plot is drawn (`Backspace` hides it, `key_6`). On; `Ctrl` resets it.
    pub plot: bool,
}

impl Default for Flags {
    fn default() -> Self {
        Self {
            phong: true,
            grid: true,
            refine: true,
            axes: false,
            lit: true,
            plot: true,
        }
    }
}

/// A toggle in [`Flags`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// [`Flags::phong`].
    Phong,
    /// [`Flags::grid`].
    Grid,
    /// [`Flags::refine`].
    Refine,
    /// [`Flags::axes`].
    Axes,
    /// [`Flags::lit`].
    Lit,
    /// [`Flags::plot`].
    Plot,
}

/// Everything the user can change.
#[derive(Clone, Debug, PartialEq)]
pub struct AppState {
    /// 2D or 3D.
    pub mode: Mode,
    /// 0 is the title screen, then 1..=7 (3D) or 1..=5 (2D).
    pub variant: u8,
    /// The 3D view.
    pub camera: Camera,
    /// World axis for keyboard rotation (`key_7`); the C version starts with Z.
    pub rotation_axis: Axis,
    /// How a left-drag turns the view (`t`; not in C, which has the
    /// trackball only). `Ctrl` keeps it.
    pub camera_mode: CameraMode,
    /// What `Up`/`Down` move in 3D.
    pub arrow_target: ArrowTarget,
    /// `Left`/`Right` turn the light instead of the plot, while lit (`l`,
    /// `key_9`).
    pub light_mode: bool,
    /// Angle of the light in the camera's x-z plane, in degrees (`iter`).
    pub light_deg: i32,
    /// The 2D view.
    pub plane: Plane,
    /// Grid lines across the 2D plane (`x` shows them, `y` and `z` hide them:
    /// `key_7 == 1` in C).
    pub plane_grid: bool,
    /// Number of 2D interpolation nodes, also the BVP grid (`n`).
    pub nodes: usize,
    /// Placement of the 2D interpolation nodes.
    pub spacing: Spacing,
    /// The nodes given by hand, the segment's ends included, while
    /// [`Self::spacing`] is [`Spacing::Given`]; empty otherwise.
    pub given: Vec<f64>,
    /// The segment of interpolation `[a, b]`, `[-5, 5]` as in C unless given
    /// ([`Command::SetSegment`], `--segment`). The nodes span it, the graph
    /// of `f` is drawn over it, `c` and `v` zoom about its middle, and a
    /// fresh 2D view is centred there.
    pub segment: (f64, f64),
    /// `Tab` cycles 1, 2, 3 (`key_10`): the solver coefficient 1, 0.1, 0.01
    /// in 3D, the equation of 2D variant 5.
    pub coefficient: u8,
    /// Solver grid size, `ngrid` x `ngrid` (3D variants 5-7).
    pub ngrid: usize,
    /// Render toggles.
    pub flags: Flags,
    /// The expressions, compiled.
    pub exprs: Exprs,
    /// Most sweeps of the iterative solvers (`max_iter`, set with `iters` in
    /// the editor). `Ctrl` keeps it, as in C.
    pub max_iter: usize,
    /// The expression editor, while it is open (`i`).
    pub editor: Option<Editor>,
    /// Bumped on every change that invalidates tessellation caches
    /// (`renderEpoch` in C).
    pub epoch: u64,
    /// The plot still places the camera (`key == 0` in C): from selecting a
    /// variant or a mode until the user moves the camera or zooms. While
    /// set, a plot whose placement depends on its functions (the tube)
    /// moves the camera again when they change.
    pub auto_place: bool,
    /// The polyhedron's file, `data.txt` in the working directory as in C.
    pub data_path: PathBuf,
    /// The polyhedron of 3D variant 4, as last read from [`Self::data_path`].
    pub faces: Vec<Face>,
    /// Read [`Self::data_path`] again, or solve again, when 3D variant 4, 6
    /// or 7 is next shown (`key_11` in C): set at start-up and by selecting
    /// variants 4 to 7, `+`, `-`, `Tab` and a new `iters`.
    pub recompute: bool,
    /// What the solver of 3D variant 6 or 7 left, the last time it ran.
    pub solve: Option<Solve>,
    /// Why the title screen is back: the polyhedron's file is missing or
    /// bad (C prints it in the terminal). Selecting a variant or a mode
    /// clears it.
    pub notice: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        let (width, height) = WINDOW_SIZE;
        Self {
            mode: Mode::default(),
            variant: 0,
            camera: Camera::initial(),
            rotation_axis: Axis::Z,
            camera_mode: CameraMode::default(),
            arrow_target: ArrowTarget::default(),
            light_mode: false,
            light_deg: 0,
            plane: Plane::new(f64::from(width), f64::from(height)),
            plane_grid: false,
            nodes: NODES,
            spacing: Spacing::default(),
            given: Vec::new(),
            segment: SEGMENT,
            coefficient: 1,
            ngrid: NGRID_RANGE.0,
            flags: Flags::default(),
            exprs: Exprs::default(),
            max_iter: DEFAULT_MAX_ITER,
            editor: None,
            epoch: 0,
            auto_place: true,
            data_path: PathBuf::from("data.txt"),
            faces: Vec::new(),
            recompute: true,
            solve: None,
            notice: None,
        }
    }
}

/// A user action, after the shell has mapped keys and mouse input
/// (`keymap::command` for keys).
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Quit the application.
    Quit,
    /// Save the frame on screen to a file (`e`). It changes nothing here:
    /// the window saves it, on [`Redraw::Save`] ([`crate::export`]).
    SaveFrame,
    /// Show variant `n` of the current mode; out-of-range values are ignored.
    /// Variants 4 to 7 read the polyhedron's file or solve again (`key_11`
    /// in C).
    SelectVariant(u8),
    /// Switch between 2D and 3D, back to the title screen, resetting what C
    /// resets.
    ToggleMode,
    /// The window is now `width` x `height` logical pixels.
    Resize {
        /// Width in logical pixels.
        width: f64,
        /// Height in logical pixels.
        height: f64,
    },
    /// Choose the world axis for keyboard rotation.
    SelectAxis(Axis),
    /// One keyboard rotation step about the selected axis; `dir` is +1 or -1.
    RotateWorld {
        /// +1 or -1, as `mode` in C.
        dir: i8,
    },
    /// Trackball drag by a pixel delta ([`Camera::trackball`]).
    Trackball {
        /// Horizontal delta in pixels.
        dx: f64,
        /// Vertical delta in pixels.
        dy: f64,
    },
    /// Turntable drag by a pixel delta ([`Camera::turntable`]).
    Turntable {
        /// Horizontal delta in pixels.
        dx: f64,
        /// Vertical delta in pixels.
        dy: f64,
    },
    /// Switch left-drags between turntable and trackball.
    ToggleCameraMode,
    /// Change the camera distance (the screen moves with the camera).
    Distance(f64),
    /// Change the screen distance (zoom).
    Zoom(f64),
    /// Choose what `Up`/`Down` move.
    SetArrowTarget(ArrowTarget),
    /// Switch `Left`/`Right` between rotating the plot and turning the light.
    ToggleLightMode,
    /// Turn the light by one degree; `dir` is +1 or -1.
    TurnLight {
        /// +1 or -1.
        dir: i8,
    },
    /// Move the 2D window by fractions of its width and height (see
    /// [`Plane::pan`]).
    PanPlane {
        /// Fraction of the width; positive moves the window right.
        x: f64,
        /// Fraction of the height; positive moves the window up.
        y: f64,
    },
    /// Zoom the 2D view out (`dir` > 0) or in by `factor`, about the line
    /// `x = centre` (see [`Plane::zoom`]).
    ZoomPlane {
        /// +1 out, -1 in.
        dir: i8,
        /// The vertical line that stays put.
        centre: f64,
        /// Zoom factor, > 1.
        factor: f64,
    },
    /// Show or hide the 2D grid lines.
    SetPlaneGrid(bool),
    /// Add (+1) or remove (-1) an interpolation node: placed again, or, for
    /// nodes given by hand, [`interp::insert`] and [`interp::remove`].
    Nodes(i8),
    /// Place the interpolation nodes evenly or at Chebyshev points, as many
    /// as there are. [`Spacing::Given`] does nothing: see
    /// [`Command::GiveNodes`].
    SetSpacing(Spacing),
    /// Interpolate on the segment's ends and these nodes between them,
    /// increasing, inside the segment, at most [`NODE_RANGE`]'s top less two
    /// (`--nodes-at`; C's node mode 2). Others are ignored.
    GiveNodes(Vec<f64>),
    /// Interpolate on `[a, b]` (`--segment`; `a < b`, both finite, else
    /// ignored), with a fresh 2D view centred on its middle. Nodes given by
    /// hand give way to as many evenly spaced.
    SetSegment {
        /// The left end.
        a: f64,
        /// The right end.
        b: f64,
    },
    /// Next coefficient (`Tab`).
    CycleCoefficient,
    /// Grow (+1) or shrink (-1) the solver grid.
    SolverGrid(i8),
    /// Flip a render toggle.
    Toggle(Flag),
    /// Open the expression editor on what the screen shows (`i`).
    OpenEditor,
    /// Change the open editor's text, or apply or close it.
    Edit(Edit),
}

/// What a command requires of the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redraw {
    /// Nothing visible changed.
    None,
    /// Only what is drawn over the plot changed (the editor): a full frame,
    /// not a coarse one, though it came from a key.
    Overlay,
    /// Re-project and re-rasterize; cached tessellation is still valid.
    Frame,
    /// Geometry changed: `epoch` was bumped and caches are stale.
    Geometry,
    /// The user asked to quit.
    Quit,
    /// The user asked to save the frame on screen.
    Save,
}

/// Where the plot puts the camera: screen distance and eye-to-screen
/// distance (`InitCameraPosition` in C), from the extent in y of what it
/// draws, `near` the largest: `(near + 5, 2 (near - far))`.
///
/// C places it from the draw function on every frame while `key == 0`
/// ([`AppState::auto_place`]). The placement only changes with the variant
/// and its functions, so the port places it when either changes.
fn placement(state: &AppState) -> Option<(f64, f64)> {
    let (near, far) = match (state.mode, state.variant) {
        // DrawGraph3DX over [-5, 5].
        (Mode::ThreeD, 1) => (5.0, -5.0),
        // ParametricCurve3D: the extent of cy.
        (Mode::ThreeD, 2) => {
            let cy = state.exprs.get(Slot::Cy);
            dgx_plot::tube::y_range(|t| cy.eval(&[t]), dgx_plot::tube::RANGE)
        }
        // ParametricGraph3D: the extent of py on its grid.
        (Mode::ThreeD, 3) => {
            let py = state.exprs.get(Slot::Py);
            let range = dgx_plot::parametric::RANGE;
            dgx_plot::parametric::y_range(|t, s| py.eval(&[t, s]), range, range)
        }
        // DrawPolytope: InitCameraPosition(5, 2), whatever the polyhedron.
        (Mode::ThreeD, 4) => return Some((5.0, 2.0)),
        // DrawLinear3D: InitCameraPosition(10, 20), whatever the grid.
        (Mode::ThreeD, 5..=7) => return Some((10.0, 20.0)),
        _ => return None,
    };
    Some((near + 5.0, 2.0 * (near - far)))
}

/// Place the camera for the current plot, while the plot places it.
fn place(state: &mut AppState) {
    if !state.auto_place {
        return;
    }
    if let Some((pos, focus)) = placement(state) {
        state.camera.set_position(pos, focus);
    }
}

/// The middle of the segment `(a, b)`, as C computes it for zooms.
fn middle((a, b): (f64, f64)) -> f64 {
    (b + a) / 2.0
}

/// The 2D interpolation nodes, in increasing order.
pub fn nodes(state: &AppState) -> Vec<f64> {
    let (a, b) = state.segment;
    let mode = match state.spacing {
        Spacing::Uniform => NodeMode::Uniform,
        Spacing::Chebyshev => NodeMode::Chebyshev,
        Spacing::Given => return state.given.clone(),
    };
    interp::nodes(mode, a, b, state.nodes)
}

/// `value` moved one step by `dir` within `lo..=hi`; `None` at the ends.
fn step(value: usize, dir: i8, (lo, hi): (usize, usize)) -> Option<usize> {
    match dir.signum() {
        1 if value < hi => Some(value + 1),
        -1 if value > lo => Some(value - 1),
        _ => None,
    }
}

/// Why the polyhedron's file could not be read.
fn read_error(path: &Path, err: &io::Error) -> String {
    let path = path.display();
    match err.kind() {
        io::ErrorKind::NotFound => format!("{path} not found"),
        _ => format!("cannot read {path}: {err}"),
    }
}

/// Read the polyhedron of 3D variant 4. A missing or bad file returns to the
/// title screen with a [`notice`](AppState::notice).
fn load_data(state: &mut AppState) -> Redraw {
    let path = &state.data_path;
    let faces = std::fs::read_to_string(path)
        .map_err(|err| read_error(path, &err))
        .and_then(|text| {
            polytope::parse(&text).map_err(|err| format!("bad {}: {err}", path.display()))
        });
    match faces {
        Ok(faces) => {
            state.faces = faces;
            state.epoch += 1;
            Redraw::Geometry
        }
        Err(notice) => {
            state.faces.clear();
            state.variant = 0;
            state.notice = Some(notice);
            Redraw::Frame
        }
    }
}

/// Apply `command` to `state`. A command that leaves work for [`prepare`]
/// asks for a frame at least.
pub fn update(state: &mut AppState, command: Command) -> Redraw {
    match apply(state, command) {
        Redraw::None if pending(state) => Redraw::Frame,
        redraw => redraw,
    }
}

/// The plot shown is to be computed again: [`prepare`] has work.
fn pending(state: &AppState) -> bool {
    state.recompute && state.mode == Mode::ThreeD && matches!(state.variant, 4 | 6 | 7)
}

/// Before a frame, do what C does when it draws one: in 2D, move the grid
/// level a step towards the view ([`Plane::follow_grid`]); after `key_11` is
/// set ([`AppState::recompute`]), read the polyhedron's file for 3D variant
/// 4, or run the solver of variant 6 or 7 and time it. [`Redraw::None`] when
/// there is nothing more to do than draw the frame.
pub fn prepare(state: &mut AppState) -> Redraw {
    if state.mode == Mode::TwoD && state.variant != 0 {
        state.plane.follow_grid();
    }
    if !pending(state) {
        return Redraw::None;
    }
    state.recompute = false;
    if state.variant == 4 {
        return load_data(state);
    }
    state.solve = solve::run(state);
    state.epoch += 1;
    Redraw::Geometry
}

fn apply(state: &mut AppState, command: Command) -> Redraw {
    match command {
        Command::Quit => Redraw::Quit,
        Command::SaveFrame => Redraw::Save,
        Command::SelectVariant(n) if n <= state.mode.max_variant() => {
            state.variant = n;
            state.notice = None;
            if n >= 4 {
                state.recompute = true;
            }
            state.auto_place = true;
            place(state);
            if n >= 4 {
                state.epoch += 1;
                Redraw::Geometry
            } else {
                Redraw::Frame
            }
        }
        Command::SelectVariant(_) => Redraw::None,
        Command::ToggleMode => {
            state.mode = match state.mode {
                Mode::TwoD => Mode::ThreeD,
                Mode::ThreeD => Mode::TwoD,
            };
            state.variant = 0;
            state.notice = None;
            state.camera = Camera::initial();
            state.rotation_axis = Axis::Z;
            state.light_mode = false;
            let (width, height) = state.plane.size();
            state.plane = Plane::centred(width, height, middle(state.segment));
            state.plane_grid = false;
            state.spacing = Spacing::Uniform;
            state.given.clear();
            state.flags.axes = false;
            state.flags.plot = true;
            state.flags.lit = state.mode == Mode::ThreeD;
            state.auto_place = true;
            // The editor takes the keys while open, Ctrl too; just in case.
            state.editor = None;
            state.epoch += 1;
            Redraw::Geometry
        }
        Command::Resize { width, height } => {
            state.plane.resize(width, height);
            Redraw::Frame
        }
        Command::SelectAxis(axis) => {
            state.rotation_axis = axis;
            Redraw::None
        }
        Command::RotateWorld { dir } => {
            let angle = f64::from(dir.signum()) * KEY_STEP_DEG.to_radians();
            state.camera.rotate_world(state.rotation_axis, angle);
            Redraw::Frame
        }
        Command::Trackball { dx, dy } => {
            state.camera.trackball(dx, dy);
            Redraw::Frame
        }
        Command::Turntable { dx, dy } => {
            state.camera.turntable(dx, dy);
            Redraw::Frame
        }
        Command::ToggleCameraMode => {
            state.camera_mode = match state.camera_mode {
                CameraMode::Turntable => CameraMode::Trackball,
                CameraMode::Trackball => CameraMode::Turntable,
            };
            Redraw::None
        }
        Command::Distance(delta) => {
            state.camera.change_camera_pos(delta);
            state.auto_place = false;
            Redraw::Frame
        }
        Command::Zoom(delta) => {
            state.camera.change_screen_pos(delta);
            state.auto_place = false;
            Redraw::Frame
        }
        Command::SetArrowTarget(target) => {
            state.arrow_target = target;
            Redraw::None
        }
        Command::ToggleLightMode => {
            state.light_mode = !state.light_mode;
            Redraw::None
        }
        Command::TurnLight { dir } => {
            state.light_deg += i32::from(dir.signum());
            Redraw::Frame
        }
        Command::PanPlane { x, y } => {
            state.plane.pan(x, y);
            Redraw::Frame
        }
        Command::ZoomPlane {
            dir,
            centre,
            factor,
        } => {
            state.plane.zoom(dir, centre, factor);
            Redraw::Frame
        }
        Command::SetPlaneGrid(on) => {
            state.plane_grid = on;
            Redraw::Frame
        }
        Command::Nodes(dir) => match step(state.nodes, dir, NODE_RANGE) {
            Some(n) => {
                if state.spacing == Spacing::Given {
                    if dir > 0 {
                        interp::insert(&mut state.given);
                    } else {
                        interp::remove(&mut state.given);
                    }
                }
                state.nodes = n;
                state.epoch += 1;
                Redraw::Geometry
            }
            None => Redraw::None,
        },
        Command::SetSpacing(Spacing::Given) => Redraw::None,
        Command::SetSpacing(spacing) if spacing != state.spacing => {
            state.spacing = spacing;
            state.given.clear();
            state.epoch += 1;
            Redraw::Geometry
        }
        Command::SetSpacing(_) => Redraw::None,
        Command::GiveNodes(inner) => {
            let (a, b) = state.segment;
            let inside = inner.windows(2).all(|w| w[0] < w[1])
                && inner.iter().all(|&x| a < x && x < b)
                && inner.len() + 2 <= NODE_RANGE.1;
            if !inside {
                return Redraw::None;
            }
            state.given = [a].into_iter().chain(inner).chain([b]).collect();
            state.nodes = state.given.len();
            state.spacing = Spacing::Given;
            state.epoch += 1;
            Redraw::Geometry
        }
        Command::SetSegment { a, b } => {
            if !(a.is_finite() && b.is_finite() && a < b) {
                return Redraw::None;
            }
            state.segment = (a, b);
            let (width, height) = state.plane.size();
            state.plane = Plane::centred(width, height, middle(state.segment));
            if state.spacing == Spacing::Given {
                state.spacing = Spacing::Uniform;
                state.given.clear();
            }
            state.epoch += 1;
            Redraw::Geometry
        }
        Command::CycleCoefficient => {
            state.coefficient = state.coefficient % 3 + 1;
            state.recompute = true;
            state.epoch += 1;
            Redraw::Geometry
        }
        Command::SolverGrid(dir) => {
            // C solves again, and reads the polyhedron again, at the limits too.
            state.recompute = true;
            match step(state.ngrid, dir, NGRID_RANGE) {
                Some(n) => {
                    state.ngrid = n;
                    state.epoch += 1;
                    Redraw::Geometry
                }
                None => Redraw::None,
            }
        }
        Command::Toggle(flag) => {
            let flags = &mut state.flags;
            let value = match flag {
                Flag::Phong => &mut flags.phong,
                Flag::Grid => &mut flags.grid,
                Flag::Refine => &mut flags.refine,
                Flag::Axes => &mut flags.axes,
                Flag::Lit => &mut flags.lit,
                Flag::Plot => &mut flags.plot,
            };
            *value = !*value;
            Redraw::Frame
        }
        Command::OpenEditor => {
            let target = Target::of(state.mode, state.variant);
            state.editor = Some(Editor::open(target, state));
            Redraw::Overlay
        }
        Command::Edit(edit) => {
            let redraw = editor::apply(state, edit);
            if redraw == Redraw::Geometry {
                place(state);
            }
            redraw
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_like_the_c_version() {
        let state = AppState::default();
        assert_eq!(state.mode, Mode::ThreeD);
        assert_eq!(state.variant, 0);
        assert_eq!(state.rotation_axis, Axis::Z);
        assert_eq!(state.flags, Flags::default());
        assert_eq!(state.camera, Camera::initial());
        assert_eq!((state.nodes, state.ngrid, state.coefficient), (6, 10, 1));
        assert_eq!(state.plane.window(), [-4.0, 4.0, -3.5, 3.5]);
    }

    #[test]
    fn variant_range_depends_on_mode() {
        let mut state = AppState::default();
        assert_eq!(update(&mut state, Command::SelectVariant(3)), Redraw::Frame);
        assert_eq!(state.variant, 3);
        update(&mut state, Command::ToggleMode);
        assert_eq!(state.mode, Mode::TwoD);
        assert_eq!(update(&mut state, Command::SelectVariant(6)), Redraw::None);
        assert_eq!(state.variant, 0);
    }

    #[test]
    fn variants_4_to_7_recompute_on_selection() {
        let mut state = AppState::default();
        assert_eq!(
            shown(&mut state, Command::SelectVariant(6)),
            Redraw::Geometry
        );
        let first = state.solve.clone().unwrap();
        assert_eq!(
            shown(&mut state, Command::SelectVariant(6)),
            Redraw::Geometry
        );
        // Solved again: the same grid, timed again.
        let second = state.solve.clone().unwrap();
        assert_eq!(
            (&first.grid, first.iterations),
            (&second.grid, second.iterations)
        );
        assert!(!state.recompute);
        // The selection and the solve each move the epoch.
        assert_eq!(state.epoch, 4);
    }

    #[test]
    fn commands_between_two_frames_make_one_solve() {
        let mut state = AppState::default();
        shown(&mut state, Command::SelectVariant(7));
        let before = state.solve.clone().unwrap();
        for _ in 0..3 {
            assert_eq!(update(&mut state, Command::SolverGrid(1)), Redraw::Geometry);
        }
        update(&mut state, Command::CycleCoefficient);
        // Not solved yet: the next frame solves, once, for all of them.
        assert_eq!(state.solve.as_ref().unwrap().grid.n(), 10);
        assert_eq!(prepare(&mut state), Redraw::Geometry);
        let after = state.solve.clone().unwrap();
        assert_eq!(after.grid.n(), 13);
        assert_ne!(after.iterations, before.iterations);
        assert_eq!(prepare(&mut state), Redraw::None);
        // At the largest grid `+` still solves again, as C.
        state.ngrid = NGRID_RANGE.1;
        assert_eq!(update(&mut state, Command::SolverGrid(1)), Redraw::Frame);
        assert_eq!(prepare(&mut state), Redraw::Geometry);
        assert_eq!(state.solve.unwrap().grid.n(), NGRID_RANGE.1);
    }

    #[test]
    fn toggle_mode_resets_what_c_resets() {
        let mut state = AppState::default();
        update(&mut state, Command::SelectVariant(3));
        let changes = [
            Command::Trackball {
                dx: 40.0,
                dy: -15.0,
            },
            Command::ToggleCameraMode,
            Command::SelectAxis(Axis::X),
            Command::ToggleLightMode,
            Command::TurnLight { dir: 1 },
            Command::PanPlane { x: 0.5, y: 0.0 },
            Command::SetPlaneGrid(true),
            Command::Nodes(1),
            Command::SetSpacing(Spacing::Chebyshev),
            Command::CycleCoefficient,
            Command::SolverGrid(1),
            Command::SetArrowTarget(ArrowTarget::Screen),
            Command::Toggle(Flag::Axes),
            Command::Toggle(Flag::Plot),
            Command::Toggle(Flag::Phong),
        ];
        for command in changes {
            update(&mut state, command);
        }
        let epoch = state.epoch;
        assert_eq!(update(&mut state, Command::ToggleMode), Redraw::Geometry);
        assert_eq!((state.variant, state.epoch), (0, epoch + 1));
        assert_eq!(state.camera, Camera::initial());
        assert_eq!(state.rotation_axis, Axis::Z);
        assert!(!state.light_mode && !state.plane_grid);
        assert_eq!(state.plane, Plane::new(800.0, 700.0));
        assert_eq!(state.spacing, Spacing::Uniform);
        let flags = Flags {
            phong: false,
            lit: false,
            ..Flags::default()
        };
        assert_eq!(state.flags, flags, "2D: axes off, plot shown, not lit");
        // Kept, as in C.
        assert_eq!(
            (state.light_deg, state.nodes, state.coefficient, state.ngrid),
            (1, 7, 2, 11)
        );
        assert_eq!(state.arrow_target, ArrowTarget::Screen);
        assert_eq!(state.camera_mode, CameraMode::Trackball);
        update(&mut state, Command::ToggleMode);
        assert!(state.flags.lit, "3D: lit again");
    }

    #[test]
    fn camera_commands_keep_the_cache() {
        let mut state = AppState::default();
        for command in [
            Command::RotateWorld { dir: -1 },
            Command::Trackball { dx: 1.0, dy: 2.0 },
            Command::Turntable { dx: 1.0, dy: 2.0 },
            Command::Distance(1.0),
            Command::Zoom(-0.5),
            Command::TurnLight { dir: -1 },
            Command::PanPlane { x: 0.0, y: 0.01 },
            Command::ZoomPlane {
                dir: 1,
                centre: 0.0,
                factor: 1.1,
            },
            Command::Resize {
                width: 300.0,
                height: 200.0,
            },
        ] {
            assert_eq!(update(&mut state, command), Redraw::Frame);
        }
        assert_eq!(state.epoch, 0);
        assert_eq!(state.light_deg, -1);
        assert_eq!(state.plane.size(), (300.0, 200.0));
    }

    #[test]
    fn variant_1_places_the_camera_like_c() {
        let mut state = AppState::default();
        update(&mut state, Command::SelectVariant(1));
        assert_eq!(
            (state.camera.camera_pos(), state.camera.screen_pos()),
            (30.0, 10.0)
        );
        // Moving the camera keeps it moved until a variant is selected again.
        update(&mut state, Command::Distance(2.0));
        assert_eq!(state.camera.camera_pos(), 32.0);
        update(&mut state, Command::SelectVariant(1));
        assert_eq!(state.camera.camera_pos(), 30.0);
    }

    /// The camera's (eye, screen) distances.
    fn distances(state: &AppState) -> (f64, f64) {
        (state.camera.camera_pos(), state.camera.screen_pos())
    }

    /// Set `slot` through the editor, as `i` does.
    fn set_expr(state: &mut AppState, slot: Slot, source: &str) -> Redraw {
        update(state, Command::OpenEditor);
        while state
            .editor
            .as_ref()
            .is_some_and(|e| e.target != Target::Expr(slot))
        {
            update(state, Command::Edit(Edit::Next));
        }
        update(state, Command::Edit(Edit::End));
        for _ in 0..200 {
            update(state, Command::Edit(Edit::Backspace));
        }
        for c in source.chars() {
            update(state, Command::Edit(Edit::Insert(c)));
        }
        update(state, Command::Edit(Edit::Apply))
    }

    #[test]
    fn the_tube_places_the_camera_from_cy_until_it_is_moved() {
        let mut state = AppState::default();
        update(&mut state, Command::SelectVariant(2));
        // cy = 5 sin t: (5 + 5, 2 (5 + 5)).
        assert_eq!(distances(&state), (30.0, 10.0));
        // While the plot places the camera, a new cy moves it.
        assert_eq!(set_expr(&mut state, Slot::Cy, "2*sin(t)"), Redraw::Geometry);
        assert_eq!(distances(&state), (15.0, 7.0));
        // A constant has no extent: C falls back to [-5, 5].
        set_expr(&mut state, Slot::Cy, "1");
        assert_eq!(distances(&state), (30.0, 10.0));
        // Once the user moves the camera or zooms, it stays.
        update(&mut state, Command::Zoom(1.0));
        assert!(!state.auto_place);
        set_expr(&mut state, Slot::Cy, "2*sin(t)");
        assert_eq!(distances(&state), (30.0, 11.0));
        // Selecting the variant again places it.
        update(&mut state, Command::SelectVariant(2));
        assert_eq!(distances(&state), (15.0, 7.0));
        update(&mut state, Command::Distance(-1.0));
        set_expr(&mut state, Slot::Cy, "sin(t)");
        assert_eq!(distances(&state), (14.0, 6.0));
        // So does switching mode and back.
        update(&mut state, Command::ToggleMode);
        update(&mut state, Command::ToggleMode);
        assert!(state.auto_place);
        update(&mut state, Command::SelectVariant(2));
        assert_eq!(distances(&state), (10.0, 6.0));
    }

    #[test]
    fn the_parametric_surface_places_the_camera_from_py() {
        let mut state = AppState::default();
        update(&mut state, Command::SelectVariant(3));
        let (pos, screen) = distances(&state);
        assert!(pos > 60.0 && screen > 17.0, "{pos} {screen}");
        // py = 2 cos s reaches 2 and -2 on the grid (s = 0, ±π).
        assert_eq!(set_expr(&mut state, Slot::Py, "2*cos(s)"), Redraw::Geometry);
        assert_eq!(distances(&state), (15.0, 7.0));
        // Editing another variant's expression places it the same way.
        set_expr(&mut state, Slot::Cy, "sin(t)");
        assert_eq!(distances(&state), (15.0, 7.0));
    }

    #[test]
    fn keyboard_rotation_uses_the_selected_axis() {
        let mut state = AppState::default();
        update(&mut state, Command::SelectAxis(Axis::X));
        update(&mut state, Command::RotateWorld { dir: 1 });
        let mut expected = Camera::initial();
        expected.rotate_world(Axis::X, KEY_STEP_DEG.to_radians());
        assert_eq!(state.camera, expected);
    }

    #[test]
    fn counts_stop_at_their_limits() {
        let mut state = AppState::default();
        assert_eq!(update(&mut state, Command::SolverGrid(-1)), Redraw::None);
        for _ in 0..200 {
            update(&mut state, Command::SolverGrid(1));
        }
        assert_eq!(state.ngrid, 100);
        for _ in 0..10 {
            update(&mut state, Command::Nodes(-1));
        }
        assert_eq!(state.nodes, 2);
        assert_eq!(state.epoch, 90 + 4, "only real changes bump the epoch");
    }

    #[test]
    fn tab_cycles_three_coefficients() {
        let mut state = AppState::default();
        let mut seen = vec![];
        for _ in 0..4 {
            assert_eq!(
                update(&mut state, Command::CycleCoefficient),
                Redraw::Geometry
            );
            seen.push(state.coefficient);
        }
        assert_eq!(seen, [2, 3, 1, 2]);
    }

    #[test]
    fn spacing_changes_invalidate_geometry() {
        let mut state = AppState::default();
        let chebyshev = Command::SetSpacing(Spacing::Chebyshev);
        assert_eq!(update(&mut state, chebyshev.clone()), Redraw::Geometry);
        assert_eq!(update(&mut state, chebyshev), Redraw::None);
        assert_eq!(state.epoch, 1);
    }

    #[test]
    fn toggles_flip_one_flag() {
        let mut state = AppState::default();
        update(&mut state, Command::Toggle(Flag::Grid));
        update(&mut state, Command::Toggle(Flag::Plot));
        assert_eq!(
            state.flags,
            Flags {
                grid: false,
                plot: false,
                ..Flags::default()
            }
        );
    }

    /// A file of `text` for one test, in the system's temporary directory.
    fn data_file(name: &str, text: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("dgx-{}-{name}.txt", std::process::id()));
        std::fs::write(&path, text).unwrap();
        path
    }

    /// Apply `command` and prepare the next frame, as the window does:
    /// what the frame's preparation asks for, else what the command did.
    fn shown(state: &mut AppState, command: Command) -> Redraw {
        match (update(state, command), prepare(state)) {
            (redraw, Redraw::None) => redraw,
            (_, prepared) => prepared,
        }
    }

    fn select_polytope(path: PathBuf) -> (AppState, Redraw) {
        let mut state = AppState {
            data_path: path,
            ..AppState::default()
        };
        let redraw = shown(&mut state, Command::SelectVariant(4));
        (state, redraw)
    }

    const TRIANGLE: &str = "1\n3  0 0 0  1 0 0  0 1 0\n";

    #[test]
    fn variant_4_reads_the_polyhedron_and_places_the_camera_like_c() {
        let (state, redraw) = select_polytope(dgx_golden::dir().join("data.txt"));
        assert_eq!(redraw, Redraw::Geometry);
        assert_eq!((state.variant, state.faces.len()), (4, 12));
        assert!(!state.recompute);
        assert_eq!(state.notice, None);
        // InitCameraPosition(5, 2).
        assert_eq!(distances(&state), (7.0, 5.0));
    }

    #[test]
    fn a_missing_file_returns_to_the_title_screen_with_a_notice() {
        let path = std::env::temp_dir().join("dgx-there-is-no-such-file.txt");
        let (state, redraw) = select_polytope(path.clone());
        assert_eq!(redraw, Redraw::Frame);
        assert_eq!(state.variant, 0);
        assert_eq!(state.notice, Some(format!("{} not found", path.display())));
    }

    #[test]
    fn a_bad_file_says_where_it_is_wrong() {
        let path = data_file("bad", "1\n3  0 0 0  1 0 x\n");
        let (mut state, _) = select_polytope(path.clone());
        assert_eq!(state.variant, 0);
        let notice = state.notice.clone().unwrap();
        assert!(
            notice.starts_with(&format!("bad {}: line 2: ", path.display())),
            "{notice}"
        );
        assert!(state.faces.is_empty());
        // Fixed, the file is read again when the variant is selected again,
        // and the notice goes.
        std::fs::write(&path, TRIANGLE).unwrap();
        shown(&mut state, Command::SelectVariant(4));
        assert_eq!(
            (state.variant, state.faces.len(), &state.notice),
            (4, 1, &None)
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn changing_mode_clears_the_notice() {
        let (mut state, _) = select_polytope(std::env::temp_dir().join("dgx-no-such-file.txt"));
        assert!(state.notice.is_some());
        update(&mut state, Command::ToggleMode);
        assert_eq!(state.notice, None);
    }

    #[test]
    fn plus_minus_and_tab_read_the_polyhedron_again_as_in_c() {
        let path = data_file("reload", TRIANGLE);
        let (mut state, _) = select_polytope(path.clone());
        std::fs::write(&path, "2\n3  0 0 0  1 0 0  0 1 0\n3  0 0 0  0 1 0  0 0 1\n").unwrap();
        // Moving the camera does not read it.
        shown(&mut state, Command::Distance(1.0));
        assert_eq!(state.faces.len(), 1);
        // `-` at the smallest grid still does, as C: the command asks for a
        // frame, and the frame reads it.
        let epoch = state.epoch;
        assert_eq!(update(&mut state, Command::SolverGrid(-1)), Redraw::Frame);
        assert_eq!(state.faces.len(), 1);
        assert_eq!(prepare(&mut state), Redraw::Geometry);
        assert_eq!((state.faces.len(), state.epoch), (2, epoch + 1));
        std::fs::write(&path, "oops").unwrap();
        shown(&mut state, Command::CycleCoefficient);
        assert_eq!(state.variant, 0);
        assert!(state.notice.is_some());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn other_variants_do_not_read_the_file() {
        let mut state = AppState {
            data_path: std::env::temp_dir().join("dgx-not-read.txt"),
            ..AppState::default()
        };
        for n in [1, 5, 6, 7] {
            shown(&mut state, Command::SelectVariant(n));
            assert_eq!((state.variant, &state.notice), (n, &None));
        }
        shown(&mut state, Command::ToggleMode);
        shown(&mut state, Command::SelectVariant(4));
        assert_eq!(
            (state.mode, state.variant, &state.notice),
            (Mode::TwoD, 4, &None)
        );
    }

    #[test]
    fn nodes_given_by_hand() {
        let mut state = AppState::default();
        update(&mut state, Command::ToggleMode);
        let given = Command::GiveNodes(vec![-1.0, 3.0]);
        assert_eq!(update(&mut state, given), Redraw::Geometry);
        assert_eq!((state.spacing, state.nodes), (Spacing::Given, 4));
        assert_eq!(nodes(&state), [-5.0, -1.0, 3.0, 5.0]);
        // The interpolants pass through f at each of them.
        let f = state.exprs.get(Slot::F).clone();
        let f = |x: f64| f.eval(&[x]);
        let at = nodes(&state);
        let hermite = interp::Piecewise::hermite(at.clone(), f, |x| interp::slope(f, x));
        let spline = interp::Piecewise::spline(at.clone(), f, |x| interp::slope(f, x));
        for (i, &x) in at.iter().enumerate().take(at.len() - 1) {
            assert_eq!(hermite.eval_in(i, x), f(x), "{x}");
            assert_eq!(spline.eval_in(i, x), f(x), "{x}");
        }
        // n and b: interp::insert and interp::remove; the ends stay.
        update(&mut state, Command::Nodes(1));
        assert_eq!(
            (nodes(&state), state.nodes),
            (vec![-5.0, -3.0, -1.0, 3.0, 5.0], 5)
        );
        for _ in 0..5 {
            update(&mut state, Command::Nodes(-1));
        }
        assert_eq!((nodes(&state), state.nodes), (vec![-5.0, 5.0], 2));
        // 9 places as many at Chebyshev points; Given is not a key's.
        update(&mut state, Command::GiveNodes(vec![0.0]));
        let ignored = Command::SetSpacing(Spacing::Given);
        assert_eq!(update(&mut state, ignored), Redraw::None);
        update(&mut state, Command::SetSpacing(Spacing::Chebyshev));
        assert_eq!(
            (state.spacing, state.nodes, state.given.len()),
            (Spacing::Chebyshev, 3, 0)
        );
        // Ctrl leaves them, as it resets the spacing.
        update(&mut state, Command::GiveNodes(vec![0.0, 1.0]));
        update(&mut state, Command::ToggleMode);
        assert_eq!(
            (state.spacing, state.nodes, state.given.len()),
            (Spacing::Uniform, 4, 0)
        );
        // Nodes not inside the segment, or not increasing, are ignored.
        for bad in [vec![-5.0], vec![1.0, 0.0], vec![0.0; 99]] {
            assert_eq!(update(&mut state, Command::GiveNodes(bad)), Redraw::None);
        }
        assert_eq!(state.spacing, Spacing::Uniform);
    }

    #[test]
    fn another_segment() {
        let mut state = AppState::default();
        let moved = Command::SetSegment { a: 0.0, b: 10.0 };
        assert_eq!(update(&mut state, moved), Redraw::Geometry);
        assert_eq!(state.plane, Plane::centred(800.0, 700.0, 5.0));
        update(&mut state, Command::ToggleMode);
        assert_eq!(state.plane, Plane::centred(800.0, 700.0, 5.0));
        assert_eq!(
            nodes(&state),
            interp::nodes(NodeMode::Uniform, 0.0, 10.0, 6)
        );
        // Nodes given by hand give way to as many evenly spaced.
        update(&mut state, Command::GiveNodes(vec![1.0]));
        update(&mut state, Command::SetSegment { a: -1.0, b: 1.0 });
        assert_eq!((state.spacing, state.nodes), (Spacing::Uniform, 3));
        assert_eq!(nodes(&state), [-1.0, 0.0, 1.0]);
        for (a, b) in [
            (1.0, 1.0),
            (2.0, 1.0),
            (f64::NAN, 1.0),
            (0.0, f64::INFINITY),
        ] {
            assert_eq!(
                update(&mut state, Command::SetSegment { a, b }),
                Redraw::None
            );
        }
        assert_eq!(state.segment, (-1.0, 1.0));
    }
}
