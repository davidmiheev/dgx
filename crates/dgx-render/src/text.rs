//! Text, rectangles and circles over a finished frame, drawn the way C has
//! the X server draw them after copying its framebuffer (`XDrawString`,
//! `XDrawArc`): no depth, the last drawn on top.
//!
//! The font is X's misc-fixed 6x13, which is public domain (`font.rs` says
//! where it comes from). It is `fixed` on X servers. C asks for Adobe
//! Helvetica and falls back to `fixed` where that is missing, as it is where
//! the golden images are made, so text drawn in it matches C's frames pixel
//! for pixel.

use crate::canvas::{Canvas, Rgb};
use crate::font::GLYPHS;

/// Pixels from the start of one character to the next.
pub const ADVANCE: usize = 6;

/// Rows of a glyph. Drawn on baseline `y`, a glyph covers rows `y - 11` to
/// `y + 1`.
pub const HEIGHT: usize = 13;

/// Rows of a glyph above the baseline row `y`.
pub const ASCENT: usize = 11;

/// The glyph of `c`: printable ASCII, or the font's default glyph (a dotted
/// box) for anything else.
fn glyph(c: char) -> &'static [u8; HEIGHT] {
    match c {
        ' '..='~' => &GLYPHS[c as usize - 0x1f],
        _ => &GLYPHS[0],
    }
}

/// The width of `text` in pixels, at scale 1.
pub fn width(text: &str) -> usize {
    text.chars().count() * ADVANCE
}

impl Canvas {
    /// Draw `text` in `colour`, starting at pixel `x` on the baseline `y`
    /// (`XDrawString`). Each pixel of the font is `scale` x `scale` canvas
    /// pixels (at least 1), for HiDPI screens. What falls off the canvas is
    /// clipped.
    pub fn draw_text(&mut self, x: i64, y: i64, text: &str, colour: Rgb, scale: usize) {
        // Far enough off any canvas either way, and small enough that the
        // offsets below can't overflow (a label projected to infinity).
        const FAR: i64 = 1 << 40;
        let (x, y) = (x.clamp(-FAR, FAR), y.clamp(-FAR, FAR));
        let s = scale.clamp(1, 1 << 8) as i64;
        let top = y - ASCENT as i64 * s;
        for (i, c) in text.chars().enumerate() {
            let left = x + (i * ADVANCE) as i64 * s;
            for (row, bits) in (0..).zip(glyph(c)) {
                for col in 0..ADVANCE as i64 {
                    if bits & (0x80 >> col) == 0 {
                        continue;
                    }
                    for dy in 0..s {
                        for dx in 0..s {
                            self.put(left + col * s + dx, top + row * s + dy, colour);
                        }
                    }
                }
            }
        }
    }

    /// Fill the rectangle of `width` x `height` pixels whose top left is
    /// `(x, y)`; what falls off the canvas is clipped.
    pub fn fill_rect(&mut self, x: i64, y: i64, width: i64, height: i64, colour: Rgb) {
        let clip = |start: i64, len: i64, size: usize| {
            let end = start.saturating_add(len.max(0)).clamp(0, size as i64);
            (start.clamp(0, size as i64) as usize, end as usize)
        };
        let (x0, x1) = clip(x, width, self.width());
        let (y0, y1) = clip(y, height, self.height());
        for row in y0..y1 {
            for col in x0..x1 {
                self.put(col as i64, row as i64, colour);
            }
        }
    }

    /// Stroke a circle of `radius` about `centre`, `width` pixels wide: every
    /// pixel whose coordinates lie within `width / 2` of the circle. At width 1
    /// these are exactly the pixels of the X server's `XDrawArc` of a full
    /// circle with line width 1.
    pub fn draw_circle(&mut self, centre: [f64; 2], radius: f64, width: f64, colour: Rgb) {
        let (inner, outer) = (radius - width / 2.0, radius + width / 2.0);
        if !(outer >= 0.0 && outer.is_finite() && centre.iter().all(|c| c.is_finite())) {
            return;
        }
        let (inner2, outer2) = (inner.max(0.0).powi(2), outer * outer);
        let span = |c: f64, len: usize| {
            let lo = (c - outer).floor().max(0.0);
            let hi = (c + outer).ceil().min(len as f64 - 1.0);
            (lo as i64, hi as i64)
        };
        let (x0, x1) = span(centre[0], self.width());
        let (y0, y1) = span(centre[1], self.height());
        for y in y0..=y1 {
            let dy = y as f64 - centre[1];
            for x in x0..=x1 {
                let dx = x as f64 - centre[0];
                let d2 = dx * dx + dy * dy;
                if d2 >= inner2 && d2 <= outer2 {
                    self.put(x, y, colour);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::named::{BLACK, WHITE};

    /// The canvas as rows of `#` and `.`.
    fn picture(canvas: &Canvas) -> Vec<String> {
        canvas
            .color()
            .chunks(canvas.width())
            .map(|row| {
                row.iter()
                    .map(|&c| if c == BLACK { '.' } else { '#' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_glyph_sits_on_its_baseline() {
        let mut canvas = Canvas::new(8, 14);
        canvas.draw_text(1, 11, "A", WHITE, 1);
        // Baseline 11: the glyph spans rows 0 to 12, and A ends just above it.
        let expected = [
            "........", "........", "...#....", "..#.#...", ".#...#..", ".#...#..", ".#...#..",
            ".#####..", ".#...#..", ".#...#..", ".#...#..", "........", "........", "........",
        ];
        assert_eq!(picture(&canvas), expected);
    }

    #[test]
    fn descenders_go_below_the_baseline() {
        // Baseline 11: rows 11 and 12 are the font's descent.
        let mut canvas = Canvas::new(12, 13);
        canvas.draw_text(0, ASCENT as i64, "pA", WHITE, 1);
        let rows = picture(&canvas);
        assert_eq!(rows[11], "#...........", "{rows:#?}");
        assert_eq!(rows[12], "#...........", "{rows:#?}");
    }

    #[test]
    fn characters_advance_six_pixels_and_others_draw_a_box() {
        assert_eq!(width("DGraphX"), 42);
        assert_eq!(width("é"), 6);
        let mut a = Canvas::new(20, 13);
        a.draw_text(0, 11, "\u{1}é", WHITE, 1);
        let rows = picture(&a);
        assert_eq!(rows[2], "#.#.#.#.#.#.........", "two dotted boxes");
    }

    #[test]
    fn scaled_text_is_blocky() {
        let mut one = Canvas::new(6, 13);
        one.draw_text(0, 11, "x", WHITE, 1);
        let mut two = Canvas::new(12, 26);
        two.draw_text(0, 22, "x", WHITE, 2);
        for y in 0..26 {
            for x in 0..12 {
                let small = one.color()[(y / 2) * 6 + x / 2];
                assert_eq!(two.color()[y * 12 + x], small, "({x}, {y})");
            }
        }
    }

    #[test]
    fn text_off_the_canvas_is_clipped() {
        let mut canvas = Canvas::new(10, 10);
        // Wholly off the canvas, however far: nothing.
        canvas.draw_text(8, 100, "W", WHITE, 3);
        canvas.draw_text(-100, 5, "W", WHITE, 1);
        canvas.draw_text(i64::MAX, i64::MIN, "WW", WHITE, usize::MAX);
        canvas.draw_text(i64::MIN, i64::MAX, "WW", WHITE, 1);
        assert!(!canvas.color().contains(&WHITE));
        // Partly on it: the part that is.
        canvas.draw_text(-3, 5, "WWW", WHITE, 1);
        assert!(canvas.color().contains(&WHITE));
    }

    #[test]
    fn rectangles_clip() {
        let mut canvas = Canvas::new(6, 4);
        canvas.fill_rect(4, -1, 5, 3, WHITE);
        canvas.fill_rect(1, 3, 2, 1, WHITE);
        canvas.fill_rect(0, 0, -3, 9, WHITE);
        canvas.fill_rect(i64::MAX, i64::MIN, i64::MAX, i64::MAX, WHITE);
        canvas.fill_rect(i64::MIN, 0, i64::MAX, 1, WHITE);
        assert_eq!(picture(&canvas), ["....##", "....##", "......", ".##..."]);
    }

    #[test]
    fn a_thin_circle_is_one_pixel_wide() {
        let mut canvas = Canvas::new(11, 11);
        canvas.draw_circle([5.0, 5.0], 4.0, 1.0, WHITE);
        // Pixels 3.5 to 4.5 from the centre: (3, 1) is 4.47 away, (2, 2) 4.24.
        let expected = [
            "...........",
            "...#####...",
            "..##...##..",
            ".##.....##.",
            ".#.......#.",
            ".#.......#.",
            ".#.......#.",
            ".##.....##.",
            "..##...##..",
            "...#####...",
            "...........",
        ];
        assert_eq!(picture(&canvas), expected);
    }

    #[test]
    fn circles_clip_and_skip_nonsense() {
        let mut canvas = Canvas::new(10, 10);
        canvas.draw_circle([0.0, 0.0], 6.0, 2.0, WHITE);
        let lit = canvas.color().iter().filter(|&&c| c == WHITE).count();
        assert!(lit > 0);
        canvas.draw_circle([f64::NAN, 1.0], 3.0, 1.0, BLACK);
        canvas.draw_circle([5.0, 5.0], -3.0, 1.0, BLACK);
        canvas.draw_circle([1e300, 5.0], 3.0, 1.0, BLACK);
        canvas.draw_circle([5.0, 5.0], f64::INFINITY, 1.0, BLACK);
        assert_eq!(canvas.color().iter().filter(|&&c| c == WHITE).count(), lit);
    }
}
