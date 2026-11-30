//! Random input never makes compiling or evaluating panic. A cheap, stable
//! companion to the `fuzz/` target, which needs nightly Rust.

use dgx_expr::Expr;

/// Fragments that make random strings likely to parse.
const PIECES: &[&str] = &[
    "x", "y", "1", "0", "2.5", ".5", "1e3", "1e", "+", "-", "*", "/", "%", "^", ",", "(", ")", " ",
    "sin", "sqrt ", "pow(", "atan2(", "fac(", "ncr(", "pi", "e", "log", "abs", "#", "π", "z",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn random_input_never_panics() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut compiled = 0;
    for _ in 0..200_000 {
        let len = (rng.next() % 24) as usize;
        let src: String = (0..len)
            .map(|_| PIECES[(rng.next() % PIECES.len() as u64) as usize])
            .collect();
        if let Ok(e) = Expr::compile(&src, &["x", "y"]) {
            compiled += 1;
            // Any value is fine (NaN included); it must just not panic.
            std::hint::black_box(e.eval(&[0.5, -1.5]));
        }
    }
    // Random token strings rarely parse (about 2% here); make sure enough
    // do that evaluation is exercised too.
    assert!(compiled > 1_000, "only {compiled} inputs compiled");
}

#[test]
fn errors_stay_inside_the_source() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for _ in 0..50_000 {
        let len = (rng.next() % 16) as usize;
        let src: String = (0..len)
            .map(|_| PIECES[(rng.next() % PIECES.len() as u64) as usize])
            .collect();
        if let Err(e) = Expr::compile(&src, &["x", "y"]) {
            assert!(e.position <= src.len(), "{src:?}: {e}");
            assert!(src.is_char_boundary(e.position), "{src:?}: {e}");
        }
    }
}
