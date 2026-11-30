//! Compile and evaluate arbitrary input: must never panic, hang or overflow
//! the stack.
//!
//!   cargo +nightly fuzz run parse -- -dict=fuzz/expr.dict

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        if let Ok(expr) = dgx_expr::Expr::compile(src, &["x", "y"]) {
            std::hint::black_box(expr.eval(&[0.5, -1.5]));
        }
    }
});
