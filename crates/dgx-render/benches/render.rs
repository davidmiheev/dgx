//! Renderer benchmarks (step 2.8): `cargo bench -p dgx-render`.
//!
//! - `surface/*`: a synthetic lit surface of 80,000 triangles at 800x700, the
//!   size of variant 1; always available.
//! - `dump/<scene>/*`: the C frames in `tests/golden/fb` (run
//!   `scripts/sync-goldens.sh` first; skipped when absent).
//!
//! Each measures projection (world geometry to commands), banded `render`
//! (parallel with the default `parallel` feature) and `render_serial`.

// criterion_group! generates an undocumented public function.
#![allow(missing_docs)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use dgx_golden::fb;
use dgx_math::{Camera, DVec3};
use dgx_render::palette::{self, Mode, Spec, named};
use dgx_render::{
    Canvas, Command, DrawList, MAX_ATTRS, Projection, Shader, Shading, Viewport, render,
    render_serial,
};

/// The 3D viewport of the C version's 800x700 window.
const VIEWPORT: Viewport = Viewport {
    width: 800,
    height: 700,
    xc: 0.01,
    yc: 0.01,
    xmin: -4.0,
    xmax: 4.0,
    ymin: -3.5,
    ymax: 3.5,
};

struct Triangle {
    v: [[f64; 3]; 3],
    attrs: [[f32; MAX_ATTRS]; 3],
}

/// `z = 3 cos(3r) exp(-r/3)` (DGraphX's default `u`) on [-5, 5]^2, 201 x 201
/// points, two triangles per cell, with normals and to-camera vectors as the
/// Phong shader expects.
fn surface(camera: &Camera) -> Vec<Triangle> {
    const N: usize = 201;
    let z = |x: f64, y: f64| {
        let r = (x * x + y * y).sqrt();
        3.0 * (3.0 * r).cos() * (-r / 3.0).exp()
    };
    let eye =
        camera.rotation().transpose() * DVec3::new(0.0, camera.camera_pos(), 0.0) + camera.centre();
    let at = |i: usize, j: usize| {
        let (x, y) = (
            -5.0 + 10.0 * i as f64 / (N - 1) as f64,
            -5.0 + 10.0 * j as f64 / (N - 1) as f64,
        );
        let p = DVec3::new(x, y, z(x, y));
        let h = 1e-4;
        let n = DVec3::new(
            -(z(x + h, y) - z(x - h, y)) / (2.0 * h),
            -(z(x, y + h) - z(x, y - h)) / (2.0 * h),
            1.0,
        );
        let v = eye - p;
        let mut a = [0.0f32; MAX_ATTRS];
        for (k, c) in [n.x, n.y, n.z, v.x, v.y, v.z].into_iter().enumerate() {
            a[k] = c as f32;
        }
        (p.to_array(), a)
    };
    let mut out = Vec::with_capacity(2 * (N - 1) * (N - 1));
    for i in 0..N - 1 {
        for j in 0..N - 1 {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            out.push(Triangle {
                v: [a.0, b.0, c.0],
                attrs: [a.1, b.1, c.1],
            });
            out.push(Triangle {
                v: [a.0, c.0, d.0],
                attrs: [a.1, c.1, d.1],
            });
        }
    }
    out
}

fn bench_surface(c: &mut Criterion) {
    let mut camera = Camera::initial();
    camera.set_position(10.0, 20.0);
    let projection = Projection::new(&camera, VIEWPORT);
    let triangles = surface(&camera);
    let project = |out: &mut Vec<Command>| {
        out.clear();
        for t in &triangles {
            projection.triangle(&t.v, &t.attrs, 6, Shader::Phong, 0, out);
        }
    };
    let mut commands = Vec::new();
    project(&mut commands);
    let list = DrawList {
        background: 0,
        commands,
    };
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

    let mut group = c.benchmark_group("surface");
    group.sample_size(20);
    let mut scratch = Vec::new();
    group.bench_function("project", |b| b.iter(|| project(black_box(&mut scratch))));
    let mut canvas = Canvas::new(VIEWPORT.width, VIEWPORT.height);
    group.bench_function("render", |b| {
        b.iter(|| render(black_box(&list), &shading, &mut canvas))
    });
    group.bench_function("render_serial", |b| {
        b.iter(|| render_serial(black_box(&list), &shading, &mut canvas))
    });
    group.finish();
}

fn bench_dumps(c: &mut Criterion) {
    if !fb::available() {
        eprintln!("tests/golden/fb not present: skipping dump/* (run scripts/sync-goldens.sh)");
        return;
    }
    for scene in common::raster_scenes() {
        let (frame, _) = fb::load(&scene).expect("dump present");
        let geometry = fb::load_geometry(&scene).expect("geometry present");
        let (list, shading) = common::draw_list(&frame);
        let projection = common::projection(&geometry);
        let mut group = c.benchmark_group(format!("dump/{scene}"));
        group.sample_size(10);
        let mut scratch = Vec::new();
        group.bench_function("project", |b| {
            b.iter(|| {
                scratch.clear();
                for t in &geometry.triangles {
                    let shader = if t.attr_count > 0 {
                        common::shader(t.shader)
                    } else {
                        Shader::Phong
                    };
                    projection.triangle(
                        &t.v,
                        &t.attrs,
                        t.attr_count,
                        shader,
                        t.flat_colour,
                        &mut scratch,
                    );
                }
                for s in &geometry.segments {
                    projection.segment(&s.a, &s.b, s.colour, &mut scratch);
                }
                black_box(scratch.len())
            })
        });
        let mut canvas = Canvas::new(frame.width, frame.height);
        group.bench_function("render", |b| {
            b.iter(|| render(black_box(&list), &shading, &mut canvas))
        });
        group.bench_function("render_serial", |b| {
            b.iter(|| render_serial(black_box(&list), &shading, &mut canvas))
        });
        group.finish();
    }
}

criterion_group!(benches, bench_surface, bench_dumps);
criterion_main!(benches);
