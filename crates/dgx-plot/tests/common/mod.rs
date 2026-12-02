//! What the golden plot tests share: C's dumped camera as an [`Eye`] and a
//! [`Projection`], the bits of geometry C's rasterizer reads, and the
//! comparison against C's geometry and buffers.

use dgx_golden::fb::{self, GeomSegment, GeomTriangle, Geometry as CGeometry};
use dgx_plot::{Eye, Geometry, Projector, Segment, Triangle};
use dgx_render::palette::named::BLACK;
use dgx_render::{Canvas, DrawList, Projection, Rgb, Shader, Shading, Viewport};

pub fn eye(g: &CGeometry, light_deg: i32) -> Eye {
    Eye::new(&g.rotation, g.camera_pos, g.centre, light_deg)
}

pub fn projection(g: &CGeometry) -> Projection {
    Projection {
        rotation: g.rotation,
        camera_pos: g.camera_pos,
        screen_pos: g.screen_pos,
        centre: g.centre,
        viewport: Viewport {
            width: g.width,
            height: g.height,
            xc: g.scale[0],
            yc: g.scale[1],
            xmin: g.window[0],
            xmax: g.window[1],
            ymin: g.window[2],
            ymax: g.window[3],
        },
    }
}

/// The fields C's rasterizer reads, as bits.
pub fn triangle_bits(t: &Triangle) -> Vec<u64> {
    let mut bits: Vec<u64> = t.v.iter().flatten().map(|x| x.to_bits()).collect();
    bits.push(t.attr_count as u64);
    if t.attr_count > 0 {
        bits.push(t.shader as u64);
        for a in &t.attrs {
            bits.extend(a[..t.attr_count].iter().map(|x| u64::from(x.to_bits())));
        }
    } else {
        bits.push(u64::from(t.flat));
    }
    bits
}

pub fn c_triangle(t: &GeomTriangle) -> Triangle {
    Triangle {
        v: t.v,
        attrs: t.attrs,
        attr_count: t.attr_count,
        shader: match t.shader {
            fb::Shader::Height => Shader::Height,
            _ => Shader::Phong,
        },
        flat: t.flat_colour,
    }
}

pub fn segment_bits(s: &Segment) -> Vec<u64> {
    let mut bits: Vec<u64> = s.a.iter().chain(&s.b).map(|x| x.to_bits()).collect();
    bits.push(u64::from(s.colour));
    bits
}

pub fn c_segment(s: &GeomSegment) -> Segment {
    Segment {
        a: s.a,
        b: s.b,
        colour: s.colour,
    }
}

/// First difference between two lists, as a report line.
pub fn first_difference<T: std::fmt::Debug>(
    what: &str,
    ours: &[T],
    theirs: &[T],
    bits: impl Fn(&T) -> Vec<u64>,
) -> Option<String> {
    if ours.len() != theirs.len() {
        return Some(format!("{} {what}, C has {}", ours.len(), theirs.len()));
    }
    let differing: Vec<usize> = (0..ours.len())
        .filter(|&i| bits(&ours[i]) != bits(&theirs[i]))
        .collect();
    differing.first().map(|&i| {
        format!(
            "{} of {} {what} differ; first #{i}:\n  ours {:?}\n  C    {:?}",
            differing.len(),
            ours.len(),
            ours[i],
            theirs[i]
        )
    })
}

/// Differences between `ours` and C's dumped geometry, as report lines.
pub fn geometry_differences(scene: &str, ours: &Geometry, theirs: &CGeometry) -> Vec<String> {
    let theirs_t: Vec<Triangle> = theirs.triangles.iter().map(c_triangle).collect();
    let theirs_s: Vec<Segment> = theirs.segments.iter().map(c_segment).collect();
    first_difference("triangles", &ours.triangles, &theirs_t, triangle_bits)
        .into_iter()
        .chain(first_difference(
            "segments",
            &ours.segments,
            &theirs_s,
            segment_bits,
        ))
        .map(|r| format!("{scene}: {r}"))
        .collect()
}

/// Render what `draw` emits with C's camera for `scene` and compare the
/// colour and depth buffers with C's, bit for bit; differences as report
/// lines.
pub fn render_differences(
    scene: &str,
    geometry: &CGeometry,
    eye: &Eye,
    palette: Box<[Rgb; dgx_render::PALETTE_LEN]>,
    draw: impl FnOnce(&mut Projector),
) -> Vec<String> {
    let mut report = Vec::new();
    let (frame, expected) = fb::load(scene).expect("dump present");
    if eye.light_f32() != frame.light {
        report.push(format!(
            "{scene}: light {:?}, C has {:?}",
            eye.light_f32(),
            frame.light
        ));
    }
    let shading = Shading {
        light: eye.light_f32(),
        palette,
    };
    let mut projector = Projector::new(projection(geometry));
    draw(&mut projector);
    let list = DrawList {
        background: BLACK,
        commands: projector.into_commands(),
    };
    let mut canvas = Canvas::new(frame.width, frame.height);
    dgx_render::render(&list, &shading, &mut canvas);
    let colour = canvas
        .color()
        .iter()
        .zip(&expected.colour)
        .filter(|(a, b)| a != b)
        .count();
    let depth = canvas
        .depth()
        .iter()
        .zip(&expected.depth)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    if colour + depth > 0 {
        report.push(format!(
            "{scene}: {colour} colour and {depth} depth values differ"
        ));
    }
    report
}
