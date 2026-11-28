//! Iterative solvers for the 3D demo (variants 5-7), ported from
//! `interpolation.c` (`SeidelGauss`, `RichardsonIter`, `diff`, `err`,
//! `accuracy`) and `DGraphX.c` (`solution`, `init_val`).
//!
//! The problem, on the unit square with Dirichlet boundary values:
//!
//! ```text
//! coeff (-Δu) + (1 + sin(y²)) u = g,   u = sin(2πx) sin(2πy) / 2
//! ```
//!
//! `g` is built from the exact solution `u`, so the reported error is the true
//! error of the discrete solution and falls as O(h²). The grid is `n` x `n`,
//! row-major, row = y, column = x, `h = 1/(n - 1)`.
//!
//! Both solvers stop when the scaled residual `Σ r²/(n - 1)` drops to `1e-10`,
//! or after `max_iter` sweeps.
//!
//! The port keeps the C arithmetic so iteration counts and grids match the
//! golden data. Two quirks of the C Seidel-Gauss are kept on purpose: its
//! diagonal uses `sin(x²)` where the residual uses `sin(y²)`, and its forward
//! sweep couples the end of each row to the start of the next. Both only
//! change how fast it converges, not what it converges to.

use std::f64::consts::PI;

/// Residual threshold of both solvers (`err(..., 1e-10, n)` in C).
pub const TOLERANCE: f64 = 1e-10;

/// Smallest grid (`-` stops here in C).
pub const MIN_GRID: usize = 10;

/// Largest grid (`+` stops here in C).
pub const MAX_GRID: usize = 100;

/// Default sweep cap (`max_iter` in C, set with `i` -> `iters`).
pub const DEFAULT_MAX_ITER: usize = 1000;

/// Spectrum bounds passed to `RichardsonIter` by the C version.
pub const RICHARDSON_BOUNDS: (f64, f64) = (2.0, 8.0);

/// Order in which the 5 Chebyshev parameters are used (`d` in `RichardsonIter`).
const RICHARDSON_ORDER: [f64; 5] = [1.0, 9.0, 3.0, 7.0, 5.0];

/// The exact solution at grid point `(row, col)` (`solution` in C).
pub fn exact(row: usize, col: usize, n: usize) -> f64 {
    let m = (n - 1) as f64;
    (2.0 * PI * col as f64 / m).sin() * (2.0 * PI * row as f64 / m).sin() / 2.0
}

/// Right-hand side `g(x, y)` (`func` in C).
fn rhs(x: f64, y: f64, coeff: f64) -> f64 {
    (coeff * 8.0 * PI * PI + 1.0 + (y * y).sin()) * (2.0 * PI * x).sin() * (2.0 * PI * y).sin()
        / 2.0
}

/// An `n` x `n` grid of values, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    n: usize,
    values: Vec<f64>,
}

impl Grid {
    /// The exact solution everywhere (variant 5).
    ///
    /// # Panics
    ///
    /// If `n < 3`.
    pub fn exact(n: usize) -> Self {
        assert!(n >= 3, "grid needs at least 3 points per side");
        let values = (0..n * n).map(|k| exact(k / n, k % n, n)).collect();
        Self { n, values }
    }

    /// Exact boundary values and a zero interior: the solvers' start (`init_val` in C).
    pub fn initial(n: usize) -> Self {
        let mut grid = Self::exact(n);
        for row in 1..n - 1 {
            grid.values[row * n + 1..row * n + n - 1].fill(0.0);
        }
        grid
    }

    /// Points per side.
    pub fn n(&self) -> usize {
        self.n
    }

    /// All values, row-major.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// The value at `(row, col)`.
    pub fn at(&self, row: usize, col: usize) -> f64 {
        self.values[row * self.n + col]
    }

    /// Largest difference from the exact solution (`accuracy` in C).
    pub fn max_error(&self) -> f64 {
        let n = self.n;
        let mut res = (exact(0, 0, n) - self.values[0]).abs();
        for row in 0..n {
            for col in 0..n {
                let e = (exact(row, col, n) - self.values[row * n + col]).abs();
                if res < e {
                    res = e;
                }
            }
        }
        res
    }
}

/// Shared state of one solve: the scaled right-hand side of the interior.
struct System {
    n: usize,
    h: f64,
    coeff: f64,
    b: Vec<f64>,
}

impl System {
    fn new(n: usize, coeff: f64) -> Self {
        let h = 1.0 / (n - 1) as f64;
        let m = n - 2;
        let b = (0..m * m)
            .map(|k| {
                let (i, j) = (k / m, k % m);
                h * h * rhs((j + 1) as f64 * h, (i + 1) as f64 * h, coeff) / coeff
            })
            .collect();
        Self { n, h, coeff, b }
    }

    /// Scaled residual at interior point `(i, j)` (`diff` in C).
    fn residual(&self, a: &[f64], i: usize, j: usize) -> f64 {
        let (n, h) = (self.n, self.h);
        let potential = 1.0 + ((i * i) as f64 * h * h).sin();
        self.b[(i - 1) * (n - 2) + j - 1] - (4.0 + h * h * potential / self.coeff) * a[i * n + j]
            + a[i * n + j - 1]
            + a[i * n + j + 1]
            + a[(i - 1) * n + j]
            + a[(i + 1) * n + j]
    }

    /// Whether the residual is still above [`TOLERANCE`] (`err` in C).
    fn unconverged(&self, a: &[f64]) -> bool {
        let n = self.n;
        let mut res = 0.0;
        for i in 1..n - 1 {
            for j in 1..n - 1 {
                let r = self.residual(a, i, j);
                res += r * r / (n - 1) as f64;
            }
        }
        res > TOLERANCE
    }
}

/// Seidel-Gauss iteration (`SeidelGauss` in C). Returns the number of sweeps.
pub fn seidel_gauss(grid: &mut Grid, coeff: f64, max_iter: usize) -> usize {
    let n = grid.n;
    let system = System::new(n, coeff);
    let (h, m) = (system.h, n - 2);
    let diagonal = |k: usize| {
        let col = (k % m + 1) as f64;
        4.0 + (1.0 + (col * col * h * h).sin()) * h * h / coeff
    };
    let mut d = vec![0.0; m * m];
    let mut sweeps = 0;
    while system.unconverged(&grid.values) && sweeps < max_iter {
        sweeps += 1;
        for i in 1..n - 1 {
            for j in 1..n - 1 {
                d[(i - 1) * m + j - 1] = system.residual(&grid.values, i, j);
            }
        }
        for k in 0..m * m {
            d[k] = if k == 0 {
                d[k] / (4.0 + (1.0 + (h * h).sin()) * h * h / coeff)
            } else if k < m {
                (d[k] + d[k - 1]) / diagonal(k)
            } else {
                (d[k] + d[k - 1] + d[k - m]) / diagonal(k)
            };
        }
        for i in 1..n - 1 {
            for j in 1..n - 1 {
                grid.values[i * n + j] += d[(i - 1) * m + j - 1];
            }
        }
    }
    sweeps
}

/// Richardson iteration with 5 Chebyshev parameters for the spectrum
/// [`RICHARDSON_BOUNDS`] (`RichardsonIter` in C). Returns the number of
/// sweeps; a cycle of 5 may be cut short by `max_iter`.
pub fn richardson(grid: &mut Grid, coeff: f64, max_iter: usize) -> usize {
    let n = grid.n;
    let system = System::new(n, coeff);
    let (min, max) = RICHARDSON_BOUNDS;
    let tau = RICHARDSON_ORDER.map(|d| 2.0 / (max + min + (max - min) * (PI * d / 10.0).cos()));
    let mut sweeps = 0;
    while system.unconverged(&grid.values) && sweeps < max_iter {
        for &t in &tau {
            if sweeps >= max_iter {
                break;
            }
            for i in 1..n - 1 {
                for j in 1..n - 1 {
                    let r = system.residual(&grid.values, i, j);
                    grid.values[i * n + j] += t * r;
                }
            }
            sweeps += 1;
        }
    }
    sweeps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_grid_has_no_error_and_initial_grid_is_zero_inside() {
        assert_eq!(Grid::exact(12).max_error(), 0.0);
        let g = Grid::initial(12);
        assert_eq!(g.at(5, 7), 0.0);
        assert_eq!(g.at(0, 7), exact(0, 7, 12));
        assert_eq!(g.at(11, 3), exact(11, 3, 12));
    }

    #[test]
    fn both_solvers_converge_to_the_same_grid() {
        let mut a = Grid::initial(12);
        let mut b = Grid::initial(12);
        let na = seidel_gauss(&mut a, 1.0, DEFAULT_MAX_ITER);
        let nb = richardson(&mut b, 1.0, DEFAULT_MAX_ITER);
        assert!(na < DEFAULT_MAX_ITER && nb < DEFAULT_MAX_ITER, "{na} {nb}");
        for (x, y) in a.values().iter().zip(b.values()) {
            assert!((x - y).abs() < 1e-4, "{x} {y}");
        }
    }

    #[test]
    fn error_is_second_order() {
        let error = |n| {
            let mut g = Grid::initial(n);
            seidel_gauss(&mut g, 1.0, 10 * DEFAULT_MAX_ITER);
            g.max_error()
        };
        // h halves from 1/10 to 1/20: the error falls about 4x.
        let ratio = error(11) / error(21);
        assert!((3.5..4.5).contains(&ratio), "ratio {ratio}");
    }

    #[test]
    fn max_iter_caps_sweeps() {
        let mut g = Grid::initial(20);
        assert_eq!(seidel_gauss(&mut g, 1.0, 3), 3);
        let mut g = Grid::initial(20);
        assert_eq!(richardson(&mut g, 1.0, 7), 7);
    }
}
