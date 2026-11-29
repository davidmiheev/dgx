//! Interpolation, the BVP and the grid solvers against the C version (steps
//! 1.2 and 1.3 in `docs/STEPS.md`), using the scenes in
//! `tests/golden/scenes.txt`.

use dgx_golden::{Golden, Value};
use dgx_math::bvp::{self, Equation};
use dgx_math::interp::{self, NodeMode, Piecewise};
use dgx_math::solvers::{self, Grid};

/// Interpolation and the BVP agree with C to about 1e-14. The grids agree to
/// about 1e-12: C's π is 3.14159265358, the port uses the full constant.
const TOL: f64 = 1e-9;

/// 2D mode interpolates on [-5, 5] (`a`, `b` in C's `main`).
const INTERVAL: (f64, f64) = (-5.0, 5.0);

/// The default `f`, `10./x/x-9./x`, evaluated as tinyexpr does (left to right).
fn f(x: f64) -> f64 {
    10.0 / x / x - 9.0 / x
}

/// C's `df`: a central difference of `f` with step 1e-6.
fn df(x: f64) -> f64 {
    let h = 1e-6;
    (f(x + h) - f(x - h)) / (2.0 * h)
}

fn assert_close(scene: &str, what: &str, actual: &[f64], expected: &Value) {
    assert_eq!(actual.len(), expected.data.len(), "{scene}: {what} size");
    for (k, (&a, &e)) in actual.iter().zip(&expected.data).enumerate() {
        assert!(
            dgx_golden::close(a, e, TOL),
            "{scene}: {what}[{}][{}] = {a}, C has {e}",
            k / expected.cols,
            k % expected.cols
        );
    }
}

fn int(golden: &Golden, name: &str) -> usize {
    let v = golden.value(name).scalar();
    assert!(v >= 0.0 && v.fract() == 0.0, "{name} = {v}");
    v as usize
}

#[test]
fn f_and_df_match_tinyexpr() {
    let golden = dgx_golden::load("expressions");
    for (name, func) in [("expr.f", f as fn(f64) -> f64), ("expr.df", df)] {
        let samples = golden.value(name);
        for row in 0..samples.rows {
            let (x, expected) = (samples.at(row, 0), samples.at(row, 1));
            assert!(
                dgx_golden::close(func(x), expected, TOL),
                "{name}({x}) = {}, C has {expected}",
                func(x)
            );
        }
    }
}

#[test]
fn interpolation() {
    for scene in [
        "2d-1",
        "2d-1-markers",
        "2d-1-n10",
        "2d-1-chebyshev",
        "2d-2",
        "2d-2-chebyshev",
    ] {
        let golden = dgx_golden::load(scene);
        let mode = match int(&golden, "state.node_mode") {
            1 => NodeMode::Uniform,
            3 => NodeMode::Chebyshev,
            m => panic!("{scene}: node mode {m}"),
        };
        let n = int(&golden, "state.nodes");
        let nodes = interp::nodes(mode, INTERVAL.0, INTERVAL.1, n);
        assert_close(scene, "nodes", &nodes, golden.value("interp.nodes"));

        let piecewise = match int(&golden, "state.variant") {
            1 => Piecewise::hermite(nodes, f, df),
            2 => Piecewise::spline(nodes, f, df),
            v => panic!("{scene}: variant {v}"),
        };
        let coeffs: Vec<f64> = piecewise.coeffs().iter().flatten().copied().collect();
        assert_close(scene, "coeffs", &coeffs, golden.value("interp.coeffs"));
    }
}

#[test]
fn boundary_value_problem() {
    for scene in ["2d-5", "2d-5-eq2", "2d-5-eq3"] {
        let golden = dgx_golden::load(scene);
        let equation = Equation::ALL[int(&golden, "state.coefficient") - 1];
        let points = bvp::solve(equation, int(&golden, "state.nodes"));
        let flat: Vec<f64> = points.iter().flat_map(|p| [p.x, p.y]).collect();
        assert_close(scene, "solution", &flat, golden.value("bvp.solution"));
    }
}

#[test]
fn grid_solvers() {
    for scene in ["3d-5", "3d-6", "3d-6-n20", "3d-7", "3d-7-n20"] {
        let golden = dgx_golden::load(scene);
        let n = int(&golden, "state.ngrid");
        let max_iter = int(&golden, "state.max_iter");
        // Tab: 3D parameter 1, 0.1, 0.01.
        let coeff = [1.0, 0.1, 0.01][int(&golden, "state.coefficient") - 1];

        let mut grid = Grid::initial(n);
        let sweeps = match int(&golden, "state.variant") {
            5 => {
                grid = Grid::exact(n);
                None
            }
            6 => Some(solvers::seidel_gauss(&mut grid, coeff, max_iter)),
            7 => Some(solvers::richardson(&mut grid, coeff, max_iter)),
            v => panic!("{scene}: variant {v}"),
        };
        if let Some(sweeps) = sweeps {
            assert_eq!(
                sweeps,
                int(&golden, "solver.iterations"),
                "{scene}: iterations"
            );
        }
        assert_close(scene, "grid", grid.values(), golden.value("solver.grid"));
        let error = golden.value("solver.error").scalar();
        assert!(
            dgx_golden::close(grid.max_error(), error, TOL),
            "{scene}: error {} != {error}",
            grid.max_error()
        );
    }
}
