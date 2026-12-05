//! The expression editor (step 3.8): `i` opens a one-line field at the bottom
//! of the window, holding the expression the screen shows. Enter compiles it.
//! If it compiles, it replaces the expression and the field closes. If not,
//! the field stays open with the error marked, and the plot keeps the
//! previous expression. Esc closes the field and changes nothing. Up and Down
//! go through the other expressions and `iters`, the solvers' sweep cap.
//!
//! The C version asks in the terminal instead (`XK_i` in `DGraphX.c`): for a
//! name, then the new text, while the window stops responding. A rejected
//! expression only prints a message there. What it accepts is the same, and
//! blank text changes nothing, as in C. Unlike C, `iters` must be a whole
//! number: C's `atoi` takes `12abc` as 12.

use dgx_expr::{MAX_SOURCE_LEN, ParseError, Slot};
use dgx_render::palette::named::{DARK_GRAY, LIGHT_GREEN, RED, WHITE};
use dgx_render::{Canvas, Rgb, rgb, text};

use crate::keymap::Key;
use crate::state::{AppState, Mode, Redraw};

/// Height of the field, in logical pixels: two lines of text with padding.
pub const HEIGHT: i64 = 3 * PAD + 2 * LINE;

/// Padding around and between the lines, in logical pixels (also of the
/// title screen's notice).
pub(crate) const PAD: i64 = 4;

/// A line of text, in logical pixels.
pub(crate) const LINE: i64 = text::HEIGHT as i64;

/// The field's background (also of the title screen's notice).
pub(crate) const BACKGROUND: Rgb = rgb(32, 32, 32);

/// The second line, while there is no error to show.
const HELP: &str = "Enter: apply   Esc: cancel   Up/Down: other expressions";

/// What the field edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// An expression.
    Expr(Slot),
    /// The solvers' sweep cap (`iters`; `max_iter` in C).
    Iters,
}

impl Target {
    /// Every target, in the order C lists them. Up and Down go through them.
    pub const ALL: [Target; 11] = [
        Target::Expr(Slot::F),
        Target::Expr(Slot::U),
        Target::Expr(Slot::V),
        Target::Expr(Slot::W),
        Target::Expr(Slot::Cx),
        Target::Expr(Slot::Cy),
        Target::Expr(Slot::Cz),
        Target::Expr(Slot::Px),
        Target::Expr(Slot::Py),
        Target::Expr(Slot::Pz),
        Target::Iters,
    ];

    /// What the field opens on: the expression the screen shows, or `iters`
    /// for the iterative solvers. The title screens open on `u` (3D) and `f`
    /// (2D).
    pub fn of(mode: Mode, variant: u8) -> Target {
        match (mode, variant) {
            (Mode::ThreeD, 2) | (Mode::TwoD, 4) => Target::Expr(Slot::Cx),
            (Mode::ThreeD, 3) => Target::Expr(Slot::Px),
            (Mode::ThreeD, 6 | 7) => Target::Iters,
            (Mode::ThreeD, _) => Target::Expr(Slot::U),
            (Mode::TwoD, _) => Target::Expr(Slot::F),
        }
    }

    /// The name `--set` takes: the slot's (`u`, `cx`) or `iters`.
    pub fn name(self) -> &'static str {
        match self {
            Target::Expr(slot) => slot.name(),
            Target::Iters => "iters",
        }
    }

    /// The target called `name`.
    pub fn from_name(name: &str) -> Option<Target> {
        Self::ALL.into_iter().find(|target| target.name() == name)
    }

    /// The name before the text: `u(x, y)`, `cx(t)`, `iters`.
    pub fn label(self) -> String {
        match self {
            Target::Expr(slot) => format!("{}({})", slot.name(), slot.vars().join(", ")),
            Target::Iters => "iters".to_owned(),
        }
    }

    /// The target `by` places on, round the list.
    fn step(self, by: isize) -> Target {
        let n = Self::ALL.len() as isize;
        let at = Self::ALL.iter().position(|&t| t == self).unwrap_or(0) as isize;
        Self::ALL[(at + by).rem_euclid(n) as usize]
    }

    /// The current value, as text.
    fn current(self, state: &AppState) -> String {
        match self {
            Target::Expr(slot) => state.exprs.source(slot).to_owned(),
            Target::Iters => state.max_iter.to_string(),
        }
    }
}

/// The open field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    /// What it edits.
    pub target: Target,
    /// The text, printable ASCII (what the expressions and the font have).
    pub text: String,
    /// Where typing goes: before the character at this index.
    pub cursor: usize,
    /// Why Enter did not take the text, until it is edited.
    pub error: Option<ParseError>,
}

impl Editor {
    /// The field on `target`, holding its current value, the cursor at the
    /// end.
    pub fn open(target: Target, state: &AppState) -> Editor {
        let text = target.current(state);
        Editor {
            target,
            cursor: text.len(),
            text,
            error: None,
        }
    }
}

/// A change to the open field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Type a character at the cursor.
    Insert(char),
    /// Move the cursor one character left.
    Left,
    /// Move the cursor one character right.
    Right,
    /// Move the cursor to the start.
    Home,
    /// Move the cursor to the end.
    End,
    /// Delete the character before the cursor.
    Backspace,
    /// Delete the character at the cursor.
    Delete,
    /// Edit the previous target instead (Up).
    Previous,
    /// Edit the next target instead (Down).
    Next,
    /// Apply the text (Enter).
    Apply,
    /// Close the field, changing nothing (Esc).
    Cancel,
}

/// The edit `key` makes while the field is open. Other keys do nothing, so
/// `q` types a `q` and `Ctrl` does not switch 2D/3D.
pub fn edit(key: Key) -> Option<Edit> {
    Some(match key {
        Key::Char(c) if is_typable(c) => Edit::Insert(c),
        Key::Left => Edit::Left,
        Key::Right => Edit::Right,
        Key::Home => Edit::Home,
        Key::End => Edit::End,
        Key::Backspace => Edit::Backspace,
        Key::Delete => Edit::Delete,
        Key::Up => Edit::Previous,
        Key::Down => Edit::Next,
        Key::Enter => Edit::Apply,
        Key::Escape => Edit::Cancel,
        _ => return None,
    })
}

/// Printable ASCII: what the expressions use and the font draws.
fn is_typable(c: char) -> bool {
    (' '..='~').contains(&c)
}

/// Apply `edit` to the open field of `state`. Changes to the field redraw
/// only it ([`Redraw::Overlay`]); a new expression or sweep cap changes the
/// geometry.
pub(crate) fn apply(state: &mut AppState, edit: Edit) -> Redraw {
    let Some(editor) = state.editor.as_mut() else {
        return Redraw::None;
    };
    let len = editor.text.len();
    let moved = |editor: &mut Editor, to: usize| {
        if to == editor.cursor {
            return Redraw::None;
        }
        editor.cursor = to;
        Redraw::Overlay
    };
    match edit {
        Edit::Insert(c) if is_typable(c) && len < MAX_SOURCE_LEN => {
            editor.text.insert(editor.cursor, c);
            editor.cursor += 1;
            editor.error = None;
            Redraw::Overlay
        }
        Edit::Insert(_) => Redraw::None,
        Edit::Left => moved(editor, editor.cursor.saturating_sub(1)),
        Edit::Right => moved(editor, (editor.cursor + 1).min(len)),
        Edit::Home => moved(editor, 0),
        Edit::End => moved(editor, len),
        Edit::Backspace if editor.cursor > 0 => {
            editor.cursor -= 1;
            editor.text.remove(editor.cursor);
            editor.error = None;
            Redraw::Overlay
        }
        Edit::Delete if editor.cursor < len => {
            editor.text.remove(editor.cursor);
            editor.error = None;
            Redraw::Overlay
        }
        Edit::Backspace | Edit::Delete => Redraw::None,
        Edit::Previous | Edit::Next => {
            let by = if edit == Edit::Next { 1 } else { -1 };
            let target = editor.target.step(by);
            state.editor = Some(Editor::open(target, state));
            Redraw::Overlay
        }
        Edit::Cancel => {
            state.editor = None;
            Redraw::Overlay
        }
        Edit::Apply => submit(state),
    }
}

/// Enter: take the text if it is valid, or mark why not.
fn submit(state: &mut AppState) -> Redraw {
    let Some(editor) = state.editor.take() else {
        return Redraw::None;
    };
    // Blank, or what is there already: nothing to change.
    if editor.text.trim().is_empty() || editor.text == editor.target.current(state) {
        return Redraw::Overlay;
    }
    match set(state, editor.target, &editor.text) {
        Ok(()) => {
            state.epoch += 1;
            Redraw::Geometry
        }
        Err(error) => {
            state.editor = Some(Editor {
                error: Some(error),
                ..editor
            });
            Redraw::Overlay
        }
    }
}

/// A sweep cap: a whole number from 1 to C's `INT_MAX`, spaces around it
/// allowed.
/// Give `target` the value `text`, as Enter does: an expression that
/// compiles, or a whole number of sweeps above 0. On an error nothing
/// changes, and the error says where the text went wrong. Unlike Enter, it
/// does not bump the epoch.
pub fn set(state: &mut AppState, target: Target, text: &str) -> Result<(), ParseError> {
    match target {
        Target::Expr(slot) => state.exprs.set(slot, text.to_owned()),
        Target::Iters => parse_iters(text).map(|n| {
            state.max_iter = n;
            // As C: the solvers run again, and the polyhedron is read again.
            state.recompute = true;
        }),
    }
}

/// Whether [`set`] would take `text` for `target`.
pub fn check(target: Target, text: &str) -> Result<(), ParseError> {
    match target {
        Target::Expr(slot) => slot.compile(text).map(drop),
        Target::Iters => parse_iters(text).map(drop),
    }
}

fn parse_iters(text: &str) -> Result<usize, ParseError> {
    let start = text.len() - text.trim_start().len();
    let digits = text.trim();
    let fail = |position: usize, message: &str| ParseError {
        position,
        message: message.to_owned(),
    };
    if let Some(bad) = digits.find(|c: char| !c.is_ascii_digit()) {
        return Err(fail(start + bad, "expected a whole number"));
    }
    match digits.parse::<i32>() {
        Ok(n) if n > 0 => Ok(n as usize),
        Ok(_) => Err(fail(start, "expected a number above 0")),
        Err(_) => Err(fail(start, "expected a number up to 2147483647")),
    }
}

/// The first column the field shows: 0 when the text fits, otherwise a
/// multiple of half the field, so the cursor is always in view and the text
/// moves half a field at a time rather than with every key.
fn first_column(len: usize, cursor: usize, columns: usize) -> usize {
    if len < columns {
        return 0;
    }
    let page = (columns / 2).max(1);
    let least = (cursor + 1).saturating_sub(columns);
    least.div_ceil(page) * page
}

/// Draw the field over the bottom of the frame: the target and the text,
/// with the cursor underlined, then the error, in red, with its character
/// marked in red above, or a line of help. At scale factor `scale` the field
/// keeps its size in logical pixels.
pub fn draw(editor: &Editor, scale: f64, canvas: &mut Canvas) {
    let size = crate::text_scale(scale);
    let s = size as i64;
    let advance = text::ADVANCE as i64 * s;
    let (width, height) = (canvas.width() as i64, canvas.height() as i64);
    let top = height - HEIGHT * s;
    canvas.fill_rect(0, top, width, HEIGHT * s, BACKGROUND);
    let left = PAD * s;
    let baseline = top + (PAD + text::ASCENT as i64) * s;
    let label = format!("{} = ", editor.target.label());
    canvas.draw_text(left, baseline, &label, LIGHT_GREEN, size);

    let x0 = left + label.len() as i64 * advance;
    let columns = ((width - x0 - left) / advance).max(1) as usize;
    let len = editor.text.len();
    let first = first_column(len, editor.cursor, columns);
    let x = |column: usize| x0 + (column - first) as i64 * advance;
    let glyph_top = baseline - text::ASCENT as i64 * s;
    if let Some(error) = &editor.error {
        let at = error.position.min(len);
        if (first..first + columns).contains(&at) {
            canvas.fill_rect(x(at), glyph_top, advance, LINE * s, RED);
        }
    }
    let shown = &editor.text[first..(first + columns).min(len)];
    canvas.draw_text(x0, baseline, shown, WHITE, size);
    // Under the glyphs, in the padding between the lines.
    canvas.fill_rect(x(editor.cursor), baseline + 2 * s, advance - s, s, WHITE);

    let baseline = baseline + (PAD + LINE) * s;
    match &editor.error {
        Some(error) => {
            let message = format!("{} (column {})", error.message, error.position + 1);
            canvas.draw_text(left, baseline, &message, RED, size);
        }
        None => canvas.draw_text(left, baseline, HELP, DARK_GRAY, size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Command, update};
    use dgx_render::palette::named::BLACK;

    /// The state after `i` in `variant` of `mode`.
    fn editing(mode: Mode, variant: u8) -> AppState {
        let mut state = AppState::default();
        if mode == Mode::TwoD {
            update(&mut state, Command::ToggleMode);
        }
        update(&mut state, Command::SelectVariant(variant));
        assert_eq!(update(&mut state, Command::OpenEditor), Redraw::Overlay);
        state
    }

    fn type_text(state: &mut AppState, text: &str) {
        for c in text.chars() {
            update(state, Command::Edit(Edit::Insert(c)));
        }
    }

    fn field(state: &AppState) -> &Editor {
        state.editor.as_ref().expect("the field is open")
    }

    #[test]
    fn opens_on_what_the_screen_shows() {
        let cases = [
            (Mode::ThreeD, 0, "u(x, y)"),
            (Mode::ThreeD, 1, "u(x, y)"),
            (Mode::ThreeD, 2, "cx(t)"),
            (Mode::ThreeD, 3, "px(t, s)"),
            (Mode::ThreeD, 7, "iters"),
            (Mode::TwoD, 0, "f(x)"),
            (Mode::TwoD, 4, "cx(t)"),
        ];
        for (mode, variant, label) in cases {
            let state = editing(mode, variant);
            let editor = field(&state);
            assert_eq!(editor.target.label(), label);
            assert_eq!(editor.text, editor.target.current(&state));
            assert_eq!(editor.cursor, editor.text.len());
        }
        assert_eq!(field(&editing(Mode::ThreeD, 7)).text, "1000");
    }

    #[test]
    fn up_and_down_go_round_the_targets() {
        let mut state = editing(Mode::ThreeD, 1);
        type_text(&mut state, "junk");
        update(&mut state, Command::Edit(Edit::Previous));
        assert_eq!(field(&state).target, Target::Expr(Slot::F));
        assert_eq!(field(&state).text, Slot::F.default_source(), "fresh text");
        update(&mut state, Command::Edit(Edit::Previous));
        assert_eq!(field(&state).target, Target::Iters);
        update(&mut state, Command::Edit(Edit::Next));
        update(&mut state, Command::Edit(Edit::Next));
        assert_eq!(field(&state).target, Target::Expr(Slot::U));
        assert_eq!(state.exprs.source(Slot::U), Slot::U.default_source());
    }

    #[test]
    fn editing_keys() {
        let mut state = editing(Mode::ThreeD, 1);
        let edits = [
            Edit::Home,
            Edit::Delete,
            Edit::Insert('5'),
            Edit::End,
            Edit::Backspace,
            Edit::Left,
            Edit::Left,
            Edit::Insert('+'),
            Edit::Right,
        ];
        for edit in edits {
            update(&mut state, Command::Edit(edit));
        }
        let u = Slot::U.default_source();
        let expected = format!("5{}+{}", &u[1..u.len() - 3], &u[u.len() - 3..u.len() - 1]);
        assert_eq!(field(&state).text, expected);
        assert_eq!(field(&state).cursor, expected.len() - 1);
        // At the ends, nothing to do.
        update(&mut state, Command::Edit(Edit::End));
        assert_eq!(update(&mut state, Command::Edit(Edit::Right)), Redraw::None);
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Delete)),
            Redraw::None
        );
        update(&mut state, Command::Edit(Edit::Home));
        assert_eq!(update(&mut state, Command::Edit(Edit::Left)), Redraw::None);
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Backspace)),
            Redraw::None
        );
        // Not ASCII: not typed.
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Insert('é'))),
            Redraw::None
        );
    }

    #[test]
    fn a_valid_expression_replaces_the_old_one() {
        let mut state = editing(Mode::ThreeD, 1);
        update(&mut state, Command::Edit(Edit::Home));
        for _ in 0..100 {
            update(&mut state, Command::Edit(Edit::Delete));
        }
        type_text(&mut state, "x*y");
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Apply)),
            Redraw::Geometry
        );
        assert_eq!(state.editor, None);
        assert_eq!(state.exprs.source(Slot::U), "x*y");
        assert_eq!(state.exprs.get(Slot::U).eval(&[2.0, 3.0]), 6.0);
        assert_eq!(state.epoch, 1);
    }

    #[test]
    fn an_invalid_one_is_marked_and_the_old_one_kept() {
        let mut state = editing(Mode::ThreeD, 2);
        type_text(&mut state, "+cos(t");
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Apply)),
            Redraw::Overlay
        );
        let editor = field(&state);
        let len = Slot::Cx.default_source().len() + 6;
        assert_eq!(editor.error.as_ref().unwrap().position, len);
        assert_eq!(editor.text.len(), len, "the text stays for fixing");
        assert_eq!(state.exprs.source(Slot::Cx), Slot::Cx.default_source());
        assert_eq!(state.epoch, 0);
        // Editing clears the mark; fixed, it applies.
        type_text(&mut state, ")");
        assert_eq!(field(&state).error, None);
        update(&mut state, Command::Edit(Edit::Apply));
        assert_eq!(state.editor, None);
        assert!(state.exprs.source(Slot::Cx).ends_with("+cos(t)"));
    }

    #[test]
    fn blank_or_unchanged_text_changes_nothing() {
        let mut state = editing(Mode::TwoD, 3);
        let epoch = state.epoch;
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Apply)),
            Redraw::Overlay
        );
        assert_eq!((state.editor.is_none(), state.epoch), (true, epoch));
        update(&mut state, Command::OpenEditor);
        update(&mut state, Command::Edit(Edit::Home));
        for _ in 0..100 {
            update(&mut state, Command::Edit(Edit::Delete));
        }
        type_text(&mut state, "   ");
        update(&mut state, Command::Edit(Edit::Apply));
        assert_eq!((state.editor.is_none(), state.epoch), (true, epoch));
        assert_eq!(state.exprs.source(Slot::F), Slot::F.default_source());
        // Esc, after typing: the same.
        update(&mut state, Command::OpenEditor);
        type_text(&mut state, "+1");
        update(&mut state, Command::Edit(Edit::Cancel));
        assert_eq!((state.editor.is_none(), state.epoch), (true, epoch));
        assert_eq!(state.exprs.source(Slot::F), Slot::F.default_source());
    }

    #[test]
    fn iters_is_a_whole_number() {
        assert_eq!(parse_iters(" 250 "), Ok(250));
        assert_eq!(parse_iters("2147483647"), Ok(2147483647));
        let position = |text| parse_iters(text).unwrap_err().position;
        assert_eq!(position("12abc"), 2, "C's atoi took this as 12");
        assert_eq!(position("  -5"), 2);
        assert_eq!(position(" 0"), 1);
        assert_eq!(position("2147483648"), 0);
        assert_eq!(position("1.5"), 1);

        let mut state = editing(Mode::ThreeD, 6);
        update(&mut state, Command::Edit(Edit::Backspace));
        assert_eq!(
            update(&mut state, Command::Edit(Edit::Apply)),
            Redraw::Geometry,
            "the solvers run again"
        );
        assert_eq!(state.max_iter, 100);
    }

    #[test]
    fn targets_have_names_to_set_them_by() {
        for target in Target::ALL {
            assert_eq!(Target::from_name(target.name()), Some(target));
        }
        assert_eq!(Target::from_name("iters"), Some(Target::Iters));
        assert_eq!(Target::from_name("u(x, y)"), None);

        // check says what set does, and a refused value changes nothing.
        let mut state = AppState::default();
        for (target, text, ok) in [
            (Target::Expr(Slot::V), "x-y", true),
            (Target::Expr(Slot::V), "x-t", false),
            (Target::Iters, "7", true),
            (Target::Iters, "-7", false),
        ] {
            let before = state.clone();
            assert_eq!(check(target, text).is_ok(), ok, "{text}");
            assert_eq!(set(&mut state, target, text), check(target, text));
            if !ok {
                assert_eq!(state, before, "{text}");
            }
        }
        assert_eq!((state.exprs.source(Slot::V), state.max_iter), ("x-y", 7));
    }

    #[test]
    fn typing_stops_at_the_longest_source() {
        let mut state = editing(Mode::ThreeD, 1);
        type_text(&mut state, &"+x".repeat(MAX_SOURCE_LEN));
        assert_eq!(field(&state).text.len(), MAX_SOURCE_LEN);
    }

    #[test]
    fn long_text_scrolls_by_half_a_field() {
        // Fits: from the start.
        assert_eq!(first_column(9, 9, 10), 0);
        // Ten columns, pages of five: the cursor stays in view.
        for (cursor, first) in [(0, 0), (9, 0), (10, 5), (14, 5), (15, 10), (40, 35)] {
            assert_eq!(first_column(40, cursor, 10), first, "cursor {cursor}");
        }
        for columns in 1..12 {
            for cursor in 0..=30 {
                let first = first_column(30, cursor, columns);
                assert!((first..first + columns).contains(&cursor));
            }
        }
    }

    /// Rows of `canvas` that have a pixel of `colour`.
    fn rows_with(canvas: &Canvas, colour: Rgb) -> Vec<usize> {
        let width = canvas.width();
        (0..canvas.height())
            .filter(|&y| canvas.color()[y * width..(y + 1) * width].contains(&colour))
            .collect()
    }

    #[test]
    fn the_field_is_drawn_at_the_bottom() {
        let mut state = editing(Mode::ThreeD, 1);
        let mut canvas = Canvas::new(400, 300);
        canvas.clear(BLACK);
        draw(field(&state), 1.0, &mut canvas);
        let field_rows = rows_with(&canvas, BACKGROUND);
        assert_eq!(field_rows.first(), Some(&(300 - HEIGHT as usize)));
        assert_eq!(field_rows.last(), Some(&299));
        assert!(rows_with(&canvas, RED).is_empty(), "no error");
        assert!(!rows_with(&canvas, DARK_GRAY).is_empty(), "the help");

        type_text(&mut state, ")");
        update(&mut state, Command::Edit(Edit::Apply));
        canvas.clear(BLACK);
        draw(field(&state), 1.0, &mut canvas);
        let red = rows_with(&canvas, RED);
        // The marked character's cell, the first line's 13 rows from 266, and
        // the message on the second line.
        let cell: Vec<usize> = (266..279).collect();
        assert_eq!(&red[..13], &cell[..], "{red:?}");
        assert!(red.len() > 13, "{red:?}");
        assert!(
            red[13..].iter().all(|row| (283..296).contains(row)),
            "{red:?}"
        );
        assert!(rows_with(&canvas, DARK_GRAY).is_empty(), "no help");

        // At scale 2, twice the height.
        let mut big = Canvas::new(800, 600);
        draw(field(&state), 2.0, &mut big);
        assert_eq!(rows_with(&big, BACKGROUND).first(), Some(&(600 - 2 * 38)));
    }

    #[test]
    fn a_tiny_window_still_draws() {
        let state = editing(Mode::ThreeD, 1);
        for (w, h) in [(1, 1), (10, 50), (50, 10)] {
            let mut canvas = Canvas::new(w, h);
            draw(field(&state), 1.0, &mut canvas);
        }
    }
}
