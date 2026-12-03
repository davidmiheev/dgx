//! The solver demos of 3D variants 5 to 7: the exact solution (5),
//! Seidel-Gauss (6) and Richardson iteration (7) on an `ngrid` x `ngrid`
//! grid ([`dgx_math::solvers`]), and the lines C writes over them.
//!
//! [`state::prepare`](crate::state::prepare) solves before a frame when C
//! would ([`AppState::recompute`]), and the state keeps the
//! result ([`Solve`]); the renderer draws the grid and [`labels`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use dgx_math::solvers::{self, Grid};

use crate::state::AppState;

/// What a solver left: the grid, its error, the sweeps it took and how long.
#[derive(Clone, Debug, PartialEq)]
pub struct Solve {
    /// The values, `ngrid` x `ngrid`.
    pub grid: Arc<Grid>,
    /// Largest difference from the exact solution (`accuracy` in C).
    pub error: f64,
    /// Sweeps (`niter`).
    pub iterations: usize,
    /// Wall time of the solve. C measures CPU time (`clock()`).
    pub time: Duration,
}

/// The solver coefficient of `Tab`'s setting 1, 2 or 3 (`SetParameter` in
/// C): 1, 0.1 or 0.01.
pub fn coefficient(setting: u8) -> f64 {
    match setting {
        2 => 0.1,
        3 => 0.01,
        _ => 1.0,
    }
}

/// Run variant 6's or 7's solver from C's start (`init_val`) with the state's
/// grid size, coefficient and sweep cap; `None` for other variants.
pub fn run(state: &AppState) -> Option<Solve> {
    let method = match state.variant {
        6 => solvers::seidel_gauss,
        7 => solvers::richardson,
        _ => return None,
    };
    let mut grid = Grid::initial(state.ngrid);
    let start = Instant::now();
    let iterations = method(&mut grid, coefficient(state.coefficient), state.max_iter);
    let time = start.elapsed();
    Some(Solve {
        error: grid.max_error(),
        grid: Arc::new(grid),
        iterations,
        time,
    })
}

/// `x` with five decimals, cut, not rounded, as C's `dtoa(x, s, 5)` writes
/// it. (C writes `00.00000` for `0 < x < 0.00001`; this writes `0.00000`.)
pub fn decimal(x: f64) -> String {
    // C: `n = (int) deg*x`, which truncates toward zero.
    let n = (100_000.0 * x) as i64;
    let digits = format!("{:06}", n.unsigned_abs());
    let (whole, fraction) = digits.split_at(digits.len() - 5);
    let sign = if n < 0 { "-" } else { "" };
    format!("{sign}{whole}.{fraction}")
}

/// The lines C writes at the top left of variant 5, 6 or 7, from the
/// baseline at y = 20 down, 20 apart: the method and grid size, then for
/// the solvers the error, the sweeps and the time. Empty for other variants,
/// and for a solver without a result.
pub fn labels(state: &AppState) -> Vec<String> {
    let n = state.ngrid;
    let size = |method: &str| format!("[{method}] Size of grid: {n}x{n}");
    let method = match state.variant {
        5 => return vec![size("Solution")],
        6 => "Seidel Gauss",
        7 => "Richardson iter",
        _ => return Vec::new(),
    };
    let Some(solve) = &state.solve else {
        return Vec::new();
    };
    vec![
        size(method),
        format!("error: {}", decimal(solve.error)),
        format!("number of iterations: {}", solve.iterations),
        format!("time: {} sec", decimal(solve.time.as_secs_f64())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Mode;

    #[test]
    fn decimals_are_cut_like_c_dtoa() {
        // From C's golden images.
        assert_eq!(decimal(0.019922946321392743), "0.01992");
        assert_eq!(decimal(0.00011), "0.00011");
        // Cut, not rounded.
        assert_eq!(decimal(0.0045399), "0.00453");
        assert_eq!(decimal(2.5), "2.50000");
        assert_eq!(decimal(123.456789), "123.45678");
        assert_eq!(decimal(0.0), "0.00000");
        assert_eq!(decimal(-0.25), "-0.25000");
    }

    fn state(variant: u8) -> AppState {
        AppState {
            mode: Mode::ThreeD,
            variant,
            ..AppState::default()
        }
    }

    #[test]
    fn the_exact_solution_has_one_line() {
        assert_eq!(labels(&state(5)), ["[Solution] Size of grid: 10x10"]);
        assert!(run(&state(5)).is_none());
    }

    #[test]
    fn the_solvers_match_c_and_say_so() {
        // C's dump at 3d-6 and 3d-7: 10 x 10, coefficient 1, 1000 sweeps at most.
        for (variant, method, iterations, error) in [
            (6, "Seidel Gauss", 52, 0.019922946321392743),
            (7, "Richardson iter", 60, 0.019913672555238404),
        ] {
            let mut s = state(variant);
            let solve = run(&s).unwrap();
            assert_eq!(solve.iterations, iterations);
            // To 1e-12: C's π is 3.14159265358 (dgx-math's golden_numerics).
            assert!((solve.error - error).abs() < 1e-12, "{}", solve.error);
            s.solve = Some(solve);
            let lines = labels(&s);
            assert_eq!(lines[0], format!("[{method}] Size of grid: 10x10"));
            assert_eq!(lines[1], format!("error: {}", decimal(error)));
            assert_eq!(lines[2], format!("number of iterations: {iterations}"));
            assert!(lines[3].starts_with("time: 0.") && lines[3].ends_with(" sec"));
        }
    }

    #[test]
    fn tab_settings_are_c_coefficients() {
        assert_eq!([1, 2, 3].map(coefficient), [1.0, 0.1, 0.01]);
        let mut s = state(6);
        s.coefficient = 2;
        // C's dump at 3d-6-tab.
        assert_eq!(run(&s).unwrap().iterations, 39);
    }
}
