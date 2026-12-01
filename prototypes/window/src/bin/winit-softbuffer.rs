//! The dgraphx window with winit 0.30 and softbuffer 0.4.

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dgx_render::Canvas;
use softbuffer::{Context, Surface};
use window_prototypes::{Input, Scene, frames_arg, log};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

#[derive(Default)]
struct App {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    scene: Option<Scene>,
    canvas: Option<Canvas>,
    drag: Option<PhysicalPosition<f64>>,
    cursor: PhysicalPosition<f64>,
    frames_left: Option<u32>,
    present_time: Duration,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("dgraphx (winit + softbuffer)")
            .with_inner_size(LogicalSize::new(800.0, 700.0));
        let window = Rc::new(event_loop.create_window(attrs).expect("window"));
        let context = Context::new(window.clone()).expect("softbuffer context");
        self.surface = Some(Surface::new(&context, window.clone()).expect("softbuffer surface"));
        log(format_args!("created, scale {}", window.scale_factor()));
        self.window = Some(window);
        self.scene = Some(Scene::new());
        self.frames_left = frames_arg();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let (Some(window), Some(surface), Some(scene)) =
            (&self.window, &mut self.surface, &mut self.scene)
        else {
            return;
        };
        let mut input = None;
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                log(format_args!(
                    "resized {}x{} physical, scale {}",
                    size.width,
                    size.height,
                    window.scale_factor()
                ));
                if let (Some(w), Some(h)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                {
                    surface.resize(w, h).expect("resize");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                log(format_args!("scale factor {scale_factor}"))
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => match logical_key {
                Key::Named(NamedKey::ArrowRight) => input = Some(Input::Rotate(1)),
                Key::Named(NamedKey::ArrowLeft) => input = Some(Input::Rotate(-1)),
                Key::Named(NamedKey::Escape) => event_loop.exit(),
                Key::Character(c) if c == "q" => event_loop.exit(),
                _ => {}
            },
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.drag = (state == ElementState::Pressed).then_some(self.cursor);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(last) = self.drag {
                    // Drag in logical pixels, so it feels the same at any scale.
                    let s = window.scale_factor();
                    input = Some(Input::Drag(
                        (position.x - last.x) / s,
                        (position.y - last.y) / s,
                    ));
                    self.drag = Some(position);
                }
                self.cursor = position;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                input = Some(Input::Wheel(steps));
            }
            WindowEvent::RedrawRequested => {
                let size = window.inner_size();
                let (w, h) = (size.width as usize, size.height as usize);
                if w == 0 || h == 0 {
                    return;
                }
                if self
                    .canvas
                    .as_ref()
                    .is_none_or(|c| (c.width(), c.height()) != (w, h))
                {
                    self.canvas = Some(Canvas::new(w, h));
                }
                let canvas = self.canvas.as_mut().unwrap();
                scene.draw(canvas, window.scale_factor());
                let start = Instant::now();
                // softbuffer needs an explicit size, and X11 can deliver the
                // first redraw before any Resized event: size it every time
                // (a no-op when unchanged).
                surface
                    .resize(
                        NonZeroU32::new(size.width).unwrap(),
                        NonZeroU32::new(size.height).unwrap(),
                    )
                    .expect("resize");
                let mut buffer = surface.buffer_mut().expect("buffer");
                buffer.copy_from_slice(canvas.color());
                buffer.present().expect("present");
                self.present_time += start.elapsed();
                if let Some(left) = &mut self.frames_left {
                    *left -= 1;
                    if *left == 0 {
                        let n = scene.frames;
                        log(format_args!(
                            "{n} frames at {w}x{h}: render {:.2} ms, present {:.2} ms per frame",
                            scene.render_time.as_secs_f64() * 1e3 / f64::from(n),
                            self.present_time.as_secs_f64() * 1e3 / f64::from(n)
                        ));
                        event_loop.exit();
                    } else {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
        if let Some(input) = input {
            log(format_args!("input {input:?}"));
            scene.apply(input);
            window.request_redraw();
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("event loop");
    // Sleep until an event arrives: no CPU use while nothing happens.
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut App::default()).expect("run");
}
