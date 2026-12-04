# 0004. Start-up options

- **Status:** accepted
- **Date:** 2026-12-03
- **Step:** 4.7 in [`docs/STEPS.md`](../STEPS.md)

## Context

C's `main` has start-up prompts for 2D mode. They ask on stdin how to split
the segment of interpolation, which is fixed at `[-5, 5]`:

1. uniform nodes;
2. by hand: a node count (2 to 100), then each inner node;
3. Chebyshev nodes.

They run only if `dim == 2` at start, and `dim` starts at 3, so they never
run. C always starts in 3D, on the title screen, with 10 uniform nodes. In
the window, `Ctrl` goes to 2D, `n` and `b` add and remove nodes, and `8` and
`9` pick uniform or Chebyshev nodes. `Ctrl` keeps the node count and resets
the spacing to uniform. Nothing in the window sets nodes by hand, so
`dgx-math::interp` doesn't port C's random node insertion (mode 2).

The plan asks for the prompts to be replaced by CLI flags or by in-app
settings. The options were:

- **A:** keep it as it is, with no start-up options.
- **B:** CLI flags. The smaller set covers what the keys already reach. The
  full set would add nodes given by hand (`--nodes-at`) and another segment
  (`--segment`).
- **C:** a settings screen in the window, for the node count, the spacing,
  nodes by hand and the segment.

## Decision

**B, the smaller set.** The flags start the app where a few keys would take
it:

- `--2d` starts in 2D mode, and `--variant` then picks a 2D variant (0 to 5).
- `--nodes <n>` sets the node count (2 to 100), in either mode.
- `--spacing uniform|chebyshev`, with `--2d`, picks the spacing. Without
  `--2d` it is refused, because `Ctrl` resets the spacing on the way to 2D.

They are applied in that order, before `--keys` and `--script`, and with
`--dump` too. Bad values exit with status 2 and the usage text, as the other
flags do.

Why:

- Each flag is a key press already ported and tested, so the flags add no
  new state. `two_d_flags_start_where_the_keys_go` checks that
  `--2d --variant 1 --nodes 10 --spacing chebyshev` renders the frame that
  `--keys "Control_L 1 9 n n n n"` does, and the smoke script checks it in
  the window.
- Nodes given by hand and another segment would need new state that no key
  reaches and no golden covers. The segment is a constant in the C version
  (`a = -5`, `b = 5`). These fit better in Phase 5's CLI and config file.

## Later

- **Full B:** `--nodes-at` and `--segment`, in step 5.3 (the flags are on
  `clap` since step 5.1).
- **C:** a settings screen for a more advanced interface, where the node
  count, the spacing, the nodes and the segment can be changed while the app
  runs, like the expression editor (`i`).

## Consequences

- Nodes given by hand (C's mode 2) are not ported. Only the unreachable
  prompts selected them.
- The prompts' text and their `scanf` exits (status 1 on bad input) are not
  ported.
- Without `--2d`, `--nodes` sets the count that 2D mode starts with after
  `Ctrl`, which `Ctrl` keeps. No key changes it in 3D, where nothing reads
  it.
