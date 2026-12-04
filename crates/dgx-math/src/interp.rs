//! Piecewise-cubic interpolation of a function on nodes, ported from
//! `interpolation.c` (`interpH`, `interpS`) and the node placement in
//! `DrawWindowContent` (`DGraphX.c`).
//!
//! Both interpolants are cubic on each interval `[x[i], x[i + 1]]`:
//! `m0 + m1 t + m2 t² + m3 t³` with `t = x - x[i]` (`polynom` in C). They
//! match `f` at the nodes and take slopes from `df`: Hermite uses `df` at every
//! node; the spline uses it at the two ends only and solves for the rest.
//!
//! The C version passes a central finite difference of `f` as `df`. The port
//! takes `df` as a parameter, so it can use an exact derivative when the
//! expression engine provides one.
//!
//! Nodes given by hand (C's node mode 2, which only the start-up prompts that
//! never run could select) gain and lose nodes with [`insert`] and
//! [`remove`], which choose where by a rule instead of C's `rand()` (decision
//! 0006 in `docs/decisions/`).

/// Fewest interpolation nodes (`b` stops here in C).
pub const MIN_NODES: usize = 2;

/// Most interpolation nodes (`NMAX` in C).
pub const MAX_NODES: usize = 100;

/// How nodes are placed on the interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NodeMode {
    /// Evenly spaced, both ends included (`8` in C).
    #[default]
    Uniform,
    /// Chebyshev nodes, ends excluded (`9` in C).
    Chebyshev,
}

/// The slope of `f` at `x` as C takes it (`df`): a central difference with
/// step `1e-6`.
pub fn slope(f: impl Fn(f64) -> f64, x: f64) -> f64 {
    const H: f64 = 1e-6;
    (f(x + H) - f(x - H)) / (2.0 * H)
}

/// `n` nodes on `[a, b]`, in increasing order.
///
/// # Panics
///
/// If `n < MIN_NODES`.
pub fn nodes(mode: NodeMode, a: f64, b: f64, n: usize) -> Vec<f64> {
    assert!(n >= MIN_NODES, "need at least {MIN_NODES} nodes, got {n}");
    let nf = n as f64;
    match mode {
        NodeMode::Uniform => (0..n)
            .map(|i| a + i as f64 * (b - a) / (nf - 1.0))
            .collect(),
        // x[n - 1 - i] = (a + b)/2 + (b - a) cos((2i + 1) π / (2n)) / 2, written as
        // in C (acos(0) is π/2 there).
        NodeMode::Chebyshev => (0..n)
            .rev()
            .map(|i| {
                a / 2.0
                    + b / 2.0
                    + (b - a) * ((2 * i + 1) as f64 * std::f64::consts::FRAC_PI_2 / nf).cos() / 2.0
            })
            .collect(),
    }
}

/// Insert a node in the middle of the widest gap between neighbours (the
/// first, on a tie). C inserts one at a random place.
///
/// # Panics
///
/// If `nodes` has fewer than two.
pub fn insert(nodes: &mut Vec<f64>) {
    assert!(nodes.len() >= MIN_NODES, "need at least {MIN_NODES} nodes");
    let mut at = 1;
    for i in 2..nodes.len() {
        if nodes[i] - nodes[i - 1] > nodes[at] - nodes[at - 1] {
            at = i;
        }
    }
    let middle = nodes[at - 1] / 2.0 + nodes[at] / 2.0;
    nodes.insert(at, middle);
}

/// Remove the inner node closest to its neighbours, the one with the
/// smallest `x[i + 1] - x[i - 1]` (the first, on a tie); the ends stay. C
/// removes an inner node at random. With no inner node, nothing changes.
pub fn remove(nodes: &mut Vec<f64>) {
    let span = |i: usize| nodes[i + 1] - nodes[i - 1];
    let Some(at) =
        (1..nodes.len().saturating_sub(1)).reduce(|a, i| if span(i) < span(a) { i } else { a })
    else {
        return;
    };
    nodes.remove(at);
}

/// A piecewise cubic on increasing nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Piecewise {
    nodes: Vec<f64>,
    coeffs: Vec<[f64; 4]>,
}

impl Piecewise {
    /// Hermite interpolation: value and slope `df` match at every node
    /// (`interpH` in C).
    ///
    /// # Panics
    ///
    /// If there are fewer than two nodes.
    pub fn hermite(nodes: Vec<f64>, f: impl Fn(f64) -> f64, df: impl Fn(f64) -> f64) -> Self {
        assert!(nodes.len() >= MIN_NODES, "need at least {MIN_NODES} nodes");
        let slopes: Vec<f64> = nodes.iter().map(|&x| df(x)).collect();
        let coeffs = cubic_coeffs(&nodes, &f, &slopes);
        Self { nodes, coeffs }
    }

    /// Cubic spline with the end slopes taken from `df` (`interpS` in C).
    ///
    /// # Panics
    ///
    /// If there are fewer than two nodes.
    pub fn spline(nodes: Vec<f64>, f: impl Fn(f64) -> f64, df: impl Fn(f64) -> f64) -> Self {
        let n = nodes.len();
        assert!(n >= MIN_NODES, "need at least {MIN_NODES} nodes");
        let x = &nodes;
        let r = |y: f64, x: f64| (f(y) - f(x)) / (y - x);

        // Tridiagonal elimination for the node slopes d, in C's order. Row i:
        //   h[i] d[i-1] + 2 (h[i-1] + h[i]) d[i] + h[i-1] d[i+1] = 3 (h[i] r[i-1] + h[i-1] r[i])
        // with h[i] = x[i+1] - x[i]. C used h[i] instead of h[i-1] for the
        // d[i+1] coefficient (c[i] below): the same on uniform nodes, wrong on
        // Chebyshev nodes, where the second derivative jumped at every node.
        let mut a = vec![0.0; n - 1];
        let mut b = vec![0.0; n];
        let mut c = vec![0.0; n - 1];
        b[0] = 1.0;
        for i in 0..n - 1 {
            a[i] = if i < n - 2 { x[i + 2] - x[i + 1] } else { 0.0 };
            c[i] = if i > 0 { (x[i] - x[i - 1]) / b[i] } else { 0.0 };
            b[i + 1] = if i < n - 2 {
                2.0 * (x[i + 2] - x[i]) - a[i] * c[i]
            } else {
                1.0 - a[i] * c[i]
            };
        }
        let mut d = vec![0.0; n];
        d[0] = df(x[0]);
        for i in 1..n {
            d[i] = if i < n - 1 {
                (3.0 * (r(x[i], x[i - 1]) * (x[i + 1] - x[i])
                    + r(x[i + 1], x[i]) * (x[i] - x[i - 1]))
                    - a[i - 1] * d[i - 1])
                    / b[i]
            } else {
                (df(x[i]) - a[i - 1] * d[i - 1]) / b[i]
            };
        }
        for i in (0..n - 1).rev() {
            d[i] -= c[i] * d[i + 1];
        }

        let coeffs = cubic_coeffs(&nodes, &f, &d);
        Self { nodes, coeffs }
    }

    /// The nodes.
    pub fn nodes(&self) -> &[f64] {
        &self.nodes
    }

    /// `[m0, m1, m2, m3]` per interval, in powers of `t = x - nodes[i]`.
    pub fn coeffs(&self) -> &[[f64; 4]] {
        &self.coeffs
    }

    /// The value at `t`. Outside the nodes, the end pieces are extended.
    pub fn eval(&self, t: f64) -> f64 {
        let last = self.coeffs.len() - 1;
        let i = self
            .nodes
            .partition_point(|&x| x <= t)
            .saturating_sub(1)
            .min(last);
        self.eval_in(i, t)
    }

    /// The cubic of interval `i` at `t`, inside the interval or not, as C
    /// evaluates it (`polynom`). Panics if there is no interval `i`.
    pub fn eval_in(&self, i: usize, t: f64) -> f64 {
        let [m0, m1, m2, m3] = self.coeffs[i];
        let s = t - self.nodes[i];
        m0 + m1 * s + m2 * s * s + m3 * s * s * s
    }
}

/// Cubic Hermite pieces from values `f` and node slopes `d` (the coefficient
/// formulas shared by `interpH` and `interpS`).
fn cubic_coeffs(x: &[f64], f: &impl Fn(f64) -> f64, d: &[f64]) -> Vec<[f64; 4]> {
    let r = |y: f64, x: f64| (f(y) - f(x)) / (y - x);
    (0..x.len() - 1)
        .map(|i| {
            let h = x[i + 1] - x[i];
            let ri = r(x[i + 1], x[i]);
            [
                f(x[i]),
                d[i],
                (3.0 * ri - 2.0 * d[i] - d[i + 1]) / h,
                (d[i + 1] + d[i] - 2.0 * ri) / h / h,
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cubic(x: f64) -> f64 {
        x * x * x - 2.0 * x + 1.0
    }

    fn dcubic(x: f64) -> f64 {
        3.0 * x * x - 2.0
    }

    #[test]
    fn uniform_nodes_include_both_ends() {
        assert_eq!(
            nodes(NodeMode::Uniform, -5.0, 5.0, 6),
            [-5.0, -3.0, -1.0, 1.0, 3.0, 5.0]
        );
    }

    #[test]
    fn chebyshev_nodes_are_increasing_symmetric_and_inside() {
        let x = nodes(NodeMode::Chebyshev, -5.0, 5.0, 7);
        assert!(x.windows(2).all(|w| w[0] < w[1]));
        assert!(x[0] > -5.0 && x[6] < 5.0);
        for i in 0..7 {
            assert!((x[i] + x[6 - i]).abs() < 1e-12);
        }
        assert!(x[3].abs() < 1e-12);
    }

    #[test]
    fn both_interpolants_reproduce_a_cubic_on_any_nodes() {
        for mode in [NodeMode::Uniform, NodeMode::Chebyshev] {
            let x = nodes(mode, -2.0, 3.0, 6);
            for p in [
                Piecewise::hermite(x.clone(), cubic, dcubic),
                Piecewise::spline(x.clone(), cubic, dcubic),
            ] {
                for k in 0..=50 {
                    let t = -2.0 + 5.0 * k as f64 / 50.0;
                    assert!((p.eval(t) - cubic(t)).abs() < 1e-12, "{mode:?} {t}");
                }
            }
        }
    }

    #[test]
    fn spline_has_continuous_second_derivative() {
        let x = nodes(NodeMode::Chebyshev, 0.0, 3.0, 8);
        let p = Piecewise::spline(x, f64::sin, f64::cos);
        for i in 0..p.coeffs().len() - 1 {
            let h = p.nodes()[i + 1] - p.nodes()[i];
            let [_, _, m2, m3] = p.coeffs()[i];
            let left = 2.0 * m2 + 6.0 * m3 * h;
            let right = 2.0 * p.coeffs()[i + 1][2];
            assert!(
                (left - right).abs() < 1e-9,
                "node {}: {left} != {right}",
                i + 1
            );
        }
    }

    #[test]
    fn two_nodes_give_one_piece() {
        let p = Piecewise::spline(vec![0.0, 1.0], cubic, dcubic);
        assert_eq!(p.coeffs().len(), 1);
        assert!((p.eval(0.5) - cubic(0.5)).abs() < 1e-12);
    }

    #[test]
    fn insert_splits_the_widest_gap_and_remove_undoes_it() {
        let mut x = vec![-5.0, 0.0, 5.0];
        insert(&mut x);
        assert_eq!(x, [-5.0, -2.5, 0.0, 5.0], "the first of two widest gaps");
        let mut back = x.clone();
        remove(&mut back);
        assert_eq!(back, [-5.0, 0.0, 5.0], "n then b");
        insert(&mut x);
        assert_eq!(x, nodes(NodeMode::Uniform, -5.0, 5.0, 5));
        remove(&mut x);
        assert_eq!(x, [-5.0, 0.0, 2.5, 5.0], "the first of three alike");
        let mut x = vec![-5.0, 4.0, 4.5, 5.0];
        insert(&mut x);
        assert_eq!(x, [-5.0, -0.5, 4.0, 4.5, 5.0]);
        remove(&mut x);
        assert_eq!(
            x,
            [-5.0, -0.5, 4.0, 5.0],
            "4.5 is closest to its neighbours"
        );
        let mut ends = vec![-1.0, 1.0];
        remove(&mut ends);
        assert_eq!(ends, [-1.0, 1.0], "the ends stay");
        insert(&mut ends);
        assert_eq!(ends, [-1.0, 0.0, 1.0]);
    }

    #[test]
    fn eval_extends_end_pieces() {
        let p = Piecewise::hermite(vec![0.0, 1.0, 2.0], cubic, dcubic);
        assert!((p.eval(-0.5) - cubic(-0.5)).abs() < 1e-12);
        assert!((p.eval(2.5) - cubic(2.5)).abs() < 1e-12);
    }
}
