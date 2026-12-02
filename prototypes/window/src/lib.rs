//! What both prototypes share: the scene (DGraphX's default surface, lit),
//! the inputs they map to it, and a small log the Xvfb runs read.

use std::time::{Duration, Instant};

use dgx_math::camera::KEY_STEP_DEG;
use dgx_math::{Axis, Camera, DVec3};
use dgx_render::palette::{self, Mode, Spec, named};
use dgx_render::{
    Canvas, Command, DrawList, MAX_ATTRS, Projection, Shader, Shading, Viewport, render,
};

/// Scene units per logical pixel, as in the C version (`INIT_SCALE`).
const UNITS_PER_PIXEL: f64 = 0.01;

struct Triangle {
    v: [[f64; 3]; 3],
    attrs: [[f32; MAX_ATTRS]; 3],
}

/// The lit surface `z = 3 cos(3r) exp(-r/3)`, its camera and its shading.
pub struct Scene {
    camera: Camera,
    triangles: Vec<Triangle>,
    shading: Shading,
    commands: Vec<Command>,
    /// Frames drawn and time spent rendering them.
    pub frames: u32,
    pub render_time: Duration,
}

/// What the user did, after the backend has translated its events.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Rotate(i8),
    Drag(f64, f64),
    Wheel(f64),
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    pub fn new() -> Self {
        let mut camera = Camera::initial();
        camera.set_position(10.0, 20.0);
        let spec = Spec {
            mode: Mode::Lit,
            first: named::BLUE,
            second: named::GREEN,
            shading: named::GREEN,
            rows: 64,
        };
        let light = DVec3::new(0.5, 0.3, 0.8).normalize();
        let shading = Shading {
            light: [light.x as f32, light.y as f32, light.z as f32],
            palette: palette::build(&spec),
        };
        let mut scene = Self {
            camera,
            triangles: Vec::new(),
            shading,
            commands: Vec::new(),
            frames: 0,
            render_time: Duration::ZERO,
        };
        scene.tessellate();
        scene
    }

    /// 201 x 201 points on [-5, 5]^2, as the C version's variant 1.
    fn tessellate(&mut self) {
        const N: usize = 201;
        let z = |x: f64, y: f64| {
            let r = (x * x + y * y).sqrt();
            3.0 * (3.0 * r).cos() * (-r / 3.0).exp()
        };
        let at = |i: usize, j: usize| {
            let (x, y) = (
                -5.0 + 10.0 * i as f64 / (N - 1) as f64,
                -5.0 + 10.0 * j as f64 / (N - 1) as f64,
            );
            let h = 1e-4;
            let n = [
                -(z(x + h, y) - z(x - h, y)) / (2.0 * h),
                -(z(x, y + h) - z(x, y - h)) / (2.0 * h),
                1.0,
            ];
            ([x, y, z(x, y)], n)
        };
        self.triangles.clear();
        for i in 0..N - 1 {
            for j in 0..N - 1 {
                let c = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                for [a, b, d] in [[0, 1, 2], [0, 2, 3]] {
                    let mut attrs = [[0.0f32; MAX_ATTRS]; 3];
                    for (k, &corner) in [a, b, d].iter().enumerate() {
                        for m in 0..3 {
                            attrs[k][m] = c[corner].1[m] as f32;
                        }
                    }
                    self.triangles.push(Triangle {
                        v: [c[a].0, c[b].0, c[d].0],
                        attrs,
                    });
                }
            }
        }
    }

    pub fn apply(&mut self, input: Input) {
        match input {
            Input::Rotate(dir) => self
                .camera
                .rotate_world(Axis::Z, f64::from(dir) * KEY_STEP_DEG.to_radians()),
            Input::Drag(dx, dy) => self.camera.trackball(dx, dy),
            Input::Wheel(steps) => self.camera.change_camera_pos(-0.5 * steps),
        }
    }

    /// Draw into `canvas` (physical pixels) for a display `scale` (physical
    /// pixels per logical pixel): the scene keeps its size in logical pixels.
    pub fn draw(&mut self, canvas: &mut Canvas, scale: f64) {
        let start = Instant::now();
        let (w, h) = (canvas.width() as f64, canvas.height() as f64);
        let unit = UNITS_PER_PIXEL / scale;
        let viewport = Viewport {
            width: canvas.width(),
            height: canvas.height(),
            xc: unit,
            yc: unit,
            xmin: -w * unit / 2.0,
            xmax: w * unit / 2.0,
            ymin: -h * unit / 2.0,
            ymax: h * unit / 2.0,
        };
        let projection = Projection::new(&self.camera, viewport);
        let eye = self.camera.rotation().transpose()
            * DVec3::new(0.0, self.camera.camera_pos(), 0.0)
            + self.camera.centre();
        self.commands.clear();
        for t in &self.triangles {
            let mut attrs = t.attrs;
            for (corner, v) in attrs.iter_mut().zip(&t.v) {
                for k in 0..3 {
                    corner[3 + k] = (eye[k] - v[k]) as f32;
                }
            }
            projection.triangle(&t.v, &attrs, 6, Shader::Phong, 0, &mut self.commands);
        }
        let list = DrawList {
            background: 0,
            commands: std::mem::take(&mut self.commands),
        };
        render(&list, &self.shading, canvas);
        self.commands = list.commands;
        self.frames += 1;
        self.render_time += start.elapsed();
    }
}

/// One line on stderr, for the scripted Xvfb runs.
pub fn log(what: std::fmt::Arguments) {
    eprintln!("[proto] {what}");
}

/// `--frames N`: draw N frames as fast as possible, report and exit.
pub fn frames_arg() -> Option<u32> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1)?.parse().ok())
}
