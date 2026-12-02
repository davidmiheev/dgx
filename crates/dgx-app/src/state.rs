//! Application state and the commands that change it.
//!
//! `update` is pure, so key bindings and mode logic are unit-tested without a
//! window. This is a skeleton: it covers the commands below, and the keymap
//! and the remaining rows of the parity checklist land in Phase 3
//! (`docs/STEPS.md`).

use dgx_expr::{Exprs, ParseError, Slot};
use dgx_math::camera::KEY_STEP_DEG;
use dgx_math::{Axis, Camera};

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

/// Render toggles, with C's start-up values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    /// Per-pixel (Phong) instead of per-face shading (`P`). On.
    pub phong: bool,
    /// Floor grid under 3D plots (`G`). On.
    pub grid: bool,
    /// Coarse frames while interacting (`R`). On.
    pub refine: bool,
    /// 3D axes (`Enter`, `key_5`). Off.
    pub axes: bool,
    /// Lit surfaces instead of colour by height (`L`, `key_8`). On.
    pub lit: bool,
}

impl Default for Flags {
    fn default() -> Self {
        Self {
            phong: true,
            grid: true,
            refine: true,
            axes: false,
            lit: true,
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
    /// World axis for keyboard rotation; the C version starts with Z.
    pub rotation_axis: Axis,
    /// Render toggles.
    pub flags: Flags,
    /// Angle of the light in the camera's x-z plane, in degrees (`iter`).
    pub light_deg: i32,
    /// The expressions, compiled.
    pub exprs: Exprs,
    /// Why the last expression the user entered was rejected, if it was. The
    /// slot kept its previous expression. Cleared by the next accepted one.
    pub expr_error: Option<(Slot, ParseError)>,
    /// Bumped on every change that invalidates tessellation caches
    /// (`renderEpoch` in C).
    pub epoch: u64,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            variant: 0,
            camera: Camera::initial(),
            rotation_axis: Axis::Z,
            flags: Flags::default(),
            light_deg: 0,
            exprs: Exprs::default(),
            expr_error: None,
            epoch: 0,
        }
    }
}

/// A user action, after the shell has mapped keys and mouse input.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Quit the application.
    Quit,
    /// Show variant `n` of the current mode; out-of-range values are ignored.
    SelectVariant(u8),
    /// Switch between 2D and 3D, back to the title screen with a fresh camera.
    ToggleMode,
    /// Choose the world axis for keyboard rotation.
    SelectAxis(Axis),
    /// One keyboard rotation step about the selected axis; `dir` is +1 or -1.
    RotateWorld {
        /// +1 or -1, as `mode` in C.
        dir: i8,
    },
    /// Trackball drag by a pixel delta.
    Drag {
        /// Horizontal delta in pixels.
        dx: f64,
        /// Vertical delta in pixels.
        dy: f64,
    },
    /// Change the camera distance.
    Distance(f64),
    /// Change the screen distance (zoom).
    Zoom(f64),
    /// Flip a render toggle.
    Toggle(Flag),
    /// Compile and store a new source for `slot`. If it does not compile,
    /// the slot keeps its expression and [`AppState::expr_error`] says why.
    SetSource {
        /// Which expression.
        slot: Slot,
        /// The new source text.
        source: String,
    },
}

/// What a command requires of the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redraw {
    /// Nothing visible changed.
    None,
    /// Re-project and re-rasterize; cached tessellation is still valid.
    Frame,
    /// Geometry changed: `epoch` was bumped and caches are stale.
    Geometry,
    /// The user asked to quit.
    Quit,
}

/// Where a variant puts the camera when it is selected: screen distance and
/// eye-to-screen distance (`InitCameraPosition` in C).
///
/// C calls it from the draw function on every frame until the user moves the
/// camera or zooms, and selecting a variant re-arms it (`InitKey`). For
/// variant 1 the position is fixed, so placing it once on selection is the
/// same. Variants 2 and 3 place the camera from their geometry; they come
/// with Phase 4.
fn placement(mode: Mode, variant: u8) -> Option<(f64, f64)> {
    match (mode, variant) {
        // DrawGraph3DX over [-5, 5]: (b + 5, 2 (b - a)).
        (Mode::ThreeD, 1) => Some((10.0, 20.0)),
        _ => None,
    }
}

/// Apply `command` to `state`.
pub fn update(state: &mut AppState, command: Command) -> Redraw {
    match command {
        Command::Quit => Redraw::Quit,
        Command::SelectVariant(n) if n <= state.mode.max_variant() => {
            state.variant = n;
            if let Some((pos, focus)) = placement(state.mode, n) {
                state.camera.set_position(pos, focus);
            }
            Redraw::Frame
        }
        Command::SelectVariant(_) => Redraw::None,
        Command::ToggleMode => {
            state.mode = match state.mode {
                Mode::TwoD => Mode::ThreeD,
                Mode::ThreeD => Mode::TwoD,
            };
            state.variant = 0;
            state.camera = Camera::initial();
            state.epoch += 1;
            Redraw::Geometry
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
        Command::Drag { dx, dy } => {
            state.camera.drag(dx, dy);
            Redraw::Frame
        }
        Command::Distance(delta) => {
            state.camera.change_camera_pos(delta);
            Redraw::Frame
        }
        Command::Zoom(delta) => {
            state.camera.change_screen_pos(delta);
            Redraw::Frame
        }
        Command::Toggle(flag) => {
            let flags = &mut state.flags;
            let value = match flag {
                Flag::Phong => &mut flags.phong,
                Flag::Grid => &mut flags.grid,
                Flag::Refine => &mut flags.refine,
                Flag::Axes => &mut flags.axes,
                Flag::Lit => &mut flags.lit,
            };
            *value = !*value;
            Redraw::Frame
        }
        Command::SetSource { slot, source } => match state.exprs.set(slot, source) {
            Ok(()) => {
                state.expr_error = None;
                state.epoch += 1;
                Redraw::Geometry
            }
            Err(error) => {
                state.expr_error = Some((slot, error));
                Redraw::Frame
            }
        },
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
    }

    #[test]
    fn variant_range_depends_on_mode() {
        let mut state = AppState::default();
        assert_eq!(update(&mut state, Command::SelectVariant(7)), Redraw::Frame);
        assert_eq!(state.variant, 7);
        update(&mut state, Command::ToggleMode);
        assert_eq!(state.mode, Mode::TwoD);
        assert_eq!(update(&mut state, Command::SelectVariant(6)), Redraw::None);
        assert_eq!(state.variant, 0);
    }

    #[test]
    fn toggle_mode_resets_view_and_invalidates_geometry() {
        let mut state = AppState::default();
        update(&mut state, Command::SelectVariant(3));
        update(
            &mut state,
            Command::Drag {
                dx: 40.0,
                dy: -15.0,
            },
        );
        assert_ne!(state.camera, Camera::initial());
        assert_eq!(update(&mut state, Command::ToggleMode), Redraw::Geometry);
        assert_eq!((state.variant, state.epoch), (0, 1));
        assert_eq!(state.camera, Camera::initial());
    }

    #[test]
    fn camera_commands_keep_the_cache() {
        let mut state = AppState::default();
        for command in [
            Command::RotateWorld { dir: -1 },
            Command::Drag { dx: 1.0, dy: 2.0 },
            Command::Distance(1.0),
            Command::Zoom(-0.5),
        ] {
            assert_eq!(update(&mut state, command), Redraw::Frame);
        }
        assert_eq!(state.epoch, 0);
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
    fn toggles_flip_one_flag() {
        let mut state = AppState::default();
        update(&mut state, Command::Toggle(Flag::Grid));
        assert_eq!(
            state.flags,
            Flags {
                grid: false,
                ..Flags::default()
            }
        );
    }

    #[test]
    fn new_source_bumps_epoch() {
        let mut state = AppState::default();
        let command = Command::SetSource {
            slot: Slot::U,
            source: "x*y".to_owned(),
        };
        assert_eq!(update(&mut state, command), Redraw::Geometry);
        assert_eq!(state.exprs.source(Slot::U), "x*y");
        assert_eq!(state.exprs.get(Slot::U).eval(&[2.0, 3.0]), 6.0);
        assert_eq!(state.epoch, 1);
    }

    #[test]
    fn rejected_source_keeps_the_old_one_and_reports_why() {
        let mut state = AppState::default();
        let bad = Command::SetSource {
            slot: Slot::Cx,
            source: "cos(t".to_owned(),
        };
        // Redraw to show the error; the geometry is unchanged.
        assert_eq!(update(&mut state, bad), Redraw::Frame);
        assert_eq!(state.epoch, 0);
        assert_eq!(state.exprs.source(Slot::Cx), Slot::Cx.default_source());
        let (slot, error) = state.expr_error.clone().unwrap();
        assert_eq!((slot, error.position), (Slot::Cx, 5));

        let good = Command::SetSource {
            slot: Slot::Cx,
            source: "cos(t)".to_owned(),
        };
        assert_eq!(update(&mut state, good), Redraw::Geometry);
        assert_eq!(state.expr_error, None);
    }
}
