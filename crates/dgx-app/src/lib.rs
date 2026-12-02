//! The DGraphX application: state, commands, rendering of a frame, and the
//! window.
//!
//! The window (`window`, behind the default `window` feature) maps input to
//! [`state::Command`]s ([`keymap`] for keys, [`mouse`] for the mouse), calls
//! [`state::update`] and presents what a [`Renderer`] draws: the plot, the
//! [`title`] screens, and the expression [`editor`] over them. [`script`] plays
//! the C version's scene scripts through the same maps. Library crates never depend on windowing crates; only
//! this one does.

pub mod editor;
pub mod keymap;
pub mod mouse;
pub mod pacing;
pub mod script;
pub mod state;
pub mod title;
#[cfg(feature = "window")]
pub mod window;

use dgx_expr::Slot;
use dgx_plot::overlay::AXIS_LABELS;
use dgx_plot::{Eye, Projector, Quality, Style, Surface};
use dgx_render::palette::{self, Spec, named};
use dgx_render::{Canvas, DrawList, Projection, Rgb, Shading, Viewport};
use state::{AppState, Mode};

/// Background of 3D frames (`FB_Begin(BLACK)` in C).
pub const BACKGROUND: Rgb = named::BLACK;

/// Scene units per logical pixel in 3D (`INIT_SCALE` in C).
pub const UNITS_PER_PX: f64 = 0.01;

/// Domain of 3D variant 1: `[-5, 5]²`.
const SURFACE_DOMAIN: (f64, f64) = (-5.0, 5.0);

/// The 2D interpolation segment `[a, b]` (`a`, `b` in C's `main`); `C` and
/// `V` zoom about its middle.
const SEGMENT: (f64, f64) = (-5.0, 5.0);

/// How many canvas pixels each pixel of the font takes at display scale
/// factor `scale`: the nearest whole number, at least 1.
pub fn text_scale(scale: f64) -> usize {
    if scale.is_finite() && scale >= 1.5 {
        scale.round() as usize
    } else {
        1
    }
}

/// Draws frames, and keeps what does not change between them: the sampled
/// surface, per geometry epoch, and the palette.
#[derive(Debug, Default)]
pub struct Renderer {
    palette: palette::Cache,
    surface: Option<(u64, Surface)>,
}

impl Renderer {
    /// A renderer with empty caches.
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw `state` into `canvas` at `quality`. `scale` is the display's
    /// scale factor: the canvas is in physical pixels, and the scene keeps its
    /// size in logical pixels.
    ///
    /// Drawn so far: the title screens (variant 0) and 3D variant 1.
    /// Everything else, and a hidden plot (`Backspace`), is a blank frame.
    /// The expression editor, while open, goes over the bottom of the frame.
    pub fn render(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        match (state.mode, state.variant) {
            (mode, 0) => title::draw(mode, scale, canvas),
            (Mode::ThreeD, 1) if state.flags.plot => self.surface(state, quality, scale, canvas),
            _ => canvas.clear(BACKGROUND),
        }
        if let Some(editor) = &state.editor {
            editor::draw(editor, scale, canvas);
        }
    }

    /// 3D variant 1: `z = u(x, y)` (`DrawGraph3DX(-5, 5, {u}, BLUE, GREEN, ...)`).
    fn surface(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        let epoch = state.epoch;
        if self.surface.as_ref().is_none_or(|(e, _)| *e != epoch) {
            let u = state.exprs.get(Slot::U);
            let (a, b) = SURFACE_DOMAIN;
            self.surface = Some((epoch, Surface::sample(|x, y| u.eval(&[x, y]), a, b)));
        }
        let Some((_, surface)) = &self.surface else {
            unreachable!("sampled above")
        };
        let flags = &state.flags;
        let style = Style {
            lit: flags.lit,
            phong: flags.phong,
            grid: flags.grid,
            axes: flags.axes,
            quality,
        };
        // SetShadingColor(GREEN), then pallette(BLUE, GREEN, key_8, 64).
        let palette = self.palette.get(&Spec {
            mode: if flags.lit {
                palette::Mode::Lit
            } else {
                palette::Mode::Ramp
            },
            first: named::BLUE,
            second: named::GREEN,
            shading: named::GREEN,
            rows: 64,
        });
        let eye = Eye::of(&state.camera, state.light_deg);
        let viewport = Viewport::centred(canvas.width(), canvas.height(), UNITS_PER_PX / scale);
        let projection = Projection::new(&state.camera, viewport);
        let mut projector = Projector::new(projection);
        surface.draw(&style, &eye, palette, &mut projector);
        let list = DrawList {
            background: BACKGROUND,
            commands: projector.into_commands(),
        };
        let shading = Shading {
            light: eye.light_f32(),
            palette: Box::new(*palette),
        };
        dgx_render::render(&list, &shading, canvas);
        if flags.axes {
            // Over the frame, at the projected point cut to whole pixels, as
            // C stores it in an `XPoint` (`DrawAxisLabels`).
            let text = text_scale(scale);
            for (name, at) in AXIS_LABELS {
                let [x, y] = projection.point(&at);
                canvas.draw_text(x as i64, y as i64, name, named::LIGHT_GREEN, text);
            }
        }
    }
}
