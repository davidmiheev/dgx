//! Banded rendering (parallel with the `parallel` feature) equals the serial
//! reference exactly, for random command lists (step 2.6).

use dgx_render::{
    BAND_ROWS, Canvas, Command, DrawList, MAX_ATTRS, PALETTE_LEN, Shader, Shading, Vertex, render,
    render_serial,
};
use proptest::prelude::*;

/// Mostly on-canvas coordinates, sometimes far off, beyond `int` or NaN.
///
/// Not between ~1e5 and 2^31: a segment that long takes that many steps, in C
/// too, which would make this test take minutes. Beyond 2^31 C's `(int)`
/// gives `INT_MIN` and the segment draws nothing.
fn coord(extent: f64) -> impl Strategy<Value = f64> {
    prop_oneof![
        12 => -10.0..extent + 10.0,
        2 => -1e4..1e4,
        1 => prop_oneof![Just(-1e12), Just(1e12), Just(f64::INFINITY)],
        1 => Just(f64::NAN),
    ]
}

fn vertex(w: f64, h: f64) -> impl Strategy<Value = Vertex> {
    (
        coord(w),
        coord(h),
        prop_oneof![9 => 0.01..1.0, 1 => Just(f64::NAN)],
    )
        .prop_map(|(x, y, q)| Vertex { x, y, q })
}

fn command(w: f64, h: f64) -> impl Strategy<Value = Command> {
    let v3 = || [vertex(w, h), vertex(w, h), vertex(w, h)];
    prop_oneof![
        (v3(), any::<u32>()).prop_map(|(v, c)| Command::Tri {
            v,
            colour: c & 0xff_ffff
        }),
        (
            v3(),
            any::<bool>(),
            prop::array::uniform3(prop::array::uniform8(-2.0f32..2.0))
        )
            .prop_map(
                |(v, phong, attrs): ([Vertex; 3], bool, [[f32; MAX_ATTRS]; 3])| {
                    Command::ShadedTri {
                        v,
                        shader: if phong { Shader::Phong } else { Shader::Height },
                        attrs,
                        attr_count: if phong { 6 } else { 1 },
                    }
                }
            ),
        (vertex(w, h), vertex(w, h), any::<u32>()).prop_map(|(a, b, c)| Command::Segment {
            a,
            b,
            colour: c & 0xff_ffff
        }),
    ]
}

fn scene() -> impl Strategy<Value = (usize, usize, Vec<Command>)> {
    // Heights from one band to several, with partial last bands.
    (1usize..60, 1usize..(4 * BAND_ROWS + 7)).prop_flat_map(|(w, h)| {
        (
            Just(w),
            Just(h),
            prop::collection::vec(command(w as f64, h as f64), 0..40),
        )
    })
}

fn shading() -> Shading {
    let mut palette = Box::new([0; PALETTE_LEN]);
    for (i, p) in palette.iter_mut().enumerate() {
        *p = (i as u32).wrapping_mul(2_654_435_761) & 0xff_ffff;
    }
    Shading {
        light: [0.48, 0.6, 0.64],
        palette,
    }
}

proptest! {
    #[test]
    fn banded_equals_serial((w, h, commands) in scene()) {
        let list = DrawList { background: 0x10_2030, commands };
        let shading = shading();
        let (mut banded, mut serial) = (Canvas::new(w, h), Canvas::new(w, h));
        render(&list, &shading, &mut banded);
        render_serial(&list, &shading, &mut serial);
        prop_assert_eq!(banded.color(), serial.color());
        let bits = |c: &Canvas| c.depth().iter().map(|d| d.to_bits()).collect::<Vec<_>>();
        prop_assert_eq!(bits(&banded), bits(&serial));
    }
}
