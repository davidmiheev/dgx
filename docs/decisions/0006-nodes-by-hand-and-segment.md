# 0006. Nodes given by hand, and another segment

- **Status:** accepted
- **Date:** 2026-12-04
- **Step:** 5.3 in [`docs/STEPS.md`](../STEPS.md)

## Context

Decision 0004 left out two things from C's start-up prompts, which never ran:

- **Nodes given by hand** (C's node mode 2). The prompt asks for a count, then
  for each inner node. The segment's ends, `a` and `b`, are always nodes.
  There, `n` inserts a node at a random place (`rand()`, in steps of 0.01)
  and `b` removes a random inner node. `8` and `9` switch to uniform or
  Chebyshev nodes, and `Ctrl` resets the mode to uniform.
- **Another segment of interpolation.** The prompt says "enter the endpoints
  of the segment", but reads none: `a = -5` and `b = 5` are constants.

Step 5.3 adds both as start options. What is left to settle is what the keys
do to nodes given by hand, and what else the segment moves.

## Decision

### `--nodes-at <x,...>` (config: `nodes-at = [...]`)

- The inner nodes, as in C: the segment's ends are nodes too. Values may come
  in any order, and are sorted.
- Each node must lie strictly between the ends, appear once, and there are at
  most 98 of them (100 nodes in all, C's `NMAX`). At least one is needed; for
  just the two ends, use `--nodes 2`.
- In 2D only, as `--spacing` (decision 0004): `Ctrl` resets the spacing.
- It cannot be used with `--nodes` or `--spacing`: it gives the count and
  the placement.

### The keys, on nodes given by hand

- **`n`** inserts a node in the middle of the widest gap between
  neighbours, the first on a tie (`interp::insert`).
- **`b`** removes the inner node closest to its neighbours, the one with
  the smallest `x[i + 1] - x[i - 1]`, the first on a tie
  (`interp::remove`). The ends stay, and `b` stops at 2 nodes, as in C.
- **`8`** and **`9`** place as many nodes evenly or at Chebyshev points,
  as C does. The nodes given by hand are gone.
- **`Ctrl`** resets to evenly spaced nodes, keeping the count, as it resets
  the spacing.

Why a rule and not `rand()`: scripts, `--keys` and tests must give the same
frame every time, and a rule can be written down. These rules spread the
nodes, as random insertions do on average. They also undo each other in the
common case: from evenly spaced nodes, `n` then `b` returns to them, and
three nodes plus `n n` are the five evenly spaced ones (both are tested).

### `--segment <a,b>` (config: `segment = [a, b]`)

- `a < b`, both finite and within 10⁶ of 0.
- The nodes span it.
- In variants 1 to 3, its marks are drawn on the axis, and the graph of `f`
  is drawn over it.
- `c` and `v` zoom about its middle, as they do about C's.
- A fresh 2D view, at start and after `Ctrl`, is centred on its middle at
  C's scale (`Plane::centred`). For `[-5, 5]` that is C's view, bit for
  bit. Without centring, a segment such as `[10, 20]` would start off the
  screen.
- `Ctrl` keeps it: no key changes it.
- It does not move the boundary value problem of variant 5, whose interval
  is part of its equation.

## Consequences

- `AppState` gains `segment` and `given`, `Spacing` gains `Given`, and
  `Command` gains `GiveNodes` and `SetSegment`. The settings screen (step
  5.10) will use these commands.
- C's dump writes the node mode as `node_mode`, 2 for nodes given by hand,
  so the state replay maps `Spacing::Given` to 2.
- Without the new flags, the 2D goldens are unchanged.
