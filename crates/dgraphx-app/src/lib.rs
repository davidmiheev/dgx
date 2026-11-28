//! The DGraphX application: state, commands and rendering of a frame.
//!
//! The window shell (Phase 3 in `docs/STEPS.md`) will map input to
//! [`state::Command`]s, call [`state::update`] and present what [`render`]
//! draws. Library crates never depend on windowing crates; only this one will.

pub mod state;

use dgraphx_plot::Quality;
use dgraphx_render::{Canvas, Rgb, rgb};
use state::AppState;

/// Placeholder background until the C colours are ported.
pub const BACKGROUND: Rgb = rgb(0, 0, 0);

/// Draw `state` into `canvas` at `quality`.
///
/// Scaffold: only clears the canvas. Plots arrive with Phases 3 and 4.
pub fn render(_state: &AppState, _quality: Quality, canvas: &mut Canvas) {
    canvas.clear(BACKGROUND);
}
