//! Tessellation for each DGraphX plot type. Pure: no window and no renderer
//! state, so it runs headless in tests.
//!
//! A plot samples its functions once per geometry epoch (the cache C keeps
//! in statics), then emits world-space [`Triangle`]s and [`Segment`]s for the
//! current camera into a [`Sink`]: [`Geometry`] keeps them, [`Projector`]
//! turns them into draw-list commands. The output matches the C version's
//! dumped geometry exactly (`tests/golden_surface.rs`, `tests/golden_tube.rs`,
//! `tests/golden_parametric.rs`, `tests/golden_polytope.rs`).
//!
//! Ported so far: [`Surface`], 3D variant 1, with the [`overlay`]s it draws,
//! [`Tube`], 3D variant 2, [`ParametricSurface`], 3D variant 3, and
//! [`Polytope`], 3D variant 4, with the `data.txt` reader
//! ([`polytope::parse`]). To come (Phase 4 in `docs/STEPS.md`), with the C
//! functions:
//!
//! | Plot | C | Notes |
//! |---|---|---|
//! | solver grids | `DrawLinear3D` | variants 5-7 |
//! | 2D graphs | `DrawGraph2D`, `DrawParametric2D` | 2D mode |

pub mod eye;
pub mod overlay;
pub mod parametric;
pub mod polytope;
pub mod scene;
pub mod surface;
pub mod tube;

pub use eye::Eye;
pub use parametric::ParametricSurface;
pub use polytope::Polytope;
pub use scene::{Geometry, Projector, Segment, Sink, Triangle};
pub use surface::{Style, Surface};
pub use tube::Tube;

/// The largest and smallest of `values`, compared as C compares them
/// (`nearY`, `farY`): from the first, skipping NaNs unless the first is
/// NaN. Without a usable range (a NaN first, all equal) it is `(5, -5)`.
/// The plots place the camera from their extent in y.
pub(crate) fn extent(values: impl IntoIterator<Item = f64>) -> (f64, f64) {
    let mut values = values.into_iter();
    let Some(first) = values.next() else {
        return (5.0, -5.0);
    };
    let (mut near, mut far) = (first, first);
    for v in values {
        if v > near {
            near = v;
        }
        if v < far {
            far = v;
        }
    }
    if near > far { (near, far) } else { (5.0, -5.0) }
}

/// How finely to tessellate a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// While the user interacts: every second grid sample (stride 2 in C).
    Coarse,
    /// When input has stopped.
    #[default]
    Full,
}

impl Quality {
    /// Use every `stride()`-th grid sample.
    pub fn stride(self) -> usize {
        match self {
            Quality::Coarse => 2,
            Quality::Full => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarse_skips_every_other_sample() {
        assert_eq!(Quality::Coarse.stride(), 2);
        assert_eq!(Quality::Full.stride(), 1);
        assert_eq!(Quality::default(), Quality::Full);
    }
}
