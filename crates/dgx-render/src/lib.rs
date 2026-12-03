//! Software z-buffer renderer for DGraphX, to be ported from the `FB_*`
//! framebuffer in `Xfun.c` and `rasterTriA` in `DX.c`.
//!
//! Conventions, kept from C:
//! - colour is `0x00RRGGBB`, which is also what `softbuffer` presents;
//! - depth is `1/w` as `f32`, **larger is nearer**, cleared to 0;
//! - attributes are interpolated perspective-correctly (`a/w` over `1/w`).
//!
//! Present: the [`Canvas`], the [`DrawList`] of one frame, triangle and
//! segment rasterization with the Phong and height shaders, the shading
//! [`palette`], and [`render`], which draws row bands in parallel. A replay of
//! the C rasterizer's commands reproduces its colour and depth buffers bit for
//! bit, and its palettes exactly (`tests/replay.rs`). [`Projection`] turns
//! world-space triangles and segments into draw-list commands, clipping
//! against the near plane; projecting C's dumped geometry reproduces its
//! commands exactly (`tests/projection.rs`). [`text`] draws text in an
//! embedded bitmap font, and circles, over a finished frame. [`xdraw`]
//! draws lines and polygons as the X server draws them, for 2D frames,
//! which C draws with Xlib.

pub mod canvas;
pub mod draw;
mod font;
pub mod palette;
pub mod project;
pub mod raster;
pub mod shade;
pub mod text;
pub mod xdraw;

pub use canvas::{Band, Canvas, Rgb, rgb};
pub use draw::{Command, DrawList, MAX_ATTRS, PALETTE_LEN, Shader, Shading, Vertex};
pub use project::{Projection, Viewport};
pub use raster::{BAND_ROWS, draw, render, render_serial};
