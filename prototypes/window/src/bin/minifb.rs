//! The dgraphx window with minifb 0.29.

use std::time::{Duration, Instant};

use dgx_render::Canvas;
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use window_prototypes::{Input, Scene, frames_arg, log};

fn main() {
    let options = WindowOptions {
        resize: true,
        ..WindowOptions::default()
    };
    let mut window = Window::new("dgraphx (minifb)", 800, 700, options).expect("window");
    // minifb has no event wait: the loop polls, sleeping to this rate.
    window.set_target_fps(60);
    log(format_args!("created"));
    let mut scene = Scene::new();
    let mut canvas = Canvas::new(800, 700);
    let mut frames_left = frames_arg();
    let mut dirty = true;
    let mut drag: Option<(f32, f32)> = None;
    let mut present_time = Duration::ZERO;
    let mut size = (0, 0);

    while window.is_open() && !window.is_key_down(Key::Escape) && !window.is_key_down(Key::Q) {
        let (w, h) = window.get_size();
        if (w, h) != size {
            log(format_args!("resized {w}x{h}"));
            size = (w, h);
            canvas = Canvas::new(w.max(1), h.max(1));
            dirty = true;
        }
        let mut inputs = Vec::new();
        for key in window.get_keys_pressed(KeyRepeat::Yes) {
            match key {
                Key::Right => inputs.push(Input::Rotate(1)),
                Key::Left => inputs.push(Input::Rotate(-1)),
                _ => {}
            }
        }
        let pos = window.get_mouse_pos(MouseMode::Pass);
        if window.get_mouse_down(MouseButton::Left) {
            if let (Some((lx, ly)), Some((x, y))) = (drag, pos) {
                if (x, y) != (lx, ly) {
                    inputs.push(Input::Drag(f64::from(x - lx), f64::from(y - ly)));
                }
            }
            drag = pos;
        } else {
            drag = None;
        }
        if let Some((_, dy)) = window.get_scroll_wheel() {
            if dy != 0.0 {
                inputs.push(Input::Wheel(f64::from(dy) / 3.0));
            }
        }
        for input in inputs {
            log(format_args!("input {input:?}"));
            scene.apply(input);
            dirty = true;
        }
        if dirty || frames_left.is_some() {
            scene.draw(&mut canvas, 1.0);
            let start = Instant::now();
            window
                .update_with_buffer(canvas.color(), canvas.width(), canvas.height())
                .expect("present");
            present_time += start.elapsed();
            dirty = false;
            if let Some(left) = &mut frames_left {
                *left -= 1;
                if *left == 0 {
                    let n = scene.frames;
                    log(format_args!(
                        "{n} frames at {}x{}: render {:.2} ms, present {:.2} ms per frame",
                        canvas.width(),
                        canvas.height(),
                        scene.render_time.as_secs_f64() * 1e3 / f64::from(n),
                        present_time.as_secs_f64() * 1e3 / f64::from(n)
                    ));
                    break;
                }
            }
        } else {
            // Nothing changed: process events without presenting.
            window.update();
        }
    }
}
