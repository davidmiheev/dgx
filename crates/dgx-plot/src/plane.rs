//! 2D mode's plots, drawn as C draws them with Xlib: the axes
//! (`DrawAxes2D`), the grid lines (`DrawGrid`), the graph of `f`
//! (`DrawGraph2D`), the parametric curve (`DrawParametric2D`), the BVP
//! solution (`DrawLinear`), and the interpolant, node marks and labels of
//! `DrawWindowContent`. The lines and polygons go through
//! [`dgx_render::xdraw`], so the pixels are the X server's.
//!
//! A point of the plane goes to the window as C's `invmap` takes it there:
//! to a pixel position in floating point, then to C's `short` the way gcc
//! converts it ([`short`]), so points far off the window wrap around as they
//! do in C. Curves are sampled as C samples them, every `1e-3` from the
//! start by repeated addition, a segment drawn where both ends are strictly
//! inside the view.
//!
//! At a display scale factor other than 1 the view is in physical pixels:
//! the plane keeps its size in logical pixels, the fixed sizes (arrow heads,
//! points, label offsets, wide lines) are scaled and rounded, and thin lines
//! stay one pixel wide. At scale 1 the frame is C's, pixel for pixel
//! (`dgx-app/tests/golden_images.rs`).

use dgx_math::interp::Piecewise;
use dgx_math::{Plane, c};
use dgx_render::palette::named::{LIGHT_GREEN, MAGENTA, RED};
use dgx_render::xdraw::{Line, Pen};
use dgx_render::{Canvas, Rgb};

/// Sampling step of the curves (`dx` in `DrawGraph2D`, `EPS` in C).
const STEP: f64 = 1e-3;

/// Grid lines across the view beyond which an axis gets none (C draws them
/// all, if its `int` loop ends). The grid level keeps the count near ten.
pub const MAX_GRID_LINES: i64 = 1 << 16;

/// `v` as gcc converts a `double` to `short` on x86-64: to an `int` first
/// ([`c::int`]: NaN and values out of range give `INT_MIN`), then cut to 16
/// bits.
pub fn short(v: f64) -> i32 {
    i32::from(c::int(v) as i16)
}

/// The view a frame is drawn in: C's window onto the plane (`xmin`, `xmax`,
/// `ymin`, `ymax`) and its scale (`xc`, `yc`), for a canvas of `width` x
/// `height` pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    width: f64,
    height: f64,
    window: [f64; 4],
    /// Plane units per canvas pixel.
    units: [f64; 2],
    /// Canvas pixels per logical pixel.
    scale: f64,
}

impl View {
    /// The view of `plane` on a canvas of `size` pixels at display scale
    /// factor `scale` (`plane` is in logical pixels).
    pub fn new(plane: &Plane, (width, height): (usize, usize), scale: f64) -> Self {
        let [xc, yc] = plane.scale();
        Self {
            width: width as f64,
            height: height as f64,
            window: plane.window(),
            units: [xc / scale, yc / scale],
            scale,
        }
    }

    /// `[xmin, xmax, ymin, ymax]`.
    pub fn window(&self) -> [f64; 4] {
        self.window
    }

    /// Where the plane's `(x, y)` is on the canvas (`invmap`).
    pub fn map(&self, x: f64, y: f64) -> [i32; 2] {
        let [xmin, xmax, ymin, ymax] = self.window;
        let [xc, yc] = self.units;
        let kx = (-xmin) / (xmax - xmin);
        let ky = ymax / (ymax - ymin);
        [
            short(x / xc + self.width * kx),
            short(-y / yc + self.height * ky),
        ]
    }

    /// `(x, y)` is strictly inside the window, as C tests a curve's points.
    pub fn inside(&self, [x, y]: [f64; 2]) -> bool {
        let [xmin, xmax, ymin, ymax] = self.window;
        x > xmin && x < xmax && y > ymin && y < ymax
    }

    /// `x` is strictly between the window's sides.
    fn spans(&self, x: f64) -> bool {
        x > self.window[0] && x < self.window[1]
    }

    /// `v` logical pixels in canvas pixels.
    pub fn px(&self, v: i32) -> i32 {
        (f64::from(v) * self.scale).round() as i32
    }

    /// A line `width` logical pixels wide.
    fn wide(&self, width: u16) -> Line {
        Line::Wide((f64::from(width) * self.scale).round() as u16)
    }

    /// The view `DrawGrid` draws its lines in: everything doubled `level`
    /// times (halved if negative), so the lines at whole numbers fall
    /// `2^-level` units apart.
    fn grid(&self, level: i32) -> Self {
        let mut view = *self;
        let mut each = |by: fn(f64) -> f64| {
            view.window = view.window.map(by);
            view.units = view.units.map(by);
        };
        for _ in 0..level.unsigned_abs() {
            each(if level > 0 { |v| v * 2.0 } else { |v| v / 2.0 });
        }
        view
    }
}

/// Draws 2D plots on a canvas, as C draws them on its pixmap.
pub struct Painter<'a> {
    pen: Pen<'a>,
    view: View,
    /// Canvas pixels per pixel of the font.
    text: usize,
}

impl<'a> Painter<'a> {
    /// A painter for `canvas`, showing `view`, writing in the font at
    /// `text` canvas pixels per font pixel.
    pub fn new(canvas: &'a mut Canvas, view: View, text: usize) -> Self {
        Self {
            pen: Pen::new(canvas),
            view,
            text,
        }
    }

    /// The view.
    pub fn view(&self) -> &View {
        &self.view
    }

    /// Clear the canvas to `colour`.
    pub fn clear(&mut self, colour: Rgb) {
        self.pen.canvas().clear(colour);
    }

    /// A line between two points of the plane, none if an end is not finite
    /// (`DrawLine`).
    pub fn line(&mut self, [x1, y1]: [f64; 2], [x2, y2]: [f64; 2], line: Line, colour: Rgb) {
        if [x1, y1, x2, y2].iter().all(|v| v.is_finite()) {
            let (from, to) = (self.view.map(x1, y1), self.view.map(x2, y2));
            self.pen.line(from, to, line, colour);
        }
    }

    /// A square `2d` logical pixels across, its top left corner at `at -
    /// d` (`DrawPoint(x, y, d)`).
    pub fn point(&mut self, [x, y]: [i32; 2], d: i32, colour: Rgb) {
        let d = self.view.px(d);
        let corners = [
            [x - d, y - d],
            [x - d, y + d],
            [x + d, y + d],
            [x + d, y - d],
        ];
        self.pen.fill_polygon(&corners, colour);
    }

    /// Write `text`, its baseline starting at canvas pixel `at`
    /// (`WDrawString`).
    pub fn text(&mut self, at: [i32; 2], text: &str, colour: Rgb) {
        self.pen.text(at, text, colour, self.text);
    }

    /// Write `text` at a fixed place, `at` in logical pixels.
    pub fn label(&mut self, [x, y]: [i32; 2], text: &str, colour: Rgb) {
        let at = [self.view.px(x), self.view.px(y)];
        self.text(at, text, colour);
    }

    /// The axes through the origin, with arrow heads at the top and right
    /// and their names, in light green (`DrawAxes2D`). The axes cross the
    /// window wherever the origin is, off it too.
    pub fn axes(&mut self) {
        let c = LIGHT_GREEN;
        let line = self.view.wide(3);
        let [ox, oy] = self.view.map(0.0, 0.0);
        let px = |v| self.view.px(v);
        let (w, h) = (self.view.width as i32, self.view.height as i32);
        let (p5, p20, p29, p30) = (px(5), px(20), px(29), px(30));
        self.pen.line([0, oy], [w - p29, oy], line, c);
        let up = [[ox, p5], [ox - p5, p30], [ox + p5, p30]];
        self.pen.fill_polygon(&up, c);
        self.pen.line([ox, p29], [ox, h], line, c);
        let right = [[w - p5, oy], [w - p30, oy - p5], [w - p30, oy + p5]];
        self.pen.fill_polygon(&right, c);
        self.text([w - p20, oy + p20], "X", c);
        self.text([ox - p20, p20], "Y", c);
        self.point([ox, oy], 4, c);
    }

    /// Thin light-green lines at every `2^-level` units but the axes, across
    /// the view (`DrawGrid` when `key_7` is 1).
    pub fn grid(&mut self, level: i32) {
        let view = self.view.grid(level);
        let [xmin, xmax, ymin, ymax] = view.window;
        let lines = |lo: f64, hi: f64| {
            let (lo, hi) = (i64::from(c::int(lo)), i64::from(c::int(hi)));
            let few = hi - lo <= MAX_GRID_LINES;
            (lo..=hi).filter(move |&i| few && i != 0).map(|i| i as f64)
        };
        let finite = [xmin, xmax, ymin, ymax].iter().all(|v| v.is_finite());
        if !finite {
            return;
        }
        for x in lines(xmin, xmax) {
            let (from, to) = (view.map(x, ymin), view.map(x, ymax));
            self.pen.line(from, to, Line::Thin, LIGHT_GREEN);
        }
        for y in lines(ymin, ymax) {
            let (from, to) = (view.map(xmin, y), view.map(xmax, y));
            self.pen.line(from, to, Line::Thin, LIGHT_GREEN);
        }
    }

    /// The marks of the interpolation segment `[a, b]` (2D variants 1 to
    /// 3), in light green: a tick and a point at each end in view, with its
    /// value below to two decimals (`dtoa(a, s, 2)`, which writes `-5` and
    /// `5` as `{:.2}` does); with `markers` (`Enter`), at each node in
    /// view, a point on the axis and on the graph of `f` with a dashed line
    /// between, and at the nodes inside a smaller tick. C tests the first
    /// node against the right side only and the last against the left only.
    pub fn segment(
        &mut self,
        (a, b): (f64, f64),
        nodes: &[f64],
        f: impl Fn(f64) -> f64,
        markers: bool,
    ) {
        let c = LIGHT_GREEN;
        let [xmin, xmax, ymin, ymax] = self.view.window;
        let stp = 0.05 * (ymax - ymin) / 2.0;
        let (Some(&first), Some(&last)) = (nodes.first(), nodes.last()) else {
            return;
        };
        let ends = [
            (a, markers && first < xmax, first),
            (b, markers && last > xmin, last),
        ];
        for (end, marked, node) in ends {
            if self.view.spans(end) {
                self.line([end, stp], [end, -stp], Line::Thin, c);
                self.point(self.view.map(end, 0.0), 3, c);
                if marked {
                    self.node(node, &f);
                }
            }
        }
        for end in [a, b] {
            if self.view.spans(end) {
                let at = self.view.map(end - 1.1 * stp, -1.9 * stp);
                self.text(at, &format!("{end:.2}"), c);
            }
        }
        let inner = nodes.get(1..nodes.len() - 1).unwrap_or_default();
        for &x in inner {
            if markers && self.view.spans(x) {
                self.line([x, stp / 2.0], [x, -stp / 2.0], Line::Thin, c);
                self.node(x, &f);
            }
        }
    }

    /// A node's marks: a point on the axis and, where `f` is finite, one on
    /// its graph and a dashed line between.
    fn node(&mut self, x: f64, f: impl Fn(f64) -> f64) {
        let c = LIGHT_GREEN;
        self.point(self.view.map(x, 0.0), 3, c);
        let y = f(x);
        if y.is_finite() {
            self.point(self.view.map(x, y), 3, c);
            self.line([x, 0.0], [x, y], Line::Dashed, c);
        }
    }

    /// The graph of `f` over `[a, b]`, red, 4 pixels wide (`DrawGraph2D`).
    pub fn graph(&mut self, f: impl Fn(f64) -> f64, (a, b): (f64, f64)) {
        let line = self.view.wide(4);
        self.curve(a, |t| t < b, |t| [t, f(t)], line, RED);
    }

    /// The curve `(x(t), y(t))` for `t` from 0 to C's 2π and a step beyond,
    /// magenta, 4 pixels wide (`DrawParametric2D(parf, 0, 2 PI)`).
    pub fn parametric(&mut self, x: impl Fn(f64) -> f64, y: impl Fn(f64) -> f64) {
        let line = self.view.wide(4);
        let end = 2.0 * c::PI;
        self.curve(0.0, |t| t < end + STEP, |t| [x(t), y(t)], line, MAGENTA);
    }

    /// The interpolant, each interval's cubic from its node to the next, in
    /// `colour`, 4 pixels wide (the `polynom` loop of `DrawWindowContent`).
    pub fn interpolant(&mut self, p: &Piecewise, colour: Rgb) {
        let line = self.view.wide(4);
        let x = p.nodes();
        for i in 0..x.len().saturating_sub(1) {
            let end = x[i + 1];
            self.curve(x[i], |t| t < end, |t| [t, p.eval_in(i, t)], line, colour);
        }
    }

    /// The polyline through `points`, segment `i` in `colour(i)`, 4 pixels
    /// wide, in view or not (`DrawLinear`).
    pub fn polyline(&mut self, points: &[[f64; 2]], colour: impl Fn(usize) -> Rgb) {
        let line = self.view.wide(4);
        for (i, pair) in points.windows(2).enumerate() {
            self.line(pair[0], pair[1], line, colour(i));
        }
    }

    /// The segments from `at(t)` to `at(t + 1e-3)`, `t` from `from` while
    /// `go(t)`, both ends strictly in view. `t` steps by repeated addition,
    /// as C's loops do, and each point is computed once.
    fn curve(
        &mut self,
        from: f64,
        go: impl Fn(f64) -> bool,
        at: impl Fn(f64) -> [f64; 2],
        line: Line,
        colour: Rgb,
    ) {
        let mut t = from;
        let mut p = at(t);
        while go(t) {
            let next = t + STEP;
            let q = at(next);
            if self.view.inside(p) && self.view.inside(q) {
                self.line(p, q, line, colour);
            }
            (t, p) = (next, q);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dgx_render::palette::named::BLACK;

    fn view() -> View {
        View::new(&Plane::new(800.0, 700.0), (800, 700), 1.0)
    }

    fn lit(canvas: &Canvas, colour: Rgb) -> usize {
        canvas.color().iter().filter(|&&c| c == colour).count()
    }

    #[test]
    fn shorts_convert_as_gcc_does() {
        let cases = [
            (12.9, 12),
            (-12.9, -12),
            (32767.9, 32767),
            (32768.5, -32768),
            (40000.2, -25536),
            (-40000.2, 25536),
            (1e9, -13824),
            (3e9, 0),
            (-3e9, 0),
            (f64::NAN, 0),
            (f64::INFINITY, 0),
        ];
        for (v, s) in cases {
            assert_eq!(short(v), s, "{v}");
        }
    }

    #[test]
    fn the_origin_is_in_the_middle_of_a_fresh_view() {
        let view = view();
        assert_eq!(view.map(0.0, 0.0), [400, 350]);
        assert_eq!(view.map(1.0, 1.0), [500, 250]);
        assert_eq!(view.map(-4.0, -3.5), [0, 700]);
        // Twice the pixels at scale 2, the same plane.
        let hidpi = View::new(&Plane::new(800.0, 700.0), (1600, 1400), 2.0);
        assert_eq!(hidpi.map(1.0, 1.0), [1000, 500]);
    }

    #[test]
    fn grid_lines_fall_a_unit_apart_at_level_0() {
        let mut canvas = Canvas::new(800, 700);
        Painter::new(&mut canvas, view(), 1).grid(0);
        // x = -4 .. 4 but 0: on the left edge too.
        let row: Vec<usize> = (0..800)
            .filter(|&x| canvas.color()[125 * 800 + x] == LIGHT_GREEN)
            .collect();
        assert_eq!(row, [0, 100, 200, 300, 500, 600, 700]);
        // Level 1: every half unit; level -1: every 2 units.
        let mut fine = Canvas::new(800, 700);
        Painter::new(&mut fine, view(), 1).grid(1);
        let count = |c: &Canvas| {
            (0..800)
                .filter(|&x| c.color()[125 * 800 + x] == LIGHT_GREEN)
                .count()
        };
        assert_eq!(count(&fine), 15);
        let mut coarse = Canvas::new(800, 700);
        Painter::new(&mut coarse, view(), 1).grid(-1);
        assert_eq!(count(&coarse), 3);
    }

    #[test]
    fn curves_stay_strictly_inside_the_view() {
        let mut canvas = Canvas::new(800, 700);
        let mut painter = Painter::new(&mut canvas, view(), 1);
        // y = 10 is off the top: nothing.
        painter.graph(|_| 10.0, (-5.0, 5.0));
        // y = x is cut at the corners.
        painter.graph(|x| x, (-5.0, 5.0));
        let red = lit(&canvas, RED);
        assert!(red > 4 * 700 && red < 6 * 800, "{red}");
        assert_eq!(canvas.color()[0], BLACK);
    }

    #[test]
    fn the_parametric_curve_closes() {
        let mut canvas = Canvas::new(800, 700);
        let mut painter = Painter::new(&mut canvas, view(), 1);
        painter.parametric(f64::cos, f64::sin);
        // The circle of radius 1 crosses x = 1 at y = 0, start and end.
        assert_eq!(canvas.color()[350 * 800 + 500], MAGENTA);
        let magenta = lit(&canvas, MAGENTA);
        // About 2π · 100 pixels long, 4 wide.
        assert!((2000..3000).contains(&magenta), "{magenta}");
    }

    #[test]
    fn nodes_are_marked_only_with_markers() {
        let nodes = [-5.0, -3.0, -1.0, 1.0, 3.0, 5.0];
        // The ends are off the 8-unit-wide view: no ticks or labels.
        let marks = |markers| {
            let mut canvas = Canvas::new(800, 700);
            let mut painter = Painter::new(&mut canvas, view(), 1);
            painter.segment((-5.0, 5.0), &nodes, |x| x, markers);
            lit(&canvas, LIGHT_GREEN)
        };
        assert_eq!(marks(false), 0);
        assert!(marks(true) > 4 * 36);
    }

    #[test]
    fn the_polyline_takes_a_colour_per_segment() {
        let mut canvas = Canvas::new(800, 700);
        let mut painter = Painter::new(&mut canvas, view(), 1);
        let points = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
        painter.polyline(&points, |i| [RED, MAGENTA][i]);
        assert_eq!(canvas.color()[350 * 800 + 450], RED);
        assert_eq!(canvas.color()[300 * 800 + 500], MAGENTA);
    }
}
