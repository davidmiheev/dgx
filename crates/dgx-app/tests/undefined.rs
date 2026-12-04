//! Where an expression is undefined (NaN), frames leave a gap: nothing is
//! drawn there, and in particular not the plot of 0 (the parity checklist's
//! "NaN/undefined regions leave gaps; nothing is drawn at a fabricated 0").

use dgx_app::state::{self, AppState, Command};
use dgx_app::{BACKGROUND, Renderer};
use dgx_expr::Slot;
use dgx_plot::Quality;
use dgx_render::Canvas;
use dgx_render::palette::named;

const SIZE: (usize, usize) = (800, 700);

/// A full-quality frame of `slot` set to `source` in `variant` of 3D mode,
/// or of 2D mode with `two_d`, with the floor grid unless `G` turned it off.
fn frame(two_d: bool, variant: u8, slot: Slot, source: &str) -> Canvas {
    frame_with(two_d, variant, slot, source, true)
}

fn frame_with(two_d: bool, variant: u8, slot: Slot, source: &str, grid: bool) -> Canvas {
    let (width, height) = SIZE;
    let mut app = AppState::default();
    state::update(
        &mut app,
        Command::Resize {
            width: width as f64,
            height: height as f64,
        },
    );
    if two_d {
        state::update(&mut app, Command::ToggleMode);
    }
    app.exprs.set(slot, source.to_owned()).unwrap();
    state::update(&mut app, Command::SelectVariant(variant));
    app.flags.grid = grid;
    state::prepare(&mut app);
    let mut canvas = Canvas::new(width, height);
    Renderer::new().render(&app, Quality::Full, 1.0, &mut canvas);
    canvas
}

fn drawn(canvas: &Canvas) -> usize {
    canvas.color().iter().filter(|&&c| c != BACKGROUND).count()
}

#[test]
fn a_surface_undefined_everywhere_draws_nothing() {
    assert_eq!(drawn(&frame_with(false, 1, Slot::U, "sqrt(-1)", false)), 0);
    assert!(drawn(&frame_with(false, 1, Slot::U, "0*x", false)) > 50_000);
    // The floor grid is still drawn, half a unit below 0 (C: below the last
    // surface drawn), but not the surface z = 0 above it.
    let floor = drawn(&frame(false, 1, Slot::U, "sqrt(-1)"));
    let zero = drawn(&frame(false, 1, Slot::U, "0*x"));
    assert!(floor > 0 && floor < zero / 4, "{floor} of {zero} pixels");
}

#[test]
fn a_surface_undefined_for_x_below_0_leaves_that_half_out() {
    // 0 where x >= 0, undefined where x < 0: drawing NaN as 0 would give the
    // frame of z = 0.
    let half = frame(false, 1, Slot::U, "0*sqrt(x)");
    let zero = frame(false, 1, Slot::U, "0*x");
    let (half, zero) = (drawn(&half), drawn(&zero));
    assert!(half > 10_000, "{half} pixels");
    assert!(half < zero * 3 / 4, "{half} of {zero} pixels");
}

#[test]
fn a_parametric_surface_undefined_everywhere_draws_nothing() {
    assert_eq!(drawn(&frame_with(false, 3, Slot::Pz, "sqrt(-1)", false)), 0);
}

#[test]
fn the_graph_of_f_leaves_out_where_f_is_undefined() {
    // A hundred pixels to the unit, x = 0 at column 400; the graph is red,
    // four pixels wide.
    let canvas = frame(true, 3, Slot::F, "sqrt(x)");
    let (width, _) = SIZE;
    let columns: Vec<usize> = canvas
        .color()
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == named::RED)
        .map(|(i, _)| i % width)
        .collect();
    assert!(columns.len() > 1000, "{} red pixels", columns.len());
    let left = columns.iter().min().unwrap();
    assert!(*left >= 398, "red at column {left}");
}
