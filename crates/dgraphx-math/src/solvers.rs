//! Numerical solvers, to be ported from `DGraphX.c`:
//!
//! - `solveEq` / `shoot`: boundary value problem by shooting plus bisection
//!   (2D variant 5);
//! - `SeidelGauss` and `RichardsonIter` (5 Chebyshev parameters) on an
//!   `ngrid` x `ngrid` grid (3D variants 6 and 7), both capped by `max_iter`.
//!
//! The 3D demo uses a manufactured solution (`func` built from
//! `solution = sin(2πx) sin(2πy) / 2`), so the displayed error is the true max
//! error and must fall about 4x when `ngrid - 1` doubles.
//!
//! Not ported yet; see step 1.3 in `docs/STEPS.md`. Do not copy the C bugs
//! listed there.
