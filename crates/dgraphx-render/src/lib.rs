//! Software z-buffer renderer for DGraphX, to be ported from the `FB_*`
//! framebuffer in `Xfun.c` and `rasterTriA` in `DX.c`.
//!
//! Conventions, kept from C:
//! - colour is `0x00RRGGBB`, which is also what `softbuffer` presents;
//! - depth is `1/w` as `f32`, **larger is nearer**, cleared to 0;
//! - attributes are interpolated perspective-correctly (`a/w` over `1/w`).
//!
//! Present now: [`Canvas`]. Still to come (Phase 2 in `docs/STEPS.md`): the
//! backend-neutral draw list, near-plane clipping, triangle and segment
//! rasterization, the shading table and the banded parallel flush.

pub mod canvas;

pub use canvas::{Band, Canvas, Rgb, rgb};
