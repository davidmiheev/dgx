//! 2D mode's frames, variants 1 to 5, drawn in the order C draws them
//! (`DrawWindowContent`) with [`dgx_plot::plane`]:
//!
//! 1. the axes, and the grid lines if shown (`x`);
//! 2. in variants 1 to 3, the marks of the segment `[-5, 5]` and, with `a`,
//!    of the nodes;
//! 3. the node count, at the top left;
//! 4. the graph of `f`, in variants 1 to 3, unless hidden (`Backspace`);
//! 5. by variant: the Hermite interpolant in blue (1) or the spline in
//!    magenta (2), drawn hidden or not; the curve `(cx, cy)(t)` (4), unless
//!    hidden; the BVP's equation and solution (5), from red to blue.

use dgx_expr::Slot;
use dgx_math::bvp::{self, Equation};
use dgx_math::interp::{self, NodeMode, Piecewise};
use dgx_plot::plane::{Painter, View};
use dgx_render::Canvas;
use dgx_render::palette::{self, COLUMNS, ROWS, Spec, named};

use crate::SEGMENT;
use crate::state::{AppState, Spacing};

/// Draw 2D variant `state.variant` (1 to 5) into `canvas` at display scale
/// factor `scale`. The BVP's colours come from `palettes`.
pub fn draw(state: &AppState, scale: f64, palettes: &mut palette::Cache, canvas: &mut Canvas) {
    let view = View::new(&state.plane, (canvas.width(), canvas.height()), scale);
    let mut painter = Painter::new(canvas, view, crate::text_scale(scale));
    let green = named::LIGHT_GREEN;
    painter.clear(named::BLACK);
    painter.axes();
    if state.plane_grid {
        painter.grid(state.plane.level());
    }
    let f = state.exprs.get(Slot::F);
    let f = |x: f64| f.eval(&[x]);
    let mode = match state.spacing {
        Spacing::Uniform => NodeMode::Uniform,
        Spacing::Chebyshev => NodeMode::Chebyshev,
    };
    let (a, b) = SEGMENT;
    let nodes = interp::nodes(mode, a, b, state.nodes);
    let variant = state.variant;
    if matches!(variant, 1..=3) {
        painter.segment(SEGMENT, &nodes, f, state.flags.axes);
    }
    let count = format!("Number of interpolation nodes = {}", state.nodes);
    painter.label([20, 20], &count, green);
    if state.flags.plot && matches!(variant, 1..=3) {
        painter.graph(f, SEGMENT);
    }
    match variant {
        1 => {
            let hermite = Piecewise::hermite(nodes, f, |x| interp::slope(f, x));
            painter.interpolant(&hermite, named::BLUE);
        }
        2 => {
            let spline = Piecewise::spline(nodes, f, |x| interp::slope(f, x));
            painter.interpolant(&spline, named::MAGENTA);
        }
        4 if state.flags.plot => {
            let [x, y] = [Slot::Cx, Slot::Cy].map(|slot| state.exprs.get(slot));
            painter.parametric(|t| x.eval(&[t]), |t| y.eval(&[t]));
        }
        5 => {
            let at = painter.view().map(1.0, 0.0);
            painter.point(at, 4, green);
            let equation = equation(state.coefficient);
            painter.label([20, 40], &format!("Equation: {}", equation.label()), green);
            let points: Vec<[f64; 2]> = bvp::solve(equation, state.nodes)
                .iter()
                .map(|p| p.to_array())
                .collect();
            // pallette(RED, BLUE, 0, n - 1): a row per segment, from red to
            // blue. C has 64 rows at most, and reads past them for more
            // segments; here they take the last.
            let rows = points.len().saturating_sub(1).clamp(1, ROWS);
            let spec = Spec {
                mode: palette::Mode::Ramp,
                first: named::RED,
                second: named::BLUE,
                shading: named::BLACK,
                rows,
            };
            let palette = palettes.get(&spec);
            painter.polyline(&points, |i| palette[i.min(rows - 1) * COLUMNS]);
        }
        _ => {}
    }
}

/// The equation of 2D variant 5 for `Tab`'s setting, 1 to 3 (`key_10`).
fn equation(coefficient: u8) -> Equation {
    match coefficient {
        2 => Equation::ExpHalf,
        3 => Equation::ExpSquare,
        _ => Equation::Sin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Mode;

    fn frame(variant: u8, edit: impl Fn(&mut AppState)) -> Canvas {
        let mut state = AppState {
            mode: Mode::TwoD,
            variant,
            ..AppState::default()
        };
        edit(&mut state);
        let mut canvas = Canvas::new(800, 700);
        draw(&state, 1.0, &mut palette::Cache::default(), &mut canvas);
        canvas
    }

    fn count(canvas: &Canvas, colour: u32) -> usize {
        canvas.color().iter().filter(|&&c| c == colour).count()
    }

    #[test]
    fn each_variant_draws_in_its_colours() {
        let hermite = frame(1, |_| {});
        assert!(count(&hermite, named::BLUE) > 1000);
        assert!(count(&hermite, named::RED) > 1000);
        let spline = frame(2, |_| {});
        assert!(count(&spline, named::MAGENTA) > 1000);
        // (20 cos² t, 5 sin t) is under x = 4 only where |y| > 4.4: out of a
        // fresh view, 3.5 high.
        assert_eq!(count(&frame(4, |_| {}), named::MAGENTA), 0);
        let curve = frame(4, |s| s.plane.zoom(1, 0.0, 4.0));
        assert!(count(&curve, named::MAGENTA) > 1000);
        assert_eq!(count(&curve, named::RED), 0);
        let bvp = frame(5, |_| {});
        assert_eq!(count(&bvp, named::BLUE), 0, "0.65 times blue at most");
        assert!(count(&bvp, named::LIGHT_GREEN) > count(&curve, named::LIGHT_GREEN));
    }

    #[test]
    fn backspace_hides_the_graph_and_the_curve_only() {
        let hidden = |s: &mut AppState| s.flags.plot = false;
        assert_eq!(count(&frame(3, hidden), named::RED), 0);
        let zoomed = |s: &mut AppState| {
            hidden(s);
            s.plane.zoom(1, 0.0, 4.0);
        };
        assert_eq!(count(&frame(4, zoomed), named::MAGENTA), 0);
        let hermite = frame(1, hidden);
        assert_eq!(count(&hermite, named::RED), 0);
        assert!(count(&hermite, named::BLUE) > 1000);
    }

    #[test]
    fn tab_picks_the_equation() {
        assert_eq!(equation(1), Equation::Sin);
        assert_eq!(equation(2), Equation::ExpHalf);
        assert_eq!(equation(3), Equation::ExpSquare);
        assert_ne!(
            frame(5, |_| {}).color(),
            frame(5, |s| s.coefficient = 2).color()
        );
    }

    #[test]
    fn many_bvp_nodes_keep_to_the_palette() {
        let canvas = frame(5, |s| s.nodes = interp::MAX_NODES);
        assert!(count(&canvas, named::LIGHT_GREEN) > 0);
    }
}
