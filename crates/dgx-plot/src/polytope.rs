//! The polyhedron of 3D variant 4, read from `data.txt`, ported from the
//! loader in `DGraphX.c` and `DrawPolytope` in `DX.c`.
//!
//! [`parse`] reads the faces: their number, then for each its number of
//! vertices and their coordinates, all separated by white space. Anything
//! after the last face is ignored, as C does. [`Polytope::new`] does what C
//! caches per epoch: it merges corners that several faces share, turns each
//! face's normal away from the centre of the vertices, and gives each vertex
//! the normalized sum of its faces' normals, so per-pixel shading is smooth
//! across edges. [`Polytope::draw`] emits each face turned towards the eye
//! as a fan of triangles, and the floor grid, every frame. The polyhedron is
//! always lit and draws no axes. The arithmetic follows C, so the output
//! matches C's dumped geometry exactly (`tests/golden_polytope.rs`).

use std::fmt;

use dgx_math::c::{self, Vec3};
use dgx_render::{MAX_ATTRS, PALETTE_LEN, Rgb, Shader};

use crate::eye::Eye;
use crate::overlay;
use crate::scene::{Sink, Triangle};
use crate::surface::Style;

/// Most faces a file may have (C's `faces[100]`).
pub const MAX_FACES: usize = 100;

/// Most vertices a face may have (C's `vertex[3][10]`).
pub const MAX_VERTICES: usize = 10;

/// How far below the lowest vertex the floor grid goes.
const FLOOR_DROP: f64 = 0.4;

/// A face: its corners, in order around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Corners; a face with fewer than three draws nothing.
    pub vertices: Vec<Vec3>,
}

/// Why a file is not a polyhedron, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Line of the offending text, from 1; `None` at the end of the file.
    pub line: Option<usize>,
    /// What was expected there.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => write!(f, "at the end: {}", self.message),
        }
    }
}

impl std::error::Error for ParseError {}

/// The white-space separated words of `text`, with their line numbers.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .flat_map(|(i, line)| line.split_ascii_whitespace().map(move |w| (i + 1, w)))
}

/// The next word, read by `read`, or why not: `expected` and what was
/// there instead.
fn next<'a, T>(
    words: &mut impl Iterator<Item = (usize, &'a str)>,
    expected: String,
    read: impl Fn(&str) -> Option<T>,
) -> Result<T, ParseError> {
    match words.next() {
        None => Err(ParseError {
            line: None,
            message: expected,
        }),
        Some((line, word)) => read(word).ok_or_else(|| ParseError {
            line: Some(line),
            message: format!("{expected}, not {word:?}"),
        }),
    }
}

/// A count from 0 to `max`.
fn count(word: &str, max: usize) -> Option<usize> {
    word.parse::<i64>()
        .ok()
        .filter(|n| (0..=max as i64).contains(n))
        .map(|n| n as usize)
}

/// Read a polyhedron: the number of faces (0 to [`MAX_FACES`]), then for
/// each face its number of vertices (0 to [`MAX_VERTICES`]) and their x, y
/// and z. Counts are whole numbers and coordinates finite numbers, each a
/// word of its own.
pub fn parse(text: &str) -> Result<Vec<Face>, ParseError> {
    let mut words = words(text);
    let faces = next(
        &mut words,
        format!("expected the number of faces, a whole number from 0 to {MAX_FACES}"),
        |w| count(w, MAX_FACES),
    )?;
    let mut parsed = Vec::with_capacity(faces);
    for f in 1..=faces {
        let n = next(
            &mut words,
            format!(
                "expected the number of vertices of face {f}, a whole number from 0 to {MAX_VERTICES}"
            ),
            |w| count(w, MAX_VERTICES),
        )?;
        let mut vertices = Vec::with_capacity(n);
        for v in 1..=n {
            let mut point = [0.0; 3];
            for (k, axis) in point.iter_mut().zip(["x", "y", "z"]) {
                *k = next(
                    &mut words,
                    format!("expected {axis} of vertex {v} of face {f}, a finite number"),
                    |w| w.parse::<f64>().ok().filter(|x| x.is_finite()),
                )?;
            }
            vertices.push(point);
        }
        parsed.push(Face { vertices });
    }
    Ok(parsed)
}

/// The polyhedron ready to draw: the cache C keeps per epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct Polytope {
    faces: Vec<Face>,
    /// For each face corner, its vertex among the distinct ones (`pvid`).
    ids: Vec<Vec<usize>>,
    /// Unit normal of each distinct vertex (`pvn`).
    vertex_normals: Vec<Vec3>,
    /// Outward normal of each face, unnormalized (`pfn`).
    face_normals: Vec<Vec3>,
    /// Bounds of the distinct vertices; none without vertices.
    bounds: Option<Bounds>,
}

/// The least and greatest x, the least and greatest y, and the lowest z of
/// the corners (`pvx0`, `pvx1`, `pvy0`, `pvy1`, `pvz0`).
type Bounds = ((f64, f64), (f64, f64), f64);

impl Polytope {
    /// Merge shared corners and work out the normals and bounds of `faces`.
    pub fn new(faces: &[Face]) -> Self {
        // Distinct vertices, exactly equal coordinates being one (`pvL`).
        let mut distinct: Vec<Vec3> = Vec::new();
        let ids: Vec<Vec<usize>> = faces
            .iter()
            .map(|face| {
                face.vertices
                    .iter()
                    .map(|p| match distinct.iter().position(|q| q == p) {
                        Some(m) => m,
                        None => {
                            distinct.push(*p);
                            distinct.len() - 1
                        }
                    })
                    .collect()
            })
            .collect();

        // Centre of the distinct vertices; each face normal turned away
        // from it and added to its corners' normals.
        let mut centre = [0.0; 3];
        for p in &distinct {
            centre = std::array::from_fn(|k| centre[k] + p[k]);
        }
        let scale = 1.0 / distinct.len() as f64;
        let centre = centre.map(|x| scale * x);
        let mut vertex_normals = vec![[0.0; 3]; distinct.len()];
        let face_normals: Vec<Vec3> = faces
            .iter()
            .zip(&ids)
            .map(|(face, ids)| {
                let v = &face.vertices;
                let n = v.len();
                let mut face_centre = [0.0; 3];
                for p in v {
                    face_centre = std::array::from_fn(|k| face_centre[k] + p[k] / n as f64);
                }
                // C takes the edges from corner 0 to corners 1 and n - 1;
                // with fewer than three corners the normal is zero.
                let normal = if n >= 3 {
                    let e1 = std::array::from_fn(|k| v[1][k] - v[0][k]);
                    let e2 = std::array::from_fn(|k| v[n - 1][k] - v[0][k]);
                    let normal = c::cross(e1, e2);
                    let out = std::array::from_fn(|k| face_centre[k] - centre[k]);
                    if c::dot(normal, out) < 0.0 {
                        normal.map(|x| -x)
                    } else {
                        normal
                    }
                } else {
                    [0.0; 3]
                };
                for &m in ids {
                    vertex_normals[m] = std::array::from_fn(|k| vertex_normals[m][k] + normal[k]);
                }
                normal
            })
            .collect();
        let vertex_normals = vertex_normals.into_iter().map(c::normalize).collect();

        let bounds = distinct.split_first().map(|(first, rest)| {
            let (mut x, mut y, mut z) = ((first[0], first[0]), (first[1], first[1]), first[2]);
            for p in rest {
                if p[0] < x.0 {
                    x.0 = p[0];
                }
                if p[0] > x.1 {
                    x.1 = p[0];
                }
                if p[1] < y.0 {
                    y.0 = p[1];
                }
                if p[1] > y.1 {
                    y.1 = p[1];
                }
                if p[2] < z {
                    z = p[2];
                }
            }
            (x, y, z)
        });

        Self {
            faces: faces.to_vec(),
            ids,
            vertex_normals,
            face_normals,
            bounds,
        }
    }

    /// Number of distinct vertices.
    pub fn vertex_count(&self) -> usize {
        self.vertex_normals.len()
    }

    /// Height of the floor grid, a little below the lowest vertex; none
    /// without vertices.
    pub fn floor(&self) -> Option<f64> {
        self.bounds.map(|(_, _, z)| z - FLOOR_DROP)
    }

    /// Emit the faces turned towards `eye`, and the floor grid, into `sink`.
    /// `palette` is the frame's shading palette. The polyhedron is always
    /// lit and has no axes, and coarse frames are the same as full ones:
    /// only `style.phong` and `style.grid` apply. Without vertices nothing
    /// is drawn (C draws a floor grid from stale bounds).
    pub fn draw(
        &self,
        style: &Style,
        eye: &Eye,
        palette: &[Rgb; PALETTE_LEN],
        sink: &mut impl Sink,
    ) {
        if let (true, Some((x, y, z))) = (style.grid, self.bounds) {
            overlay::floor_grid(sink, x, y, z - FLOOR_DROP);
        }
        for ((face, ids), normal) in self.faces.iter().zip(&self.ids).zip(&self.face_normals) {
            let v = &face.vertices;
            let Some(&first) = v.first() else {
                continue;
            };
            let to_eye = c::normalize(eye.to_eye(first));
            if c::dot(to_eye, *normal) < 0.0 {
                continue;
            }
            for j in 1..v.len().saturating_sub(1) {
                let corners = [0, j, j + 1];
                let tri = corners.map(|q| v[q]);
                let attrs = corners.map(|q| {
                    let n = self.vertex_normals[ids[q]];
                    let e = eye.to_eye(v[q]);
                    let mut at = [0.0f32; MAX_ATTRS];
                    for k in 0..3 {
                        at[k] = n[k] as f32;
                        at[k + 3] = e[k] as f32;
                    }
                    at
                });
                sink.triangle(&Triangle {
                    v: tri,
                    attrs,
                    attr_count: if style.phong { 6 } else { 0 },
                    shader: Shader::Phong,
                    flat: if style.phong {
                        0 // unused
                    } else {
                        eye.flat_lit(&tri, to_eye, palette)
                    },
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Quality;
    use crate::scene::Geometry;

    const CUBE: &str = "6
        4  -1 -1 -1   1 -1 -1   1 1 -1   -1 1 -1
        4  -1 -1  1   1 -1  1   1 1  1   -1 1  1
        4  -1 -1 -1   1 -1 -1   1 -1 1   -1 -1 1
        4  -1  1 -1   1  1 -1   1 1  1   -1 1  1
        4  -1 -1 -1  -1  1 -1  -1 1  1   -1 -1 1
        4   1 -1 -1   1  1 -1   1 1  1    1 -1 1
    ";

    fn style(phong: bool, grid: bool) -> Style {
        Style {
            lit: false,
            phong,
            grid,
            axes: true,
            quality: Quality::Coarse,
        }
    }

    /// An eye along `dir`, 30 away.
    fn eye(dir: Vec3) -> Eye {
        Eye {
            view: dir,
            light: [1.0, 0.0, 0.0],
            camera_pos: 30.0,
            centre: [0.0; 3],
        }
    }

    fn draw(p: &Polytope, style: &Style, eye: &Eye) -> Geometry {
        let mut g = Geometry::default();
        p.draw(style, eye, &[0; PALETTE_LEN], &mut g);
        g
    }

    #[test]
    fn reads_faces_and_ignores_what_follows() {
        let faces = parse("2\n3 0 0 0  1 0 0\n 0 1 0\n0\nanything").unwrap();
        assert_eq!(faces.len(), 2);
        assert_eq!(
            faces[0].vertices,
            [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        );
        assert!(faces[1].vertices.is_empty());
        assert_eq!(parse("0").unwrap(), []);
        // C's number syntax: signs, exponents, a point at either end.
        let faces = parse("1 1 +1.5 -2e1 .5").unwrap();
        assert_eq!(faces[0].vertices, [[1.5, -20.0, 0.5]]);
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        let cases = [
            (
                "",
                None,
                "expected the number of faces, a whole number from 0 to 100",
            ),
            (
                "101",
                Some(1),
                "expected the number of faces, a whole number from 0 to 100, not \"101\"",
            ),
            ("-1", Some(1), "not \"-1\""),
            ("2.0", Some(1), "not \"2.0\""),
            (
                "1\n\n11",
                Some(3),
                "expected the number of vertices of face 1, a whole number from 0 to 10, not \"11\"",
            ),
            (
                "1 3 0 0 0 1 0",
                None,
                "expected z of vertex 2 of face 1, a finite number",
            ),
            (
                "1 3 0 0 0\n1 x 0",
                Some(2),
                "expected y of vertex 2 of face 1, a finite number, not \"x\"",
            ),
            ("1 1 0 inf 0", Some(1), "not \"inf\""),
            ("1 1 nan 0 0", Some(1), "not \"nan\""),
            (
                "2 1 0 0 0",
                None,
                "expected the number of vertices of face 2",
            ),
        ];
        for (text, line, message) in cases {
            let err = parse(text).unwrap_err();
            assert_eq!(err.line, line, "{text:?}: {err}");
            assert!(
                err.message.starts_with(message) || err.message.ends_with(message),
                "{text:?}: {err}"
            );
        }
        let err = parse("1\n\n11").unwrap_err();
        assert!(
            err.to_string()
                .starts_with("line 3: expected the number of vertices")
        );
        assert!(
            parse("")
                .unwrap_err()
                .to_string()
                .starts_with("at the end: ")
        );
    }

    #[test]
    fn shared_corners_are_merged_and_normals_point_out() {
        let cube = Polytope::new(&parse(CUBE).unwrap());
        assert_eq!(cube.vertex_count(), 8);
        for (face, normal) in cube.faces.iter().zip(&cube.face_normals) {
            let centre: f64 = face.vertices.iter().map(|v| c::dot(*v, *normal)).sum();
            assert!(centre > 0.0, "{normal:?}");
        }
        // A corner's normal is along the diagonal.
        let s = 1.0 / 3f64.sqrt();
        let corner = cube.ids[1][2]; // (1, 1, 1)
        for (a, b) in cube.vertex_normals[corner].iter().zip([s, s, s]) {
            assert!((a - b).abs() < 1e-15);
        }
        assert_eq!(cube.floor(), Some(-1.4));
    }

    #[test]
    fn faces_away_from_the_eye_are_culled() {
        let cube = Polytope::new(&parse(CUBE).unwrap());
        // Looking down the y axis from +y: only the y = 1 face, two
        // triangles.
        let g = draw(&cube, &style(true, false), &eye([0.0, 1.0, 0.0]));
        assert_eq!(g.triangles.len(), 2);
        assert!(g.triangles.iter().flat_map(|t| t.v).all(|v| v[1] == 1.0));
        assert!(g.triangles.iter().all(|t| t.attr_count == 6));
        // No axes, whatever the style says; the grid when asked.
        assert!(g.segments.is_empty());
        let g = draw(
            &cube,
            &style(false, true),
            &eye(c::normalize([1.0, 1.0, 1.0])),
        );
        assert_eq!(g.triangles.len(), 6);
        assert!(g.triangles.iter().all(|t| t.attr_count == 0));
        assert_eq!(g.segments.len(), 2 * (overlay::GRID_DIVISIONS + 1));
        assert_eq!(g.segments[0].a[2], -1.4);
    }

    #[test]
    fn small_faces_and_no_faces_draw_nothing() {
        let p = Polytope::new(&parse("3  0  1 5 5 5  2 0 0 0 1 1 1").unwrap());
        assert_eq!(p.vertex_count(), 3);
        assert_eq!(p.face_normals, [[0.0; 3]; 3]);
        let g = draw(&p, &style(true, true), &eye([0.0, 1.0, 0.0]));
        assert!(g.triangles.is_empty());
        assert_eq!(g.segments.len(), 22);
        let empty = Polytope::new(&[]);
        assert_eq!(empty.floor(), None);
        assert_eq!(
            draw(&empty, &style(true, true), &eye([0.0, 1.0, 0.0])),
            Geometry::default()
        );
    }
}
