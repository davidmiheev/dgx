//! The interactive window (step 3.2): winit opens it and delivers input,
//! softbuffer presents the frames (decision 0002).
//!
//! Frames are rendered at the window's physical size, with the scene scaled
//! by the display's scale factor, so it keeps its logical size and stays sharp
//! on HiDPI screens. Keys go through [`keymap::command`], and the mouse
//! through [`Mouse`] in logical pixels, to [`state::update`]. While the
//! expression editor is open, a key gives the characters it types, as the
//! platform composes them (Shift, AltGr, dead keys), rather than the key.
//!
//! The loop (step 3.5) applies every queued event, then asks the [`Pacer`]
//! what to draw: a coarse frame while the user interacts, a full one after,
//! about 30 a second at most. Pointer motion is coalesced: of the motions
//! queued together, only the last reaches the mouse map, so a drag turns the
//! view once per batch, as in C. Between frames the loop sleeps until an event
//! arrives, or until a frame is due.
//!
//! `e` saves a full frame of the state, at the window's size and scale
//! factor, to the next numbered file in the working directory
//! ([`export`]), and says where in a bar across the bottom of the window, and
//! on stderr. The bar is not part of the frame saved; the next key press,
//! button or wheel click takes it away.
//!
//! With `DGRAPHX_TRACE` set (not empty), each frame prints a line to stderr:
//! `frame <start> <coarse|full> <duration>`, in milliseconds from the start.

use std::fmt;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;

use dgx_plot::Quality;
use dgx_render::palette::named::{LIGHT_GREEN, RED};
use dgx_render::{Canvas, Rgb};
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::Renderer;
use crate::export;
use crate::keymap;
use crate::mouse::{Button, Mouse};
use crate::pacing::{Next, Pacer};
use crate::state::{self, AppState, Command, Redraw};
use crate::title;

/// Window title (`WND_TITLE` in C).
pub const TITLE: &str = "DGraphX";

/// Smallest window, in logical pixels (`WND_MIN_WDT`, `WND_MIN_HGT` in C).
pub const MIN_SIZE: (u32, u32) = (50, 50);

/// Logical pixels of touchpad scrolling per wheel click.
pub const PIXELS_PER_CLICK: f64 = 20.0;

/// Why the window could not be shown, or stopped.
#[derive(Debug)]
pub struct Error {
    what: &'static str,
    cause: String,
}

impl Error {
    fn new(what: &'static str, cause: impl fmt::Display) -> Self {
        let cause = cause.to_string();
        // winit's OS errors start with the winit source line that raised them.
        let cause = match cause.strip_prefix("os error at ") {
            Some(rest) => rest.split_once(": ").map_or(rest, |(_, msg)| msg),
            None => &cause,
        };
        Self {
            what,
            cause: cause.to_owned(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.what, self.cause)
    }
}

impl std::error::Error for Error {}

/// Open a window of `size` logical pixels showing `state`, and run until the
/// user quits or closes it.
pub fn run(state: AppState, size: (u32, u32)) -> Result<(), Error> {
    let event_loop = new_event_loop()?;
    // Sleep until an event arrives: no CPU use while nothing happens.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut shell = Shell {
        state,
        size,
        renderer: Renderer::new(),
        mouse: Mouse::new(),
        motion: None,
        pacer: Pacer::new(),
        requested: None,
        trace: std::env::var_os("DGRAPHX_TRACE")
            .filter(|v| !v.is_empty())
            .map(|_| Instant::now()),
        canvas: None,
        message: None,
        view: None,
        error: None,
    };
    event_loop
        .run_app(&mut shell)
        .map_err(|e| Error::new("the event loop failed", e))?;
    shell.error.map_or(Ok(()), Err)
}

/// The event loop, connected to the display. winit panics, rather than
/// returning an error, when a library it loads at run time is missing
/// (libxkbcommon-x11 on X11): that becomes an error too, without the panic
/// message.
fn new_event_loop() -> Result<EventLoop<()>, Error> {
    const WHAT: &str = "cannot connect to a display";
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(EventLoop::new);
    std::panic::set_hook(hook);
    match result {
        Ok(event_loop) => event_loop.map_err(|e| Error::new(WHAT, e)),
        Err(panic) => {
            let cause = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "winit failed".to_owned());
            Err(Error::new(WHAT, cause))
        }
    }
}

/// The keymap's key for a winit key, if the keymap has one.
pub fn keymap_key(key: &Key) -> Option<keymap::Key> {
    use keymap::Key as K;
    Some(match key {
        Key::Character(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => K::Char(c),
                _ => return None,
            }
        }
        Key::Named(named) => match named {
            NamedKey::ArrowUp => K::Up,
            NamedKey::ArrowDown => K::Down,
            NamedKey::ArrowLeft => K::Left,
            NamedKey::ArrowRight => K::Right,
            NamedKey::Enter => K::Enter,
            NamedKey::Backspace => K::Backspace,
            NamedKey::Tab => K::Tab,
            NamedKey::Control => K::Control,
            NamedKey::Escape => K::Escape,
            NamedKey::Home => K::Home,
            NamedKey::End => K::End,
            NamedKey::Delete => K::Delete,
            NamedKey::Space => K::Char(' '),
            NamedKey::F1 => K::F(1),
            NamedKey::F2 => K::F(2),
            NamedKey::F3 => K::F(3),
            NamedKey::F4 => K::F(4),
            NamedKey::F5 => K::F(5),
            NamedKey::F6 => K::F(6),
            NamedKey::F7 => K::F(7),
            NamedKey::F8 => K::F(8),
            NamedKey::F9 => K::F(9),
            NamedKey::F10 => K::F(10),
            NamedKey::F11 => K::F(11),
            NamedKey::F12 => K::F(12),
            _ => return None,
        },
        _ => return None,
    })
}

/// The keymap's keys for a key press while the editor is open: the printable
/// ASCII characters it types (`text`), or the editing key it is. With Ctrl
/// a letter types a control character, which is dropped.
pub fn typed_keys(key: &Key, text: Option<&str>) -> Vec<keymap::Key> {
    match key {
        Key::Character(_) | Key::Dead(_) | Key::Named(NamedKey::Space) => text
            .unwrap_or_default()
            .chars()
            .filter(|c| (' '..='~').contains(c))
            .map(keymap::Key::Char)
            .collect(),
        _ => keymap_key(key).into_iter().collect(),
    }
}

/// The mouse map's button for a winit button, if it has one.
pub fn mouse_button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        _ => None,
    }
}

/// Wheel clicks for a winit scroll, positive up (away from the user):
/// touchpads scroll in pixels, [`PIXELS_PER_CLICK`] logical pixels a click.
pub fn wheel_clicks(delta: MouseScrollDelta, scale: f64) -> f64 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => f64::from(y),
        MouseScrollDelta::PixelDelta(p) => p.to_logical::<f64>(scale).y / PIXELS_PER_CLICK,
    }
}

/// `physical` in logical pixels at `scale`.
fn logical(physical: PhysicalSize<u32>, scale: f64) -> (f64, f64) {
    let size: LogicalSize<f64> = physical.to_logical(scale);
    (size.width, size.height)
}

/// `position` in logical pixels at `scale`.
fn logical_position(position: PhysicalPosition<f64>, scale: f64) -> (f64, f64) {
    let p = position.to_logical::<f64>(scale);
    (p.x, p.y)
}

/// The window and what presents to it.
struct View {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct Shell {
    state: AppState,
    /// Size to open the window at, in logical pixels.
    size: (u32, u32),
    renderer: Renderer,
    mouse: Mouse,
    /// The last pointer position not yet given to the mouse map, in logical
    /// pixels.
    motion: Option<(f64, f64)>,
    pacer: Pacer,
    /// The quality the pacer asked for, until the frame is drawn.
    requested: Option<Quality>,
    /// With `DGRAPHX_TRACE`: when the loop started.
    trace: Option<Instant>,
    /// The last frame, at the window's physical size.
    canvas: Option<Canvas>,
    /// Where `e` saved the frame, or why it could not, in its colour: shown
    /// until the next input.
    message: Option<(String, Rgb)>,
    view: Option<View>,
    error: Option<Error>,
}

impl Shell {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Error) {
        self.error = Some(error);
        event_loop.exit();
    }

    fn open(&self, event_loop: &ActiveEventLoop) -> Result<View, Error> {
        let attributes = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(self.size.0, self.size.1))
            .with_min_inner_size(LogicalSize::new(MIN_SIZE.0, MIN_SIZE.1));
        let window = Rc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| Error::new("cannot create a window", e))?,
        );
        let context = Context::new(window.clone())
            .map_err(|e| Error::new("cannot present to the display", e))?;
        let surface = Surface::new(&context, window.clone())
            .map_err(|e| Error::new("cannot present to the window", e))?;
        Ok(View { window, surface })
    }

    /// Render the state at the window's size and `quality`, and present it.
    /// `false`: the window has no area, so nothing was drawn.
    fn redraw(&mut self, quality: Quality) -> Result<bool, Error> {
        let Some(view) = &mut self.view else {
            return Ok(false);
        };
        let size = view.window.inner_size();
        // Minimized, or not mapped yet: nothing to draw.
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(false);
        };
        let scale = view.window.scale_factor();
        ready(&mut self.state, size, scale);
        let (width, height) = (size.width as usize, size.height as usize);
        let canvas = match &mut self.canvas {
            Some(c) if (c.width(), c.height()) == (width, height) => c,
            other => other.insert(Canvas::new(width, height)),
        };
        self.renderer.render(&self.state, quality, scale, canvas);
        if let Some((message, colour)) = &self.message {
            title::draw_bar(message, *colour, scale, canvas);
        }
        // softbuffer needs the size explicitly, and X11 can deliver the first
        // redraw before any Resized event: set it every time (free when unchanged).
        view.surface
            .resize(w, h)
            .map_err(|e| Error::new("cannot resize the frame", e))?;
        let mut buffer = view
            .surface
            .buffer_mut()
            .map_err(|e| Error::new("cannot get a frame buffer", e))?;
        buffer.copy_from_slice(canvas.color());
        view.window.pre_present_notify();
        buffer
            .present()
            .map_err(|e| Error::new("cannot present the frame", e))?;
        Ok(true)
    }

    /// Save a full frame of the state, as the window shows it once still,
    /// to the next numbered file in the working directory, and say where.
    fn save(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let size = view.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let scale = view.window.scale_factor();
        ready(&mut self.state, size, scale);
        let mut canvas = Canvas::new(size.width as usize, size.height as usize);
        self.renderer
            .render(&self.state, Quality::Full, scale, &mut canvas);
        let message = match std::env::current_dir() {
            Ok(dir) => match export::save(&dir, &canvas) {
                Ok(path) => (format!("saved {}", path.display()), LIGHT_GREEN),
                Err(err) => (format!("cannot save in {}: {err}", dir.display()), RED),
            },
            Err(err) => (format!("cannot save: no working directory: {err}"), RED),
        };
        eprintln!("dgraphx: {}", message.0);
        self.message = Some(message);
        self.pacer.changed(false, Instant::now());
    }

    /// Take the message away, if there is one: input came.
    fn dismiss(&mut self) {
        if self.message.take().is_some() {
            self.pacer.changed(false, Instant::now());
        }
    }

    /// Draw the frame the pacer asked for, or a full one if the window
    /// system asked (an expose), and tell the pacer.
    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        let quality = self.requested.take().unwrap_or(Quality::Full);
        let start = Instant::now();
        match self.redraw(quality) {
            Ok(drawn) => {
                let end = Instant::now();
                // Nothing drawn: nothing to replace later either.
                let shown = if drawn { quality } else { Quality::Full };
                self.pacer.drawn(shown, start, end);
                if let (true, Some(t0)) = (drawn, self.trace) {
                    let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
                    let name = match quality {
                        Quality::Coarse => "coarse",
                        Quality::Full => "full",
                    };
                    eprintln!("frame {:.1} {name} {:.1}", ms(start - t0), ms(end - start));
                }
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    /// Give the mouse map the last pointer position, if it has not had it.
    fn flush_motion(&mut self, event_loop: &ActiveEventLoop) {
        if let Some((x, y)) = self.motion.take() {
            if let Some(command) = self.mouse.moved(&self.state, x, y) {
                self.apply(event_loop, command, true);
            }
        }
    }

    /// The display's scale factor (1 before the window opens).
    fn scale(&self) -> f64 {
        self.view.as_ref().map_or(1.0, |v| v.window.scale_factor())
    }

    /// Apply `command`; `input`: it comes from the user (a key, the mouse),
    /// not from the window.
    fn apply(&mut self, event_loop: &ActiveEventLoop, command: Command, input: bool) {
        match state::update(&mut self.state, command) {
            Redraw::None => {}
            Redraw::Overlay => self.pacer.changed(false, Instant::now()),
            Redraw::Frame | Redraw::Geometry => self.pacer.changed(input, Instant::now()),
            Redraw::Quit => event_loop.exit(),
            Redraw::Save => self.save(),
        }
    }
}

/// Bring `state` up to date for a frame at the window's physical `size` and
/// scale factor `scale`: the 2D view follows the window (SetSize in C), from
/// Resized, and here, as X11 may deliver the first redraw before any
/// Resized; then what C computes when it draws (the polyhedron's file, a
/// solve), once for all the commands since the last frame. A new notice goes
/// to stderr too, as C prints it.
fn ready(state: &mut AppState, size: PhysicalSize<u32>, scale: f64) {
    let (width, height) = logical(size, scale);
    if state.plane.size() != (width, height) {
        state::update(state, Command::Resize { width, height });
    }
    let noticed = state.notice.is_some();
    state::prepare(state);
    if let (false, Some(notice)) = (noticed, &state.notice) {
        eprintln!("dgraphx: {notice}");
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(event_loop) {
            Ok(view) => {
                self.view = Some(view);
                // The first frame.
                self.pacer.changed(false, Instant::now());
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // Motion waits for the next event or the end of the batch, so the
        // motions queued together reach the mouse map as one.
        if !matches!(event, WindowEvent::CursorMoved { .. }) {
            self.flush_motion(event_loop);
        }
        match event {
            WindowEvent::CloseRequested => self.apply(event_loop, Command::Quit, false),
            WindowEvent::Resized(size) => {
                if let Some(view) = &self.view {
                    let (width, height) = logical(size, view.window.scale_factor());
                    if width > 0.0 && height > 0.0 {
                        // Before any key that follows it, as in C.
                        self.apply(event_loop, Command::Resize { width, height }, false);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => self.pacer.changed(false, Instant::now()),
            WindowEvent::RedrawRequested => self.frame(event_loop),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        text,
                        state: ElementState::Pressed,
                        repeat,
                        ..
                    },
                ..
            } => {
                // Any key counts as input, as in C.
                self.pacer.input(Instant::now());
                self.dismiss();
                let keys = if self.state.editor.is_some() {
                    typed_keys(&logical_key, text.as_deref())
                } else {
                    keymap_key(&logical_key).into_iter().collect()
                };
                for key in keys {
                    // Held keys repeat, as in C, except Ctrl: X does not
                    // repeat modifiers, so in C holding Ctrl switched 2D/3D
                    // once.
                    if repeat && key == keymap::Key::Control {
                        continue;
                    }
                    if let Some(command) = keymap::command(&self.state, key) {
                        self.apply(event_loop, command, true);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.motion = Some(logical_position(position, self.scale()));
            }
            WindowEvent::CursorLeft { .. } => self.mouse.left(),
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = mouse_button(button) else {
                    return;
                };
                self.pacer.input(Instant::now());
                if state == ElementState::Pressed {
                    self.dismiss();
                }
                match state {
                    ElementState::Pressed => self.mouse.press(button),
                    ElementState::Released => self.mouse.release(button),
                }
            }
            // On X11, winit 0.30 gives two events for a click of a wheel
            // without smooth-scroll valuators (XTEST, so xdotool and VNC
            // servers): one for the press of button 4 or 5, one for the
            // release. Wheels with them (libinput) give one.
            WindowEvent::MouseWheel { delta, .. } => {
                self.pacer.input(Instant::now());
                self.dismiss();
                self.mouse.scroll(wheel_clicks(delta, self.scale()));
                // One click at a time: a 2D click zooms about the middle of
                // the window as the click before left it.
                while let Some(command) = self.mouse.wheel_command(&self.state) {
                    self.apply(event_loop, command, true);
                }
            }
            // The release may go to another window.
            WindowEvent::Focused(false) => self.mouse.release_all(),
            _ => {}
        }
    }

    /// The batch is done: draw, or sleep until the next frame is due or an
    /// event comes.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.flush_motion(event_loop);
        let Some(view) = &self.view else {
            return;
        };
        let flow = match self.pacer.next(Instant::now(), self.state.flags.refine) {
            Next::Draw(quality) => {
                self.requested = Some(quality);
                view.window.request_redraw();
                ControlFlow::Wait
            }
            Next::WaitUntil(due) => ControlFlow::WaitUntil(due),
            Next::Wait => ControlFlow::Wait,
        };
        event_loop.set_control_flow(flow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key::Character(text.into())
    }

    #[test]
    fn errors_drop_winit_source_locations() {
        let e = Error::new(
            "cannot connect to a display",
            "os error at /src/linux/mod.rs:765: neither WAYLAND_DISPLAY nor DISPLAY is set.",
        );
        assert_eq!(
            e.to_string(),
            "cannot connect to a display: neither WAYLAND_DISPLAY nor DISPLAY is set."
        );
        assert_eq!(Error::new("x", "y: z").to_string(), "x: y: z");
    }

    #[test]
    fn winit_keys_reach_the_keymap() {
        use keymap::Key as K;
        let table = [
            (key("q"), Some(K::Char('q'))),
            (key("L"), Some(K::Char('L'))),
            (key("+"), Some(K::Char('+'))),
            (Key::Named(NamedKey::ArrowLeft), Some(K::Left)),
            (Key::Named(NamedKey::Enter), Some(K::Enter)),
            (Key::Named(NamedKey::Control), Some(K::Control)),
            (Key::Named(NamedKey::F7), Some(K::F(7))),
            (Key::Named(NamedKey::Escape), Some(K::Escape)),
            (Key::Named(NamedKey::Space), Some(K::Char(' '))),
            (Key::Named(NamedKey::Shift), None),
            (key("ab"), None),
        ];
        for (winit, expected) in table {
            assert_eq!(keymap_key(&winit), expected, "{winit:?}");
        }
    }

    #[test]
    fn the_editor_gets_what_a_key_types() {
        use keymap::Key as K;
        use winit::keyboard::NativeKey;
        let dead = Key::Dead(Some('^'));
        let table = [
            (key("a"), Some("A"), vec![K::Char('A')]),
            (key("8"), Some("*"), vec![K::Char('*')]),
            (Key::Named(NamedKey::Space), Some(" "), vec![K::Char(' ')]),
            // Ctrl+A types a control character.
            (key("a"), Some("\u{1}"), vec![]),
            (key("a"), None, vec![]),
            // A dead key composes with the next.
            (dead.clone(), None, vec![]),
            (dead, Some("^"), vec![K::Char('^')]),
            (key("e"), Some("é"), vec![]),
            (key("e"), Some("^e"), vec![K::Char('^'), K::Char('e')]),
            (Key::Named(NamedKey::Enter), Some("\r"), vec![K::Enter]),
            (Key::Named(NamedKey::Escape), None, vec![K::Escape]),
            (Key::Named(NamedKey::Home), None, vec![K::Home]),
            (Key::Named(NamedKey::Shift), None, vec![]),
            (
                Key::Unidentified(NativeKey::Unidentified),
                Some("x"),
                vec![],
            ),
        ];
        for (winit, text, expected) in table {
            assert_eq!(typed_keys(&winit, text), expected, "{winit:?} {text:?}");
        }
    }

    #[test]
    fn winit_mouse_input_reaches_the_mouse_map() {
        assert_eq!(mouse_button(MouseButton::Left), Some(Button::Left));
        assert_eq!(mouse_button(MouseButton::Middle), Some(Button::Middle));
        assert_eq!(mouse_button(MouseButton::Right), Some(Button::Right));
        assert_eq!(mouse_button(MouseButton::Back), None);
        assert_eq!(mouse_button(MouseButton::Other(9)), None);
        let line = MouseScrollDelta::LineDelta(0.0, -2.0);
        assert_eq!(wheel_clicks(line, 2.0), -2.0);
        let pixels = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 80.0));
        assert_eq!(wheel_clicks(pixels, 2.0), 2.0);
        let p = logical_position(PhysicalPosition::new(120.0, 7.0), 2.0);
        assert_eq!(p, (60.0, 3.5));
    }

    #[test]
    fn logical_size() {
        assert_eq!(logical(PhysicalSize::new(800, 700), 2.0), (400.0, 350.0));
        assert_eq!(logical(PhysicalSize::new(801, 3), 1.5), (534.0, 2.0));
    }
}
