//! Conversions from the C dumps (`dgx_golden::fb`) to dgx-render types,
//! shared by the golden tests and the timing example.

#![allow(dead_code)]

use dgx_golden::fb::{self, Kind};
use dgx_render::{Command, DrawList, Projection, Shader, Shading, Vertex, Viewport};

pub fn shader(s: fb::Shader) -> Shader {
    match s {
        fb::Shader::Phong => Shader::Phong,
        fb::Shader::Height => Shader::Height,
        fb::Shader::None => panic!("a shaded triangle needs a shader"),
    }
}

pub fn command(c: &fb::Command) -> Command {
    let v = [0, 1, 2].map(|k| Vertex {
        x: c.x[k],
        y: c.y[k],
        q: c.q[k],
    });
    match c.kind {
        Kind::FlatTri => Command::Tri {
            v,
            colour: c.colour,
        },
        Kind::Segment => Command::Segment {
            a: v[0],
            b: v[1],
            colour: c.colour,
        },
        Kind::ShadedTri => Command::ShadedTri {
            v,
            shader: shader(c.shader),
            attrs: c.attrs,
            attr_count: c.attr_count,
        },
    }
}

pub fn draw_list(frame: &fb::Frame) -> (DrawList, Shading) {
    let palette = Box::new(frame.palette.clone().try_into().expect("2048 entries"));
    (
        DrawList {
            background: frame.background,
            commands: frame.commands.iter().map(command).collect(),
        },
        Shading {
            light: frame.light,
            palette,
        },
    )
}

pub fn projection(g: &fb::Geometry) -> Projection {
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

/// A command's content as bits, so NaN compares equal to NaN.
pub fn bits(c: &Command) -> Vec<u64> {
    let vertex = |v: &Vertex| [v.x.to_bits(), v.y.to_bits(), v.q.to_bits()];
    match c {
        Command::Tri { v, colour } => [
            vec![0, u64::from(*colour)],
            v.iter().flat_map(vertex).collect(),
        ]
        .concat(),
        Command::ShadedTri {
            v,
            shader,
            attrs,
            attr_count,
        } => [
            vec![1, *shader as u64, *attr_count as u64],
            v.iter().flat_map(vertex).collect(),
            attrs
                .iter()
                .flatten()
                .map(|a| u64::from(a.to_bits()))
                .collect(),
        ]
        .concat(),
        Command::Segment { a, b, colour } => [
            vec![2, u64::from(*colour)],
            vertex(a).to_vec(),
            vertex(b).to_vec(),
        ]
        .concat(),
    }
}

/// `raster` scene names from the golden scene script.
pub fn raster_scenes() -> Vec<String> {
    let script = std::fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    script
        .lines()
        .filter_map(|l| l.strip_prefix("raster "))
        .map(|s| s.trim().to_owned())
        .collect()
}
