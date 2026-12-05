//! The title screens, variant 0 in either mode, as C draws them
//! (`DrawWindow`): the name in magenta, nine circles and four lines of help
//! in light green, on black, at fixed places from the top left whatever the
//! window's size.
//!
//! The help is C's, word for word, except the last line: `i` opens the
//! [`editor`](crate::editor) in the window, where C asks in the terminal. C
//! asks for Helvetica, 16 px for the name and the first line and 12 px for
//! the rest, and falls back to `fixed` where the X server has none, as where
//! the golden images are made. All of it is in `fixed` here
//! ([`dgx_render::text`]), so the screen matches C's golden images pixel for
//! pixel, but for that line.

use dgx_render::palette::named::{BLACK, LIGHT_GREEN, MAGENTA, RED};
use dgx_render::{Canvas, Rgb, text};

use crate::state::Mode;

/// The name, and where its baseline starts.
const NAME: (&str, i64, i64) = ("DGraphX", 300, 169);

/// The help lines of each mode, and where their baselines start.
type Help = [(&'static str, i64, i64); 4];

const HELP_2D: Help = [
    ("This is 2D mode", 100, 500),
    (
        "' Ctrl ' -- change dimension; ' 1 ' -- draw interpolation with Hermite polynomial; \
         ' 2 ' -- draw interpolation with spline",
        100,
        550,
    ),
    (
        "' 3 ' -- draw graph; ' 4 ' -- draw parametric curve (x(t), y(t))",
        100,
        575,
    ),
    (EDIT_LINE, 100, EDIT_BASELINE),
];

const HELP_3D: Help = [
    ("This is 3D mode", 100, 500),
    (
        "' Ctrl ' -- change dimension; ' 1 ' -- draw 3D graph z(x,y); \
         ' 2 ' -- draw 3D parametric curve (x(t), y(t), z(t))",
        100,
        550,
    ),
    (
        "' 3 ' -- draw 3D parametric surface (x(t,s), y(t,s), z(t,s)); \
         ' 4 ' -- draw polytope (from data.txt)",
        100,
        575,
    ),
    (EDIT_LINE, 100, EDIT_BASELINE),
];

/// The help line on `i`, in both modes (C: "' i ' -- enter new function
/// expression in terminal").
const EDIT_LINE: &str = "' i ' -- edit a function expression (Enter applies, Esc cancels)";

/// The baseline of the help line on `i`: the one line that differs from C's
/// title screens.
pub const EDIT_BASELINE: i64 = 600;

/// The circles, as the boxes C draws them in: left, top, and diameter
/// (`DrawArc(193 + 3i, 170, d, d, 0, 360*64)` with `d = 50 + i(20 + 2i)`).
fn circles() -> impl Iterator<Item = (i64, i64, i64)> {
    (0..9).map(|i| (193 + 3 * i, 170, 50 + i * (20 + 2 * i)))
}

/// Draw the title screen of `mode`. At scale factor `scale` the places and
/// sizes are in logical pixels: the text is [`crate::text_scale`] times as
/// big, and the circles are `scale` pixels wide.
pub fn draw(mode: Mode, scale: f64, canvas: &mut Canvas) {
    canvas.clear(BLACK);
    let text = crate::text_scale(scale);
    let at = |v: i64| (v as f64 * scale).round() as i64;
    // The centre of logical pixel `v`, in physical pixels: the middle of the
    // block of pixels the text draws for it.
    let centre_of = |v: f64| v * scale + (scale - 1.0) / 2.0;
    let (name, x, y) = NAME;
    canvas.draw_text(at(x), at(y), name, MAGENTA, text);
    // X strokes the arc of a d x d box at `x` about `x + d/2`, radius `d/2`.
    for (left, top, d) in circles() {
        let r = d as f64 / 2.0;
        let centre = [centre_of(left as f64 + r), centre_of(top as f64 + r)];
        canvas.draw_circle(centre, r * scale, scale, LIGHT_GREEN);
    }
    let help = match mode {
        Mode::TwoD => &HELP_2D,
        Mode::ThreeD => &HELP_3D,
    };
    for &(line, x, y) in help {
        canvas.draw_text(at(x), at(y), line, LIGHT_GREEN, text);
    }
}

/// Write `notice` in red in a bar across the bottom of a title screen drawn
/// at scale factor `scale` ([`draw_bar`]): why the polyhedron is not shown,
/// which C prints in the terminal. The editor, when open, goes over it.
pub fn draw_notice(notice: &str, scale: f64, canvas: &mut Canvas) {
    draw_bar(notice, RED, scale, canvas);
}

/// Write `message` in `colour` in a bar across the bottom of a frame drawn
/// at scale factor `scale`, as the editor shows its errors, in as many
/// lines as it takes.
pub fn draw_bar(message: &str, colour: Rgb, scale: f64, canvas: &mut Canvas) {
    use crate::editor::{BACKGROUND, LINE, PAD};
    let size = crate::text_scale(scale);
    let s = size as i64;
    let (width, height) = (canvas.width() as i64, canvas.height() as i64);
    let advance = (text::ADVANCE * size) as i64;
    let columns = ((width - 2 * PAD * s) / advance).max(1) as usize;
    let lines = wrap(message, columns);
    let n = lines.len() as i64;
    let top = height - (PAD + n * (LINE + PAD)) * s;
    canvas.fill_rect(0, top, width, height - top, BACKGROUND);
    for (i, line) in (0..).zip(&lines) {
        let baseline = top + (PAD + i * (LINE + PAD) + text::ASCENT as i64) * s;
        canvas.draw_text(PAD * s, baseline, line, colour, size);
    }
}

/// `text` in lines of at most `columns` characters, broken at spaces, and
/// within words longer than a line.
fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let mut word: Vec<char> = word.chars().collect();
        let len = line.chars().count();
        if len > 0 && len + 1 + word.len() > columns {
            lines.push(std::mem::take(&mut line));
        } else if len > 0 {
            line.push(' ');
        }
        while line.chars().count() + word.len() > columns {
            let room = columns - line.chars().count();
            line.extend(word.drain(..room));
            lines.push(std::mem::take(&mut line));
        }
        line.extend(word);
    }
    lines.push(line);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(canvas: &Canvas) -> usize {
        canvas.color().iter().filter(|&&c| c != BLACK).count()
    }

    #[test]
    fn the_modes_differ_only_in_their_help() {
        let mut two = Canvas::new(800, 700);
        let mut three = Canvas::new(800, 700);
        draw(Mode::TwoD, 1.0, &mut two);
        draw(Mode::ThreeD, 1.0, &mut three);
        let width = 800;
        let differ: Vec<usize> = (0..800 * 700)
            .filter(|&i| two.color()[i] != three.color()[i])
            .map(|i| i / width)
            .collect();
        assert!(!differ.is_empty());
        // Only rows of the help lines (baselines 500 to 600).
        assert!(
            differ.iter().all(|&row| (489..=601).contains(&row)),
            "{differ:?}"
        );
    }

    #[test]
    fn the_name_is_magenta_over_the_circles() {
        let mut canvas = Canvas::new(800, 700);
        draw(Mode::ThreeD, 1.0, &mut canvas);
        // "DGraphX" spans x 300 to 341, rows 158 to 170.
        let name = (158..=170)
            .flat_map(|y| (300..342).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.color()[y * 800 + x] == MAGENTA)
            .count();
        assert!(name > 50, "{name} magenta pixels");
        assert_eq!(
            canvas.color()[170 * 800 + 218],
            LIGHT_GREEN,
            "top of the first circle"
        );
    }

    #[test]
    fn at_scale_2_everything_is_twice_as_big() {
        let mut one = Canvas::new(800, 700);
        let mut two = Canvas::new(1600, 1400);
        draw(Mode::ThreeD, 1.0, &mut one);
        draw(Mode::ThreeD, 2.0, &mut two);
        // Text is exactly four times the pixels; rings about four times.
        let ratio = lit(&two) as f64 / lit(&one) as f64;
        assert!((3.8..4.2).contains(&ratio), "{ratio}");
        // The name's pixels, block for block.
        for y in 158..=170 {
            for x in 300..342 {
                if one.color()[y * 800 + x] == MAGENTA {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let p = (2 * y + dy) * 1600 + 2 * x + dx;
                        assert_eq!(two.color()[p], MAGENTA, "({x}, {y})");
                    }
                }
            }
        }
    }

    #[test]
    fn a_notice_goes_in_a_bar_at_the_bottom() {
        use crate::editor::{BACKGROUND, HEIGHT, LINE, PAD};
        for (width, height) in [(800, 700), (640, 480)] {
            let mut plain = Canvas::new(width, height);
            let mut noted = Canvas::new(width, height);
            draw(Mode::ThreeD, 1.0, &mut plain);
            draw(Mode::ThreeD, 1.0, &mut noted);
            draw_notice("data.txt not found", 1.0, &mut noted);
            let bar = height - (2 * PAD + LINE) as usize;
            let rows: Vec<usize> = (0..width * height)
                .filter(|&i| plain.color()[i] != noted.color()[i])
                .map(|i| i / width)
                .collect();
            assert!(rows.iter().all(|&y| y >= bar), "{width}x{height}");
            let colours = |c| {
                noted.color()[bar * width..]
                    .iter()
                    .filter(|&&p| p == c)
                    .count()
            };
            assert!(colours(RED) > 50 && colours(BACKGROUND) > width * 10);
        }
        // A long notice takes more lines: two are as high as the editor.
        let mut canvas = Canvas::new(320, 200);
        draw_notice(&"word ".repeat(20), 1.0, &mut canvas);
        let first = canvas
            .color()
            .iter()
            .position(|&c| c == BACKGROUND)
            .unwrap()
            / 320;
        assert_eq!(first, 200 - HEIGHT as usize);
    }

    #[test]
    fn a_bar_takes_its_colour() {
        let mut red = Canvas::new(400, 300);
        let mut green = Canvas::new(400, 300);
        draw_notice("saved /tmp/dgraphx-0001.png", 1.0, &mut red);
        draw_bar("saved /tmp/dgraphx-0001.png", LIGHT_GREEN, 1.0, &mut green);
        let count = |canvas: &Canvas, c| canvas.color().iter().filter(|&&p| p == c).count();
        assert_eq!(count(&green, LIGHT_GREEN), count(&red, RED));
        assert_eq!(count(&green, RED), 0);
        assert!(count(&green, LIGHT_GREEN) > 50);
    }

    #[test]
    fn long_notices_wrap_at_spaces_and_in_long_words() {
        assert_eq!(wrap("data.txt not found", 40), ["data.txt not found"]);
        assert_eq!(wrap("bad a.txt: line 3", 10), ["bad a.txt:", "line 3"]);
        assert_eq!(
            wrap("bad /a/very/long/path.txt: line 3", 10),
            ["bad", "/a/very/lo", "ng/path.tx", "t: line 3"]
        );
        assert_eq!(wrap("", 10), [""]);
    }

    #[test]
    fn a_small_window_shows_part_of_it() {
        let mut canvas = Canvas::new(320, 200);
        draw(Mode::TwoD, 1.0, &mut canvas);
        assert!(lit(&canvas) > 0);
    }
}
