//! The DGraphX application: state, commands, rendering of a frame, and the
//! window.
//!
//! The window (`window`, behind the default `window` feature) maps input to
//! [`state::Command`]s ([`keymap`] for keys, [`mouse`] for the mouse), calls
//! [`state::update`] and presents what a [`Renderer`] draws: the plot, the
//! [`title`] screens, and the expression [`editor`] over them. [`script`] plays
//! the C version's scene scripts through the same maps, and [`export`] saves
//! the frame on screen to a file. [`options`] and
//! [`config`] check the start options `dgraphx` takes from its flags and its
//! config file. Library crates never depend on windowing crates; only this
//! one does.

pub mod config;
pub mod editor;
pub mod export;
pub mod keymap;
pub mod mouse;
pub mod options;
pub mod pacing;
pub mod plane;
pub mod script;
pub mod solve;
pub mod state;
pub mod title;
#[cfg(feature = "window")]
pub mod window;

use dgx_expr::Slot;
use dgx_math::solvers::Grid;
use dgx_plot::overlay::AXIS_LABELS;
use dgx_plot::{
    Eye, GridSurface, ParametricSurface, Polytope, Projector, Quality, Style, Surface, Tube,
    parametric, tube,
};
use dgx_render::palette::{self, Spec, named};
use dgx_render::{Canvas, DrawList, PALETTE_LEN, Projection, Rgb, Shading, Viewport};
use state::{AppState, Mode};

/// Background of 3D frames (`FB_Begin(BLACK)` in C).
pub const BACKGROUND: Rgb = named::BLACK;

/// Scene units per logical pixel in 3D (`INIT_SCALE` in C).
pub const UNITS_PER_PX: f64 = 0.01;

/// Domain of 3D variant 1: `[-5, 5]²`.
const SURFACE_DOMAIN: (f64, f64) = (-5.0, 5.0);

/// The 2D interpolation segment `[a, b]` unless another is given (`a`, `b`
/// in C's `main`; [`state::AppState::segment`]).
pub const SEGMENT: (f64, f64) = (-5.0, 5.0);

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
/// plots, per geometry epoch, and the palette.
#[derive(Debug, Default)]
pub struct Renderer {
    palette: palette::Cache,
    surface: Option<(u64, Surface)>,
    tube: Option<(u64, Tube)>,
    parametric: Option<(u64, ParametricSurface)>,
    polytope: Option<(u64, Polytope)>,
    grid: Option<(u64, GridSurface)>,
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
    /// The title screens (variant 0), with the [`notice`](AppState::notice)
    /// if any; 2D mode ([`plane`]); and 3D mode, the solver grids (variants
    /// 5 to 7) with C's lines at the top left. A hidden 3D plot
    /// (`Backspace`) is a blank frame, but for the solver's lines. The
    /// expression editor, while open, goes over the bottom of the frame.
    pub fn render(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        match (state.mode, state.variant) {
            (mode, 0) => {
                title::draw(mode, scale, canvas);
                if let Some(notice) = &state.notice {
                    title::draw_notice(notice, scale, canvas);
                }
            }
            (Mode::TwoD, 1..=5) => plane::draw(state, scale, &mut self.palette, canvas),
            (Mode::ThreeD, 1) if state.flags.plot => self.surface(state, quality, scale, canvas),
            (Mode::ThreeD, 2) if state.flags.plot => self.tube(state, quality, scale, canvas),
            (Mode::ThreeD, 3) if state.flags.plot => self.parametric(state, quality, scale, canvas),
            (Mode::ThreeD, 4) if state.flags.plot => self.polytope(state, quality, scale, canvas),
            (Mode::ThreeD, 5..=7) if state.flags.plot => self.grid(state, quality, scale, canvas),
            _ => canvas.clear(BACKGROUND),
        }
        if state.mode == Mode::ThreeD {
            // Over the plot, or where it would be.
            let text = text_scale(scale);
            let at = |v: i64| (v as f64 * scale).round() as i64;
            for (line, y) in solve::labels(state).iter().zip((20..).step_by(20)) {
                canvas.draw_text(at(20), at(y), line, named::LIGHT_GREEN, text);
            }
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
        // SetShadingColor(GREEN), then pallette(BLUE, GREEN, key_8, 64).
        let spec = Spec {
            mode: if state.flags.lit {
                palette::Mode::Lit
            } else {
                palette::Mode::Ramp
            },
            first: named::BLUE,
            second: named::GREEN,
            shading: named::GREEN,
            rows: 64,
        };
        let style = style(state, quality);
        let palette = self.palette.get(&spec);
        frame(
            state,
            palette,
            scale,
            canvas,
            state.flags.axes,
            |eye, projector| {
                surface.draw(&style, eye, palette, projector);
            },
        );
    }

    /// 3D variant 2: a tube along `(cx, cy, cz)(t)`, `t` in `[0, 10π]`
    /// (`ParametricCurve3D(curvefun, 0, 10 PI, ...)`).
    fn tube(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        let epoch = state.epoch;
        if self.tube.as_ref().is_none_or(|(e, _)| *e != epoch) {
            let curve = [Slot::Cx, Slot::Cy, Slot::Cz].map(|slot| state.exprs.get(slot));
            let tube = Tube::sample(|k, t| curve[k].eval(&[t]), tube::RANGE);
            self.tube = Some((epoch, tube));
        }
        let Some((_, tube)) = &self.tube else {
            unreachable!("sampled above")
        };
        // SetShadingColor(BLUE), then pallette(BLUE, BLACK, 1, 64): always lit.
        let spec = Spec {
            mode: palette::Mode::Lit,
            first: named::BLUE,
            second: named::BLACK,
            shading: named::BLUE,
            rows: 64,
        };
        let style = style(state, quality);
        let palette = self.palette.get(&spec);
        frame(
            state,
            palette,
            scale,
            canvas,
            state.flags.axes,
            |eye, projector| {
                tube.draw(&style, eye, palette, projector);
            },
        );
    }

    /// 3D variant 3: the surface `(px, py, pz)(t, s)` over `[-π, π]²`
    /// (`ParametricGraph3D(parfun, RED, BLUE, -PI, PI, -PI, PI, ...)`).
    fn parametric(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        let epoch = state.epoch;
        if self.parametric.as_ref().is_none_or(|(e, _)| *e != epoch) {
            let f = [Slot::Px, Slot::Py, Slot::Pz].map(|slot| state.exprs.get(slot));
            let range = parametric::RANGE;
            let surface = ParametricSurface::sample(|k, t, s| f[k].eval(&[t, s]), range, range);
            self.parametric = Some((epoch, surface));
        }
        let Some((_, surface)) = &self.parametric else {
            unreachable!("sampled above")
        };
        // SetShadingColor(MAGENTA), then pallette(RED, BLUE, key_8, 64).
        let spec = Spec {
            mode: if state.flags.lit {
                palette::Mode::Lit
            } else {
                palette::Mode::Ramp
            },
            first: named::RED,
            second: named::BLUE,
            shading: named::MAGENTA,
            rows: 64,
        };
        let style = style(state, quality);
        let palette = self.palette.get(&spec);
        frame(
            state,
            palette,
            scale,
            canvas,
            state.flags.axes,
            |eye, projector| {
                surface.draw(&style, eye, palette, projector);
            },
        );
    }

    /// 3D variant 4: the polyhedron read from the data file
    /// (`DrawPolytope(faces, nFaces)`). It has no axes, and `L` does not
    /// change it.
    fn polytope(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        let epoch = state.epoch;
        if self.polytope.as_ref().is_none_or(|(e, _)| *e != epoch) {
            self.polytope = Some((epoch, Polytope::new(&state.faces)));
        }
        let Some((_, polytope)) = &self.polytope else {
            unreachable!("built above")
        };
        // SetShadingColor(BLUE), then pallette(RED, BLUE, 1, 64): always lit.
        let spec = Spec {
            mode: palette::Mode::Lit,
            first: named::RED,
            second: named::BLUE,
            shading: named::BLUE,
            rows: 64,
        };
        let style = style(state, quality);
        let palette = self.palette.get(&spec);
        frame(state, palette, scale, canvas, false, |eye, projector| {
            polytope.draw(&style, eye, palette, projector);
        });
    }

    /// 3D variants 5 to 7: the exact solution, or what the solver left, on
    /// the `ngrid` x `ngrid` grid (`DrawLinear3D(fval, ngrid, BLUE, ...)`).
    /// Blank while a solver has no result.
    fn grid(&mut self, state: &AppState, quality: Quality, scale: f64, canvas: &mut Canvas) {
        let epoch = state.epoch;
        if self.grid.as_ref().is_none_or(|(e, _)| *e != epoch) {
            let surface = match (state.variant, &state.solve) {
                (5, _) => {
                    let exact = Grid::exact(state.ngrid);
                    Some(GridSurface::new(exact.values(), exact.n()))
                }
                (_, Some(solve)) => Some(GridSurface::new(solve.grid.values(), solve.grid.n())),
                (_, None) => None,
            };
            self.grid = surface.map(|surface| (epoch, surface));
        }
        let Some((_, surface)) = &self.grid else {
            canvas.clear(BACKGROUND);
            return;
        };
        // SetShadingColor(GREEN, BLUE or RED), then pallette(BLUE, BLACK, 1,
        // 64): always lit.
        let shading = match state.variant {
            5 => named::GREEN,
            6 => named::BLUE,
            _ => named::RED,
        };
        let spec = Spec {
            mode: palette::Mode::Lit,
            first: named::BLUE,
            second: named::BLACK,
            shading,
            rows: 64,
        };
        let style = style(state, quality);
        let palette = self.palette.get(&spec);
        frame(
            state,
            palette,
            scale,
            canvas,
            state.flags.axes,
            |eye, projector| {
                surface.draw(&style, eye, palette, projector);
            },
        );
    }
}

/// How to draw the current 3D plot.
fn style(state: &AppState, quality: Quality) -> Style {
    let flags = &state.flags;
    Style {
        lit: flags.lit,
        phong: flags.phong,
        grid: flags.grid,
        axes: flags.axes,
        quality,
    }
}

/// Render a 3D frame: what `draw` emits for the current camera, shaded with
/// `palette`, then the axis labels if `labels`.
fn frame(
    state: &AppState,
    palette: &[Rgb; PALETTE_LEN],
    scale: f64,
    canvas: &mut Canvas,
    labels: bool,
    draw: impl FnOnce(&Eye, &mut Projector),
) {
    let eye = Eye::of(&state.camera, state.light_deg);
    let viewport = Viewport::centred(canvas.width(), canvas.height(), UNITS_PER_PX / scale);
    let projection = Projection::new(&state.camera, viewport);
    let mut projector = Projector::new(projection);
    draw(&eye, &mut projector);
    let list = DrawList {
        background: BACKGROUND,
        commands: projector.into_commands(),
    };
    let shading = Shading {
        light: eye.light_f32(),
        palette: Box::new(*palette),
    };
    dgx_render::render(&list, &shading, canvas);
    if labels {
        // Over the frame, at the projected point cut to whole pixels, as C
        // stores it in an `XPoint` (`DrawAxisLabels`).
        let text = text_scale(scale);
        for (name, at) in AXIS_LABELS {
            let [x, y] = projection.point(&at);
            canvas.draw_text(x as i64, y as i64, name, named::LIGHT_GREEN, text);
        }
    }
}
