//! Lines and polygons as the X server draws them, for C's 2D frames, which
//! C draws with Xlib straight into its window's pixmap (`XDrawLine`,
//! `XFillPolygon`), not through its framebuffer.
//!
//! Ported from X.Org's server 21.1 as `Xvfb` runs it, where the golden
//! images are made: thin lines from `fb/fbbits.h` and `fb/fbseg.c`
//! (Bresenham, with the line bias `Xvfb` sets, none), thin dashed lines from
//! `fbBresDash` (the default dashes, 4 on and 4 off, counted from the first
//! point of each line), wide lines from `mi/miwideline.c` (`miWideSegment`:
//! one segment, butt caps), and polygons from `mi/mipoly.c`
//! (`miFillConvexPoly`). The integer arithmetic is the server's, so the
//! pixels are too.
//!
//! Coordinates are a window's, as C passes them. C draws into a pixmap
//! 3000 pixels square with the window's top left at `origin`, and X carries
//! coordinates as 16-bit integers: a [`Pen`] adds the origin and wraps the
//! sum as C's requests do, draws in the pixmap's coordinates, and keeps what
//! falls on the canvas.

use crate::canvas::{Canvas, Rgb};

/// The side of the square pixmap C draws into (`PIXMAP_SIZE`).
pub const PIXMAP: i32 = 3000;

/// How a line is drawn (the GC's line width and style).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Width 0: one pixel per step along the major axis, both ends drawn.
    Thin,
    /// Width 0, `LineOnOffDash` with the default dashes: 4 pixels on, 4 off.
    Dashed,
    /// This many pixels wide, butt caps. Width 0 is [`Line::Thin`].
    Wide(u16),
}

/// Pixels drawn, then skipped, by [`Line::Dashed`] (the GC's default dashes).
const DASH: i32 = 4;

/// Draws on a canvas the way the X server draws on C's pixmap.
pub struct Pen<'a> {
    canvas: &'a mut Canvas,
    /// Where the canvas's top left is in the pixmap.
    origin: [i32; 2],
}

impl<'a> Pen<'a> {
    /// A pen for `canvas`, placed in the pixmap as C places its window:
    /// centred, `PIXMAP / 2 - size / 2` from the top left.
    pub fn new(canvas: &'a mut Canvas) -> Self {
        let centred = |size: usize| PIXMAP / 2 - (size.min(1 << 20) as i32) / 2;
        let origin = [centred(canvas.width()), centred(canvas.height())];
        Self { canvas, origin }
    }

    /// The canvas.
    pub fn canvas(&mut self) -> &mut Canvas {
        self.canvas
    }

    /// `v`, a window coordinate on axis `axis`, in the pixmap as a request
    /// carries it: offset by the origin and cut to 16 bits.
    fn wire(&self, v: i32, axis: usize) -> i32 {
        self.origin[axis].wrapping_add(v) as i16 as i32
    }

    /// Set the pixmap's pixel `(x, y)`, if it falls on the canvas.
    fn put(&mut self, x: i32, y: i32, colour: Rgb) {
        let (cx, cy) = (x - self.origin[0], y - self.origin[1]);
        self.canvas.put(cx as i64, cy as i64, colour);
    }

    /// Fill the span of `width` pixels from `(x, y)` in the pixmap.
    fn span(&mut self, x: i32, y: i32, width: i32, colour: Rgb) {
        let (cx, cy) = (x - self.origin[0], y - self.origin[1]);
        self.canvas
            .fill_rect(cx as i64, cy as i64, width as i64, 1, colour);
    }

    /// Draw a line from `from` to `to` (`XDrawLine`).
    pub fn line(&mut self, from: [i32; 2], to: [i32; 2], line: Line, colour: Rgb) {
        let a = [self.wire(from[0], 0), self.wire(from[1], 1)];
        let b = [self.wire(to[0], 0), self.wire(to[1], 1)];
        match line {
            Line::Thin | Line::Wide(0) => self.thin(a, b, false, colour),
            Line::Dashed => self.thin(a, b, true, colour),
            Line::Wide(width) => self.wide(a, b, width as i32, colour),
        }
    }

    /// Write `text` in the `fixed` font ([`crate::text`]) at `scale`, its
    /// baseline starting at `at` (`XDrawString`).
    pub fn text(&mut self, at: [i32; 2], text: &str, colour: Rgb, scale: usize) {
        let [x, y] = [0, 1].map(|axis| self.wire(at[axis], axis) - self.origin[axis]);
        self.canvas
            .draw_text(i64::from(x), i64::from(y), text, colour, scale);
    }

    /// Fill the convex polygon with corners `points` (`XFillPolygon` with
    /// `Convex`).
    pub fn fill_polygon(&mut self, points: &[[i32; 2]], colour: Rgb) {
        let pts: Vec<[i32; 2]> = points
            .iter()
            .map(|p| [self.wire(p[0], 0), self.wire(p[1], 1)])
            .collect();
        self.convex(&pts, colour);
    }

    /// A thin line, solid or dashed: Bresenham with no bias, the last point
    /// drawn (`fbSegment`; the solid fast paths draw the same pixels).
    fn thin(&mut self, [x1, y1]: [i32; 2], [x2, y2]: [i32; 2], dashed: bool, colour: Rgb) {
        let (adx, sx) = ((x2 - x1).abs(), if x2 < x1 { -1 } else { 1 });
        let (ady, sy) = ((y2 - y1).abs(), if y2 < y1 { -1 } else { 1 });
        let x_major = adx > ady;
        let (major, minor) = if x_major { (adx, ady) } else { (ady, adx) };
        let e1 = minor << 1;
        let e3 = -(major << 1);
        let mut e = -major;
        let (mut x, mut y) = (x1, y1);
        let mut on = true;
        let mut left = DASH;
        for _ in 0..=major {
            if on || !dashed {
                self.put(x, y, colour);
            }
            e += e1;
            if x_major {
                x += sx;
                if e >= 0 {
                    y += sy;
                    e += e3;
                }
            } else {
                y += sy;
                if e >= 0 {
                    x += sx;
                    e += e3;
                }
            }
            left -= 1;
            if left == 0 {
                left = DASH;
                on = !on;
            }
        }
    }

    /// A wide line with butt caps (`miWideSegment` for one segment, neither
    /// end projecting). A line of no length draws nothing.
    fn wide(
        &mut self,
        [mut x1, mut y1]: [i32; 2],
        [mut x2, mut y2]: [i32; 2],
        lw: i32,
        colour: Rgb,
    ) {
        // Top to bottom, always.
        if y2 < y1 || (y2 == y1 && x2 < x1) {
            (x1, x2) = (x2, x1);
            (y1, y2) = (y2, y1);
        }
        let dy = y2 - y1;
        let dx = x2 - x1;
        if dy == 0 {
            self.rect(x1, y1 - (lw >> 1), x2 - x1, lw, colour);
            return;
        }
        if dx == 0 {
            self.rect(x1 - (lw >> 1), y1, lw, y2 - y1, colour);
            return;
        }
        let l = lw as f64 / 2.0;
        let len = (dx as f64).hypot(dy as f64);
        let r = l / len;
        // Two left edges, then two right ones; which is which depends on the
        // direction (`lefts`, `rights` in C).
        let mut edges = [Edge::default(); 4];
        let (right, left, top, bottom) = if dx < 0 { (3, 0, 2, 1) } else { (2, 1, 0, 3) };
        // The upper bound at integral y, then the lower: the offset of the
        // line's upper side is (r dy, -r dx), k = l len for both.
        let mut ya = -r * dx as f64;
        let k = l * len;
        let righty = build_edge(ya, k, dx, dy, [x1, y1], 0, &mut edges[right]);
        ya = -ya;
        let lefty = build_edge(ya, -k, dx, dy, [x1, y1], 1, &mut edges[left]);
        // The top face, then the bottom.
        if dx > 0 {
            ya = -ya;
        }
        let topy = build_edge(ya, 0.0, -dy, dx, [x1, y1], (dx > 0) as i32, &mut edges[top]);
        let bottomy = build_edge(
            ya,
            0.0,
            -dy,
            dx,
            [x2, y2],
            (dx < 0) as i32,
            &mut edges[bottom],
        );
        let finaly = iceil(-ya) + y2;
        if dx < 0 {
            edges[left].height = bottomy - lefty;
            edges[right].height = finaly - righty;
            edges[top].height = righty - topy;
        } else {
            edges[right].height = bottomy - righty;
            edges[left].height = finaly - lefty;
            edges[top].height = lefty - topy;
        }
        edges[bottom].height = finaly - bottomy;
        let (lefts, rights) = edges.split_at(2);
        self.fill_edges(topy, lefts, rights, colour);
    }

    /// Fill `w` x `h` pixels from `(x, y)` in the pixmap (`PolyFillRect`).
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, colour: Rgb) {
        let (cx, cy) = (x - self.origin[0], y - self.origin[1]);
        self.canvas
            .fill_rect(cx as i64, cy as i64, w as i64, h as i64, colour);
    }

    /// Fill between left and right edges from row `y` down
    /// (`miFillPolyHelper`).
    fn fill_edges(&mut self, mut y: i32, lefts: &[Edge], rights: &[Edge], colour: Rgb) {
        let (mut li, mut ri) = (0, 0);
        let mut l = Edge::default();
        let mut r = Edge::default();
        let (mut lh, mut rh) = (0, 0);
        while (li < lefts.len() || lh != 0) && (ri < rights.len() || rh != 0) {
            if lh == 0 && li < lefts.len() {
                l = lefts[li];
                lh = l.height;
                li += 1;
            }
            if rh == 0 && ri < rights.len() {
                r = rights[ri];
                rh = r.height;
                ri += 1;
            }
            let height = lh.min(rh);
            lh -= height;
            rh -= height;
            for _ in 0..height.max(0) {
                if r.x >= l.x {
                    self.span(l.x, y, r.x - l.x + 1, colour);
                }
                y += 1;
                l.step();
                r.step();
            }
        }
    }

    /// Fill a convex polygon (`miFillConvexPoly`): the left edge runs
    /// forwards through the corners from the top one, the right edge
    /// backwards; each row is filled from one edge up to, not including, the
    /// other, and the bottom row is left out.
    fn convex(&mut self, pts: &[[i32; 2]], colour: Rgb) {
        let count = pts.len();
        if count < 3 {
            return;
        }
        let (mut imin, mut ymin, mut ymax) = (0, pts[0][1], pts[0][1]);
        for (i, p) in pts.iter().enumerate().skip(1) {
            if p[1] < ymin {
                imin = i;
                ymin = p[1];
            }
            if p[1] > ymax {
                ymax = p[1];
            }
        }
        let (mut left, mut right) = (Bres::default(), Bres::default());
        let (mut nextleft, mut nextright) = (imin, imin);
        let mut y = pts[imin][1];
        loop {
            if pts[nextleft][1] == y {
                let from = nextleft;
                nextleft = (nextleft + 1) % count;
                left.init(
                    pts[nextleft][1] - pts[from][1],
                    pts[from][0],
                    pts[nextleft][0],
                );
            }
            if pts[nextright][1] == y {
                let from = nextright;
                nextright = (nextright + count - 1) % count;
                right.init(
                    pts[nextright][1] - pts[from][1],
                    pts[from][0],
                    pts[nextright][0],
                );
            }
            let rows = pts[nextleft][1].min(pts[nextright][1]) - y;
            // Not convex after all: C stops, and draws nothing.
            if rows < 0 {
                return;
            }
            for _ in 0..rows {
                let (x, width) = if left.x < right.x {
                    (left.x, right.x - left.x)
                } else {
                    (right.x, left.x - right.x)
                };
                self.span(x, y, width, colour);
                y += 1;
                left.step();
                right.step();
            }
            if y == ymax {
                return;
            }
        }
    }
}

/// `x` rounded up to an integer, as `ICEIL` in `mi/mifpoly.h` does it.
fn iceil(x: f64) -> i32 {
    let t = x as i32;
    if x == t as f64 || x < 0.0 { t } else { t + 1 }
}

/// An edge of a wide line, stepped a row at a time (`PolyEdgeRec`).
#[derive(Clone, Copy, Debug, Default)]
struct Edge {
    height: i32,
    x: i32,
    stepx: i32,
    signdx: i32,
    e: i32,
    dy: i32,
    dx: i32,
}

impl Edge {
    fn step(&mut self) {
        self.x += self.stepx;
        self.e += self.dx;
        if self.e > 0 {
            self.x += self.signdx;
            self.e -= self.dy;
        }
    }
}

/// Set up `edge` along the slope `dx / dy` from a point `y0` rows below
/// `(xi, yi)`, with `k = x0 dy - y0 dx` for its offset `x0` across; the
/// pixels it starts on are inside if `left` is 1 (`miPolyBuildEdge`).
/// Returns the first row.
fn build_edge(
    y0: f64,
    mut k: f64,
    mut dx: i32,
    mut dy: i32,
    [xi, yi]: [i32; 2],
    left: i32,
    edge: &mut Edge,
) -> i32 {
    if dy < 0 {
        dy = -dy;
        dx = -dx;
        k = -k;
    }
    let y = iceil(y0);
    let xady = iceil(k) + y * dx;
    let x = if xady <= 0 {
        -(-xady / dy) - 1
    } else {
        (xady - 1) / dy
    };
    let mut e = xady - x * dy;
    if dx >= 0 {
        edge.signdx = 1;
        edge.stepx = dx / dy;
        edge.dx = dx % dy;
    } else {
        edge.signdx = -1;
        edge.stepx = -(-dx / dy);
        edge.dx = -dx % dy;
        e = dy - e + 1;
    }
    edge.dy = dy;
    edge.x = x + left + xi;
    edge.e = e - dy;
    y + yi
}

/// An edge of a polygon, stepped a row at a time (`BRESINITPGON`,
/// `BRESINCRPGON`).
#[derive(Clone, Copy, Debug, Default)]
struct Bres {
    x: i32,
    d: i32,
    m: i32,
    m1: i32,
    incr1: i32,
    incr2: i32,
}

impl Bres {
    /// From `x1` to `x2` over `dy` rows. A flat edge (`dy == 0`) leaves the
    /// edge as it was, as C's macro does.
    fn init(&mut self, dy: i32, x1: i32, x2: i32) {
        if dy == 0 {
            return;
        }
        self.x = x1;
        let dx = x2 - x1;
        self.m = dx / dy;
        if dx < 0 {
            self.m1 = self.m - 1;
            self.incr1 = -2 * dx + 2 * dy * self.m1;
            self.incr2 = -2 * dx + 2 * dy * self.m;
            self.d = 2 * self.m * dy - 2 * dx - 2 * dy;
        } else {
            self.m1 = self.m + 1;
            self.incr1 = 2 * dx - 2 * dy * self.m1;
            self.incr2 = 2 * dx - 2 * dy * self.m;
            self.d = -2 * self.m * dy + 2 * dx;
        }
    }

    fn step(&mut self) {
        let far = if self.m1 > 0 { self.d > 0 } else { self.d >= 0 };
        if far {
            self.x += self.m1;
            self.d += self.incr1;
        } else {
            self.x += self.m;
            self.d += self.incr2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::named::{BLACK, WHITE};

    /// What drawing on a black 12 x 8 canvas leaves, as rows of `#` and `.`.
    fn picture(draw: impl FnOnce(&mut Pen)) -> Vec<String> {
        let mut canvas = Canvas::new(12, 8);
        canvas.clear(BLACK);
        draw(&mut Pen::new(&mut canvas));
        canvas
            .color()
            .chunks(12)
            .map(|row| {
                row.iter()
                    .map(|&c| if c == BLACK { '.' } else { '#' })
                    .collect()
            })
            .collect()
    }

    fn line(from: [i32; 2], to: [i32; 2], style: Line) -> Vec<String> {
        picture(|pen| pen.line(from, to, style, WHITE))
    }

    // Every picture below is what Xvfb 21.1.12 draws for the same request.

    #[test]
    fn thin_lines_are_bresenham_with_both_ends() {
        let expected = [
            "............",
            ".##.........",
            "...###......",
            "......###...",
            ".........##.",
            "............",
            "............",
            "............",
        ];
        assert_eq!(line([1, 1], [10, 4], Line::Thin), expected);
        // The same pixels drawn the other way round.
        assert_eq!(line([10, 4], [1, 1], Line::Thin), expected);
        // A line of no length is a point.
        let point = line([3, 2], [3, 2], Line::Thin);
        assert_eq!(point[2], "...#........");
    }

    #[test]
    fn dashes_are_four_on_four_off_from_the_first_point() {
        assert_eq!(line([0, 1], [11, 1], Line::Dashed)[1], "####....####");
        assert_eq!(line([10, 1], [0, 1], Line::Dashed)[1], "###....####.");
    }

    #[test]
    fn wide_lines_have_butt_caps() {
        // One step of a graph: four wide, one pixel long.
        assert_eq!(
            line([3, 2], [4, 3], Line::Wide(4))[..4],
            [
                "............",
                "....#.......",
                "...##.......",
                "..##........"
            ]
        );
        // Horizontal and vertical lines are rectangles: half the width above
        // (or left of) the line, rounded down, the rest below.
        assert_eq!(
            line([2, 2], [4, 2], Line::Wide(4))[..5],
            [
                "..##........",
                "..##........",
                "..##........",
                "..##........",
                "............"
            ]
        );
        assert_eq!(
            line([6, 1], [6, 5], Line::Wide(3))[..6],
            [
                "............",
                ".....###....",
                ".....###....",
                ".....###....",
                ".....###....",
                "............"
            ]
        );
        assert_eq!(
            line([2, 6], [9, 1], Line::Wide(4)),
            [
                ".......##...",
                "......###...",
                ".....#####..",
                "...#######..",
                "..#######...",
                "..#####.....",
                "..####......",
                "...##.......",
            ]
        );
        // No length, nothing.
        assert!(
            line([5, 5], [5, 5], Line::Wide(4))
                .iter()
                .all(|r| !r.contains('#'))
        );
    }

    #[test]
    fn polygons_leave_out_their_right_and_bottom_edges() {
        let triangle = picture(|pen| pen.fill_polygon(&[[6, 1], [1, 6], [11, 6]], WHITE));
        assert_eq!(
            triangle,
            [
                "............",
                "............",
                ".....##.....",
                "....####....",
                "...######...",
                "..########..",
                "............",
                "............",
            ]
        );
        // C's DrawPoint: the square of half-side 3 about (6, 4).
        let square = picture(|pen| pen.fill_polygon(&[[3, 1], [3, 7], [9, 7], [9, 1]], WHITE));
        assert_eq!(&square[1..7], ["...######..."; 6]);
        assert_eq!(square[7], "............");
        // Fewer than three corners, nothing.
        let two = picture(|pen| pen.fill_polygon(&[[1, 1], [9, 6]], WHITE));
        assert!(two.iter().all(|r| !r.contains('#')));
    }

    #[test]
    fn coordinates_wrap_at_16_bits_like_requests() {
        // 65536 pixels to the right is the same place on the wire.
        assert_eq!(
            line([1 + 65536, 1], [10 + 65536, 4], Line::Thin),
            line([1, 1], [10, 4], Line::Thin)
        );
    }

    #[test]
    fn text_wraps_at_16_bits_too() {
        let write = |at: [i32; 2]| {
            let mut canvas = Canvas::new(40, 20);
            Pen::new(&mut canvas).text(at, "X", 0xffffff, 1);
            canvas.color().to_vec()
        };
        let plain = write([5, 15]);
        assert!(plain.iter().any(|&c| c != 0));
        assert_eq!(write([5 - 65536, 15 + 65536]), plain);
    }
}
