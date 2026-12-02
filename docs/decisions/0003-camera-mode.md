# 0003. Default camera mode

- **Status:** accepted
- **Date:** 2026-12-02
- **Step:** 3.4 in [`docs/STEPS.md`](../STEPS.md)

## Context

In 3D, a left-drag turns the view. The C version has one way to do that,
`RotateDrag`: a **trackball**. A horizontal drag turns the view about the
screen's vertical axis, and a vertical drag turns it about the screen's
horizontal axis, at 0.005 rad per pixel. The plan asks for a second mode, a
**turntable**, and for a choice of default.

- **Trackball** (`Camera::trackball`): both turns are about screen axes, so
  any orientation can be reached, including tilted horizons. The cost is that
  turns don't commute. A drag that comes back to where it started can leave
  the view turned, and diagonal drags roll the picture.
- **Turntable** (`Camera::turntable`): a horizontal drag turns the scene
  about its own vertical axis (`z`), and a vertical drag tilts the view about
  the screen's horizontal axis. The tilt stops at the top and bottom views
  (±90°). The scene's `z` axis always stays upright on screen. This is how
  most plotting tools turn a 3D plot.

Both modes turn the view by the same angle per pixel, so they feel the same
for short drags. A vertical drag tilts the view the same way in both
(`the_turntable_tilts_like_the_trackball`).

## What was measured

Both modes were started from the start-up view (35° above the floor, no roll)
and given the same drags, each in 10 motion events. The table shows how far
the view ended up turned from where it started (the angle of the rotation
between the two views), and its roll, which is how far the scene's `z` axis
leans on screen.

| Drag | Trackball | Turntable |
|---|---|---|
| Square loop, 50 px a side, back to the start | turned 3.6°, roll 2.6° | **unchanged** |
| Square loop, 100 px | turned 14.0°, roll 9.1° | **unchanged** |
| Square loop, 200 px | turned 53.2°, roll 27.4° | turned 2.3°, roll 0° (1) |
| Diagonal, 300 px right and 90 px down | roll -51.1° | **roll 0°**, tilt 35° → 61° |

(1) The tilt stopped at the top view along the way, so the return leg didn't
undo all of it.

The tests pin these down: `a_turntable_loop_comes_back`,
`a_trackball_loop_leaves_the_view_turned`, `the_turntable_never_rolls`, and
the property `the_turntable_keeps_the_plot_upright` in
`dgx-math/tests/properties.rs`.

## Decision

The **turntable** is the default. `t` switches left-drags in 3D between the
turntable and the trackball. The mode is kept across `Ctrl` and variant
changes, like the other display toggles.

Why:

- Every DGraphX scene is a plot over a horizontal domain: `z = u(x, y)`, the
  floor grid and the axes. With a turntable the vertical stays vertical, so the
  floor stays a floor whatever the drag.
- Turntable drags can be undone: dragging back returns the view. With a
  trackball, small circular motions add up to a rolled view (a 100 px loop
  turns it 14°), and the only way back is `Ctrl` twice.
- The trackball is still there, on `t`, for views the turntable can't reach
  (a tilted horizon, or looking from below the floor past the bottom view).

The C version's behaviour stays reproducible. `tests/golden_state.rs` replays
C's scene script with the trackball selected and matches C's camera after its
drags. The window smoke script checks both modes against `--dump --script`.

## Consequences

- A left-drag in 3D doesn't do what it did in C until `t` is pressed. The
  plan's list of differences from C records this.
- The turntable's tilt limit is an absolute angle, so a view the trackball or
  the keys have turned past the top or bottom view keeps its tilt until a drag
  brings it back within the limit
  (`past_a_limit_the_turntable_tilts_freely_back`).
- The arrow keys still turn the view about the axis chosen with `x`/`y`/`z`,
  as in C, in both modes.
