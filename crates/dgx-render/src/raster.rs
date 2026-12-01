//! Triangle and segment rasterization (steps 2.3 and 2.4), ported from
//! `fbTriRast`, `fbTriARast` and `fbSegRast` in `Xfun.c`.
//!
//! The arithmetic follows C step by step so a replay of the C rasterizer's
//! commands reproduces its colour and depth buffers bit for bit
//! (`tests/replay.rs`, `scripts/replay_fb.py`):
//!
//! - a triangle covers a pixel when the barycentric weights at its centre are
//!   all `>= 0`; depth is the weighted `q`, rounded to `f32`;
//! - attributes are interpolated perspective-correctly in `f64` and rounded
//!   to `f32` before shading;
//! - a segment takes `max(|dx|, |dy|)` steps and writes pixel
//!   `(trunc(x + 0.5), trunc(y + 0.5))`;
//! - the depth test is strict: a pixel is written only if nearer
//!   (`q > depth`), so the earlier command wins ties.
//!
//! [`render`] splits the canvas into bands of [`BAND_ROWS`] rows, gives each
//! band the commands that can touch it in submission order, and draws the
//! bands in parallel (feature `parallel`, on by default) or one after another.
//! Since each band sees its commands in the original order, the result equals
//! [`render_serial`] exactly (step 2.6, as `FB_Flush` in C).

use crate::canvas::{Band, Canvas, Rgb};
use crate::draw::{Command, DrawList, MAX_ATTRS, Shader, Shading, Vertex};
use crate::shade::shade;

/// C's `(int)` of a double as x86-64 computes it: truncation toward zero, and
/// `INT_MIN` for NaN or out-of-range values. The C rasterizer relies on this
/// for geometry far off screen (for example a bounding box ending past
/// `INT_MAX` is empty), so the port reproduces it on every platform.
pub(crate) fn c_int(v: f64) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&v) {
        v as i32
    } else {
        i32::MIN
    }
}

/// Rows per band. Small bands keep threads evenly loaded: in C, one band per
/// thread left the thread with the middle of a plot doing ~1.5x the average.
pub const BAND_ROWS: usize = 32;

/// Draw the whole list into `canvas`: clear to the background, then draw the
/// commands band by band, in parallel with the `parallel` feature.
pub fn render(list: &DrawList, shading: &Shading, canvas: &mut Canvas) {
    canvas.clear(list.background);
    let (offsets, indices) = bin(list, canvas.height());
    let bands: Vec<Band> = canvas.bands(BAND_ROWS).collect();
    let draw_band = |(b, mut band): (usize, Band)| {
        for &i in &indices[offsets[b]..offsets[b + 1]] {
            draw(&list.commands[i as usize], shading, &mut band);
        }
    };
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        bands.into_par_iter().enumerate().for_each(draw_band);
    }
    #[cfg(not(feature = "parallel"))]
    bands.into_iter().enumerate().for_each(draw_band);
}

/// The reference: clear, then every command over the whole canvas, in order.
pub fn render_serial(list: &DrawList, shading: &Shading, canvas: &mut Canvas) {
    canvas.clear(list.background);
    let height = canvas.height().max(1);
    for mut band in canvas.bands(height) {
        for command in &list.commands {
            draw(command, shading, &mut band);
        }
    }
}

/// Commands per band, in submission order, as a counting sort: the commands
/// of band `b` are `indices[offsets[b]..offsets[b + 1]]` (`fbBinCommands`).
fn bin(list: &DrawList, height: usize) -> (Vec<usize>, Vec<u32>) {
    let bands = height.div_ceil(BAND_ROWS);
    let rows: Vec<Option<(usize, usize)>> = list.commands.iter().map(|c| c.rows(height)).collect();
    let mut offsets = vec![0; bands + 1];
    for &(lo, hi) in rows.iter().flatten() {
        for b in lo / BAND_ROWS..=hi / BAND_ROWS {
            offsets[b + 1] += 1;
        }
    }
    for b in 0..bands {
        offsets[b + 1] += offsets[b];
    }
    let mut next = offsets.clone();
    let mut indices = vec![0; offsets[bands]];
    for (i, r) in rows.iter().enumerate() {
        if let Some((lo, hi)) = *r {
            for b in lo / BAND_ROWS..=hi / BAND_ROWS {
                indices[next[b]] = i as u32;
                next[b] += 1;
            }
        }
    }
    (offsets, indices)
}

/// Draw one command into one band.
pub fn draw(command: &Command, shading: &Shading, band: &mut Band) {
    match command {
        Command::Tri { v, colour } => triangle(band, v, None, |_| *colour),
        Command::ShadedTri {
            v,
            shader,
            attrs,
            attr_count,
        } => shaded(band, v, *shader, attrs, *attr_count, shading),
        Command::Segment { a, b, colour } => segment(band, a, b, *colour),
    }
}

fn shaded(
    band: &mut Band,
    v: &[Vertex; 3],
    shader: Shader,
    attrs: &[[f32; MAX_ATTRS]; 3],
    count: usize,
    shading: &Shading,
) {
    let count = count.min(MAX_ATTRS);
    triangle(band, v, Some((attrs, count)), |a| shade(shader, a, shading));
}

/// Rows of the band, as `[first, last]` canvas rows.
fn band_rows(band: &Band) -> (i32, i32) {
    let rows = band.color.len() / band.width.max(1);
    (band.y0 as i32, (band.y0 + rows) as i32 - 1)
}

/// `fbTriRast` (no attributes) and `fbTriARast` (with attributes).
fn triangle(
    band: &mut Band,
    v: &[Vertex; 3],
    attrs: Option<(&[[f32; MAX_ATTRS]; 3], usize)>,
    mut colour: impl FnMut(&[f32]) -> Rgb,
) {
    let width = band.width as i32;
    let (y0b, y1b) = band_rows(band);
    let [
        Vertex {
            x: ax,
            y: ay,
            q: aq,
        },
        Vertex {
            x: bx,
            y: by,
            q: bq,
        },
        Vertex {
            x: cx,
            y: cy,
            q: cq,
        },
    ] = *v;
    let denom = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay);
    if denom == 0.0 {
        return;
    }
    // fmin/fmax skip NaN, as f64::min/max do.
    let mut xlo = c_int(ax.min(bx.min(cx)));
    let mut xhi = c_int(ax.max(bx.max(cx)).ceil());
    let mut ylo = c_int(ay.min(by.min(cy)));
    let mut yhi = c_int(ay.max(by.max(cy)).ceil());
    xlo = xlo.max(0);
    ylo = ylo.max(0);
    if xhi >= width {
        xhi = width - 1;
    }
    ylo = ylo.max(y0b);
    yhi = yhi.min(y1b);
    if xlo > xhi || ylo > yhi {
        return;
    }
    let inv = 1.0 / denom;
    let mut interpolated = [0.0f32; MAX_ATTRS];
    for y in ylo..=yhi {
        let py = f64::from(y) + 0.5;
        let row = (y - y0b) as usize * band.width;
        for x in xlo..=xhi {
            let px = f64::from(x) + 0.5;
            let w0 = ((bx - px) * (cy - py) - (cx - px) * (by - py)) * inv;
            let w1 = ((cx - px) * (ay - py) - (ax - px) * (cy - py)) * inv;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let qd = w0 * aq + w1 * bq + w2 * cq;
            let q = qd as f32;
            let i = row + x as usize;
            if q <= band.depth[i] {
                continue;
            }
            let rgb = match attrs {
                None => colour(&[]),
                Some((a, n)) => {
                    // Perspective-correct: q is affine in screen space, the
                    // attributes are not; interpolate a*q and divide by q.
                    let (p0, p1, p2) = (w0 * aq / qd, w1 * bq / qd, w2 * cq / qd);
                    for k in 0..n {
                        interpolated[k] = (p0 * f64::from(a[0][k])
                            + p1 * f64::from(a[1][k])
                            + p2 * f64::from(a[2][k]))
                            as f32;
                    }
                    colour(&interpolated[..n])
                }
            };
            band.depth[i] = q;
            band.color[i] = rgb;
        }
    }
}

/// `fbSegRast`.
fn segment(band: &mut Band, a: &Vertex, b: &Vertex, colour: Rgb) {
    let (y0b, y1b) = band_rows(band);
    if a.y.max(b.y) + 2.0 < f64::from(y0b) || a.y.min(b.y) - 2.0 > f64::from(y1b) {
        return;
    }
    let width = band.width as i32;
    let steps = c_int((b.x - a.x).abs().max((b.y - a.y).abs()));
    for i in 0..=steps {
        let t = if steps != 0 {
            f64::from(i) / f64::from(steps)
        } else {
            0.0
        };
        let x = c_int(a.x + (b.x - a.x) * t + 0.5);
        let y = c_int(a.y + (b.y - a.y) * t + 0.5);
        if x < 0 || x >= width || y < y0b || y > y1b {
            continue;
        }
        let q = (a.q + (b.q - a.q) * t) as f32;
        let i = (y - y0b) as usize * band.width + x as usize;
        if q > band.depth[i] {
            band.depth[i] = q;
            band.color[i] = colour;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::PALETTE_LEN;

    fn vtx(x: f64, y: f64, q: f64) -> Vertex {
        Vertex { x, y, q }
    }

    fn shading() -> Shading {
        Shading {
            light: [0.0, 0.0, 1.0],
            palette: Box::new([0; PALETTE_LEN]),
        }
    }

    fn render_list(commands: Vec<Command>, w: usize, h: usize) -> Canvas {
        let mut canvas = Canvas::new(w, h);
        render(
            &DrawList {
                background: 1,
                commands,
            },
            &shading(),
            &mut canvas,
        );
        canvas
    }

    #[test]
    fn c_int_matches_x86() {
        assert_eq!(c_int(2.9), 2);
        assert_eq!(c_int(-2.9), -2);
        assert_eq!(c_int(f64::NAN), i32::MIN);
        assert_eq!(c_int(3e9), i32::MIN);
        assert_eq!(c_int(-3e9), i32::MIN);
        assert_eq!(c_int(2_147_483_647.5), i32::MAX);
    }

    #[test]
    fn triangle_covers_pixel_centres_inside() {
        // Right triangle covering pixel centres with x + y < 4 (and on the edge).
        let c = render_list(
            vec![Command::Tri {
                v: [vtx(0.0, 0.0, 1.0), vtx(4.0, 0.0, 1.0), vtx(0.0, 4.0, 1.0)],
                colour: 7,
            }],
            6,
            6,
        );
        let covered: Vec<(usize, usize)> = (0..36)
            .filter(|&i| c.color()[i] == 7)
            .map(|i| (i % 6, i / 6))
            .collect();
        let expected: Vec<(usize, usize)> = (0..6)
            .flat_map(|y| (0..6).map(move |x| (x, y)))
            .filter(|&(x, y)| x as f64 + y as f64 + 1.0 <= 4.0)
            .collect();
        assert_eq!(covered, expected);
        assert!(
            c.depth()
                .iter()
                .zip(c.color())
                .all(|(&d, &col)| (col == 7) == (d == 1.0))
        );
    }

    #[test]
    fn nearer_wins_and_ties_keep_the_first() {
        let square = |q: f64, colour| Command::Tri {
            v: [vtx(0.0, 0.0, q), vtx(8.0, 0.0, q), vtx(0.0, 8.0, q)],
            colour,
        };
        let c = render_list(vec![square(0.5, 2), square(0.25, 3), square(0.5, 4)], 4, 4);
        assert_eq!(c.color()[0], 2);
        let c = render_list(vec![square(0.25, 3), square(0.5, 2)], 4, 4);
        assert_eq!(c.color()[0], 2);
    }

    #[test]
    fn degenerate_and_off_screen_triangles_draw_nothing() {
        let c = render_list(
            vec![
                Command::Tri {
                    v: [vtx(0.0, 0.0, 1.0), vtx(2.0, 2.0, 1.0), vtx(4.0, 4.0, 1.0)],
                    colour: 9,
                },
                Command::Tri {
                    v: [
                        vtx(-9.0, 0.0, 1.0),
                        vtx(-5.0, 0.0, 1.0),
                        vtx(-9.0, 3.0, 1.0),
                    ],
                    colour: 9,
                },
                Command::Tri {
                    v: [vtx(0.0, 0.0, 1.0), vtx(4e9, 0.0, 1.0), vtx(0.0, 4.0, 1.0)],
                    colour: 9,
                },
            ],
            8,
            8,
        );
        assert!(c.color().iter().all(|&p| p == 1));
    }

    #[test]
    fn perspective_correct_attributes_reproduce_depth() {
        // With attribute w = 1/q at each corner, perspective-correct
        // interpolation gives exactly 1/q at every pixel.
        let v = [vtx(0.5, 0.5, 0.9), vtx(30.0, 3.0, 0.1), vtx(4.0, 25.0, 0.4)];
        let mut attrs = [[0.0f32; MAX_ATTRS]; 3];
        for k in 0..3 {
            attrs[k][0] = (1.0 / v[k].q) as f32;
        }
        let mut canvas = Canvas::new(32, 32);
        canvas.clear(0);
        let mut seen = 0;
        for mut band in canvas.bands(32) {
            triangle(&mut band, &v, Some((&attrs, 1)), |a| {
                seen += 1;
                (a[0] * 1000.0) as Rgb
            });
        }
        assert!(seen > 100);
        for (&d, &c) in canvas.depth().iter().zip(canvas.color()) {
            if d > 0.0 {
                let expected = 1000.0 / d;
                assert!(
                    (c as f32 - expected).abs() <= expected * 1e-5 + 1.0,
                    "{c} vs {expected}"
                );
            }
        }
    }

    #[test]
    fn segment_steps_and_rounds() {
        let c = render_list(
            vec![Command::Segment {
                a: vtx(0.0, 0.0, 1.0),
                b: vtx(4.0, 2.0, 1.0),
                colour: 5,
            }],
            6,
            4,
        );
        let lit: Vec<usize> = (0..24).filter(|&i| c.color()[i] == 5).collect();
        // Steps of 1/4: (0,0) (1,1) (2,1) (3,2) (4,2); 0.5 rounds up.
        assert_eq!(lit, [0, 7, 8, 15, 16]);
    }

    #[test]
    fn bands_give_the_same_result_as_one_pass() {
        let commands = vec![
            Command::Tri {
                v: [vtx(1.0, 1.0, 0.3), vtx(30.0, 5.0, 0.6), vtx(9.0, 37.0, 0.2)],
                colour: 3,
            },
            Command::Segment {
                a: vtx(0.0, 39.0, 0.9),
                b: vtx(31.0, 0.0, 0.9),
                colour: 4,
            },
        ];
        let whole = render_list(commands.clone(), 32, 40);
        let mut banded = Canvas::new(32, 40);
        banded.clear(1);
        for mut band in banded.bands(7) {
            for c in &commands {
                draw(c, &shading(), &mut band);
            }
        }
        assert_eq!(whole, banded);
    }
}
