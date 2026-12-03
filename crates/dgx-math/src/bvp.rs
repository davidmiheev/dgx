//! Boundary value problem of 2D variant 5, ported from `solveEq` and `shoot`
//! in `interpolation.c`.
//!
//! ```text
//! -u'' + 6u = g(x) on [0, 1],   u(0) = 0,   ∫₀¹ u (sin x + u²) dx = 0
//! ```
//!
//! Solved by shooting: march the central-difference scheme from `u(0) = 0`
//! and a guess for `u(h)`, evaluate the integral condition by the trapezoid
//! rule, and bisect on the guess between 5 and -1 until the integral is below
//! `1e-5` (at most 100 rounds).
//!
//! The port keeps C's call order: the returned points are those of the last
//! shot, as in C. It does not copy two C bugs: equation 1 was labelled
//! `exp(x)` but solved with `100 sin(20x)` (labels now come from the
//! equation), and `solveEq` wrote `res.txt` and printed every frame.

use glam::DVec2;

/// Stop when the integral condition is this small.
const TOLERANCE: f64 = 1e-5;

/// Most bisection rounds (`N_ITER` in C).
const MAX_ROUNDS: usize = 100;

/// The right-hand side `g` (`Tab` cycles through them in C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Equation {
    /// `g(x) = 100 sin(20x)` (equation 1).
    #[default]
    Sin,
    /// `g(x) = exp(x/2)` (equation 2).
    ExpHalf,
    /// `g(x) = exp(x²)` (equation 3).
    ExpSquare,
}

impl Equation {
    /// All equations, in `Tab` order.
    pub const ALL: [Equation; 3] = [Equation::Sin, Equation::ExpHalf, Equation::ExpSquare];

    /// The equation as C shows it on screen, after "Equation: ".
    pub fn label(self) -> &'static str {
        match self {
            Equation::Sin => "-u'' + 6u = 100sin(20x)",
            Equation::ExpHalf => "-u'' + 6u = exp(x/2)",
            Equation::ExpSquare => "-u'' + 6u = exp(x^2)",
        }
    }

    /// `g(x)`.
    pub fn rhs(self, x: f64) -> f64 {
        match self {
            Equation::Sin => 100.0 * (20.0 * x).sin(),
            Equation::ExpHalf => (x / 2.0).exp(),
            Equation::ExpSquare => (x * x).exp(),
        }
    }

    /// The next equation (`Tab`).
    pub fn next(self) -> Equation {
        match self {
            Equation::Sin => Equation::ExpHalf,
            Equation::ExpHalf => Equation::ExpSquare,
            Equation::ExpSquare => Equation::Sin,
        }
    }
}

/// Solve on `n` evenly spaced points; returns the points `(x, u(x))`.
///
/// # Panics
///
/// If `n < 2`.
pub fn solve(equation: Equation, n: usize) -> Vec<DVec2> {
    assert!(n >= 2, "need at least 2 points, got {n}");
    let (mut c, mut d) = (5.0, -1.0);
    let (mut x, mut points) = shoot(equation, c, n);
    let mut round = 0;
    while x.abs() > TOLERANCE && round < MAX_ROUNDS {
        let (a, _) = shoot(equation, c, n);
        let (b, pb) = shoot(equation, d, n);
        points = pb;
        if a * b < 0.0 {
            let mid = c / 2.0 + d / 2.0;
            let (xm, pm) = shoot(equation, mid, n);
            x = xm;
            points = pm;
            // Replace the end whose condition has the same sign as the middle
            // (a NaN middle takes the second branch, as in C).
            if x != 0.0 {
                if x < 0.0 {
                    if a < b { c = mid } else { d = mid }
                } else if a < b {
                    d = mid
                } else {
                    c = mid
                }
            }
        }
        round += 1;
    }
    points
}

/// March from `u(0) = 0`, `u(h) = guess`; returns the integral condition and
/// the points.
fn shoot(equation: Equation, guess: f64, n: usize) -> (f64, Vec<DVec2>) {
    let h = 1.0 / (n - 1) as f64;
    let mut points = vec![DVec2::ZERO; n];
    let (mut u0, mut u1) = (0.0, guess);
    let mut res = 0.0;
    for (i, point) in points.iter_mut().enumerate().take(n - 2) {
        res += h
            * (u0 * ((i as f64 * h).sin() + u0 * u0) / 2.0
                + u1 * (((i + 1) as f64 * h).sin() + u1 * u1) / 2.0);
        *point = DVec2::new(i as f64 / (n - 1) as f64, u0);
        let x = (i + 1) as f64 * h;
        let u2 = (6.0 * h * h + 2.0) * u1 - equation_term(equation, x, i + 1, h) * h * h - u0;
        (u0, u1) = (u1, u2);
    }
    res += h
        * ((u0 * (((n - 2) as f64 * h).sin() + u0 * u0)) / 2.0
            + (u1 * (1f64.sin() + u1 * u1)) / 2.0);
    points[n - 2] = DVec2::new((n - 2) as f64 / (n - 1) as f64, u0);
    points[n - 1] = DVec2::new(1.0, u1);
    (res, points)
}

/// `g` at node `k`, computed as C does for each equation.
fn equation_term(equation: Equation, x: f64, k: usize, h: f64) -> f64 {
    match equation {
        // 100*sin(20*(i+1)*h): (20*(i+1)) is an integer product in C.
        Equation::Sin => 100.0 * ((20 * k) as f64 * h).sin(),
        Equation::ExpHalf => (x / 2.0).exp(),
        // exp((i+1)*h*(i+1)*h), evaluated left to right.
        Equation::ExpSquare => (k as f64 * h * k as f64 * h).exp(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solution_satisfies_the_scheme() {
        for equation in Equation::ALL {
            let n = 41;
            let p = solve(equation, n);
            let h = 1.0 / (n - 1) as f64;
            assert_eq!(p[0], DVec2::ZERO);
            assert_eq!(p[n - 1].x, 1.0);
            for i in 1..n - 1 {
                let lhs = -(p[i + 1].y - 2.0 * p[i].y + p[i - 1].y) / (h * h) + 6.0 * p[i].y;
                let rhs = equation.rhs(p[i].x);
                assert!(
                    (lhs - rhs).abs() < 1e-6 * rhs.abs().max(1.0),
                    "{equation:?} {i}: {lhs} {rhs}"
                );
            }
        }
    }

    #[test]
    fn integral_condition_holds() {
        for equation in Equation::ALL {
            let p = solve(equation, 41);
            let integral: f64 = p
                .windows(2)
                .map(|w| {
                    (w[1].x - w[0].x)
                        * (w[0].y * (w[0].x.sin() + w[0].y * w[0].y)
                            + w[1].y * (w[1].x.sin() + w[1].y * w[1].y))
                        / 2.0
                })
                .sum();
            assert!(integral.abs() <= TOLERANCE, "{equation:?}: {integral}");
        }
    }

    #[test]
    fn tab_cycles_through_all_equations() {
        let mut e = Equation::default();
        for expected in [Equation::ExpHalf, Equation::ExpSquare, Equation::Sin] {
            e = e.next();
            assert_eq!(e, expected);
        }
    }
}
