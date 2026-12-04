# Golden data

Reference data produced by the C version,
[DGraphX](https://github.com/davidmiheev/DGraphX), with its headless dump
(`DGRAPHX_DUMP`, in `dump.c` there). The port is checked against it.

```
tests/golden/
├── SOURCE          # the DGraphX commit the set was generated from
├── scenes.txt      # the scene script that produced it (DGraphX's dump-scenes.txt)
├── data.txt        # the polyhedron it read for 3D variant 4 (DGraphX's data.txt)
├── numeric/        # one text file per scene, plus expressions.txt   (committed)
├── images/         # one PPM per scene                               (not committed)
└── fb/             # rasterizer dumps of `raster` scenes             (not committed)
```

## Updating

The set is frozen: the C version is retired, and `SOURCE` names its last
commit (step 4.9 in `docs/STEPS.md`). To get the images and rasterizer dumps,
which are not committed, check that commit out and run the script:

```sh
git -C ../DGraphX checkout "$(cat tests/golden/SOURCE)"
scripts/sync-goldens.sh ../DGraphX
```

It builds the DGraphX checkout, runs the dump under Xvfb, replaces `numeric/`,
`images/`, `fb/`, `scenes.txt` and `data.txt`, and writes the commit to
`SOURCE`; at that commit only the uncommitted files change. It refuses any
other commit unless given `--new-source`, and a checkout with uncommitted
changes unless given `--allow-dirty`, and then `SOURCE` ends in `-dirty`;
never commit such a set. Needs `make`, a C compiler, the X11 headers and
`xvfb-run` (Debian/Ubuntu: `build-essential libx11-dev xvfb xfonts-base`).

Never edit goldens by hand. Regenerate them and commit `SOURCE` with them.

Images (about 1.6 MB each) and rasterizer dumps (up to ~17 MB per scene) are
not committed: run the script to get them for the commit in `SOURCE`. Tests
that need them skip when they are absent; the image tests (Phase 2 in
`docs/STEPS.md`) will run the script in CI.

## Scene script (`scenes.txt`)

One command per line; `#` starts a comment. The program starts in 3D on the
title screen, at 800x700.

| Command | Meaning |
|---|---|
| `key <keysym> [count]` | Press a key `count` times (default 1). `keysym` is an X keysym name: `1`, `x`, `X`, `Right`, `Return`, `BackSpace`, `Tab`, `plus`, `minus`, `Control_L`, ... |
| `drag <button> <x> <y> <dx> <dy> <steps>` | Press `button` (1 left, 3 right) at `(x, y)`, move to `(x + dx*i/steps, y + dy*i/steps)` for `i = 1..steps` (integer division, truncating), release at `(x + dx, y + dy)`. Scripts keep `dx` and `dy` divisible by `steps`. |
| `scroll up\|down [count]` | Mouse wheel (buttons 4 and 5) at the window centre. |
| `shot <scene>` | Draw a full-quality frame and write `numeric/<scene>.txt` and `images/<scene>.ppm`. |
| `coarse <scene>` | The same, drawn as a coarse (interactive) frame. |
| `raster <scene>` | Like `shot`, and also dump the rasterizer's input and output for the frame to `fb/` (below). |

Every input that asks for a redraw is followed by a full-quality redraw, as
the interactive program does once input stops. To reproduce a scene, replay
the script from the start up to its `shot`: state carries over between scenes.

## Numeric files

Text, UTF-8, `\n` line ends. Lines starting with `#` are comments (the first
two are `# DGraphX golden v1` and `# scene <name>`). The rest is a sequence of
values, each a header line and its rows:

```
<name> <rows> <cols>
<cols numbers>      # repeated <rows> times
```

Numbers are separated by single spaces and printed with 17 significant digits
(`%.17g`), so every `f64` round-trips exactly. NaN is `nan`, infinities are
`inf` and `-inf`. Names are unique within a file. Matrices are row-major.

### Per-scene values

| Name | Shape | Meaning |
|---|---|---|
| `state.dim` | 1x1 | 2 or 3 |
| `state.variant` | 1x1 | 0 (title) to 7 |
| `state.show_axes` | 1x1 | `Enter`: 3D axes, 2D node markers |
| `state.hide_plot` | 1x1 | `Backspace` |
| `state.rotation_axis` | 1x1 | keyboard rotation axis: 1 X, 2 Y, 3 Z; in 2D, 1 shows grid lines |
| `state.shaded` | 1x1 | `L`: 1 shaded, 0 colour by height |
| `state.light_mode` | 1x1 | `l`: arrows move the light |
| `state.coefficient` | 1x1 | `Tab`: 3D parameter (1, 0.1, 0.01), 2D variant 5 equation |
| `state.arrow_target` | 1x1 | `s`/`f`: `Up`/`Down` move the camera (1) or the screen (2) |
| `state.light_iter` | 1x1 | light angle in degrees |
| `state.node_mode` | 1x1 | interpolation nodes: 1 uniform, 3 Chebyshev |
| `state.nodes` | 1x1 | number of interpolation nodes |
| `state.ngrid` | 1x1 | solver grid size |
| `state.max_iter` | 1x1 | solver iteration cap |
| `state.phong`, `state.grid`, `state.refine` | 1x1 | `P`, `G`, `R` toggles |
| `view.window` | 1x4 | 2D view: `xmin xmax ymin ymax` |
| `view.scale` | 1x2 | 2D units per pixel: `xc yc` |
| `view.grid` | 1x5 | 2D grid lines: their level (`key_1` in `DX.c`; `2^-level` units apart), then the window it was set at, `left right down up` |
| `camera.rotation` | 3x3 | `M`, world to camera space |
| `camera.distances` | 1x2 | `cameraPos screenPos` |
| `camera.centre` | 1x3 | centre of the plotted object |
| `interp.nodes` | 1xn | 2D variants 1 and 2: node positions |
| `interp.coeffs` | (n-1)x4 | 2D variants 1 and 2: on interval `i`, `m0 + m1 t + m2 t² + m3 t³` with `t = x - nodes[i]` |
| `bvp.solution` | nx2 | 2D variant 5: points `(x, u(x))` |
| `solver.grid` | ngrid x ngrid | 3D variants 5-7: the grid |
| `solver.error` | 1x1 | 3D variants 5-7: max error against the exact solution |
| `solver.iterations` | 1x1 | 3D variants 6 and 7 |

### `expressions.txt`

The default expressions sampled on fixed grids, one row per sample with the
inputs first and the value last: `expr.f` and `expr.df` (finite difference)
at `x = -5 + i/4`, `i = 0..40` (`x = 0` is a pole: `nan`); `expr.u`, `expr.v`,
`expr.w` at integer `x, y` in [-5, 5]; `expr.cx`, `expr.cy`, `expr.cz` at
`t = 10πi/40`; `expr.px`, `expr.py`, `expr.pz` at `t, s = -π + πk/4`. The C
code's π is `3.14159265358`; use the inputs as written, not your own grid.

## Rasterizer dumps (`fb/`)

For each `raster` scene, four files hold a frame's geometry and the C
rasterizer's input and output, so projection and rasterization can each be
checked on their own:

- `<scene>.geom`: the world-space geometry and the camera it was projected with;

- `<scene>.cmds`: the commands, the light and the palette;
- `<scene>.ppm`: the colour buffer the commands produced, before any text was
  drawn, as a binary PPM;
- `<scene>.depth`: the depth buffer, `width * height` little-endian `f32`
  (`1/w`, larger is nearer, 0 where nothing was drawn).

`<scene>.cmds` is little-endian:

| Bytes | Content |
|---|---|
| 8 | `DGXFB001` |
| 4 x u32 | width, height, background `0x00RRGGBB`, command count |
| 3 x f32 | the unit light vector, as the Phong shader reads it |
| 2048 x u32 | the palette, `0x00RRGGBB`, index `diffuse * 32 + specular` |
| 176 per command | u8 type (0 flat triangle, 1 shaded triangle, 2 segment), u8 shader (0 none, 1 Phong, 2 height), u8 attributes per vertex, u8 0, u32 colour `0x00RRGGBB` (flat triangle, segment), f64 x[3], f64 y[3], f64 q[3] (a segment uses two vertices), f32 attributes[3][8] |

`<scene>.geom` is little-endian: the input of the projection stage, recorded at
`rasterTriA` and at the three 3D segment sites (axes, floor grid,
`emitSeg3`):

| Bytes | Content |
|---|---|
| 8 | `DGXGM001` |
| 4 x u32 | width, height, triangle count, segment count |
| 20 x f64 | `M` (9, row-major), `cameraPos`, `screenPos`, `centre` (3), `xc`, `yc`, `xmin`, `xmax`, `ymin`, `ymax` |
| 176 per triangle | u8 shader (0 none, 1 Phong, 2 height), u8 attributes per vertex (0: flat), u16 0, u32 flat colour `0x00RRGGBB`, f64 corners[3][3], f32 attributes[3][8] |
| 56 per segment | u32 colour `0x00RRGGBB`, u32 0, f64 a[3], f64 b[3] |

Each C draw function rasterizes all its triangles, then all its segments, so
projecting the triangles and then the segments with `dgx-render`'s
`Projection` reproduces `<scene>.cmds` exactly (`tests/projection.rs`). The
triangles are also each plot's tessellation, with normals: `dgx-plot`
reproduces variant 1's exactly (`crates/dgx-plot/tests/golden_surface.rs`).

Commands are in submission order. The depth test is strict (`q > depth`), so
order decides ties. `crates/dgx-golden/src/fb.rs` reads the dumps, and
`scripts/replay_fb.py` replays them in numpy, reproducing both buffers bit for
bit: it is the executable reference for the arithmetic below.

- Triangles cover pixel `(x, y)` when the barycentric weights at its centre,
  `(x + 0.5, y + 0.5)`, are all `>= 0` (computed in f64). Depth is the weighted
  `q`, rounded to f32.
- A shaded triangle interpolates its attributes perspective-correctly in f64
  (`w_i q_i / q`), rounds them to f32, and shades in f32.
  - Phong: normalise the normal and the view vector, flip the normal to face
    the view, then look up `palette[idx(n·l, 64) * 32 + idx(r·v, 32)]`, where
    `idx(t, n) = clamp(trunc((t/2 + 0.5) n), 0, n - 1)`.
  - Height: `palette[trunc((0.5 + atan(a0)/π) * 64) * 32]`, where π is C's
    `3.14159265358`.
- A segment takes `max(|dx|, |dy|)` steps. It writes pixel
  `(trunc(x + 0.5), trunc(y + 0.5))` with f32 depth, sequentially (truncation
  toward zero).

## Comparing

- Numbers: relative tolerance of about 1e-9, unless a test says why it needs
  more. NaN equals NaN.
- Images: at most 1% of pixels may differ by more than 8 levels, with text
  masked. Text depends on the X server's fonts. `dgx_golden::image` implements
  this (`compare`, `Tolerance`, `Rect` masks).
- Known non-determinism: the `time:` label of 3D variants 6 and 7 (rows 71-79,
  near x = 90) changes from run to run. Mask it.
