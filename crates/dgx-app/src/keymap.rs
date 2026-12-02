//! The keyboard (step 3.3): [`Key`]s, and [`command`], the table from a key
//! to the [`Command`] it gives in the current state.
//!
//! The table is C's `KeyPressFunction` together with the part of the draw
//! function that acts on the keys it records, checked against C's scene
//! script by `tests/golden_state.rs`. Where C misbehaves, the port does not:
//!
//! - C records a key that moves the view (arrows, `C`/`V`, `n`/`b`) and
//!   applies it at the next redraw, once. So presses that arrive between two
//!   redraws count once, and on the title screen the last one is applied to
//!   the next plot. Here each press counts, and on the title screen they do
//!   nothing.
//! - `L` and `l` are 3D keys. In C they also work in 2D, where light mode
//!   silently stops `Left`/`Right` from panning.
//! - In C, light mode outlives `L` switching to colour by height, so
//!   `Left`/`Right` turn a light nothing uses, and `l` cannot switch it off.
//!   Here `Left`/`Right` turn the light only while the plot is lit.
//!
//! The rest is as in C: letters work in either case except `L`/`l`; `Ctrl`
//! switches 2D/3D when pressed, on its own or with another key. One key is
//! new: `t` switches left-drags in 3D between turntable and C's trackball
//! (decision 0003).

use crate::SEGMENT;
use crate::state::{AppState, ArrowTarget, Command, Flag, Mode, Spacing};
use dgx_math::Axis;

/// One step of camera or screen distance (`C`, `V`, `Up`, `Down` in 3D).
pub const DISTANCE_STEP: f64 = 0.5;

/// One arrow step in 2D, as a fraction of the window (`SHIFT` in C).
pub const PAN_STEP: f64 = 0.01;

/// One `C`/`V` zoom step in 2D (`LAMBDA` in C).
pub const ZOOM_FACTOR: f64 = 1.1;

/// A key, as the keymap sees it, whatever the window library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key that types a character, as typed: Shift and Caps Lock make `L`
    /// from `l` and `+` from `=`.
    Char(char),
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Return.
    Enter,
    /// Backspace.
    Backspace,
    /// Tab.
    Tab,
    /// Either Control key.
    Control,
    /// A function key, `F(1)` to `F(12)`.
    F(u8),
}

impl Key {
    /// The key an X keysym name stands for, as in C's scene scripts and
    /// `xdotool`: `Right`, `Return`, `BackSpace`, `Control_L`, `F1`, `plus`,
    /// `minus`, `equal`, `x`. Any other single character stands for itself.
    pub fn from_keysym(name: &str) -> Option<Key> {
        Some(match name {
            "Up" => Key::Up,
            "Down" => Key::Down,
            "Left" => Key::Left,
            "Right" => Key::Right,
            "Return" => Key::Enter,
            "BackSpace" => Key::Backspace,
            "Tab" => Key::Tab,
            "Control_L" | "Control_R" => Key::Control,
            "plus" => Key::Char('+'),
            "minus" => Key::Char('-'),
            "equal" => Key::Char('='),
            _ => {
                let function = name.strip_prefix('F').and_then(|n| n.parse().ok());
                if let Some(n) = function.filter(|n| (1..=12).contains(n)) {
                    return Some(Key::F(n));
                }
                let mut chars = name.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if !c.is_control() && !c.is_whitespace() => Key::Char(c),
                    _ => return None,
                }
            }
        })
    }
}

/// The command `key` gives in `state`, if any.
pub fn command(state: &AppState, key: Key) -> Option<Command> {
    Some(match key {
        Key::Char('q' | 'Q') => Command::Quit,
        Key::Char(digit @ '0'..='7') => Command::SelectVariant(digit as u8 - b'0'),
        Key::F(n @ 1..=7) => Command::SelectVariant(n),
        Key::Control => Command::ToggleMode,
        Key::Enter => Command::Toggle(Flag::Axes),
        Key::Backspace => Command::Toggle(Flag::Plot),
        Key::Tab => Command::CycleCoefficient,
        Key::Char('+' | '=') => Command::SolverGrid(1),
        Key::Char('-') => Command::SolverGrid(-1),
        Key::Char('s' | 'S') => Command::SetArrowTarget(ArrowTarget::Camera),
        Key::Char('f' | 'F') => Command::SetArrowTarget(ArrowTarget::Screen),
        Key::Char('p' | 'P') => Command::Toggle(Flag::Phong),
        Key::Char('g' | 'G') => Command::Toggle(Flag::Grid),
        Key::Char('r' | 'R') => Command::Toggle(Flag::Refine),
        _ => {
            return match state.mode {
                Mode::ThreeD => three_d(state, key),
                Mode::TwoD => two_d(state, key),
            };
        }
    })
}

/// Keys that act only in 3D.
fn three_d(state: &AppState, key: Key) -> Option<Command> {
    let turn_light = state.flags.lit && state.light_mode;
    let up_down = |dir: f64| match state.arrow_target {
        ArrowTarget::Camera => Command::Distance(dir * DISTANCE_STEP),
        ArrowTarget::Screen => Command::Zoom(dir * DISTANCE_STEP),
    };
    Some(match key {
        Key::Char('x' | 'X') => Command::SelectAxis(Axis::X),
        Key::Char('y' | 'Y') => Command::SelectAxis(Axis::Y),
        Key::Char('z' | 'Z') => Command::SelectAxis(Axis::Z),
        Key::Char('L') => Command::Toggle(Flag::Lit),
        Key::Char('l') if state.flags.lit => Command::ToggleLightMode,
        // Not in C: the turntable is new (decision 0003).
        Key::Char('t' | 'T') => Command::ToggleCameraMode,
        // Nothing to move on the title screen.
        _ if state.variant == 0 => return None,
        Key::Right if turn_light => Command::TurnLight { dir: 1 },
        Key::Left if turn_light => Command::TurnLight { dir: -1 },
        Key::Right => Command::RotateWorld { dir: 1 },
        Key::Left => Command::RotateWorld { dir: -1 },
        Key::Up => up_down(-1.0),
        Key::Down => up_down(1.0),
        Key::Char('c' | 'C') => Command::Distance(-DISTANCE_STEP),
        Key::Char('v' | 'V') => Command::Distance(DISTANCE_STEP),
        _ => return None,
    })
}

/// Keys that act only in 2D.
fn two_d(state: &AppState, key: Key) -> Option<Command> {
    let (a, b) = SEGMENT;
    let zoom = |dir| Command::ZoomPlane {
        dir,
        centre: (b + a) / 2.0,
        factor: ZOOM_FACTOR,
    };
    Some(match key {
        Key::Char('x' | 'X') => Command::SetPlaneGrid(true),
        Key::Char('y' | 'Y' | 'z' | 'Z') => Command::SetPlaneGrid(false),
        Key::Char('8') => Command::SetSpacing(Spacing::Uniform),
        Key::Char('9') => Command::SetSpacing(Spacing::Chebyshev),
        // Nothing to move on the title screen.
        _ if state.variant == 0 => return None,
        Key::Right => Command::PanPlane {
            x: PAN_STEP,
            y: 0.0,
        },
        Key::Left => Command::PanPlane {
            x: -PAN_STEP,
            y: 0.0,
        },
        Key::Up => Command::PanPlane {
            x: 0.0,
            y: PAN_STEP,
        },
        Key::Down => Command::PanPlane {
            x: 0.0,
            y: -PAN_STEP,
        },
        Key::Char('c' | 'C') => zoom(-1),
        Key::Char('v' | 'V') => zoom(1),
        Key::Char('n' | 'N') => Command::Nodes(1),
        Key::Char('b' | 'B') => Command::Nodes(-1),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{self, Redraw};

    fn press(state: &mut AppState, names: &str) {
        for name in names.split_whitespace() {
            let key = Key::from_keysym(name).unwrap();
            if let Some(command) = command(state, key) {
                state::update(state, command);
            }
        }
    }

    fn in_variant(mode: Mode, variant: &str) -> AppState {
        let mut state = AppState::default();
        if mode == Mode::TwoD {
            press(&mut state, "Control_L");
        }
        press(&mut state, variant);
        state
    }

    #[test]
    fn keysym_names() {
        for (name, key) in [
            ("Right", Key::Right),
            ("Return", Key::Enter),
            ("BackSpace", Key::Backspace),
            ("Control_R", Key::Control),
            ("F7", Key::F(7)),
            ("F", Key::Char('F')),
            ("plus", Key::Char('+')),
            ("+", Key::Char('+')),
            ("L", Key::Char('L')),
        ] {
            assert_eq!(Key::from_keysym(name), Some(key), "{name}");
        }
        for name in ["", "F13", "F0", "Escape", "ab", " "] {
            assert_eq!(Key::from_keysym(name), None, "{name:?}");
        }
    }

    #[test]
    fn global_keys() {
        let state = AppState::default();
        let table = [
            (Key::Char('q'), Command::Quit),
            (Key::Char('Q'), Command::Quit),
            (Key::Char('0'), Command::SelectVariant(0)),
            (Key::Char('7'), Command::SelectVariant(7)),
            (Key::F(3), Command::SelectVariant(3)),
            (Key::Control, Command::ToggleMode),
            (Key::Enter, Command::Toggle(Flag::Axes)),
            (Key::Backspace, Command::Toggle(Flag::Plot)),
            (Key::Tab, Command::CycleCoefficient),
            (Key::Char('='), Command::SolverGrid(1)),
            (Key::Char('-'), Command::SolverGrid(-1)),
            (Key::Char('F'), Command::SetArrowTarget(ArrowTarget::Screen)),
            (Key::Char('P'), Command::Toggle(Flag::Phong)),
            (Key::Char('g'), Command::Toggle(Flag::Grid)),
            (Key::Char('r'), Command::Toggle(Flag::Refine)),
        ];
        for (key, expected) in table {
            assert_eq!(command(&state, key), Some(expected), "{key:?}");
        }
        for key in [Key::Char('8'), Key::F(8), Key::Char('k'), Key::Char(' ')] {
            assert_eq!(command(&state, key), None, "{key:?}");
        }
    }

    #[test]
    fn arrows_in_3d() {
        let mut state = in_variant(Mode::ThreeD, "1");
        assert_eq!(
            command(&state, Key::Left),
            Some(Command::RotateWorld { dir: -1 })
        );
        assert_eq!(command(&state, Key::Up), Some(Command::Distance(-0.5)));
        assert_eq!(
            command(&state, Key::Char('V')),
            Some(Command::Distance(0.5))
        );
        press(&mut state, "f");
        assert_eq!(command(&state, Key::Down), Some(Command::Zoom(0.5)));
        assert_eq!(
            command(&state, Key::Char('c')),
            Some(Command::Distance(-0.5))
        );
    }

    #[test]
    fn light_mode_only_while_lit() {
        let mut state = in_variant(Mode::ThreeD, "1");
        press(&mut state, "l");
        assert!(state.light_mode);
        assert_eq!(
            command(&state, Key::Right),
            Some(Command::TurnLight { dir: 1 })
        );
        press(&mut state, "Right Right Left");
        assert_eq!(state.light_deg, 1);
        // Colour by height: the arrows rotate, and `l` does nothing.
        press(&mut state, "L");
        assert_eq!(
            command(&state, Key::Right),
            Some(Command::RotateWorld { dir: 1 })
        );
        assert_eq!(command(&state, Key::Char('l')), None);
        // Lit again: back to the light.
        press(&mut state, "L");
        assert_eq!(
            command(&state, Key::Left),
            Some(Command::TurnLight { dir: -1 })
        );
    }

    #[test]
    fn t_switches_the_camera_mode_in_3d() {
        use crate::state::CameraMode;
        let mut state = AppState::default();
        assert_eq!(state.camera_mode, CameraMode::Turntable);
        press(&mut state, "t");
        assert_eq!(state.camera_mode, CameraMode::Trackball);
        press(&mut state, "T Control_L t");
        assert_eq!(state.camera_mode, CameraMode::Turntable, "nothing in 2D");
    }

    #[test]
    fn view_keys_do_nothing_on_the_title_screen() {
        for mode in [Mode::ThreeD, Mode::TwoD] {
            let state = in_variant(mode, "0");
            for name in ["Left", "Right", "Up", "Down", "c", "V", "n", "b"] {
                let key = Key::from_keysym(name).unwrap();
                assert_eq!(command(&state, key), None, "{mode:?} {name}");
            }
        }
        // Selections still apply.
        let mut state = AppState::default();
        press(&mut state, "x f");
        assert_eq!(
            (state.rotation_axis, state.arrow_target),
            (Axis::X, ArrowTarget::Screen)
        );
    }

    #[test]
    fn keys_in_2d() {
        let mut state = in_variant(Mode::TwoD, "1");
        let table = [
            ("Right", Command::PanPlane { x: 0.01, y: 0.0 }),
            ("Down", Command::PanPlane { x: 0.0, y: -0.01 }),
            (
                "c",
                Command::ZoomPlane {
                    dir: -1,
                    centre: 0.0,
                    factor: 1.1,
                },
            ),
            ("N", Command::Nodes(1)),
            ("b", Command::Nodes(-1)),
            ("9", Command::SetSpacing(Spacing::Chebyshev)),
            ("x", Command::SetPlaneGrid(true)),
            ("z", Command::SetPlaneGrid(false)),
        ];
        for (name, expected) in table {
            let key = Key::from_keysym(name).unwrap();
            assert_eq!(command(&state, key), Some(expected), "{name}");
        }
        // 3D keys do nothing; in C, `L` then `l` stopped Left/Right panning.
        for name in ["L", "l"] {
            assert_eq!(command(&state, Key::from_keysym(name).unwrap()), None);
        }
        press(&mut state, "L l");
        assert!(matches!(
            command(&state, Key::Right),
            Some(Command::PanPlane { .. })
        ));
        // 2D keys do nothing in 3D.
        let state = in_variant(Mode::ThreeD, "1");
        for name in ["n", "b", "8", "9"] {
            assert_eq!(command(&state, Key::from_keysym(name).unwrap()), None);
        }
    }

    #[test]
    fn each_press_counts() {
        let mut state = in_variant(Mode::ThreeD, "1");
        press(&mut state, "c c c");
        assert_eq!(state.camera.camera_pos(), 30.0 - 1.5);
        let command = command(&state, Key::Char('q')).unwrap();
        assert_eq!(state::update(&mut state, command), Redraw::Quit);
    }
}
