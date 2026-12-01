//! World-space output of the plots, and where it goes.
//!
//! A plot emits [`Triangle`]s and [`Segment`]s into a [`Sink`], in C's order.
//! [`Geometry`] keeps them (the tests compare it with C's `fb/<scene>.geom`
//! dumps); [`Projector`] projects them into draw-list commands as they arrive.
//! Triangles and segments are kept apart: each C draw function rasterizes all
//! its triangles, then all its segments, even the segments it emitted first.

use dgx_render::{Command, MAX_ATTRS, Projection, Rgb, Shader};

/// A world-space triangle, as `rasterTriA` receives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Triangle {
    /// Corners.
    pub v: [[f64; 3]; 3],
    /// Attributes per corner; the first `attr_count` are used.
    pub attrs: [[f32; MAX_ATTRS]; 3],
    /// Attributes per corner. 0: drawn in `flat`.
    pub attr_count: usize,
    /// Shader of a triangle with attributes.
    pub shader: Shader,
    /// Colour of a triangle without attributes.
    pub flat: Rgb,
}

/// A world-space one-pixel line: axes, floor grid, contours, iso-curves.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// First end.
    pub a: [f64; 3],
    /// Second end.
    pub b: [f64; 3],
    /// Colour.
    pub colour: Rgb,
}

/// Receives a plot's geometry.
///
/// Plots split their work across threads: each part goes to a [`Sink::fork`],
/// and the parts are joined back in order, so the result is the same as one
/// thread's.
pub trait Sink: Send + Sync + Sized {
    /// Take a triangle.
    fn triangle(&mut self, t: &Triangle);
    /// Take a segment.
    fn segment(&mut self, s: &Segment);
    /// An empty sink of the same kind, for one part of the work.
    fn fork(&self) -> Self;
    /// Append a part's output, which comes after everything taken so far.
    fn join(&mut self, part: Self);
}

/// Keeps the geometry as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry {
    /// Triangles in emission order.
    pub triangles: Vec<Triangle>,
    /// Segments in emission order.
    pub segments: Vec<Segment>,
}

impl Sink for Geometry {
    fn triangle(&mut self, t: &Triangle) {
        self.triangles.push(t.clone());
    }

    fn segment(&mut self, s: &Segment) {
        self.segments.push(s.clone());
    }

    fn fork(&self) -> Self {
        Self::default()
    }

    fn join(&mut self, part: Self) {
        self.triangles.extend(part.triangles);
        self.segments.extend(part.segments);
    }
}

/// Projects geometry into draw-list commands as it arrives.
#[derive(Clone, Debug)]
pub struct Projector {
    projection: Projection,
    triangles: Vec<Command>,
    segments: Vec<Command>,
}

impl Projector {
    /// A projector onto `projection`.
    pub fn new(projection: Projection) -> Self {
        Self {
            projection,
            triangles: Vec::new(),
            segments: Vec::new(),
        }
    }

    /// The commands, in the order C submits them: triangles, then segments.
    pub fn into_commands(self) -> Vec<Command> {
        let mut commands = self.triangles;
        commands.extend(self.segments);
        commands
    }
}

impl Sink for Projector {
    fn triangle(&mut self, t: &Triangle) {
        self.projection.triangle(
            &t.v,
            &t.attrs,
            t.attr_count,
            t.shader,
            t.flat,
            &mut self.triangles,
        );
    }

    fn segment(&mut self, s: &Segment) {
        self.projection
            .segment(&s.a, &s.b, s.colour, &mut self.segments);
    }

    fn fork(&self) -> Self {
        Self::new(self.projection)
    }

    fn join(&mut self, part: Self) {
        self.triangles.extend(part.triangles);
        self.segments.extend(part.segments);
    }
}
