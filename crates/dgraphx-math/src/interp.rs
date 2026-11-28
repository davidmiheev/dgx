//! Interpolation, to be ported from `interpolation.c`: Hermite (`interpH`) and
//! cubic spline (`interpS`) interpolation of the runtime function `f`, with
//! uniform, random insert/remove and Chebyshev node placement (the node logic
//! lives in `DrawWindowContent` in `DGraphX.c`).
//!
//! Not ported yet; see step 1.2 in `docs/STEPS.md`. In the port, take the
//! derivative from the expression crate (exact, if the chosen engine can
//! differentiate) instead of the C finite difference `df()`.
