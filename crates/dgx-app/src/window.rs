//! The interactive window (step 3.2): winit opens it and delivers input,
//! softbuffer presents the frames (decision 0002).
//!
//! Frames are rendered at the window's physical size, with the scene scaled
//! by the display's scale factor, so it keeps its logical size and stays sharp
//! on HiDPI screens. The loop sleeps until an event arrives. Input goes
//! through [`key_command`] to [`state::update`]; the full keymap, the mouse
//! and the frame pacing are steps 3.3 to 3.5.

use std::fmt;
use std::num::NonZeroU32;
use std::rc::Rc;

use dgx_plot::Quality;
use dgx_render::Canvas;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::Key;
use winit::window::{Window, WindowId};

use crate::Renderer;
use crate::state::{self, AppState, Command, Redraw};

/// Window title (`WND_TITLE` in C).
pub const TITLE: &str = "DGraphX";

/// Smallest window, in logical pixels (`WND_MIN_WDT`, `WND_MIN_HGT` in C).
pub const MIN_SIZE: (u32, u32) = (50, 50);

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
        canvas: None,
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

/// The command a key press gives, if any. Provisional, until the keymap
/// (step 3.3): `q` quits and the digits select a variant, as in C.
pub fn key_command(key: &Key) -> Option<Command> {
    let Key::Character(text) = key else {
        return None;
    };
    match text.as_str() {
        "q" | "Q" => Some(Command::Quit),
        digit @ ("1" | "2" | "3" | "4" | "5" | "6" | "7") => {
            Some(Command::SelectVariant(digit.parse().ok()?))
        }
        _ => None,
    }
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
    /// The last frame, at the window's physical size.
    canvas: Option<Canvas>,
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

    /// Render the state at the window's size and present it.
    fn redraw(&mut self) -> Result<(), Error> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        let size = view.window.inner_size();
        // Minimized, or not mapped yet: nothing to draw.
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let (width, height) = (size.width as usize, size.height as usize);
        let canvas = match &mut self.canvas {
            Some(c) if (c.width(), c.height()) == (width, height) => c,
            other => other.insert(Canvas::new(width, height)),
        };
        self.renderer.render(
            &self.state,
            Quality::Full,
            view.window.scale_factor(),
            canvas,
        );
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
            .map_err(|e| Error::new("cannot present the frame", e))
    }

    fn apply(&mut self, event_loop: &ActiveEventLoop, command: Command) {
        match state::update(&mut self.state, command) {
            Redraw::None => {}
            Redraw::Frame | Redraw::Geometry => {
                if let Some(view) = &self.view {
                    view.window.request_redraw();
                }
            }
            Redraw::Quit => event_loop.exit(),
        }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(event_loop) {
            Ok(view) => self.view = Some(view),
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.apply(event_loop, Command::Quit),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(view) = &self.view {
                    view.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.fail(event_loop, e);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                if let Some(command) = key_command(&logical_key) {
                    self.apply(event_loop, command);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::NamedKey;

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
    fn q_quits_and_digits_select_variants() {
        assert_eq!(key_command(&key("q")), Some(Command::Quit));
        assert_eq!(key_command(&key("Q")), Some(Command::Quit));
        assert_eq!(key_command(&key("1")), Some(Command::SelectVariant(1)));
        assert_eq!(key_command(&key("7")), Some(Command::SelectVariant(7)));
        assert_eq!(key_command(&key("8")), None);
        assert_eq!(key_command(&key("x")), None);
        assert_eq!(key_command(&Key::Named(NamedKey::Escape)), None);
    }
}
