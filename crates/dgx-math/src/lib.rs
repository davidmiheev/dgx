//! Math for DGraphX: the perspective camera and its rotations, the 2D view,
//! interpolation, the boundary value problem of 2D variant 5 and the grid
//! solvers of 3D variants 5-7.
//!
//! Ported from the C reference in [DGraphX](https://github.com/davidmiheev/DGraphX):
//! the camera and 2D view code in `DX.c`, and `interpolation.c` with the parts of
//! `DGraphX.c` that drive it. Geometry and numerics use `f64`, as in C.

pub mod bvp;
pub mod c;
pub mod camera;
pub mod interp;
pub mod plane;
pub mod solvers;

pub use camera::{Axis, Camera, Projected};
pub use glam::{DMat3, DVec2, DVec3};
pub use plane::Plane;
