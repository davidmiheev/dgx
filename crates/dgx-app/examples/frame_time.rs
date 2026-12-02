//! Time the stages of a variant-1 frame at 800x700:
//! `cargo run --release -p dgx-app --example frame_time`.
use std::time::Instant;

use dgx_app::state::{self, AppState, Command};
use dgx_expr::Slot;
use dgx_plot::{Eye, Projector, Quality, Style, Surface};
use dgx_render::palette::{self, Mode, Spec, named};
use dgx_render::{Canvas, DrawList, Projection, Shading, Viewport};

fn main() {
    let mut app = AppState::default();
    state::update(&mut app, Command::SelectVariant(1));
    let u = app.exprs.get(Slot::U);
    let spec = Spec {
        mode: Mode::Lit,
        first: named::BLUE,
        second: named::GREEN,
        shading: named::GREEN,
        rows: 64,
    };
    let pal = palette::build(&spec);
    let eye = Eye::of(&app.camera, 0);
    let n = 20;
    for quality in [Quality::Full, Quality::Coarse] {
        let (mut ts, mut tt, mut tr) = (0.0, 0.0, 0.0);
        let mut canvas = Canvas::new(800, 700);
        for _ in 0..n {
            let t0 = Instant::now();
            let surface = Surface::sample(|x, y| u.eval(&[x, y]), -5.0, 5.0);
            let t1 = Instant::now();
            let style = Style {
                lit: true,
                phong: true,
                grid: true,
                axes: false,
                quality,
            };
            let mut p = Projector::new(Projection::new(
                &app.camera,
                Viewport::centred(800, 700, 0.01),
            ));
            surface.draw(&style, &eye, &pal, &mut p);
            let list = DrawList {
                background: 0,
                commands: p.into_commands(),
            };
            let t2 = Instant::now();
            dgx_render::render(
                &list,
                &Shading {
                    light: eye.light_f32(),
                    palette: pal.clone(),
                },
                &mut canvas,
            );
            let t3 = Instant::now();
            ts += (t1 - t0).as_secs_f64();
            tt += (t2 - t1).as_secs_f64();
            tr += (t3 - t2).as_secs_f64();
        }
        let ms = |t: f64| t * 1e3 / n as f64;
        println!(
            "{quality:?}: sample {:.1} ms, tessellate+project {:.1} ms, render {:.1} ms",
            ms(ts),
            ms(tt),
            ms(tr)
        );
    }
}
