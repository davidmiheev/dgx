//! Compatibility with tinyexpr, on the corpus generated from the real tinyexpr
//! (`benches/expr-engines/tinyexpr_ref.c`), and on DGraphX's default
//! expressions sampled by the C version's headless dump.

#[path = "data/tinyexpr_corpus.rs"]
mod corpus;

use dgx_expr::{Expr, Slot};

/// Same libm functions on Linux; other platforms may differ in the last bits.
const TOL: f64 = 1e-12;

fn same(actual: f64, expected: f64) -> bool {
    dgx_golden::close(actual, expected, TOL)
}

#[test]
fn every_corpus_case_matches_tinyexpr() {
    let mut failures = Vec::new();
    for (src, expected) in corpus::CASES {
        let got = Expr::compile(src, &["x", "y"]).map(|e| e.eval(&[corpus::X, corpus::Y]));
        let ok = match (expected, &got) {
            (Ok(e), Ok(g)) => same(*g, *e),
            (Err(_), Err(_)) => true,
            _ => false,
        };
        if !ok {
            failures.push(format!("{src:?}: tinyexpr {expected:?}, dgx-expr {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn default_expressions_match_the_c_samples() {
    let golden = dgx_golden::load("expressions");
    for slot in Slot::ALL {
        let name = format!("expr.{}", slot.name());
        let samples = golden.value(&name);
        let arity = slot.vars().len();
        assert_eq!(samples.cols, arity + 1, "{name}");
        let expr = slot.compile(slot.default_source()).unwrap();
        for row in 0..samples.rows {
            let row = samples.row(row);
            let (args, expected) = (&row[..arity], row[arity]);
            let got = expr.eval(args);
            assert!(
                same(got, expected),
                "{name}{args:?} = {got}, C has {expected}"
            );
        }
    }
}
