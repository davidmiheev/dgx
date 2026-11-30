# Expression engines: benchmark and tinyexpr compatibility

The evidence for [decision 0001](../../docs/decisions/0001-expression-engine.md).
This is a standalone crate, not a workspace member, so its dependencies never
reach the real crates.

```sh
cargo run --release
```

It prints Markdown tables in three parts:
- speed on DGraphX's default expressions (331,776 points each);
- compatibility with tinyexpr on the corpus in
  `crates/dgx-expr/tests/data/tinyexpr_corpus.rs` (shared with dgx-expr's tests);
- sample error messages.

`src/handrolled.rs` is the prototype of the chosen engine.

## C reference and baseline

The corpus is generated from the real tinyexpr. To regenerate it, or to time C
tinyexpr on the same workloads, use a DGraphX checkout:

```sh
cc -O2 -o tinyexpr_ref tinyexpr_ref.c ../../../DGraphX/tinyexpr.c -I../../../DGraphX -lm
./tinyexpr_ref > ../../crates/dgx-expr/tests/data/tinyexpr_corpus.rs
cc -O2 -o tinyexpr_bench tinyexpr_bench.c ../../../DGraphX/tinyexpr.c -I../../../DGraphX -lm
./tinyexpr_bench
```
