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

At parity with the C version (Phases 0 to 4 of
[`docs/STEPS.md`](docs/STEPS.md)). The window opens on the title screen, shows
every variant of both modes, 2D ([below](#2d-mode)) and 3D, takes the C
version's keys and mouse ([below](#keys)) and edits the expressions in the
window. Flags can start it in 2D mode with a node count and spacing. Every
frame of the C version's scene script matches its images pixel for pixel, and
frames are faster than C's ([below](#build)). The C version,
[DGraphX](https://github.com/davidmiheev/DGraphX), is retired; the golden data
is frozen at its last commit (`tests/golden/SOURCE`). Phase 5, new
features, has begun ([`docs/STEPS.md`](docs/STEPS.md), steps 5.1 to 5.4): the
flags are on `clap`, `--set` gives an expression at start-up, a config file
([below](#the-config-file)) holds the start options, 2D mode takes nodes
given by hand and another segment, and `e` saves the frame on screen.
- `dgx-math` is ported and matches the C version: camera, interpolation, the
  boundary value problem and the grid solvers.
- `dgx-expr` compiles expressions in tinyexpr's grammar into thread-safe
  closures.
- `dgx-render` rasterizes and shades a frame's draw list exactly as the C
  version does: replaying C's rasterizer commands reproduces its colour and
  depth buffers bit for bit. It draws text in the font C's text falls back
  to, so the title screens and axis labels match C's images too, and lines
  and polygons as the X server draws them, for 2D mode.
- `dgx-plot` draws 3D variant 1, the surface `z = u(x, y)` with its axes,
  floor grid, contours and iso-curves, variant 2, the tube along
  `(cx, cy, cz)(t)`, variant 3, the parametric surface
  `(px, py, pz)(t, s)`, variant 4, the polyhedron read from a file
  ([below](#the-polyhedron)), and variants 5 to 7, the solver grids
  ([below](#the-solvers)); their geometry and frames match C's bit for bit.
  It draws 2D mode as the C version draws it with Xlib, and those frames
  match C's images pixel for pixel.
- `dgx-app` holds the state, its commands and the keymap, renders frames,
  and shows them in a window (winit + softbuffer) or writes them to a file.
  Replaying the C version's scene script through the keymap gives the same
  state as C at every scene.

## Layout

| Crate | Role | Ported from |
|---|---|---|
| [`dgx-math`](crates/dgx-math) | camera and rotations, 2D view, interpolation, solvers | `DX.c`, `interpolation.c`, `DGraphX.c` |
| [`dgx-expr`](crates/dgx-expr) | expression slots, compiled to thread-safe closures | tinyexpr, `compile_functions` |
| [`dgx-render`](crates/dgx-render) | canvas, clipping, raster, shading; X lines and polygons | `FB_*` in `Xfun.c`, `rasterTriA`; the X server's `fb` and `mi` |
| [`dgx-plot`](crates/dgx-plot) | tessellation per 3D plot type, caches; 2D drawing | `DrawGraph3DX`, `ParametricCurve3D`, ..., `DrawGraph2D`, `DrawGrid`, ... |
| [`dgx-app`](crates/dgx-app) | `AppState`, `Command`, `update`, keymap, the `dgraphx` binary | `DGraphX.c` key handling, `DrawWindow` |
| [`dgx-golden`](crates/dgx-golden) | reader for the golden data (test support) | |

Only `dgx-app` depends on windowing crates; everything else runs
headless, so it can be tested in CI. [`tests/golden/`](tests/golden) holds
reference data produced by the C version's headless dump, frozen at the
DGraphX commit in `tests/golden/SOURCE`; `scripts/sync-goldens.sh
<path-to-DGraphX>` on that commit brings back the images, which are not
committed.

## Build

Needs Rust 1.85 or newer. Building needs no system libraries.

```sh
cargo run --release -p dgx-app -- --variant 1             # the window, on 3D variant 1
cargo run -p dgx-app -- --dump frame.png --variant 1      # the same frame, headless
cargo run -p dgx-app -- --dump frame.png --variant 1 --keys "x Right Right L"   # after some keys
cargo run -p dgx-app -- --dump frame.png --variant 1 --script scene.txt          # after a scene script
cargo run -p dgx-app -- --dump frame.png --variant 4 --data tests/golden/data.txt # a polyhedron
cargo run --release -p dgx-app -- --2d --variant 2 --nodes 20 --spacing chebyshev  # 2D, a spline on 20 Chebyshev nodes
cargo run --release -p dgx-app -- --variant 1 --set "u=sin(x)*cos(y)"  # another surface
cargo run --release -p dgx-app -- --2d --variant 1 --segment 0,10 --nodes-at 1,2,6  # nodes given by hand
cargo run -p dgx-app -- --help                                              # every flag
cargo test --workspace
```

On Linux the window loads its libraries at run time. X11 needs libX11,
libX11-xcb, libXcursor, libXi, libXext, libxcb-xkb, libxkbcommon and
libxkbcommon-x11; Wayland needs libwayland-client and libxkbcommon. Desktop
systems have them. Minimal ones may lack libxkbcommon-x11 (Debian and Ubuntu:
`libxkbcommon-x11-0`); without it, or without a display, `dgraphx` exits
with status 1 and says why. `--dump` needs none of them, and building
`dgx-app` without its `window` feature leaves them out.

`scripts/window-smoke.sh` drives the window on an X server and compares it
with `--dump`, pixel for pixel. It also checks the frame pacing from the
lines `DGRAPHX_TRACE=1` makes the window print to stderr, one per frame:
`frame <start> <coarse|full> <duration>`, in milliseconds.

```sh
xvfb-run -a -s "-screen 0 1280x1024x24" scripts/window-smoke.sh target/debug/dgraphx
```

`scripts/bench.sh` times a frame of every variant at 800x700, full and
coarse, in the C version and here, and prints the medians side by side. It
needs a DGraphX checkout (its `bench-scenes.txt`), what that builds with, and
`xvfb-run`. On 4 cores a full frame of 3D variant 1 takes about 21 ms here
and 40 ms in C ([`docs/STEPS.md`](docs/STEPS.md), step 4.8).

```sh
scripts/bench.sh ../DGraphX
```

## The config file

`dgraphx` reads its start options from `dgraphx/config.toml` in the config
directory, when the file is there: `$XDG_CONFIG_HOME` or `~/.config` on Linux
and BSD, `$XDG_CONFIG_HOME` or `~/Library/Application Support` on macOS,
`%APPDATA%` on Windows. `--config <file>` reads another file and `--no-config`
none. Its keys are the start flags' names, checked as the flags are; unknown
keys are an error, and so is a bad value, with its line and column:

```toml
size = "1024x768"
2d = true
variant = 1
nodes = 12                # or nodes-at = [-2, 0, 1.5]
spacing = "chebyshev"
segment = [-4, 6]
keys = "x Return"
script = "start.txt"      # paths are from the file's directory
data = "cube.txt"

[set]
f = "sin(x)/x"
iters = 200
```

A flag replaces the file's value. `[set]`, `keys` and `script` come first and
the flags' after them. A flag for the nodes of one kind, a count and spacing
or nodes given by hand, drops the file's keys of the other, and `--3d` starts
in 3D whatever the file says
([`docs/decisions/0005-config-file.md`](docs/decisions/0005-config-file.md)).

## Keys

As in the C version, plus `t` and `e`, with `i` editing in the window. `--keys` presses keys
before the first frame, by their X keysym names (`Right`, `Return`, `BackSpace`, `Control_L`,
`plus`, `x`); `q` and `e` do nothing there.

| Key | 3D | 2D |
|---|---|---|
| `q` | quit | quit |
| `e` | save the frame (below) | the same |
| `0`, `1`-`7`, `F1`-`F7` | title screen, variant | title screen, variant (1-5) |
| `Ctrl` | switch to 2D | switch to 3D |
| `←` `→` | rotate about the axis chosen with `x`/`y`/`z`; in light mode (`l`), turn the light | pan |
| `↑` `↓` | camera distance, or screen distance after `f` (`s` goes back) | pan |
| `C` `V` | camera distance | zoom |
| `Enter` | axes | node markers |
| `L`, `P`, `G`, `R` | colour by height, Phong shading, floor grid, coarse frames while moving | |
| `t` | left-drags turn the view as a turntable (the default) or as C's trackball | |
| `n` `b`, `8` `9`, `x` | | more/fewer nodes, uniform/Chebyshev nodes, grid lines (`y`/`z` hide them) |
| `Backspace`, `Tab`, `+` `-` | hide the plot, next coefficient, solver grid size | the same; `Tab` picks the equation of variant 5 |

`i` opens the expression editor, a field at the bottom of the window, on the expression the
screen shows (`u(x, y)` for the surface, `f(x)` in 2D). While it is open, keys type into it:
`←` `→`, `Home` `End`, `Backspace` `Delete` edit, `↑` `↓` go through the other expressions
(`f`, `u`, `v`, `w`, `cx`, `cy`, `cz`, `px`, `py`, `pz`) and `iters`, the solvers' sweep cap.
`Enter` applies the text; if it does not compile, the field stays open with the error marked,
and the plot keeps the previous expression. `Esc` closes the field and changes nothing. The C
version asks in the terminal instead. `--set <name>=<text>` does the same before the first
frame, for any of those names: `--set "u=sin(x)*cos(y)" --set iters=200`. Text the editor
would refuse is refused there too, with exit status 2.

`e` saves the frame on screen to `dgraphx-0001.png`, then `dgraphx-0002.png` and so on, in the
working directory: the number after the highest there, so no file is overwritten. The file has
the window's pixels, at the display's scale factor, and is what `--dump` writes for the same
state and size (`--scale` for the scale factor), drawn in full even while frames are coarse. A
bar at the bottom of the window says where it went, and so does stderr; the next key, button
or wheel click takes the bar away, and it is not saved. Without the `export` feature, the files
are PPM.

## 2D mode

`Ctrl` switches to 2D mode, a hundred pixels to the unit, centred on the
origin. Variants 1 and 2 interpolate `f` (`10/x/x - 9/x` at first) on `[-5, 5]` with
a Hermite cubic (blue) or a cubic spline (magenta), over the graph of `f`
(red); variant 3 is the graph alone; variant 4 the curve `(cx, cy)(t)` for
`t` from 0 to 2π (magenta); variant 5 the boundary value problem
`-u'' + 6u = g` on `[0, 1]`, with `u(0) = 0` and an integral condition,
solved by shooting on the nodes and drawn from red to blue, its equation at
the top left (`Tab` picks `g`). `n` and `b` add and remove nodes (2 to
100), `8` and `9` place them evenly or at Chebyshev points, and `Enter`
marks them on the axis and on the graph. `x` shows grid lines, a power of
two apart, which follow the zoom a step at a time. `Backspace` hides the
graph and the curve, but not the interpolants. Frames match the C version's
window images pixel for pixel.

`--2d` starts in 2D mode, with `--variant` picking a 2D variant (0 to 5).
`--nodes <n>` sets the node count and, with `--2d`, `--spacing uniform` or
`--spacing chebyshev` the spacing. They replace the C version's start-up
prompts, which never run there: it always starts in 3D. They take effect
before `--keys` and `--script`, so
`--2d --variant 1 --nodes 10 --spacing chebyshev` starts where the keys
`Control_L 1 9 n n n n` lead
([`docs/decisions/0004-start-up-options.md`](docs/decisions/0004-start-up-options.md)).

`--nodes-at <x,...>` gives the nodes by hand, as C's prompt would have: the
inner ones, since the segment's ends are always nodes, up to 98 of them.
There `n` puts a node in the middle of the widest gap and `b` takes out the
inner node closest to its neighbours, so that scripts give the same frame
every time; `8`, `9` and `Ctrl` go back to evenly spaced or Chebyshev nodes.
`--segment <a,b>` interpolates on `[a, b]` instead of `[-5, 5]`: the nodes,
the marks and the graph of `f` move to it, the view is centred on it, and `c`
and `v` zoom about its middle. It stays after `Ctrl`, and the boundary value
problem keeps `[0, 1]`
([`docs/decisions/0006-nodes-by-hand-and-segment.md`](docs/decisions/0006-nodes-by-hand-and-segment.md)).

## The polyhedron

3D variant 4 draws the polyhedron in `data.txt` in the working directory, as
the C version does, or in the file given with `--data <file>`. The file holds
whitespace-separated numbers: the number of faces (at most 100), then for
each face the number of its corners (at most 10) and their `x y z`. What
follows is ignored. A triangle:

```text
1
3   0 0 0   1 0 0   0 1 0
```

Faces may list their corners either way round. The file is read when the
variant is selected, and again on `+`, `-` and `Tab`, so an edited file
shows without restarting. If it is missing or wrong, the title screen comes
back and says why, in a bar at the bottom, and on stderr: for example
`bad data.txt: line 2: expected z of vertex 3 of face 1, a finite number, not "x"`.
`tests/golden/data.txt` is the C version's dodecahedron.

## The solvers

3D variants 5 to 7 solve a boundary value problem on the unit square,
`c (-Δu) + (1 + sin(y²)) u = g`, whose exact solution is known
(`dgx-math::solvers`): variant 5 shows that solution, 6 the Seidel-Gauss
result and 7 Richardson iteration's, on an `n` x `n` grid (10 at first; `+`
and `-` change it by one, from 10 to 100), scaled to fit. `Tab` steps the
coefficient `c` through 1, 0.1 and 0.01, and `iters` (edited with `i`, 1000
at first) caps the sweeps. The top left says the method and grid size and,
for the solvers, the largest error against the exact solution, the sweeps
taken and the time, as the C version does; numbers are cut, not rounded, to
five decimals. The time is wall time, where the C version's is CPU time.

## Mouse

| | 3D | 2D |
|---|---|---|
| left-drag | turn the view | pan |
| right-drag | camera distance | zoom about the middle of the window |
| wheel | camera distance | zoom about the middle of the window |

In 3D, a left-drag works as a turntable: a horizontal drag turns the scene
about its vertical axis, and a vertical drag tilts the view, stopping at the
top and bottom views, so the plot stays upright. `t` switches to the C
version's trackball, which turns the view about the screen's axes
([decision 0003](docs/decisions/0003-camera-mode.md)).

`--script <file>` plays a scene script before the first frame, in the C
version's format (`DGraphX/dump.c`): one step per line, with `#` comments.

```text
key 1                     # a key, by its X keysym name, with an optional count
key Right 30
drag 1 400 350 60 -24 3   # button 1-3, press at (400, 350), move by (60, -24) in 3 steps
scroll up 3               # wheel clicks, up or down
type x*y + 1              # characters, into the expression editor (not in C)
```

## Licence

MIT, like DGraphX. See [LICENSE](LICENSE).

The text font, [`crates/dgx-render/src/font.rs`](crates/dgx-render/src/font.rs),
is X's misc-fixed 6x13 (`fixed`), which is in the public domain ("Public
domain font. Share and enjoy."). `scripts/font-6x13.py` makes it from the
font's BDF file.
