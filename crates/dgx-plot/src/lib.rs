//! Tessellation for each DGraphX plot type. Pure: no window and no renderer
//! state, so it runs headless in tests.
//!
//! A plot samples its functions once per geometry epoch (the cache C keeps
//! in statics), then emits world-space [`Triangle`]s and [`Segment`]s for the
//! current camera into a [`Sink`]: [`Geometry`] keeps them, [`Projector`]
//! turns them into draw-list commands. The output matches the C version's
//! dumped geometry exactly (`tests/golden_surface.rs`, `tests/golden_tube.rs`).
//!
//! Ported so far: [`Surface`], 3D variant 1, with the [`overlay`]s it draws,
//! and [`Tube`], 3D variant 2. To come (Phase 4 in `docs/STEPS.md`), with the
//! C functions:
//!
//! | Plot | C | Notes |
//! |---|---|---|
//! | parametric surface on [-π, π]² | `ParametricGraph3D` (`pgv`) | variant 3 |
//! | polyhedron from `data.txt` | `DrawPolytope` | variant 4 |
//! | solver grids | `DrawLinear3D` | variants 5-7 |
//! | 2D graphs | `DrawGraph2D`, `DrawParametric2D` | 2D mode |

pub mod eye;
pub mod overlay;
pub mod scene;
pub mod surface;
pub mod tube;

pub use eye::Eye;
pub use scene::{Geometry, Projector, Segment, Sink, Triangle};
pub use surface::{Style, Surface};
pub use tube::Tube;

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
