# Fuzzing

cargo-fuzz targets, outside the workspace because they need nightly Rust.

```sh
rustup toolchain install nightly
cargo install cargo-fuzz
cd fuzz
cargo +nightly fuzz run parse -- -dict=expr.dict -max_total_time=300
```

- `parse`: compiles arbitrary input as an expression in `x` and `y`, and
  evaluates it when it compiles. It must never panic, hang or overflow the
  stack. Seed it with the tinyexpr corpus
  (`crates/dgx-expr/tests/data/tinyexpr_corpus.rs`) for a faster start.

`crates/dgx-expr/tests/random_input.rs` is a smaller, stable version that runs
in CI.
