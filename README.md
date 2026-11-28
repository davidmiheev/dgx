# dgx

The Rust port of [DGraphX](https://github.com/davidmiheev/DGraphX), a small 2D
and 3D grapher with its own software z-buffer renderer. The goal is feature
parity with the C version first, then new features, keeping what makes
DGraphX what it is: software rendering, few dependencies, fast on slow
machines.

- Design and parity checklist: [`RUST-MIGRATION.md` in DGraphX][plan]
- Steps and progress: [`docs/STEPS.md`](docs/STEPS.md)
- If we ever want GPU rendering: [`docs/GPU.md`](docs/GPU.md)

[plan]: https://github.com/davidmiheev/DGraphX/blob/master/RUST-MIGRATION.md

## Status

Phase 0, scaffold. There is no window yet. The camera is ported; the rest of
the crates hold their types and the C functions still to port.

## Layout

| Crate | Role | Ported from |
|---|---|---|
| [`dgraphx-math`](crates/dgraphx-math) | camera and rotations, interpolation, solvers | `DX.c`, `interpolation.c`, `DGraphX.c` |
| [`dgraphx-expr`](crates/dgraphx-expr) | expression slots, compiled to thread-safe closures | tinyexpr, `compile_functions` |
| [`dgraphx-render`](crates/dgraphx-render) | canvas, clipping, raster, shading | `FB_*` in `Xfun.c`, `rasterTriA` |
| [`dgraphx-plot`](crates/dgraphx-plot) | tessellation per plot type, caches | `DrawGraph3DX`, `ParametricCurve3D`, ... |
| [`dgraphx-app`](crates/dgraphx-app) | `AppState`, `Command`, `update`, the `dgraphx` binary | `DGraphX.c` key handling, `DrawWindow` |

Only `dgraphx-app` will depend on windowing crates; everything else runs
headless, so it can be tested in CI. [`tests/golden/`](tests/golden) will hold
reference data produced by the C version.

## Build

Needs Rust 1.85 or newer, and no system libraries for now.

```sh
cargo test --workspace
cargo run -p dgraphx-app -- --dump frame.ppm   # headless frame, 800x700
```

## Licence

MIT, like DGraphX. See [LICENSE](LICENSE).
