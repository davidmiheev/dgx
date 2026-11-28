//! Math for DGraphX: the perspective camera and its rotations, interpolation and
//! numerical solvers.
//!
//! Ported from the C reference in [DGraphX](https://github.com/davidmiheev/DGraphX):
//! the camera code in `DX.c`, `interpolation.c` and the solvers in `DGraphX.c`.
//! Geometry and numerics use `f64`, as in C.

pub mod camera;
pub mod interp;
pub mod solvers;

pub use camera::{Axis, Camera, Projected};
pub use glam::{DMat3, DVec2, DVec3};
