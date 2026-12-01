//! Reader for the rasterizer dumps of `raster` scenes (`tests/golden/fb/`):
//! the world-space geometry of one frame (`.geom`), the C rasterizer's
//! commands it was projected to (`.cmds`), and the colour and depth buffers
//! they produced. The formats are specified in `tests/golden/README.md`.

use std::fmt;
use std::path::Path;

const MAGIC: &[u8; 8] = b"DGXFB001";
const HEADER: usize = 8 + 4 * 4 + 3 * 4 + PALETTE_LEN * 4;
const RECORD: usize = 4 + 4 + 9 * 8 + 3 * MAX_ATTRS * 4;

/// Entries in the shading palette: 64 diffuse x 32 specular levels.
pub const PALETTE_LEN: usize = 64 * 32;

/// Attributes per vertex in a record.
pub const MAX_ATTRS: usize = 8;

/// What a command draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A triangle in one colour.
    FlatTri,
    /// A triangle shaded per pixel from interpolated attributes.
    ShadedTri,
    /// A one-pixel line segment (uses the first two vertices).
    Segment,
}

/// The per-pixel shader of a [`Kind::ShadedTri`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shader {
    /// None (flat triangles and segments).
    None,
    /// `shadePhong`: attributes are a normal and a to-camera vector.
    Phong,
    /// `shadeHeight`: attribute 0 is the height.
    Height,
}

/// One rasterizer command, as recorded by `FB_Tri`, `FB_TriA` or `FB_Seg`.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    /// What it draws.
    pub kind: Kind,
    /// How a shaded triangle is shaded.
    pub shader: Shader,
    /// Attributes used per vertex (0 for flat triangles and segments).
    pub attr_count: usize,
    /// `0x00RRGGBB` of a flat triangle or segment.
    pub colour: u32,
    /// Screen x of the vertices.
    pub x: [f64; 3],
    /// Screen y of the vertices.
    pub y: [f64; 3],
    /// Depth `1/w` of the vertices (larger is nearer).
    pub q: [f64; 3],
    /// Per-vertex attributes; entries past `attr_count` are 0.
    pub attrs: [[f32; MAX_ATTRS]; 3],
}

/// One frame's rasterizer input (`fb/<scene>.cmds`).
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `0x00RRGGBB` the frame was cleared to.
    pub background: u32,
    /// Unit light vector, as the Phong shader reads it.
    pub light: [f32; 3],
    /// `0x00RRGGBB` per palette entry, index `diffuse * 32 + specular`.
    pub palette: Vec<u32>,
    /// The commands, in submission order (the depth test is strict, so
    /// order decides ties).
    pub commands: Vec<Command>,
}

/// The buffers the C rasterizer produced (`fb/<scene>.ppm`, `.depth`).
#[derive(Clone, Debug, PartialEq)]
pub struct Buffers {
    /// `0x00RRGGBB` per pixel, row-major.
    pub colour: Vec<u32>,
    /// Depth per pixel, row-major.
    pub depth: Vec<f32>,
}

/// A malformed dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError(pub String);

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FormatError {}

fn err<T>(msg: impl Into<String>) -> Result<T, FormatError> {
    Err(FormatError(msg.into()))
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_at(N);
        self.0 = rest;
        head.try_into().unwrap()
    }
    fn u8(&mut self) -> u8 {
        self.take::<1>()[0]
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.take())
    }
    fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.take())
    }
}

/// Parse a `.cmds` file.
pub fn parse_frame(bytes: &[u8]) -> Result<Frame, FormatError> {
    if bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return err("not a DGXFB001 dump");
    }
    let mut r = Reader(&bytes[8..]);
    let (width, height, background, count) = (
        r.u32() as usize,
        r.u32() as usize,
        r.u32(),
        r.u32() as usize,
    );
    let light = [r.f32(), r.f32(), r.f32()];
    let palette = (0..PALETTE_LEN).map(|_| r.u32()).collect();
    if r.0.len() != count * RECORD {
        return err(format!(
            "expected {count} commands ({} bytes), found {} bytes",
            count * RECORD,
            r.0.len()
        ));
    }
    let mut commands = Vec::with_capacity(count);
    for i in 0..count {
        let kind = match r.u8() {
            0 => Kind::FlatTri,
            1 => Kind::ShadedTri,
            2 => Kind::Segment,
            k => return err(format!("command {i}: unknown type {k}")),
        };
        let shader = match r.u8() {
            0 => Shader::None,
            1 => Shader::Phong,
            2 => Shader::Height,
            s => return err(format!("command {i}: unknown shader {s}")),
        };
        let attr_count = r.u8() as usize;
        if attr_count > MAX_ATTRS || (kind == Kind::ShadedTri) == (shader == Shader::None) {
            return err(format!(
                "command {i}: inconsistent type, shader and attribute count"
            ));
        }
        r.u8();
        let colour = r.u32();
        let mut v3 = || [r.f64(), r.f64(), r.f64()];
        let (x, y, q) = (v3(), v3(), v3());
        let mut attrs = [[0.0; MAX_ATTRS]; 3];
        for vertex in &mut attrs {
            for a in vertex.iter_mut() {
                *a = r.f32();
            }
        }
        commands.push(Command {
            kind,
            shader,
            attr_count,
            colour,
            x,
            y,
            q,
            attrs,
        });
    }
    Ok(Frame {
        width,
        height,
        background,
        light,
        palette,
        commands,
    })
}

/// Parse a `.ppm` colour buffer and a `.depth` buffer of `width` x `height`.
pub fn parse_buffers(
    ppm: &[u8],
    depth: &[u8],
    width: usize,
    height: usize,
) -> Result<Buffers, FormatError> {
    let header = format!("P6\n{width} {height}\n255\n");
    let n = width * height;
    let Some(rgb) = ppm.strip_prefix(header.as_bytes()) else {
        return err(format!(
            "colour buffer is not a {width}x{height} binary PPM"
        ));
    };
    if rgb.len() != 3 * n || depth.len() != 4 * n {
        return err("buffer sizes do not match the frame");
    }
    let colour = rgb
        .chunks_exact(3)
        .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
        .collect();
    let depth = depth
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    Ok(Buffers { colour, depth })
}

const GEOM_MAGIC: &[u8; 8] = b"DGXGM001";
const GEOM_HEADER: usize = 8 + 4 * 4 + 20 * 8;
const GEOM_TRIANGLE: usize = 4 + 4 + 9 * 8 + 3 * MAX_ATTRS * 4;
const GEOM_SEGMENT: usize = 8 + 6 * 8;

/// A world-space triangle as it entered C's `rasterTriA`.
#[derive(Clone, Debug, PartialEq)]
pub struct GeomTriangle {
    /// Shader passed in (used only when `attr_count > 0`).
    pub shader: Shader,
    /// Attributes per vertex; 0 means flat colour.
    pub attr_count: usize,
    /// `0x00RRGGBB` used when there are no attributes.
    pub flat_colour: u32,
    /// World coordinates of the corners.
    pub v: [[f64; 3]; 3],
    /// Per-corner attributes; entries past `attr_count` are 0.
    pub attrs: [[f32; MAX_ATTRS]; 3],
}

/// A world-space segment (axes, floor grid, contours, iso-curves).
#[derive(Clone, Debug, PartialEq)]
pub struct GeomSegment {
    /// `0x00RRGGBB`.
    pub colour: u32,
    /// First end, world coordinates.
    pub a: [f64; 3],
    /// Second end, world coordinates.
    pub b: [f64; 3],
}

/// One frame's projection input (`fb/<scene>.geom`): the camera, the
/// viewport mapping, and the geometry in submission order. C rasterizes all
/// triangles first, then all segments.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    /// Canvas width in pixels.
    pub width: usize,
    /// Canvas height in pixels.
    pub height: usize,
    /// World-to-camera rotation `M`, row-major.
    pub rotation: [[f64; 3]; 3],
    /// `cameraPos`.
    pub camera_pos: f64,
    /// `screenPos`.
    pub screen_pos: f64,
    /// Centre of the plotted object.
    pub centre: [f64; 3],
    /// Units per pixel, horizontal and vertical (`xc`, `yc`).
    pub scale: [f64; 2],
    /// Scene window `xmin, xmax, ymin, ymax`.
    pub window: [f64; 4],
    /// Triangles, in `rasterTriA` order.
    pub triangles: Vec<GeomTriangle>,
    /// Segments, in recording order.
    pub segments: Vec<GeomSegment>,
}

/// Parse a `.geom` file.
pub fn parse_geometry(bytes: &[u8]) -> Result<Geometry, FormatError> {
    if bytes.len() < GEOM_HEADER || &bytes[..8] != GEOM_MAGIC {
        return err("not a DGXGM001 dump");
    }
    let mut r = Reader(&bytes[8..]);
    let (width, height) = (r.u32() as usize, r.u32() as usize);
    let (tris, segs) = (r.u32() as usize, r.u32() as usize);
    let mut rotation = [[0.0; 3]; 3];
    for row in &mut rotation {
        for x in row.iter_mut() {
            *x = r.f64();
        }
    }
    let (camera_pos, screen_pos) = (r.f64(), r.f64());
    let centre = [r.f64(), r.f64(), r.f64()];
    let scale = [r.f64(), r.f64()];
    let window = [r.f64(), r.f64(), r.f64(), r.f64()];
    if r.0.len() != tris * GEOM_TRIANGLE + segs * GEOM_SEGMENT {
        return err(format!(
            "expected {tris} triangles and {segs} segments, found {} bytes",
            r.0.len()
        ));
    }
    let mut triangles = Vec::with_capacity(tris);
    for i in 0..tris {
        let shader = match r.u8() {
            0 => Shader::None,
            1 => Shader::Phong,
            2 => Shader::Height,
            s => return err(format!("triangle {i}: unknown shader {s}")),
        };
        let attr_count = r.u8() as usize;
        if attr_count > MAX_ATTRS {
            return err(format!("triangle {i}: {attr_count} attributes"));
        }
        r.u8();
        r.u8();
        let flat_colour = r.u32();
        let mut v = [[0.0; 3]; 3];
        for corner in &mut v {
            for x in corner.iter_mut() {
                *x = r.f64();
            }
        }
        let mut attrs = [[0.0; MAX_ATTRS]; 3];
        for corner in &mut attrs {
            for a in corner.iter_mut() {
                *a = r.f32();
            }
        }
        triangles.push(GeomTriangle {
            shader,
            attr_count,
            flat_colour,
            v,
            attrs,
        });
    }
    let mut segments = Vec::with_capacity(segs);
    for _ in 0..segs {
        let colour = r.u32();
        r.u32();
        let a = [r.f64(), r.f64(), r.f64()];
        let b = [r.f64(), r.f64(), r.f64()];
        segments.push(GeomSegment { colour, a, b });
    }
    Ok(Geometry {
        width,
        height,
        rotation,
        camera_pos,
        screen_pos,
        centre,
        scale,
        window,
        triangles,
        segments,
    })
}

/// Load `fb/<scene>.geom`, or `None` if the dumps were not generated.
///
/// # Panics
///
/// If the file exists but is malformed: this is a test helper.
pub fn load_geometry(scene: &str) -> Option<Geometry> {
    let bytes = std::fs::read(crate::dir().join("fb").join(format!("{scene}.geom"))).ok()?;
    Some(parse_geometry(&bytes).unwrap_or_else(|e| panic!("{scene}.geom: {e}")))
}

/// Load `fb/<scene>.*` from the golden directory, or `None` if the dumps were
/// not generated (they are not committed; `scripts/sync-goldens.sh` makes them).
///
/// # Panics
///
/// If the files exist but are malformed: this is a test helper.
pub fn load(scene: &str) -> Option<(Frame, Buffers)> {
    let dir = crate::dir().join("fb");
    let read = |ext: &str| std::fs::read(dir.join(format!("{scene}.{ext}")));
    let cmds = read("cmds").ok()?;
    let frame = parse_frame(&cmds).unwrap_or_else(|e| panic!("{scene}.cmds: {e}"));
    let (ppm, depth) = (read("ppm"), read("depth"));
    let (ppm, depth) = (
        ppm.unwrap_or_else(|e| panic!("{scene}.ppm: {e}")),
        depth.unwrap_or_else(|e| panic!("{scene}.depth: {e}")),
    );
    let buffers = parse_buffers(&ppm, &depth, frame.width, frame.height)
        .unwrap_or_else(|e| panic!("{scene}: {e}"));
    Some((frame, buffers))
}

/// Whether the rasterizer dumps are present.
pub fn available() -> bool {
    Path::new(&crate::dir().join("fb")).is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_bytes(commands: &[(u8, u8, u8, u32)]) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        for v in [2u32, 1, 0x0011_2233, commands.len() as u32] {
            b.extend(v.to_le_bytes());
        }
        for l in [0.0f32, 0.6, 0.8] {
            b.extend(l.to_le_bytes());
        }
        for i in 0..PALETTE_LEN as u32 {
            b.extend(i.to_le_bytes());
        }
        for &(kind, shader, na, colour) in commands {
            b.extend([kind, shader, na, 0]);
            b.extend(colour.to_le_bytes());
            for k in 0..9 {
                b.extend((k as f64 + 0.5).to_le_bytes());
            }
            for k in 0..3 * MAX_ATTRS {
                b.extend((k as f32).to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn parses_header_and_records() {
        let bytes = frame_bytes(&[(1, 1, 6, 0), (2, 0, 0, 0x00ff_0000), (0, 0, 0, 7)]);
        let f = parse_frame(&bytes).unwrap();
        assert_eq!((f.width, f.height, f.background), (2, 1, 0x0011_2233));
        assert_eq!(f.light, [0.0, 0.6, 0.8]);
        assert_eq!((f.palette.len(), f.palette[33]), (PALETTE_LEN, 33));
        let [a, b, c] = &f.commands[..] else { panic!() };
        assert_eq!(
            (a.kind, a.shader, a.attr_count),
            (Kind::ShadedTri, Shader::Phong, 6)
        );
        assert_eq!((b.kind, b.colour), (Kind::Segment, 0x00ff_0000));
        assert_eq!((c.kind, c.colour), (Kind::FlatTri, 7));
        assert_eq!(
            (a.x, a.y, a.q),
            ([0.5, 1.5, 2.5], [3.5, 4.5, 5.5], [6.5, 7.5, 8.5])
        );
        assert_eq!(a.attrs[1][2], 10.0);
    }

    #[test]
    fn rejects_bad_dumps() {
        let good = frame_bytes(&[(1, 2, 1, 0)]);
        assert!(parse_frame(&good[..good.len() - 1]).is_err());
        assert!(parse_frame(b"DGXFB002").is_err());
        for bad in [(3, 0, 0, 0), (1, 0, 6, 0), (0, 1, 0, 0), (1, 1, 9, 0)] {
            assert!(parse_frame(&frame_bytes(&[bad])).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn parses_geometry() {
        let mut b = GEOM_MAGIC.to_vec();
        for v in [800u32, 700, 1, 1] {
            b.extend(v.to_le_bytes());
        }
        for k in 0..20 {
            b.extend((k as f64).to_le_bytes());
        }
        b.extend([1, 6, 0, 0]);
        b.extend(0x0012_3456u32.to_le_bytes());
        for k in 0..9 {
            b.extend((k as f64 * 0.5).to_le_bytes());
        }
        for k in 0..3 * MAX_ATTRS {
            b.extend((k as f32).to_le_bytes());
        }
        b.extend(0x00ff_00ffu32.to_le_bytes());
        b.extend(0u32.to_le_bytes());
        for k in 0..6 {
            b.extend((k as f64 - 1.0).to_le_bytes());
        }
        let g = parse_geometry(&b).unwrap();
        assert_eq!((g.width, g.height), (800, 700));
        assert_eq!(g.rotation[1], [3.0, 4.0, 5.0]);
        assert_eq!(
            (g.camera_pos, g.screen_pos, g.centre),
            (9.0, 10.0, [11.0, 12.0, 13.0])
        );
        assert_eq!(
            (g.scale, g.window),
            ([14.0, 15.0], [16.0, 17.0, 18.0, 19.0])
        );
        let t = &g.triangles[0];
        assert_eq!(
            (t.shader, t.attr_count, t.flat_colour),
            (Shader::Phong, 6, 0x0012_3456)
        );
        assert_eq!(t.v[2], [3.0, 3.5, 4.0]);
        assert_eq!(t.attrs[2][7], 23.0);
        assert_eq!(
            g.segments[0],
            GeomSegment {
                colour: 0x00ff_00ff,
                a: [-1.0, 0.0, 1.0],
                b: [2.0, 3.0, 4.0]
            }
        );
        assert!(parse_geometry(&b[..b.len() - 1]).is_err());
    }

    #[test]
    fn parses_buffers() {
        let ppm = b"P6\n2 1\n255\n\x01\x02\x03\xff\x00\x10".to_vec();
        let depth: Vec<u8> = [0.25f32, 0.0]
            .iter()
            .flat_map(|d| d.to_le_bytes())
            .collect();
        let b = parse_buffers(&ppm, &depth, 2, 1).unwrap();
        assert_eq!(b.colour, [0x0001_0203, 0x00ff_0010]);
        assert_eq!(b.depth, [0.25, 0.0]);
        assert!(parse_buffers(&ppm, &depth, 1, 2).is_err());
        assert!(parse_buffers(&ppm, &depth[..4], 2, 1).is_err());
    }
}
