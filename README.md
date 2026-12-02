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

Phase 3. There is no window yet; frames render headless.
- `dgx-math` is ported and matches the C version: camera, interpolation, the
  boundary value problem and the grid solvers.
- `dgx-expr` compiles expressions in tinyexpr's grammar into thread-safe
  closures.
- `dgx-render` rasterizes and shades a frame's draw list exactly as the C
  version does: replaying C's rasterizer commands reproduces its colour and
  depth buffers bit for bit.
- `dgx-plot` draws 3D variant 1, the surface `z = u(x, y)` with its axes,
  floor grid, contours and iso-curves; its geometry and frames match C's bit
  for bit. The other plot types are still to port.
- `dgx-app` holds the state and its commands, and renders a frame.

## Layout

| Crate | Role | Ported from |
|---|---|---|
| [`dgx-math`](crates/dgx-math) | camera and rotations, interpolation, solvers | `DX.c`, `interpolation.c`, `DGraphX.c` |
| [`dgx-expr`](crates/dgx-expr) | expression slots, compiled to thread-safe closures | tinyexpr, `compile_functions` |
| [`dgx-render`](crates/dgx-render) | canvas, clipping, raster, shading | `FB_*` in `Xfun.c`, `rasterTriA` |
| [`dgx-plot`](crates/dgx-plot) | tessellation per plot type, caches | `DrawGraph3DX`, `ParametricCurve3D`, ... |
| [`dgx-app`](crates/dgx-app) | `AppState`, `Command`, `update`, the `dgraphx` binary | `DGraphX.c` key handling, `DrawWindow` |
| [`dgx-golden`](crates/dgx-golden) | reader for the golden data (test support) | |

Only `dgx-app` will depend on windowing crates; everything else runs
headless, so it can be tested in CI. [`tests/golden/`](tests/golden) holds
reference data produced by the C version's headless dump; regenerate it with
`scripts/sync-goldens.sh <path-to-DGraphX>`.

## Build

Needs Rust 1.85 or newer, and no system libraries for now.

```sh
cargo test --workspace
cargo run -p dgx-app -- --dump frame.png --variant 1   # headless frame, 800x700
```

## Licence

MIT, like DGraphX. See [LICENSE](LICENSE).
