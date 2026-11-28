//! Tessellation for each DGraphX plot type, with caches keyed by a geometry
//! epoch. Pure: no window and no renderer state, so it runs headless in tests.
//!
//! To be ported (Phases 3 and 4 in `docs/STEPS.md`), with the C functions:
//!
//! | Plot | C | Notes |
//! |---|---|---|
//! | surface `z = u(x, y)` on [-5, 5]² | `DrawGraph3DX` (`gv`/`gm`) | variant 1; floor contours and iso-curves |
//! | tube along `(cx, cy, cz)(t)` | `ParametricCurve3D` (`rings`), `tubeRingAt` | variant 2; parallel transport, NaN gaps |
//! | parametric surface on [-π, π]² | `ParametricGraph3D` (`pgv`) | variant 3 |
//! | polyhedron from `data.txt` | `DrawPolytope` | variant 4 |
//! | solver grids | `DrawLinear3D` | variants 5-7 |
//! | 2D graphs | `DrawGraph2D`, `DrawParametric2D` | 2D mode |
//!
//! Tessellation output should be indexed meshes cached per epoch, not
//! triangles pushed straight into the rasterizer: camera moves then only
//! re-project, and a GPU backend could upload the same meshes (`docs/GPU.md`).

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
