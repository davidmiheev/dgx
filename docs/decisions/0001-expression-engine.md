# 0001. Expression engine

- **Status:** accepted (2026-11-30, dgx#4); implemented in `dgx-expr` (step 1.5)
- **Date:** 2026-11-29
- **Step:** 1.4 in [`docs/STEPS.md`](../STEPS.md)

## Context

DGraphX evaluates user-typed expressions (`f`, `u`, `v`, `w`, `cx`..`pz`) with
tinyexpr, through shared globals, so tessellation runs on one thread. The port
needs an engine whose compiled expressions are `Fn + Send + Sync`, so surfaces
can be tessellated in parallel. The migration plan names three candidates and
the criteria:

- speed on one surface rebuild, about 330k evaluations;
- `Send + Sync`;
- error positions;
- maintenance;
- derivatives, a nice-to-have: exact normals and `df` instead of finite differences.

Two more criteria emerged from the comparison:

- **tinyexpr compatibility,** so expressions users already type keep their meaning;
- **licence,** since `evalexpr` moved from MIT to AGPL-3.0 at version 12.

## What was measured

[`benches/expr-engines`](../../benches/expr-engines) (standalone crate,
`cargo run --release`) compares:

- **hand-written:** a ~500-line prototype with tinyexpr's grammar. One parser feeds three
  evaluators: a tree walk, a tree of closures (what tinyexpr does with function
  pointers) and a stack machine.
- **`exmex` 0.21:** MIT/Apache, maintained, can differentiate.
- **`evalexpr` 11.3.1:** the last MIT release. It needed shims for tinyexpr's function names.
- **`fasteval` 0.2.4:** unmaintained since 2020, included for speed. It needed shims for
  `sqrt`, `exp` and others.
- **C tinyexpr:** what DGraphX uses today (`tinyexpr_bench.c`).
- **native Rust:** a hand-coded closure, as the lower bound.

The **workloads** are DGraphX's default expressions on 576² = 331,776 points:
`u` (the variant-1 surface), `px` (the variant-3 parametric surface) and
`f` (the 2D graph).

The **compatibility corpus** has 57 cases. They are the default expressions, plus
precedence, functions with and without parentheses, number formats, the comma
operator, special values and rejected input. The expected results come from the
real tinyexpr (`tinyexpr_ref.c` → `src/corpus.rs`).

The machine was a 4-core cloud container: Rust 1.100 `--release` and `gcc -O2`. Times are
the median of 9 passes. They varied by up to ~25% between runs; the ranking
did not change.

## Results

### Speed, `u` (surface rebuild)

| Engine | ns/eval | ms/rebuild, 1 thread | ms/rebuild, 4 threads |
|---|---:|---:|---:|
| native Rust (lower bound) | 21 | 7.0 | 2.0 |
| **hand-written, closures** | **49** | **16.1** | **6.9** |
| hand-written, stack machine | 72 | 24.0 | 10.3 |
| hand-written, tree walk | 105 | 34.8 | 11.8 |
| exmex 0.21 | 99 | 32.7 | 13.2 |
| C tinyexpr (today) | 99 | 32.7 | not thread-safe |
| fasteval 0.2 | 229 | 76.1 | not `Sync` |
| evalexpr 11.3 | 1370 | 454.6 | not `Sync` |

On `px`, closures took 59 ns against 113 (exmex) and 103 (C). On `f`, closures
took 12 ns against 46 (exmex) and 24 (C).

### Compatibility with tinyexpr (57 cases)

| Engine | Passed | Differences |
|---|---:|---|
| **hand-written** | **57** | none |
| exmex 0.21 | 45 | Rejects `1e3*x` and `1.5e-2` (no scientific notation). `log(100)` = 4.6, because `log` is ln. No `%`, `pow`, `pi`, `fac`, `ncr`, `npr`, or comma operator. |
| evalexpr 11.3 | 47 | Integer arithmetic: `1+2*3-4/5` = 7, and `1/0` is an error. `-2^2` = -4. No `fac`, `ncr`, `npr`, or comma operator. |
| fasteval 0.2 | 47 | `2^3^2` = 512 (right-associative). `0/0` = 1. No function calls without parentheses (`sin x`). No `fac`, `ncr`, `npr`, or comma operator. |

### Other criteria

| | hand-written | exmex | evalexpr 11 | fasteval |
|---|---|---|---|---|
| `Send + Sync` compiled form | yes | yes | no (mutable context per call) | no (namespace callback) |
| Error position | byte offset, short message | message without position | message without position | message without position |
| Derivatives | not yet (feasible, below) | yes (`partial` feature) | no | no |
| Licence | ours (MIT) | MIT/Apache-2.0 | MIT (11.x only; 12+ AGPL-3.0) | MIT |
| Maintained | by us | yes | 11.x frozen | no (last release 2020) |
| Dependencies | 0 | 7 | 0 | 0 |

## Decision

Write the engine in `dgx-expr`: tinyexpr's grammar with its default options
(`^` left-associative, unary minus binding tighter than `^`, `log` = log10).
Parse to a syntax tree with constant folding, then compile it to a tree of
`Send + Sync` closures.

Why:

- **It's the only candidate that keeps every expression's meaning.** `exmex` would
  silently change `log(...)`. `evalexpr` would silently change `4/5`. `fasteval`
  would silently change `2^3^2` and `0/0`.
- **It's the fastest:** about 2x faster than C tinyexpr and `exmex` on one thread.
  Because it's thread-safe, a surface rebuild drops from ~33 ms in C to ~7 ms on
  4 threads.
- **It has error positions and no dependencies,** which fits the project's
  small-footprint goal.

Closures rather than a tree walk or a stack machine: they are 1.5-2x faster
here, and match tinyexpr's design.

## Consequences

- **Step 1.5** moves the prototype into `dgx-expr` and adds:
  - the corpus as a test;
  - a check against the golden `expressions.txt`;
  - a nesting-depth limit, so hostile input cannot overflow the stack;
  - a `cargo-fuzz` target.
- **Derivatives are not free.** Symbolic differentiation over the syntax tree is about
  100-150 lines. It's worth a later step for exact surface normals and `df`;
  until then, the C finite differences are kept, for parity.
- **Hexadecimal numbers are not supported.** tinyexpr accepted `0x1F` only because
  it reads numbers with `strtod`.
- **If tessellation becomes the bottleneck,** a further option is to compile to
  closures that evaluate a whole row of points per call. That amortises the
  dynamic dispatch, which is most of the gap to native code.
- **`benches/expr-engines` stays** as the record of this decision. It is not a
  workspace member, so its dependencies never reach the product.
