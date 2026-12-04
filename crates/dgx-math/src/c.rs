//! C's numeric conventions where they show in the output: x86's `(int)`
//! conversion, the truncated constants of `DX.c`, and literal ports of the
//! `matrix.c` helpers that shading uses.
//!
//! The helpers keep C's operation order, so results match the C version bit
//! for bit (given the same `libm`). Matrices are row-major `[[f64; 3]; 3]`,
//! as in C.

/// C's π in `DX.c` (`PI`, `3.14159265358`). Truncated on purpose.
#[allow(clippy::approx_constant)]
pub const PI: f64 = 3.141_592_653_58;

/// C's degrees-to-radians factor in `DX.c` (`K`, `0.01745329251`).
pub const DEG: f64 = 0.017_453_292_51;

/// A row-major 3x3 matrix.
pub type Mat3 = [[f64; 3]; 3];

/// A 3-vector.
pub type Vec3 = [f64; 3];

/// C's `(int)` of a double as x86-64 computes it: truncation toward zero, and
/// `INT_MIN` for NaN or out-of-range values. The C rasterizer relies on this
/// for geometry far off screen (for example a bounding box ending past
/// `INT_MAX` is empty), so the port reproduces it on every platform.
#[inline]
pub fn int(v: f64) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&v) {
        v as i32
    } else {
        i32::MIN
    }
}

/// `inner`: the dot product, summed from 0 in index order.
#[inline]
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    let mut sum = 0.0;
    for i in 0..3 {
        sum += a[i] * b[i];
    }
    sum
}

/// `normalize`: `a / |a|`, or `a` unchanged if `|a| < 1e-12`.
#[inline]
pub fn normalize(a: Vec3) -> Vec3 {
    let len = dot(a, a).sqrt();
    if len < 1e-12 {
        return a;
    }
    a.map(|x| x / len)
}

/// `cross`: C's cross product is negated, `b × a`.
#[inline]
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        -(a[1] * b[2] - a[2] * b[1]),
        -(a[2] * b[0] - a[0] * b[2]),
        -(a[0] * b[1] - a[1] * b[0]),
    ]
}

/// `reflect(a, n)`: `a + 2((a·n)n - a)`, the mirror image of `a` about `n`.
/// Normalizes `n` first and, as in C, returns the normalized `n` too (C
/// normalizes it in place, and callers go on using it).
pub fn reflect(a: Vec3, n: Vec3) -> (Vec3, Vec3) {
    let n = normalize(n);
    let an = dot(a, n);
    let r = n.map(|x| an * x);
    let r = [r[0] - a[0], r[1] - a[1], r[2] - a[2]];
    let r = r.map(|x| 2.0 * x);
    ([a[0] + r[0], a[1] + r[1], a[2] + r[2]], n)
}

/// `MxV`: `m v`, each row summed left to right.
#[inline]
pub fn mul_vec(m: &Mat3, v: Vec3) -> Vec3 {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

/// `InvMatrix`: the inverse by Householder QR, or `None` when a column is
/// (numerically) zero. C uses it, not the transpose, to take the view and
/// light directions back to world space, and its rotation is not exactly
/// orthogonal, so the port keeps it.
pub fn invert(m: &Mat3) -> Option<Mat3> {
    const N: usize = 3;
    let mut a = *m;
    let mut b = [[0.0; N]; N];
    for (i, row) in b.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for i in 0..N {
        let mut tmp1 = 0.0;
        for row in &a[i + 1..] {
            tmp1 += row[i] * row[i];
        }
        let tmp2 = (tmp1 + a[i][i] * a[i][i]).sqrt();
        if tmp2 < 1e-100 {
            return None;
        }
        a[i][i] -= tmp2;
        tmp1 = (tmp1 + a[i][i] * a[i][i]).sqrt();
        if tmp1 < 1e-100 {
            a[i][i] += tmp2;
            continue;
        }
        tmp1 = 1.0 / tmp1;
        for row in &mut a[i..] {
            row[i] *= tmp1;
        }
        for k in i + 1..N {
            let mut t = 0.0;
            for row in &a[i..] {
                t += row[i] * row[k];
            }
            t *= 2.0;
            for row in &mut a[i..] {
                row[k] -= t * row[i];
            }
        }
        for bk in &mut b {
            let mut t = 0.0;
            for j in i..N {
                t += a[j][i] * bk[j];
            }
            t *= 2.0;
            for j in i..N {
                bk[j] -= t * a[j][i];
            }
        }
        a[i][i] = tmp2;
    }
    for i in 0..N {
        for j in i + 1..N {
            let t = b[i][j];
            b[i][j] = b[j][i];
            b[j][i] = t;
        }
    }
    for k in 0..N {
        for i in (0..N).rev() {
            let mut t = b[i][k];
            for j in i + 1..N {
                t -= a[i][j] * b[j][k];
            }
            b[i][k] = t / a[i][i];
        }
    }
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int_matches_x86() {
        assert_eq!(int(2.9), 2);
        assert_eq!(int(-2.9), -2);
        assert_eq!(int(f64::NAN), i32::MIN);
        assert_eq!(int(3e9), i32::MIN);
        assert_eq!(int(-3e9), i32::MIN);
        assert_eq!(int(2_147_483_647.5), i32::MAX);
    }

    #[test]
    fn cross_is_negated() {
        assert_eq!(cross([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), [0.0, 0.0, -1.0]);
    }

    #[test]
    fn reflect_mirrors_about_the_normal() {
        let (r, n) = reflect([1.0, 0.0, 1.0], [0.0, 0.0, 2.0]);
        assert_eq!(n, [0.0, 0.0, 1.0]);
        assert_eq!(r, [-1.0, 0.0, 1.0]);
    }

    #[test]
    fn normalize_leaves_tiny_vectors() {
        assert_eq!(normalize([3.0, 0.0, 4.0]), [0.6, 0.0, 0.8]);
        assert_eq!(normalize([1e-13, 0.0, 0.0]), [1e-13, 0.0, 0.0]);
    }

    fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
        std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
    }

    #[test]
    fn invert_inverts() {
        let m = [[2.0, 1.0, 0.5], [-1.0, 3.0, 0.0], [0.25, 0.0, 1.5]];
        let inv = invert(&m).unwrap();
        let id = mul(&m, &inv);
        for (i, row) in id.iter().enumerate() {
            for (j, &x) in row.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((x - want).abs() < 1e-14, "{id:?}");
            }
        }
        // Rotations, the case C uses it for, invert to their transpose.
        let (s, c) = 0.3f64.sin_cos();
        let r = [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]];
        let inv = invert(&r).unwrap();
        for i in 0..3 {
            for j in 0..3 {
                assert!((inv[i][j] - r[j][i]).abs() < 1e-15);
            }
        }
        assert_eq!(invert(&[[0.0; 3]; 3]), None);
    }
}
