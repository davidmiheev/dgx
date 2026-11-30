//! The draw list: what one frame asks the rasterizer to draw (step 2.1).
//!
//! Plain data, in submission order: the depth test is strict, so order
//! decides ties between equal depths. Shaders are an enum, not closures, so a
//! list is `Send` and another backend could consume it (`docs/GPU.md`, G1).
//! Mirrors the commands of the C framebuffer (`FB_Tri`, `FB_TriA`, `FB_Seg`).

use crate::canvas::Rgb;

/// Most attributes a shaded triangle carries per vertex (`FB_MAXATTR` in C).
pub const MAX_ATTRS: usize = 8;

/// Entries in the shading palette: 64 diffuse x 32 specular levels.
pub const PALETTE_LEN: usize = 64 * 32;

/// A projected vertex: screen position in pixels and depth `q = 1/w`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// Screen x, pixels from the left.
    pub x: f64,
    /// Screen y, pixels from the top.
    pub y: f64,
    /// Depth `1/w`; larger is nearer.
    pub q: f64,
}

/// How a shaded triangle turns its interpolated attributes into a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shader {
    /// Per-pixel lighting (`shadePhong`). Attributes: normal (3), then the
    /// vector to the camera (3).
    Phong,
    /// Colour by height (`shadeHeight`). Attribute 0 is the height.
    Height,
}

/// One drawing command.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A triangle in one colour (`FB_Tri`).
    Tri {
        /// Corners.
        v: [Vertex; 3],
        /// Colour.
        colour: Rgb,
    },
    /// A triangle shaded per pixel from perspective-correct attributes (`FB_TriA`).
    ShadedTri {
        /// Corners.
        v: [Vertex; 3],
        /// The shader.
        shader: Shader,
        /// Attributes per corner; the first `attr_count` are used.
        attrs: [[f32; MAX_ATTRS]; 3],
        /// Number of attributes used.
        attr_count: usize,
    },
    /// A one-pixel line (`FB_Seg`).
    Segment {
        /// First end.
        a: Vertex,
        /// Second end.
        b: Vertex,
        /// Colour.
        colour: Rgb,
    },
}

impl Command {
    /// Rows `[lo, hi]` of a `height`-row canvas the command can touch,
    /// conservatively, or `None` (`fbCmdRows` in C). Pixels land on rows
    /// `trunc(y + 0.5)` for segments and pixel centres `y + 0.5` for
    /// triangles, so a 2-row margin always covers them.
    pub fn rows(&self, height: usize) -> Option<(usize, usize)> {
        let ys: &[f64] = match self {
            Command::Tri { v, .. } | Command::ShadedTri { v, .. } => &[v[0].y, v[1].y, v[2].y],
            Command::Segment { a, b, .. } => &[a.y, b.y],
        };
        // f64::min/max skip NaN, like C's fmin/fmax.
        let lo = ys.iter().copied().fold(ys[0], f64::min);
        let hi = ys.iter().copied().fold(ys[0], f64::max);
        // NaN only when every y is NaN (C: `!(mn <= mx)`): draws nothing.
        if lo.is_nan() || hi.is_nan() || height == 0 {
            return None;
        }
        let lo = (lo - 2.0).max(-1.0).floor().max(0.0) as usize;
        let hi = ((hi + 2.0).min(height as f64).ceil() as usize).min(height - 1);
        Some((lo, hi))
    }
}

/// Everything one frame draws.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawList {
    /// Colour the canvas is cleared to.
    pub background: Rgb,
    /// Commands in submission order.
    pub commands: Vec<Command>,
}

/// What the shaders read: the light and the colour table.
#[derive(Clone, Debug, PartialEq)]
pub struct Shading {
    /// Unit light vector, in single precision as the C shader reads it.
    pub light: [f32; 3],
    /// Colours indexed `diffuse * 32 + specular` (diffuse 0..64, specular 0..32).
    pub palette: Box<[Rgb; PALETTE_LEN]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri(ys: [f64; 3]) -> Command {
        let v = ys.map(|y| Vertex { x: 0.0, y, q: 1.0 });
        Command::Tri { v, colour: 0 }
    }

    #[test]
    fn rows_add_a_margin_and_clamp() {
        assert_eq!(tri([10.2, 20.7, 15.0]).rows(100), Some((8, 23)));
        assert_eq!(tri([-50.0, 1.0, 0.5]).rows(100), Some((0, 3)));
        assert_eq!(tri([98.0, 500.0, 99.0]).rows(100), Some((96, 99)));
        assert_eq!(tri([f64::NAN, 5.0, f64::NAN]).rows(100), Some((3, 7)));
        assert_eq!(tri([f64::NAN; 3]).rows(100), None);
        let seg = Command::Segment {
            a: Vertex {
                x: 0.0,
                y: 4.4,
                q: 1.0,
            },
            b: Vertex {
                x: 9.0,
                y: 1.6,
                q: 1.0,
            },
            colour: 0,
        };
        assert_eq!(seg.rows(10), Some((0, 7)));
    }
}
