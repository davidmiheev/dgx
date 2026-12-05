# Migration steps

The design (goals, architecture, dependencies, validation, risks) is in the
migration plan, [`RUST-MIGRATION.md` in DGraphX][plan]. This file turns its
phases into steps you can do one pull request at a time, says which repository
each step lands in, and is where progress is ticked off.

Every step keeps CI green. A phase is done when its exit criterion holds, not
when its boxes are ticked.

[plan]: https://github.com/davidmiheev/DGraphX/blob/master/RUST-MIGRATION.md

## Two repositories instead of one

The plan puts the C code in a `c/` folder of the Rust workspace. The port lives
in this separate repository instead, so the plan's layout changes like this:

| Plan (one repo) | Here (two repos) |
|---|---|
| `c/` built and run in CI | DGraphX stays the C reference, with its own CI. |
| Goldens produced inside the workspace | DGraphX's headless dump produces them; `scripts/sync-goldens.sh` builds a DGraphX checkout, runs the dump and copies the set into `tests/golden/`, and `tests/golden/SOURCE` records the commit. Numeric goldens are committed, images are regenerated. |
| At parity: tag `c-final`, delete `c/` | At parity: point DGraphX's README here; `tests/golden/SOURCE` pins its last commit (no tag). |
| Top-level `benches/` | Benchmarks live in each crate's `benches/` (a virtual workspace has no package of its own). |
| Crates `dgraphx-math`, `dgraphx-expr`, ... | Crates `dgx-math`, `dgx-expr`, ...; the binary is still `dgraphx`. |

## Phase 0: scaffold and C reference

- [x] **0.1 (dgx) Scaffold.** Workspace with the five crates of the plan; CI
  runs fmt, clippy, docs, tests on Linux, macOS and Windows, and an MSRV (1.85)
  check. Ported so far: the camera (`dgx-math::camera`), `Canvas` with disjoint row bands
  and PPM output, expression slots with the C defaults, and an
  `AppState`/`Command`/`update` skeleton. `dgraphx --dump frame.ppm` writes a
  blank frame.
- [ ] **0.2 (DGraphX)** Turn each row of the parity checklist in the plan into
  an issue.
- [x] **0.3 (both) Golden formats**, specified in
  [`tests/golden/README.md`](../tests/golden/README.md): the scene script,
  PPM images, the numeric text format and the value names.
- [x] **0.4 (DGraphX) Headless dump.** `DGRAPHX_DUMP=<dir>` replays
  `dump-scenes.txt` (33 scenes: every variant in both modes, render toggles,
  keyboard rotation, trackball drag, distance, zoom, node controls, 2D pan and
  zoom, solver grid size) and writes images, state, camera, interpolation,
  BVP and solver data, and sampled default expressions. It found a C bug on
  the way: axis labels stayed on screen after the axes were hidden.
- [ ] **0.5 (DGraphX)** `Xvfb` smoke test in CI that renders every variant and
  uploads the goldens as an artifact. The workflow is written; it has not run
  yet because GitHub Actions jobs on this account fail to start.
- [x] **0.6 (DGraphX)** Baseline benchmarks: frame time per variant at 800x700,
  coarse and full quality. C's dump gained `bench <scene> [frames]`: it times
  30 frames at each quality, each after one not timed and each ended by
  `XSync`, so the X server's drawing counts, and writes the median and the
  fastest to `bench.txt`. DGraphX's `bench-scenes.txt` times every variant of
  both modes from the start-up view; `scripts/bench.sh <DGraphX>` runs it next
  to dgx's frames (numbers at 4.8). C's full frames on 4 cores: variant 1
  takes 40 ms, variant 3 28 ms, the others 7 ms or less, 2D under 2 ms.
- [x] **0.7 (dgx)** `scripts/sync-goldens.sh <DGraphX checkout>`: build, dump,
  import, write `SOURCE`. `dgx-golden` reads the numeric files; its tests check
  the committed set is complete and pinned to a clean commit.
- [x] **0.8 (both) Rasterizer dumps.** `raster <scene>` script lines dump the
  C rasterizer's commands, light and palette, and the colour and depth buffers
  they produced (`tests/golden/fb/`, not committed). Nine scenes cover
  Phong, flat and height shading (flat triangles coloured by height since
  3.6), axes, the tube, the parametric surface, the polytope and a solver
  grid. `scripts/replay_fb.py` replays all nine bit for bit; `dgx-golden::fb`
  reads them.
- [x] **0.9 (both) Geometry dumps.** `raster` scenes also write
  `fb/<scene>.geom`: every world-space triangle that entered `rasterTriA`
  (corners, normals and attributes, shader, flat colour) and every 3D segment,
  with the exact camera and viewport. These are each plot's tessellation and
  camera placement, the goldens for steps 3.6 and 4.1-4.4; recording does not
  change any other dump file.

*Exit:* goldens can be produced from a pinned DGraphX commit and imported here.

## Phase 1: foundations (`dgx-math`, `dgx-expr`)

- [x] **1.1 Camera against C.** `dgx-math/tests/golden_camera.rs` replays the
  start-up view, keyboard rotation, trackball drag, distance and zoom scenes:
  rotations agree to 1e-9 (C's degree constant is truncated, so not to 1e-10),
  distances exactly. Note for the keymap (3.3): in 3D, `C`/`V` and the wheel
  move the camera, not the screen; only `f` + `Up`/`Down` moves the screen.
- [x] **1.2 Interpolation** (`dgx-math::interp`). Hermite, cubic spline,
  uniform and Chebyshev nodes; nodes and coefficients match C to about 1e-14.
  Random node insertion (C's mode 2) is not ported: only the unreachable
  start-up prompts select it. The port found a C bug: the spline was wrong on
  non-uniform nodes (its second derivative jumped by up to 0.5); fixed in both,
  with a new golden scene, `2d-2-chebyshev`.
- [x] **1.3 Solvers** (`dgx-math::bvp`, `dgx-math::solvers`). The BVP by shooting
  and bisection matches C to about 1e-14 for all three equations; Seidel-Gauss
  and Richardson match C's iteration counts exactly and its grids to about
  1e-12 (C truncates π). Unit tests: O(h²) convergence, the BVP scheme and
  integral condition, both solvers reaching the same grid. Equation labels come
  from the equation (the C label for equation 1 said `exp(x)`; fixed in C too);
  no `res.txt`, no printing. Seidel-Gauss keeps two C quirks that only affect
  its speed, documented in the module.
- [x] **1.4 Expression engine.** Decision
  [0001](decisions/0001-expression-engine.md), accepted: a hand-written parser
  with tinyexpr's grammar, compiled to closures. It is the only candidate
  matching tinyexpr on all 57 corpus cases, and about 2x faster than C tinyexpr
  and `exmex`. Evidence: [`benches/expr-engines`](../benches/expr-engines).
- [x] **1.5 Expression compile API** (`dgx-expr`). `Expr::compile` /
  `Slot::compile` give a `Send + Sync` expression; `ParseError` has a byte
  position. `Exprs` keeps a slot's previous expression when a new one fails,
  and `AppState` records why (`expr_error`).
  - Tests: the 57-case tinyexpr corpus, the C samples of every default expression,
    and random input.
  - Limits: 1024 bytes of source and 64 levels of nesting, against hostile input.
  - Fuzzing: `fuzz/` (cargo-fuzz). It found a panic on `ncr` with a NaN argument,
    now fixed; then 11 million inputs ran clean.
- [x] **1.6 Property tests** (`proptest`, `dgx-math/tests/properties.rs`):
  after random input histories the rotation stays orthonormal, is undone by
  its inverse and preserves distances, and screen-plane points project
  unscaled; Hermite and spline reproduce any cubic on random nodes (this
  property fails at once on C's old spline). Replaces the hand-rolled loop.

*Exit:* the interpolation and solver goldens pass. **Phase 1 done.**

## Phase 2: renderer (`dgx-render`)

The rasterizer dumps (0.8) let every step here be checked against C on its
own: replay a dump through the Rust code and compare colour and depth with
C's, bit for bit. `scripts/replay_fb.py` and `tests/golden/README.md` spell
out the exact arithmetic.

- [x] **2.1 Draw list** (`dgx-render::draw`). Flat triangles, shaded triangles
  (per-vertex attributes and a `Shader` enum), segments; `Command::rows` gives
  the conservative row range for binning. Plain data, so a GPU backend could
  consume the same list ([`GPU.md`](GPU.md), step G1).
- [x] **2.2 Near-plane clipping and projection** (`dgx-render::project`):
  `rasterTriA`'s clip against `w = near_w`, attribute interpolation, fan
  triangulation, perspective projection and pixel mapping, and the segment path
  (no clipping; dropped when an end is behind; depth rounded to `f32`). Golden:
  projecting each scene's `.geom` reproduces its `.cmds` bit for bit
  (`tests/projection.rs`); the tube scene has 190 clipped triangles and 1235
  behind the near plane. Unit tests cover the clip, attributes through it,
  dropped segments and the conversion from `Camera`.
- [x] **2.3 Triangle raster** (`dgx-render::raster`). Bounding box and edge
  functions, depth `1/w` (larger is nearer), perspective-correct attributes,
  strict depth test. C's x86 `(int)` conversion (`INT_MIN` for NaN or out of
  range) is emulated, since off-screen geometry depends on it. Unit tests:
  pixel-centre coverage, depth order and ties, degenerate and off-screen
  triangles, perspective-correct depth reproduced.
- [x] **2.4 Segment raster**, as `fbSegRast`.
- [x] **2.5a Shaders** (`dgx-render::shade`): Phong and colour-by-height in C's
  single-precision arithmetic.
- **Golden for 2.3-2.5a:** all the rasterizer dumps (Phong, flat, height,
  axes, tube, parametric surface, polytope, solver; up to 102k commands each)
  replay bit for bit in colour and depth (`dgx-render/tests/replay.rs`). The
  test catches off-by-a-fraction pixel centres or segment rounding.
- [x] **2.5b Palette** (`dgx-render::palette`): the 64x32 table with C's integer
  ramp and truncations, the X11 named colours DGraphX uses, and a cache that
  rebuilds only when the inputs change. Golden: the palettes of all the
  dumps, built from each scene's C inputs, match entry for entry.
- [x] **2.6 Banded flush.** `render` bins commands into 32-row bands keeping
  submission order and draws the bands with `rayon` (`parallel` feature, on by
  default; CI also tests without it). A property test checks banded output
  equals `render_serial` exactly on random lists, with commands across band
  edges, off canvas, beyond `int` and NaN; the dumps replay bit for bit both
  ways. On 4 cores: 1.8-3.5x faster than serial (benchmarks in 2.8).
- [x] **2.7 Image comparison and PNG export.** `dgx-golden::image` compares
  whole frames with tolerance (levels, fraction of pixels, masks; a mask for
  the solver's time label); checked on C's own output: each window image
  equals its framebuffer except where text is drawn (axis labels, solver
  labels), and different scenes fail. `Canvas::write_png` behind the
  `export` feature of `dgx-render`, on by default in the app:
  `dgraphx --dump frame.png`.
- [x] **2.8 Benchmarks** (`cargo bench -p dgx-render --bench render`,
  criterion): a synthetic 80,000-triangle lit surface, and every C frame in
  `tests/golden/fb` when present, each timing projection, banded `render` and
  `render_serial`. On 4 cores, release: variant 1 projects in ~6 ms and
  renders in ~21 ms (~37 fps for both); variant 3 in ~2 + 24 ms. For
  reference, C redraws variant 1 at ~45 ms and variant 3 at ~28 ms per
  full-quality frame while rotating, but that includes contour recomputation,
  text and the copy to the X server, which the port does not do yet.

*Exit:* every rasterizer dump replays through `dgx-render` bit for bit.

## Phase 3: first vertical slice (`dgx-app`, `dgx-plot`)

- [x] **3.1 Windowing decision.** winit + softbuffer, accepted in
  [`docs/decisions/0002-window-library.md`](decisions/0002-window-library.md).
  Both candidates were prototyped and driven under Xvfb
  (`prototypes/window`). minifb is lighter (32 crates vs 69-79, 17 s vs
  49 s build, 1.2 vs 2.8 MB), but it loses key taps shorter than a frame, has
  no HiDPI support, polls while idle, and presents 7x slower.
- [x] **3.2 Window shell.** `dgx-app::window`: winit opens the window (C's
  title, 800x700 logical, 50x50 minimum), softbuffer presents frames rendered
  at the physical size, with the scene scaled by the scale factor, and the
  loop sleeps until an event arrives. `dgraphx` opens it (`--variant`,
  `--size`); `--dump` renders the same frame headless, now also at a
  `--scale`. No display, or a missing libxkbcommon-x11 (where winit panics),
  gives exit status 1 and a one-line reason. Provisional keys until 3.3: `q`
  quits, `1`-`7` select a variant. `scripts/window-smoke.sh` drives it under
  Xvfb and checks the window against `--dump` pixel for pixel at 800x700, after
  a resize, after keys and at scale factor 2; no CPU while idle; exit statuses
  (CI runs it on Linux). Wayland, macOS and Windows are compile-checked only.
- [x] **3.3 Keymap.** `dgx-app::keymap`: its own `Key` type (winit keys and X
  keysym names map onto it) and `command(state, key)`, the table: C's
  `KeyPressFunction` with the parts of the draw function that act on the keys
  it records. The state gained the rest of C's key state: the 2D view
  (`dgx-math::Plane`, `SetSize`, `scale`, `xshift`, `yshift` operation for
  operation), nodes and their spacing, 2D grid lines, `Tab` coefficient,
  solver grid, light mode, the `Up`/`Down` target, hidden plot; `Ctrl` resets
  what C resets. `dgx-app/tests/golden_state.rs` replays C's whole scene script
  through the keymap and matches every scene's state, the 2D view bit for bit
  and the camera as in 1.1 (`drag`/`scroll` lines through stand-ins for the
  mouse map, replaced in 3.4). DGraphX gained four scenes the replay needed: light mode,
  hidden plot, and zooms of an off-centre 2D window by key, wheel and
  right-drag; the image test covers the first two. Dropped C quirks, recorded
  in the plan: presses between two redraws counting once and keys on the title
  screen moving the next plot; `L`/`l` in 2D; light mode surviving colour by
  height. `--keys` presses keys before the first frame (also with `--dump`),
  and the smoke script checks keys typed into the window against it. The
  plan's 2D row gained `x` (grid lines), missing until now. `i` is 3.8.
- [x] **3.4 Mouse and camera modes.** `dgx-app::mouse`: `Mouse` follows the
  buttons and the cursor, in logical pixels, and gives C's commands. In 3D a
  left-drag turns the view, and a right-drag or the wheel changes the camera
  distance. In 2D a left-drag pans, and a right-drag or the wheel zooms about
  the middle of the window. `dgx-math::Camera` gained `turntable`
  (horizontal drags turn the scene about its `z` axis; the tilt stops at the
  top and bottom views) beside C's `trackball`. The turntable is the default
  and `t` switches ([decision 0003](decisions/0003-camera-mode.md): a 100 px
  loop leaves the trackball's view turned 14°, the turntable's not at all).
  `dgx-app::script` plays C's scene scripts through the keymap and the mouse.
  `tests/golden_state.rs` replays C's drags and wheel clicks through it, with
  the trackball, and `dgraphx --script <file>` plays one before the first
  frame. The window passes on the cursor, the buttons and the wheel (in
  lines, or in touchpad pixels at 20 logical pixels a click); losing focus
  ends a drag. The smoke script checks a drag in each mode, a right-drag with
  the wheel, and a drag at scale 2 against `--dump --script`. Dropped C
  quirks, recorded in the plan: the mouse moving the next plot from the title
  screen; any button's release ending a drag; a sideways 2D right-drag
  zooming by a factor of 1. Found along the way: on X11, winit 0.30 counts a
  click twice when the wheel has no smooth-scroll valuators (XTEST, so
  xdotool and VNC servers). Decision 0002's note on the wheel is corrected.
- [x] **3.5 Event loop.** `dgx-app::pacing::Pacer` decides, once per batch
  of events, whether to draw and at what quality, given the time.
  Input-driven frames are coarse while `R` is on. Frames start at least 33 ms
  apart, and a frame asked for sooner is carried over. A coarse frame is
  replaced by a full one once input has been quiet for 40 ms after it, even
  if nothing else changed. The window applies every queued event, holds back
  pointer motion so the motions queued together reach the mouse map as one
  (as C does), and asks the pacer in `about_to_wait`. It sleeps until an
  event or the next due frame. `DGRAPHX_TRACE=1` logs each frame's start,
  quality and duration to stderr. The smoke script floods the window with
  wheel clicks and checks the log: fewer frames than clicks, at least 33 ms
  apart, coarse frames, then a full frame 40 ms after the last coarse one,
  with the window ending on exactly the dumped frame. With `R` off, it checks
  that the frames are all full. Differences from C: a frame asked for within
  33 ms waits out the interval, even when no more events are queued, because
  winit can't tell a flood from a lone key; and pointer motion with no button
  held doesn't hold a coarse frame on screen.
- [x] **3.6 Variant 1.** `dgx-plot::Surface` samples `z = u(x, y)` on
  [-5, 5]² once per epoch and emits triangles (stride 2 when coarse), axes,
  floor grid, floor contours and iso-curves for each frame, on `rayon`; the
  app's `Renderer` caches it and draws it. Only `u` is drawn, as in C (`v` and
  `w` stay editable but unused until Phase 5). Goldens: the world-space
  geometry of all five variant-1 raster scenes matches C's `.geom` bit for bit,
  and rendering it matches C's colour and depth buffers
  (`dgx-plot/tests/golden_surface.rs`); all 11 variant-1 frames rendered from
  the dumped camera match C's window images pixel for pixel, except the axis
  labels (`dgx-app/tests/golden_images.rs`). DGraphX gained a
  `3d-1-height-flat` raster scene for the one path no dump covered. A frame at
  800x700 on 4 cores: tessellate and project 7 ms (3 ms coarse), render 15 ms
  (12 ms coarse); sampling, once per edit, 2 ms
  (`cargo run --release -p dgx-app --example frame_time`).
- [x] **3.7 Text.** `dgx-render::text` draws text in X's misc-fixed 6x13
  (`fixed`), and circles, over a finished frame. The font is public domain
  ("Public domain font. Share and enjoy."). `scripts/font-6x13.py` makes
  `font.rs` from its BDF, checking the licence line and the metrics. C asks
  for Adobe Helvetica and falls back to `fixed` where the X server has none,
  as where the golden images are made, so this is the font of C's images.
  The circles follow `XDrawArc` at line width 1 (the pixels within half a
  pixel of the circle). `dgx-app::title` draws both title screens with C's
  help text, unchanged until 3.8. The axis labels X, Y and Z are drawn after
  the frame, where C places them (`Projection::point`, cut to whole pixels as
  C's `XPoint`). At scale factor 2 the text is twice as big and blocky, and
  the circles are twice as wide. Goldens: the 3D and 2D title screens and all
  11 variant-1 frames, `3d-1-axes` with its labels, match C's window images
  pixel for pixel (`dgx-app/tests/golden_images.rs`). The smoke script starts
  on the title screen at scale 1 and 2. A scalable font, for other sizes and
  non-ASCII text, can come with Phase 5.
- [x] **3.8 In-window expression editor.** `dgx-app::editor`: `i` opens a
  field at the bottom of the window on the expression the screen shows (the
  title screens: `u` in 3D, `f` in 2D; the solver variants: `iters`). While it
  is open it takes every key: printable ASCII types, the arrows, `Home`,
  `End`, `Backspace` and `Delete` edit, `Up`/`Down` go through the ten
  expressions and `iters` in C's order. `Enter` compiles the text. If it
  compiles, it replaces the expression (new epoch, the surface is sampled
  again) and the field closes. If not, the field stays open with the
  character at the error position marked in red and the message below it,
  and the plot keeps the previous expression. `Esc` changes nothing, and
  neither does blank or unchanged text (C cancels blank text too). `iters`
  must be a whole number from 1 to `INT_MAX`; C's `atoi` takes `12abc` as 12.
  The state gained `max_iter`, compared with C's dumps at every scene. The
  window types what the platform composes (`KeyEvent::text`: Shift, AltGr,
  dead keys; Ctrl+letter types nothing), and redraws the field at full
  quality (`Redraw::Overlay`). Long text scrolls half a field at a time to
  keep the cursor in view. Scripts gained `type <text>`. The title screens'
  `i` line now says the editor is in the window; the image test masks that
  line, and the rest still matches C pixel for pixel. The smoke script
  types an expression with a parenthesis missing through XTEST, checks the
  marked error and the unchanged surface, then fixes it and checks the new
  surface, each against `--dump --script`.

*Exit:* the variant-1, keyboard, mouse and behaviour rows of the checklist pass.

## Phase 4: parity

- [x] **4.1 Variant 2:** tube along `(cx, cy, cz)(t)`, t in [0, 10π]:
  parallel-transport frames, one-sided differences at domain edges, gaps over
  NaN spans, backface culling. `dgx-plot::tube`: `Tube::sample` walks the
  curve once per epoch (401 rings of 10 vertices, radius a fortieth of the
  extent in y, at least 0.05), `Tube::draw` emits the faces turned to the eye,
  the axes and the floor grid two radii under the tube, every frame; coarse
  frames join every second ring. The tube is always lit (`L` does not apply)
  in C's blue palette, per pixel or flat (`P`). The camera is placed from the
  extent of `cy`, as C does on every frame until the user moves the camera
  or zooms: the state keeps that as `auto_place`, set by selecting a variant
  or a mode, cleared by the distance and zoom commands, and a new `cy` from
  the editor moves the camera while it is set. C's quirk is kept: a NaN
  anywhere on the curve makes the winding sum NaN, and the culling then
  keeps the faces turned away (the inside of the tube). Goldens: C's dump
  script gained `3d-2-coarse`, `3d-2-flat` and `3d-2-axes` (DGraphX
  `dump-scenes.txt`); the geometry of the three tube raster scenes matches
  C's `.geom` bit for bit and renders C's colour and depth buffers bit for
  bit (`dgx-plot/tests/golden_tube.rs`), the four frames match C's window
  images, labels included, and the camera distances match C's at every
  variant-2 scene. The smoke script checks `2` shows the tube.
- [x] **4.2 Variant 3:** parametric surface on [-π, π]².
  `dgx-plot::parametric`: `ParametricSurface::sample` evaluates
  `(px, py, pz)` on a 150 x 100 grid of cells once per epoch, in parallel by
  rows of `t`; `draw` emits two triangles per cell, the axes and the floor
  grid 0.4 under the lowest sample, every frame; coarse frames take every
  second sample. Nothing is culled. Lit, in C's magenta palette, the corners
  carry the normal from differences across their neighbours (one-sided at
  the edges of the square) and the vector to the eye; coloured by height
  (`L`), red to blue, their z, and flat cells take the colour of their first
  corner. The camera is placed from the extent of `py` on the grid, and a new
  `py` from the editor moves it while the plot places it (4.1). The extent
  scan, from the first sample with C's comparisons, is shared with the tube.
  Goldens: C's dump script gained `3d-3-coarse`, `3d-3-flat`,
  `3d-3-height-flat`, `3d-3-height` and `3d-3-axes` (DGraphX
  `dump-scenes.txt`); the five raster scenes' geometry matches C's `.geom`
  bit for bit and renders C's colour and depth buffers bit for bit
  (`dgx-plot/tests/golden_parametric.rs`), the six frames match C's window
  images, labels included, and the camera distances match C's at every
  variant-3 scene. The smoke script checks `3` shows the surface.
- [x] **4.3 Variant 4:** polyhedron from `data.txt` (at most 100 faces and 10
  vertices per face); parse errors as `Result`, a bad file returns to the title
  screen with a message. `dgx-plot::polytope`: `parse` reads the faces (a
  count, then per face a vertex count and its coordinates; what follows is
  ignored, as in C) and says what it expected, where, and what it found;
  `Polytope::new` merges equal corners, orients each face's normal away from
  the centre of the corners and gives each corner the normalized sum of its
  faces' normals; `draw` emits the faces turned to the eye as fans, and the
  floor grid 0.4 under the lowest corner. Always lit, in C's red-blue palette
  shaded blue, per pixel or flat (`P`); `L` and `Enter` do not apply (no
  axes, no labels), and the camera is always placed at C's `(5, 2)`. The app
  reads the file, `data.txt` in the working directory or `--data <file>`,
  when variant 4 is shown after what makes C read it again (C's `key_11`:
  start-up, selecting variants 4 to 7, `+`, `-`, `Tab`, a new `iters`). A
  missing or bad file returns to the title screen, which says why in a bar
  at the bottom (stderr too); selecting a variant or the mode clears it. Not
  kept from C: `fscanf` reading `1.5` where a vertex count is due as `1` and
  then `.5`, and coordinates of `inf` or `nan` (refused here); and an empty
  polyhedron (`0`) draws nothing, where C draws a stray floor grid from stale
  bounds. Goldens: C's dump script gained `3d-4-coarse`, `3d-4-flat` and
  `3d-4-height-axes` (with `L` and `Enter`, which change nothing), and the
  `data.txt` it read is committed (`tests/golden/data.txt`); the three raster
  scenes' geometry matches C's `.geom` bit for bit and renders C's colour and
  depth buffers bit for bit (`dgx-plot/tests/golden_polytope.rs`), the four
  frames match C's window images, and the camera distances match C's at every
  variant-4 scene. The smoke script checks `4` shows the polyhedron of
  `--data`, and that `4` again, with the file made bad, shows the title
  screen with the message.
- [x] **4.4 Variants 5-7:** solver grids with grid size, error, iteration count
  and time labels; `+`/`-` grid size (10..100); `Tab`.
  `dgx-plot::GridSurface`: `new` takes an `n` x `n` grid of heights over
  [-5, 5]², scales them to a height of 5 about their middle and gives each
  corner a normal from differences across its neighbours (one-sided at the
  edges); `draw` emits two triangles per cell, the axes and the floor grid
  half a unit under the lowest corner. Always lit, in C's blue-black palette
  shaded green (5), blue (6) or red (7), per pixel or flat (`P`); `L` does
  not apply. Coarse frames take every second row and column, the last cell
  stretching to the edge. The app shows the exact solution (5), or solves
  with Seidel-Gauss (6) or Richardson (7) from `dgx-math::solvers` with the
  grid size, `Tab`'s coefficient (1, 0.1, 0.01) and `iters`, and writes C's
  lines at the top left: method and grid size, then error, sweeps and time,
  cut (not rounded) to five decimals as C's `dtoa` does. The labels stay
  when `Backspace` hides the grid. The camera is always placed at C's
  `(10, 20)`. Solving follows C's `key_11`: `update` only marks the state,
  and `state::prepare`, before each frame, reads `data.txt` (variant 4) or
  solves (6, 7) once for all the keys pressed since the last frame. Not kept
  from C: the time is
  wall time, where C's is CPU time (`clock()`), and `dtoa`'s `00.00000` for
  errors under 0.00001 is `0.00000`. C's π is `3.14159265358`, the port's
  exact, so grids and errors differ from C's by less than 1e-12; the labels
  and iteration counts agree. Goldens: C's dump script gained `3d-6-coarse`,
  `3d-6-flat`, `3d-6-height-axes` (with `L`, which changes nothing),
  `3d-6-tab` and `3d-6-hidden`, and `3d-5` and `3d-7` became raster scenes;
  the six raster scenes' geometry matches C's `.geom` bit for bit and renders
  C's colour and depth buffers bit for bit
  (`dgx-plot/tests/golden_grid_surface.rs`); the frames match C's window
  images, labels included, outside the time line; the state replay matches
  C's camera, iteration counts, grid size and grid and error to 1e-9 at every
  scene. The smoke script checks `5` and `6` show the grids with their
  labels, the time line left out.
- [x] **4.5 Overlays:** axes, floor grid, marching-squares floor contours and
  surface iso-curves. Ported with variant 1 (`dgx-plot::overlay`); the other
  variants draw the axes and floor grid as they were ported, with the axis
  labels (3.7), so done with 4.4: variants 1 to 3 and 5 to 7 draw both,
  variant 4 the floor grid only (C draws no axes there), and the contours
  and iso-curves are variant 1's alone, as in C.
- [x] **4.6 2D mode:** viewport mapping, grid and axes, graph of `f`, parametric
  `(cx, cy)(t)`, Hermite and spline with node controls, BVP solution with its
  label; pan and zoom with keys and mouse. C draws 2D frames with Xlib, not
  through its framebuffer, so `dgx-render::xdraw` ports what the X server
  (`Xvfb` 21.1, where the golden images are made) does with C's requests:
  thin lines (Bresenham, no bias, both ends), the default 4-on-4-off dashes,
  wide lines with butt caps (`miWideSegment`), convex polygons
  (`miFillConvexPoly`), and coordinates cut to 16 bits; checked against
  `Xvfb` on 22,000 random primitives while porting. `dgx-plot::plane` maps
  the plane to the window as C's `invmap` does, through gcc's `double` to
  `short` conversion, so far points wrap as in C, and draws C's axes, grid
  lines, segment and node marks, graph of `f`, interpolants, curve and BVP
  polyline, sampling every `1e-3` by repeated addition and keeping segments
  with both ends strictly in view. The grid level (`DrawGrid`'s `key_1`) is
  `dgx-math::Plane`'s: lines `2^-level` units apart, a step towards the view
  per frame (`Plane::follow_grid`, in `state::prepare`), kept on resize. The
  app draws variants 1 to 5 in C's order, the BVP label as C writes it
  (`100sin(20x)`). At a display scale other than 1 the fixed sizes scale and
  thin lines stay one pixel. Not kept from C: the grid level resets on
  `Ctrl` (C keeps it, so its grid spacing is off after zooming), more than
  64 BVP segments take the palette's last row (C reads past it), and an axis
  with more than 65536 grid lines across the view gets none. In the window
  the grid level steps once per frame, for all events since the last;
  `script::replay` (`--keys`, `--script`, the golden tests) prepares a frame
  after each event, as C's dump redraws after each. Goldens: C's dump script
  gained the grid lines at three zoom levels (`2d-3-grid`, `2d-3-grid-in`,
  `2d-3-grid-out`), `Backspace` in variants 1, 3 and 4, a node on the pole
  of `f` with the marks on, and the BVP on 20 nodes,
  and C's dump writes `view.grid`, the level and the window it was set at;
  all 25 2D frames match C's window images pixel for pixel, and the state
  replay matches `view.grid` bit for bit at every 2D scene. The smoke script
  checks 2D variants 1, 4 and 5 in the window, with the grid lines and node
  marks, a drag panning, and 2D mode at scale factor 2.
- [x] **4.7 Start-up options:** replace the unreachable stdin prompts with CLI
  flags or in-app settings. Settled as CLI flags for what the keys reach
  ([`decisions/0004-start-up-options.md`](decisions/0004-start-up-options.md)):
  `--2d` starts in 2D mode (`--variant` then picks a 2D variant, 0 to 5),
  `--nodes <n>` sets the node count (2 to 100) and, with `--2d`,
  `--spacing uniform|chebyshev` the spacing; `--spacing` without `--2d` is
  refused, as `Ctrl` resets the spacing. They apply before `--keys` and
  `--script`, in the window and with `--dump`. Not ported: C's nodes given by
  hand (prompt mode 2) and another segment than `[-5, 5]`; those, and an
  in-app settings screen, may come in Phase 5. The tests check the flags
  render the frame the keys `Control_L 1 9 n n n n` do, and the smoke script
  checks the same in the window.
- [x] **4.8 Parity review.** Image goldens for every variant; frame times against
  the C baseline from 0.6 (target: at least 30 fps at full quality for variants
  1 and 3 at 800x700 on 4 cores). Every variant of both modes has image
  goldens: the frames of all 63 scenes of C's dump match its images pixel for
  pixel (`dgx-app/tests/golden_images.rs`), masking only the title screens'
  `i` line and the solvers' time. Every row of the plan's parity checklist is
  ticked there with the checks that cover it. The one row with no check of
  its own, NaN regions, gained `dgx-app/tests/undefined.rs`: surfaces and the
  graph of `f` that are undefined in part or everywhere draw nothing there,
  through the renderer (the floor grid stays, half a unit below 0, where C
  keeps the last surface's floor). Frame times: `examples/bench.rs` replays
  DGraphX's `bench-scenes.txt` and times frames as C's dump does
  (`state::prepare` and `Renderer::render`, without presenting);
  `scripts/bench.sh <DGraphX>` prints both. Profiling found `dgx_math::c::int`
  and the shaders not inlined into the rasterizer's inner loop across crates;
  `#[inline]` made rendering about 25% faster, with the same pixels. Medians
  of three runs at 800x700 on 4 cores, in ms (runs vary by about 15% here):

  | Variant | C full | dgx full | C coarse | dgx coarse |
  |---|---|---|---|---|
  | 3D 1, surface | 40.4 | 21.3 | 22.1 | 15.4 |
  | 3D 2, tube | 7.0 | 3.7 | 7.0 | 4.7 |
  | 3D 3, parametric surface | 27.7 | 19.5 | 21.3 | 16.0 |
  | 3D 4, polyhedron | 3.1 | 0.4 | 3.0 | 0.5 |
  | 3D 5, exact solution | 6.0 | 5.2 | 6.3 | 4.4 |
  | 3D 6, Seidel-Gauss | 6.2 | 5.2 | 5.2 | 3.9 |
  | 3D 7, Richardson | 5.6 | 4.8 | 5.2 | 4.2 |
  | 2D 1 to 4 | 1.5 to 1.8 | 0.5 to 0.6 | (no coarse frames) | |
  | 2D 5, BVP | 0.8 | 0.2 | | |

  C's times include handing the frame to the X server and waiting for it to
  draw (about 2.5 ms, most of variant 4's); dgx's end with the frame in
  memory. In the window, presenting included (`DGRAPHX_TRACE`, rotating under
  Xvfb), dgx draws a full frame of variant 1 in 26 ms (39 fps) and of variant
  3 in 20 ms (50 fps): the target is met.
- [x] **4.9 Retire C (DGraphX).** Tag `c-final`, point the README here, freeze
  the last golden set. Done without the tag: the last C commit is DGraphX
  92f5e6b, whose README and AGENTS.md say the program continues here and
  whose plan has the whole checklist ticked, and `tests/golden/SOURCE` pins it
  by hash (only `SOURCE` changed: the numeric goldens are the same).
  `scripts/sync-goldens.sh` refuses any other commit unless given
  `--new-source`, so running it on a checkout of that commit brings back the
  images and rasterizer dumps, which are not committed, and changes nothing
  else.

*Exit:* the whole checklist passes. Met at 4.8.

## Phase 5: new features (only after parity)

New behaviour is opt-in: with no new option given, every golden scene still
renders C's frame, unless a decision record says why a default changes. The
goldens stay frozen.

- [x] **5.1 CLI on `clap`.** The flags move from the hand-written parser to
  `clap`'s derive API, with the same values, the same checks and the same
  exit statuses (2 for bad usage, now with clap's messages), plus `--help`
  and `--version`. `--keys` and `--script` still play in the order given.
  New: `--set <name>=<text>`, repeatable, sets what `i` edits (an expression
  such as `u`, or `iters`) before the first frame, and refuses what the
  editor would refuse, with its error. *Exit:* the flag tests pass on the
  new parser, and `--set` renders the frame the editor gives for the same
  text, in the tests and in the window. Done: `clap` without colour adds
  `clap_derive`, `heck` and `strsim` to the lockfile (`clap` itself came with
  `criterion`), and the stripped release binary grows from 3.9 to 4.4 MB. `--set` goes through `editor::set`, the code behind Enter,
  and is checked as it is parsed (`editor::check`), so a bad value exits
  with status 2 and the editor's message before anything starts. The start
  flags still apply in a fixed order, whatever their order on the line:
  `--set`, `--data`, `--2d`, `--nodes`, `--spacing`, `--variant`, then
  `--keys` and `--script` in the order given (clap's indices of their
  values). Two changes in behaviour: `-h` gives the short help and `--help`
  the long one, and a missing `--2d` or `--dump` is reported as clap's
  missing argument. The tests check `--set u=...` and `--set f=...` against
  the frames the editor gives, every refusal, and `Command::debug_assert`;
  the smoke script checks `--set` against the editor with `--dump`, and the
  window started with it.
- [x] **5.2 Config file** (`serde`, `toml`). `--config <file>` reads the
  start options and the `--set` values from a TOML file; flags override it.
  A decision record settles whether a file in the user's config directory is
  read by default, since that changes what plain `dgraphx` shows. *Exit:* a
  config file and the flags it stands for render the same frame; unknown keys
  and bad values are refused with their line. Done: yes, it is read by
  default ([`decisions/0005-config-file.md`](decisions/0005-config-file.md)):
  `dgraphx/config.toml` in `$XDG_CONFIG_HOME`, `~/.config`,
  `~/Library/Application Support` or `%APPDATA%`, with `--config <file>`
  for another and `--no-config` for none, and `--3d` for a file that starts
  in 2D. The keys
  are the flags' names, checked by the same code (`dgx_app::options`), with
  the line and column of a bad value or an unknown key. A flag replaces its
  key; `[set]`, `keys` and `script` come before the flags'; a flag for one
  kind of nodes drops the file's keys for the other. `toml` without its
  writer adds `serde_spanned`, `toml_writer` and second copies of
  `toml_datetime` and `winnow` to the lockfile; with 5.3, the stripped
  release binary grows from 4.4 to 4.7 MB. The tests check each key, the
  errors' lines, paths from the file's directory, the default path on each
  system with a fake environment, and the merge rules against the flags'
  frames; the smoke script gives the window its own `XDG_CONFIG_HOME`, and
  checks a config file there against the flags it stands for, in the dump
  and in the window.
- [x] **5.3 Nodes given by hand and another segment** (the rest of decision
  0004). `--nodes-at <x,...>` and `--segment <a,b>`, and their config keys;
  `dgx-math::interp` takes the segment, and the record says what `n`, `b`,
  `8` and `9` do to nodes given by hand. *Exit:* without them, the 2D
  goldens; with them, interpolants checked on the nodes given, and the frame
  against the same nodes reached by keys where keys can reach them. Done
  ([`decisions/0006-nodes-by-hand-and-segment.md`](decisions/0006-nodes-by-hand-and-segment.md)):
  `--nodes-at` gives the inner nodes (the ends are nodes, 98 at most, in 2D
  only); `n` splits the widest gap and `b` takes out the inner node closest
  to its neighbours (`interp::insert` and `interp::remove`, rules in place
  of C's `rand()`), and `8`, `9` and `Ctrl` return to evenly spaced or
  Chebyshev nodes. `interp::nodes` already took the ends; `--segment` sets
  them in `AppState`, moves the marks and the graph of `f`, centres a fresh
  view on its middle (`Plane::centred`, C's view for `[-5, 5]`) and stays
  after `Ctrl`; the BVP keeps `[0, 1]`. The 2D goldens pass unchanged
  (`Spacing::Given` replays as C's node mode 2). The tests check the
  interpolants through `f` at the nodes given, `--nodes-at 0` with `n n`
  and `--nodes-at 1` with `n n 8` against `--nodes 5`, `b`'s choice, and
  `--segment -5,5` against no segment; the smoke script checks `--nodes-at`
  with keys against `--nodes 5`, and a segment with nodes given by hand in
  the window against the dump.
- [x] **5.4 PNG export from the window.** `--dump` already writes PNG and
  PPM. A key saves the frame on screen, at the display's scale, to a new
  numbered file in the working directory, and the window says where.
  *Exit:* the file equals `--dump` of the same state, in the smoke script.
  Done: `e` (free in both modes; C has no such key) renders a full frame of
  the state at the window's physical size and scale factor, and writes it to
  `dgraphx-NNNN.png` in the working directory, the number after the highest
  there, opened as a new file so none is overwritten (`dgx_app::export`;
  PPM without the `export` feature). A bar at the bottom, drawn as the title
  screen's notices are, says `saved <path>` in green, or why not in red, and
  so does stderr; the next key, button or wheel click takes it away, and it
  is never in a saved frame. In `--keys` and scripts, `e` does nothing, as
  `q` does (`Redraw::Save`). The smoke script starts the windows that save
  in a directory of its own, and checks the file against `--dump` at scale
  1 and 2, the bar in the window, a second save without the bar, and a key
  taking it away. No new dependency.
- [ ] **5.5 SVG and PDF export.** A decision record first: 2D frames are
  lines, circles and text and map to vectors directly; 3D frames are
  depth-buffered triangles, which vectors can only approximate (sorted
  polygons) or carry as an embedded image. `--dump` and the export key take
  `.svg` and `.pdf`. *Exit:* what the record sets; at least every 2D variant
  exports to both, and the SVG, rasterized back, matches the frame within
  the record's tolerance.
- [ ] **5.6 Animation.** A time variable in expressions (a decision record
  names it: `t` is the curves' parameter), a key to play and pause, and
  `--time` for `--dump`. Frames keep the 30 fps pacing, coarse while
  playing if `R` is on. *Exit:* a frame at a given time equals the frame of
  the expressions with that time written in.
- [ ] **5.7 Multiple views.** A decision record: views side by side in one
  window or in several windows; what they share (expressions, nodes) and
  what each has (mode, variant, camera). *Exit:* each view renders the
  frame its state renders alone at the view's size.
- [ ] **5.8 Variant 1 with `v` and `w`.** A toggle draws all three surfaces
  in one depth buffer; off by default, as in C (step 3.6). *Exit:* off, the
  goldens; on, each surface where it is in front, checked against frames of
  one surface at a time.
- [ ] **5.9 Scalable font.** Text at any display scale, not only whole
  multiples of C's bitmap font, and room for non-ASCII. *Exit:* scale 1
  keeps the goldens' text; at scale 1.5 the text is checked in the smoke
  script.
- [ ] **5.10 In-app settings screen** (option C of decision 0004). A screen
  like the expression editor for the node count, spacing, nodes given by
  hand and the segment, while the app runs. *Exit:* each setting made on
  the screen renders the frame its flag renders.
- [ ] **5.11 Web build.** `wasm32` with winit's web backend and a canvas,
  on one thread first (no cross-origin isolation needed), `data.txt` by
  upload. *Exit:* every variant of both modes runs in a browser, and CI
  builds the wasm target.
- [ ] **5.12 GPU backend: decide.** [`GPU.md`](GPU.md)'s G0, with 4.8's
  frame times and the same at 4K. A yes adds G1-G7 here as steps.

## Open decisions

| Decision | Settled in | Recorded in |
|---|---|---|
| Expression engine | 1.4 | `docs/decisions/0001-expression-engine.md` |
| `winit` + `softbuffer` or `minifb` | 3.1 | `docs/decisions/0002-window-library.md` |
| Default camera mode: trackball or turntable | 3.4 | `docs/decisions/0003-camera-mode.md` |
| Whether variant 1 also draws `v` and `w` | 3.6 | the checklist: only `u`, as in C |
| CLI flags or in-app settings at start-up | 4.7 | `docs/decisions/0004-start-up-options.md` |
| Read a config file by default | 5.2 | `docs/decisions/0005-config-file.md`: yes |
| What keys do to nodes given by hand | 5.3 | `docs/decisions/0006-nodes-by-hand-and-segment.md` |
| Vector export of 3D frames | 5.5 | |
| The time variable's name | 5.6 | |
| Views in one window or several | 5.7 | |
| GPU backend, yes or no | 5.12 | [`GPU.md`](GPU.md), step G0 |

## Conventions

- One step, one pull request. When a step changes the C side, link the DGraphX
  pull request.
- Only `dgx-app` may depend on windowing crates. The other crates run
  headless.
- Tick boxes here and in the plan's parity checklist in the same change.
- Do not port what the plan lists under "Do not port".
