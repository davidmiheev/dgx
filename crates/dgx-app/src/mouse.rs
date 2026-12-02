//! The mouse (step 3.4): [`Mouse`] follows the buttons and the cursor and
//! gives the [`Command`] each drag motion or wheel click stands for, as C's
//! `MouseEventHandler` does:
//!
//! | | 3D | 2D |
//! |---|---|---|
//! | left-drag | turn the view ([`CameraMode`]) | pan |
//! | right-drag | camera distance | zoom about the middle of the window |
//! | wheel | camera distance | zoom about the middle of the window |
//!
//! Positions are in logical pixels, so a drag turns the view as far on a
//! HiDPI screen as on any other. `tests/golden_state.rs` replays C's drags and
//! wheel clicks through it.
//!
//! Differences from C: on the title screen the mouse does nothing (in C it
//! moves the view of the next plot, like the keys; see `keymap`); releasing a
//! button other than the one dragging does not end the drag; a motion that
//! would not move the view gives no command (in C a sideways right-drag in 2D
//! zooms by a factor of 1, which can round the window's edges); and in 3D a
//! left-drag is a turntable unless `t` chose C's trackball (decision 0003).

use crate::state::{AppState, CameraMode, Command, Mode};

/// Camera distance per pixel of right-drag in 3D (`ChangeCameraPosition(dy * 0.1)`).
pub const DRAG_DISTANCE_PER_PX: f64 = 0.1;

/// Window fraction per pixel of left-drag in 2D (`xshift(.., 0.002 * abs(dx))`).
pub const DRAG_PAN_PER_PX: f64 = 0.002;

/// Zoom per pixel of right-drag in 2D: the factor is `1 + 0.01 |dy|`.
pub const DRAG_ZOOM_PER_PX: f64 = 0.01;

/// Camera distance per wheel click in 3D.
pub const WHEEL_DISTANCE: f64 = 0.5;

/// Zoom factor per wheel click in 2D.
pub const WHEEL_ZOOM: f64 = 1.1;

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Button 1.
    Left,
    /// Button 2: drags with it do nothing.
    Middle,
    /// Button 3.
    Right,
}

/// What the mouse is doing: the cursor, the button dragging, and wheel
/// movement short of a whole click.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mouse {
    cursor: Option<(f64, f64)>,
    drag: Option<Button>,
    wheel: f64,
}

impl Mouse {
    /// A mouse with no button down and no position yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// `button` went down: it drags from the cursor, until it goes up. A
    /// second button takes over the drag, as in C.
    pub fn press(&mut self, button: Button) {
        self.drag = Some(button);
    }

    /// `button` went up.
    pub fn release(&mut self, button: Button) {
        if self.drag == Some(button) {
            self.drag = None;
        }
    }

    /// End any drag: the window lost the pointer, and may miss the release.
    pub fn release_all(&mut self) {
        self.drag = None;
    }

    /// The button dragging, if any.
    pub fn dragging(&self) -> Option<Button> {
        self.drag
    }

    /// The cursor moved to `(x, y)`, in logical pixels from the window's
    /// top-left corner. While a button drags, the command for the motion.
    pub fn moved(&mut self, state: &AppState, x: f64, y: f64) -> Option<Command> {
        let (lx, ly) = self.cursor.replace((x, y))?;
        let button = self.drag?;
        let (dx, dy) = (x - lx, y - ly);
        if state.variant == 0 {
            return None;
        }
        let still = (dx, dy) == (0.0, 0.0);
        match (state.mode, button) {
            (Mode::ThreeD, Button::Left) if !still => Some(match state.camera_mode {
                CameraMode::Turntable => Command::Turntable { dx, dy },
                CameraMode::Trackball => Command::Trackball { dx, dy },
            }),
            (Mode::ThreeD, Button::Right) if dy != 0.0 => {
                Some(Command::Distance(dy * DRAG_DISTANCE_PER_PX))
            }
            // The window moves against the drag, so the plot follows it.
            (Mode::TwoD, Button::Left) if !still => Some(Command::PanPlane {
                x: -(DRAG_PAN_PER_PX * dx),
                y: DRAG_PAN_PER_PX * dy,
            }),
            // Down zooms in, up zooms out.
            (Mode::TwoD, Button::Right) if dy != 0.0 => Some(Command::ZoomPlane {
                dir: if dy > 0.0 { -1 } else { 1 },
                centre: middle(state),
                factor: 1.0 + dy.abs() * DRAG_ZOOM_PER_PX,
            }),
            _ => None,
        }
    }

    /// The pointer left the window: the next motion only finds it again, so
    /// the view does not jump to where it comes back in.
    pub fn left(&mut self) {
        self.cursor = None;
    }

    /// The wheel turned by `clicks`: positive away from the user (up). Whole
    /// clicks come out of [`Mouse::wheel_command`]; fractions add up.
    pub fn scroll(&mut self, clicks: f64) {
        if clicks.is_finite() {
            self.wheel += clicks;
        }
    }

    /// The command for the next whole wheel click, if there is one: call
    /// until `None`, applying each, since a 2D click zooms about the middle
    /// of the window as the previous click left it. Up moves closer or zooms
    /// in.
    pub fn wheel_command(&mut self, state: &AppState) -> Option<Command> {
        let up = match self.wheel {
            w if w >= 1.0 => true,
            w if w <= -1.0 => false,
            _ => return None,
        };
        if state.variant == 0 {
            self.wheel = self.wheel.fract();
            return None;
        }
        self.wheel -= if up { 1.0 } else { -1.0 };
        let dir: i8 = if up { -1 } else { 1 };
        Some(match state.mode {
            Mode::ThreeD => Command::Distance(f64::from(dir) * WHEEL_DISTANCE),
            Mode::TwoD => Command::ZoomPlane {
                dir,
                centre: middle(state),
                factor: WHEEL_ZOOM,
            },
        })
    }
}

/// The vertical line through the middle of the 2D window.
fn middle(state: &AppState) -> f64 {
    let [xmin, xmax, ..] = state.plane.window();
    (xmin + xmax) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{self, Redraw};

    fn on(mode: Mode, variant: u8) -> AppState {
        let mut state = AppState::default();
        if mode == Mode::TwoD {
            state::update(&mut state, Command::ToggleMode);
        }
        state::update(&mut state, Command::SelectVariant(variant));
        state
    }

    /// Drag `button` from (100, 100) through `moves`; the commands given.
    fn drag(state: &AppState, button: Button, moves: &[(f64, f64)]) -> Vec<Option<Command>> {
        let mut mouse = Mouse::new();
        assert_eq!(mouse.moved(state, 100.0, 100.0), None);
        mouse.press(button);
        let commands = moves
            .iter()
            .map(|&(x, y)| mouse.moved(state, x, y))
            .collect();
        mouse.release(button);
        assert_eq!(mouse.moved(state, 0.0, 0.0), None, "released");
        commands
    }

    #[test]
    fn drags_in_3d() {
        let mut state = on(Mode::ThreeD, 1);
        let turn = drag(&state, Button::Left, &[(110.0, 95.0)]);
        assert_eq!(turn, [Some(Command::Turntable { dx: 10.0, dy: -5.0 })]);
        state.camera_mode = CameraMode::Trackball;
        let turn = drag(&state, Button::Left, &[(110.0, 95.0), (111.0, 95.0)]);
        let expected = [
            Some(Command::Trackball { dx: 10.0, dy: -5.0 }),
            Some(Command::Trackball { dx: 1.0, dy: 0.0 }),
        ];
        assert_eq!(turn, expected);
        let distance = drag(&state, Button::Right, &[(100.0, 120.0)]);
        assert_eq!(distance, [Some(Command::Distance(2.0))]);
        let middle = drag(&state, Button::Middle, &[(150.0, 150.0)]);
        assert_eq!(middle, [None]);
        let across = drag(&state, Button::Right, &[(150.0, 100.0)]);
        assert_eq!(across, [None], "no distance");
    }

    #[test]
    fn drags_in_2d() {
        let state = on(Mode::TwoD, 3);
        let pan = drag(&state, Button::Left, &[(80.0, 110.0)]);
        assert_eq!(pan, [Some(Command::PanPlane { x: 0.04, y: 0.02 })]);
        let zoom = drag(&state, Button::Right, &[(100.0, 90.0), (100.0, 95.0)]);
        let zoom_by = |dir, factor| {
            Some(Command::ZoomPlane {
                dir,
                centre: 0.0,
                factor,
            })
        };
        assert_eq!(zoom, [zoom_by(1, 1.1), zoom_by(-1, 1.05)]);
        let across = drag(&state, Button::Right, &[(150.0, 100.0)]);
        assert_eq!(across, [None], "no zoom by 1");
    }

    #[test]
    fn no_motion_no_command() {
        let state = on(Mode::ThreeD, 1);
        assert_eq!(drag(&state, Button::Left, &[(100.0, 100.0)]), [None]);
        // Not dragging: the cursor is followed, nothing else.
        let mut mouse = Mouse::new();
        assert_eq!(mouse.moved(&state, 5.0, 5.0), None);
        assert_eq!(mouse.moved(&state, 50.0, 5.0), None);
        assert_eq!(mouse.dragging(), None);
        // Out and back in elsewhere: no jump.
        mouse.press(Button::Left);
        mouse.left();
        assert_eq!(mouse.moved(&state, 300.0, 300.0), None);
        assert!(mouse.moved(&state, 301.0, 300.0).is_some());
    }

    #[test]
    fn the_drag_belongs_to_the_last_button_pressed() {
        let state = on(Mode::ThreeD, 1);
        let mut mouse = Mouse::new();
        mouse.moved(&state, 0.0, 0.0);
        mouse.press(Button::Left);
        mouse.press(Button::Right);
        mouse.release(Button::Left);
        assert_eq!(mouse.dragging(), Some(Button::Right));
        assert_eq!(mouse.moved(&state, 0.0, 10.0), Some(Command::Distance(1.0)));
        mouse.release_all();
        assert_eq!(mouse.dragging(), None);
    }

    #[test]
    fn the_title_screen_ignores_the_mouse() {
        for mode in [Mode::ThreeD, Mode::TwoD] {
            let state = on(mode, 0);
            assert_eq!(drag(&state, Button::Left, &[(120.0, 80.0)]), [None]);
            let mut mouse = Mouse::new();
            mouse.scroll(2.5);
            assert_eq!(mouse.wheel_command(&state), None);
            // Whole clicks are dropped, the fraction is kept.
            mouse.scroll(0.5);
            assert!(mouse.wheel_command(&on(mode, 1)).is_some());
        }
    }

    #[test]
    fn whole_wheel_clicks() {
        let mut state = on(Mode::ThreeD, 1);
        let mut mouse = Mouse::new();
        mouse.scroll(0.6);
        assert_eq!(mouse.wheel_command(&state), None);
        mouse.scroll(1.6);
        let mut commands = vec![];
        while let Some(command) = mouse.wheel_command(&state) {
            commands.push(command.clone());
            assert_eq!(state::update(&mut state, command), Redraw::Frame);
        }
        assert_eq!(commands, [Command::Distance(-0.5), Command::Distance(-0.5)]);
        mouse.scroll(-1.0);
        assert_eq!(mouse.wheel_command(&state), None, "0.2 - 1 is not a click");
        mouse.scroll(f64::NAN);
        mouse.scroll(-0.5);
        assert_eq!(mouse.wheel_command(&state), Some(Command::Distance(0.5)));
    }

    #[test]
    fn wheel_clicks_in_2d_zoom_about_the_middle_as_it_is() {
        let mut state = on(Mode::TwoD, 3);
        state::update(&mut state, Command::PanPlane { x: 0.25, y: 0.0 });
        let mut mouse = Mouse::new();
        mouse.scroll(-2.0);
        let first = mouse.wheel_command(&state).unwrap();
        let Command::ZoomPlane { dir, centre, .. } = first else {
            panic!("{first:?}")
        };
        assert_eq!((dir, centre), (1, middle(&state)));
        state::update(&mut state, first);
        let Some(Command::ZoomPlane { centre, .. }) = mouse.wheel_command(&state) else {
            panic!("second click")
        };
        assert_eq!(centre, middle(&state));
    }
}
