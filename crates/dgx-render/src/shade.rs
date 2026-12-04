//! Per-pixel shaders (step 2.5), ported from `shadePhong` and `shadeHeight`
//! in `DX.c` with the same single-precision arithmetic, so colours match the
//! C rasterizer exactly.

use crate::canvas::Rgb;
use crate::draw::{Shader, Shading};
use crate::raster::c_int;

/// C's π in `DX.c` (`3.14159265358`), which the height ramp divides by.
/// Truncated on purpose: colours must match the C version exactly.
#[allow(clippy::approx_constant)]
const C_PI: f64 = 3.141_592_653_58;

/// Diffuse levels (`N_COLOR`) and specular levels (`BW_COLOR`) of the palette.
const DIFFUSE: i32 = 64;
const SPECULAR: i32 = 32;

/// Palette level of `t` in [-1, 1] among `n` levels (`shadeIdx` in C).
#[inline]
fn level(t: f32, n: i32) -> usize {
    c_int((f64::from(t) / 2.0 + 0.5) * f64::from(n)).clamp(0, n - 1) as usize
}

/// Colour of a pixel from its interpolated attributes.
#[inline]
pub fn shade(shader: Shader, attrs: &[f32], shading: &Shading) -> Rgb {
    match shader {
        Shader::Phong => phong(attrs, shading),
        Shader::Height => height(attrs[0], shading),
    }
}

/// Normal and view vector -> diffuse `n·l` and specular `r·v` -> palette.
#[inline]
fn phong(a: &[f32], shading: &Shading) -> Rgb {
    let [lx, ly, lz] = shading.light;
    let (mut nx, mut ny, mut nz, mut vx, mut vy, mut vz) = (a[0], a[1], a[2], a[3], a[4], a[5]);
    let inv_n = 1.0 / (nx * nx + ny * ny + nz * nz + 1e-30).sqrt();
    let inv_v = 1.0 / (vx * vx + vy * vy + vz * vz + 1e-30).sqrt();
    nx *= inv_n;
    ny *= inv_n;
    nz *= inv_n;
    vx *= inv_v;
    vy *= inv_v;
    vz *= inv_v;
    let mut nv = nx * vx + ny * vy + nz * vz;
    if nv < 0.0 {
        (nx, ny, nz, nv) = (-nx, -ny, -nz, -nv);
    }
    let nl = nx * lx + ny * ly + nz * lz;
    let rv = 2.0 * nl * nv - (lx * vx + ly * vy + lz * vz);
    shading.palette[level(nl, DIFFUSE) * SPECULAR as usize + level(rv, SPECULAR)]
}

/// Height -> colour ramp. C indexes without clamping, which is only defined
/// for finite heights below about 1e11; the port clamps.
#[inline]
fn height(h: f32, shading: &Shading) -> Rgb {
    let i = c_int((0.5 + f64::from(h).atan() / C_PI) * f64::from(DIFFUSE)).clamp(0, DIFFUSE - 1);
    shading.palette[i as usize * SPECULAR as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::PALETTE_LEN;

    fn shading() -> Shading {
        let mut palette = Box::new([0; PALETTE_LEN]);
        for (i, p) in palette.iter_mut().enumerate() {
            *p = i as Rgb;
        }
        Shading {
            light: [0.0, 0.0, 1.0],
            palette,
        }
    }

    #[test]
    fn levels_clamp() {
        assert_eq!(level(-1.0, 64), 0);
        assert_eq!(level(0.0, 64), 32);
        assert_eq!(level(1.0, 64), 63);
        assert_eq!(level(5.0, 32), 31);
        assert_eq!(level(f32::NAN, 32), 0);
        assert_eq!(
            level(f32::INFINITY, 32),
            0,
            "x86 (int)inf is INT_MIN, then clamped up"
        );
    }

    #[test]
    fn phong_facing_the_light_is_brightest() {
        let s = shading();
        // Normal, view and light all along +z: n·l = 1, r·v = 1.
        let c = shade(Shader::Phong, &[0.0, 0.0, 2.0, 0.0, 0.0, 3.0], &s);
        assert_eq!(c, 63 * 32 + 31);
        // A normal facing away from the viewer is flipped first.
        assert_eq!(
            shade(Shader::Phong, &[0.0, 0.0, -1.0, 0.0, 0.0, 1.0], &s),
            c
        );
    }

    #[test]
    fn height_ramp() {
        let s = shading();
        assert_eq!(shade(Shader::Height, &[0.0], &s), 32 * 32);
        assert_eq!(shade(Shader::Height, &[-1e9], &s), 0);
        assert_eq!(shade(Shader::Height, &[f32::INFINITY], &s), 63 * 32);
    }
}
