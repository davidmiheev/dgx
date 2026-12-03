//! Scene scripts: the C version's headless-dump script (`dump.c`), played
//! through the [`keymap`] and the [`Mouse`] as the window would deliver it.
//!
//! One step per line; `#` starts a comment:
//!
//! - `key <keysym> [count]`: press a key (an X keysym name, as `--keys`);
//! - `drag <button> <x> <y> <dx> <dy> <steps>`: press mouse button 1, 2 or 3
//!   at `(x, y)` (logical pixels), move to `(x + dx i / steps, y + dy i /
//!   steps)` for `i` in `1..=steps` (dividing as C's integers do), release;
//! - `scroll up|down [count]`: wheel clicks;
//! - `type <text>`: type the text, a key per character, into the expression
//!   editor (not in C, whose editor is in the terminal). The text is the rest
//!   of the line after one space, up to a `#`, without trailing spaces;
//! - `shot|coarse|raster <name>`: in C, dump the scene; here a mark that
//!   `tests/golden_state.rs` compares at, and playing skips.
//!
//! `dgraphx --script <file>` plays one before the window opens (or the frame
//! is dumped); the golden tests replay `tests/golden/scenes.txt`. Both
//! [`replay`] it as C's dump does, preparing a frame after each event: what
//! C does as it draws a frame changes the state (the 2D grid level).

use std::fmt;

use crate::keymap::{self, Key};
use crate::mouse::{Button, Mouse};
use crate::state::{self, AppState, Command};

/// One line of a script.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Press `key` `count` times.
    #[allow(missing_docs)]
    Key { key: Key, count: u32 },
    /// Drag with `button` from `from` by `by` pixels, in `steps` motions.
    #[allow(missing_docs)]
    Drag {
        button: Button,
        from: (i32, i32),
        by: (i32, i32),
        steps: u32,
    },
    /// `count` wheel clicks, up (away from the user) or down.
    #[allow(missing_docs)]
    Scroll { up: bool, count: u32 },
    /// Type each character of the text.
    Type(String),
    /// A scene to look at.
    Shot(String),
}

/// A line that is not a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The line's number, from 1.
    pub line: usize,
    /// What is wrong with it.
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

/// The steps of `text`, a script.
pub fn parse(text: &str) -> Result<Vec<Step>, Error> {
    let mut steps = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("");
        if let Some(typed) = line.trim_start().strip_prefix("type ") {
            steps.push(Step::Type(typed.trim_end().to_owned()));
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let fail = |message: String| Error {
            line: i + 1,
            message,
        };
        if let Some(step) = parse_words(&words).map_err(fail)? {
            steps.push(step);
        }
    }
    Ok(steps)
}

fn parse_words(words: &[&str]) -> Result<Option<Step>, String> {
    let count = |rest: &[&str]| match rest {
        [] => Ok(1),
        [n] => match n.parse::<u32>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err(format!("bad count '{n}'")),
        },
        _ => Err(format!("too many words after '{}'", words[0])),
    };
    Ok(Some(match *words {
        [] => return Ok(None),
        ["key", name, ref rest @ ..] => Step::Key {
            key: Key::from_keysym(name).ok_or_else(|| format!("unknown key '{name}'"))?,
            count: count(rest)?,
        },
        ["scroll", dir, ref rest @ ..] => Step::Scroll {
            up: match dir {
                "up" => true,
                "down" => false,
                _ => return Err(format!("scroll goes up or down, not '{dir}'")),
            },
            count: count(rest)?,
        },
        ["drag", ref args @ ..] => {
            let usage = || "drag needs <button> <x> <y> <dx> <dy> <steps>".to_owned();
            let numbers: Vec<i32> = args
                .iter()
                .map(|a| {
                    a.parse()
                        .map_err(|_| format!("drag needs integers, got '{a}'"))
                })
                .collect::<Result<_, _>>()?;
            let [button, x, y, dx, dy, steps] = numbers[..] else {
                return Err(usage());
            };
            Step::Drag {
                button: match button {
                    1 => Button::Left,
                    2 => Button::Middle,
                    3 => Button::Right,
                    _ => return Err(format!("no mouse button {button}; 1, 2 or 3")),
                },
                from: (x, y),
                by: (dx, dy),
                steps: u32::try_from(steps)
                    .ok()
                    .filter(|&s| s >= 1)
                    .ok_or_else(|| format!("bad drag steps {steps}"))?,
            }
        }
        ["shot" | "coarse" | "raster", name] => Step::Shot(name.to_owned()),
        [word, ..] => return Err(format!("unknown step '{word}'")),
    }))
}

/// Play `step` on `state`, with no frames between its events. A `q` does
/// nothing: a script sets a scene up.
pub fn play(state: &mut AppState, step: &Step) {
    run(state, step, &mut |_| {});
}

/// Play `step` on `state` as C's headless dump does: with a frame after each
/// event (key press, motion, wheel click), so [`state::prepare`] after each.
pub fn replay(state: &mut AppState, step: &Step) {
    run(state, step, &mut |state| {
        state::prepare(state);
    });
}

/// Play `step`, calling `frame` after each event.
fn run(state: &mut AppState, step: &Step, frame: &mut dyn FnMut(&mut AppState)) {
    let mut apply = |state: &mut AppState, command: Option<Command>| {
        if let Some(command) = command.filter(|c| *c != Command::Quit) {
            state::update(state, command);
        }
        frame(state);
    };
    match *step {
        Step::Key { key, count } => {
            for _ in 0..count {
                let command = keymap::command(state, key);
                apply(state, command);
            }
        }
        Step::Drag {
            button,
            from: (x, y),
            by: (dx, dy),
            steps,
        } => {
            let mut mouse = Mouse::new();
            let at = |x: i32, d: i32, i: u32| {
                f64::from(x) + (i64::from(d) * i64::from(i) / i64::from(steps)) as f64
            };
            mouse.moved(state, f64::from(x), f64::from(y));
            mouse.press(button);
            for i in 1..=steps {
                let command = mouse.moved(state, at(x, dx, i), at(y, dy, i));
                apply(state, command);
            }
            mouse.release(button);
        }
        Step::Scroll { up, count } => {
            let mut mouse = Mouse::new();
            for _ in 0..count {
                mouse.scroll(if up { 1.0 } else { -1.0 });
                let command = mouse.wheel_command(state);
                apply(state, command);
            }
        }
        Step::Type(ref text) => {
            for c in text.chars() {
                let command = keymap::command(state, Key::Char(c));
                apply(state, command);
            }
        }
        Step::Shot(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{CameraMode, Mode};

    #[test]
    fn parses_c_scripts() {
        let text = "# a scene\n\nkey 1\nkey Right 30  # turn\ndrag 1 400 350 60 -24 3\n\
                    scroll up 3\nscroll down\nshot 3d-1\ncoarse a\n  type  x * y  # u\n";
        let steps = parse(text).unwrap();
        let expected = [
            Step::Key {
                key: Key::Char('1'),
                count: 1,
            },
            Step::Key {
                key: Key::Right,
                count: 30,
            },
            Step::Drag {
                button: Button::Left,
                from: (400, 350),
                by: (60, -24),
                steps: 3,
            },
            Step::Scroll { up: true, count: 3 },
            Step::Scroll {
                up: false,
                count: 1,
            },
            Step::Shot("3d-1".into()),
            Step::Shot("a".into()),
            Step::Type(" x * y".into()),
        ];
        assert_eq!(steps, expected);
    }

    #[test]
    fn rejects_bad_lines() {
        let cases = [
            ("key", "unknown step 'key'"),
            ("key Rigth", "unknown key 'Rigth'"),
            ("key x 0", "bad count '0'"),
            ("key x 2 3", "too many words after 'key'"),
            ("scroll left", "scroll goes up or down, not 'left'"),
            (
                "drag 1 2 3",
                "drag needs <button> <x> <y> <dx> <dy> <steps>",
            ),
            ("drag 1 2 3 4 5 x", "drag needs integers, got 'x'"),
            ("drag 4 0 0 1 1 1", "no mouse button 4; 1, 2 or 3"),
            ("drag 1 0 0 1 1 0", "bad drag steps 0"),
            ("shot", "unknown step 'shot'"),
            ("coarse a raster b", "unknown step 'coarse'"),
            ("frobnicate", "unknown step 'frobnicate'"),
        ];
        for (line, message) in cases {
            let err = parse(&format!("key 1\n{line}\n")).unwrap_err();
            assert_eq!(
                err,
                Error {
                    line: 2,
                    message: message.into()
                },
                "{line}"
            );
        }
    }

    fn played(text: &str) -> AppState {
        let mut state = AppState::default();
        for step in parse(text).unwrap() {
            play(&mut state, &step);
        }
        state
    }

    #[test]
    fn drags_move_like_c() {
        // C's integer division: 10 * i / 4 = 2, 5, 7, 10.
        let mut state = played("key Control_L\nkey 3\n");
        let mut expected = state.clone();
        for step in parse("drag 1 0 0 10 0 4").unwrap() {
            play(&mut state, &step);
        }
        for dx in [2.0, 3.0, 2.0, 3.0] {
            let pan = Command::PanPlane {
                x: -(dx * crate::mouse::DRAG_PAN_PER_PX),
                y: 0.0,
            };
            state::update(&mut expected, pan);
        }
        assert_eq!(state.plane, expected.plane);
    }

    #[test]
    fn scrolls_and_drags_in_3d() {
        let state = played("key 1\nscroll up 2\ndrag 3 0 0 0 10 1\n");
        // 30, two clicks closer, then 10 pixels down.
        assert_eq!(state.camera.camera_pos(), 30.0);
        let turned = played("key 1\ndrag 1 400 350 60 -24 3\n");
        assert_eq!(turned.camera_mode, CameraMode::Turntable);
        assert!(turned.camera.roll().abs() < 1e-12, "a turntable drag");
        let trackball = played("key 1\nkey t\ndrag 1 400 350 60 -24 3\n");
        assert!(trackball.camera.roll().abs() > 1e-3, "a trackball drag");
    }

    #[test]
    fn types_into_the_editor() {
        let state = played("key 1\nkey i\nkey BackSpace 100\ntype x*y + 1\nkey Return\n");
        assert_eq!(state.exprs.source(dgx_expr::Slot::U), "x*y + 1");
        assert_eq!(state.editor, None);
        // Not open: the characters are keys.
        let state = played("type 2c\n");
        assert_eq!(state.variant, 2);
    }

    #[test]
    fn q_does_nothing() {
        let state = played("key 2\nkey q\nkey 3\n");
        assert_eq!((state.mode, state.variant), (Mode::ThreeD, 3));
    }
}
