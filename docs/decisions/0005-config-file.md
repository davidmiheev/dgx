# 0005. The config file

- **Status:** accepted
- **Date:** 2026-12-04
- **Step:** 5.2 in [`docs/STEPS.md`](../STEPS.md)

## Context

Step 5.2 adds a config file for the start options: what the flags of steps
4.7, 5.1 and 5.3 set (size, mode, variant, nodes, segment, expressions, keys
and scripts, the polyhedron's file). `--config <file>` reads one. The open
question was whether `dgraphx` also reads a file from the user's config
directory when no `--config` is given:

- **Yes:** settings someone always wants (a surface, trackball drags, 2D
  mode) need no flags. But plain `dgraphx` no longer shows the same thing
  on every machine, and a bad file stops it from starting.
- **No:** `dgraphx` is the same everywhere, and a config file is only read
  when asked for.

## Decision

**Yes** (the owner's choice). `dgraphx` reads `dgraphx/config.toml` from
the config directory when it is there:

| System | Directory |
|---|---|
| Linux, BSD | `$XDG_CONFIG_HOME`, else `~/.config` |
| macOS | `$XDG_CONFIG_HOME`, else `~/Library/Application Support` |
| Windows | `%APPDATA%` |

A relative `XDG_CONFIG_HOME` is ignored, as the XDG spec asks. Without a home
directory, there is no default file.

- `--config <file>` reads that file instead; it must exist.
- `--no-config` reads none.
- A missing default file is no error. A file that is there but bad stops
  `dgraphx` with status 2, as a bad flag does, with the file, line and column.

The format is TOML (`serde` and `toml`, reading only). Its keys are the
start flags' names, and the values are checked by the same code as the flags
(`dgx_app::options`):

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

Unknown keys are refused, so a typo does not pass unnoticed. Per-run flags
(`--dump`, `--scale`) have no keys.

### Flags and the file

A flag replaces the file's value for its key. Three cases need more:

- **Lists add.** `[set]`, `keys` and `script` come first, then `--set`,
  `--keys` and `--script`. A `--set` for a name the file sets wins, being
  applied later.
- **Nodes are one choice.** The nodes are either a count with a spacing or
  nodes given by hand. A flag of one kind drops the file's keys of the other:
  `--nodes` or `--spacing` drop `nodes-at`, and `--nodes-at` drops `nodes`
  and `spacing`. Within a kind, keys merge: `--nodes 7` keeps the file's
  `spacing`.
- **`--3d`** starts in 3D whatever the file's `2d`. The file's `spacing` and
  `nodes-at` give way, since only a start in 2D takes them (`Ctrl` resets
  them); its `nodes` stays, as `Ctrl` keeps the count.

Then the merged options are checked as flags alone are. A variant must fit
the merged mode, `spacing` and `nodes-at` need 2D, and `nodes-at` must fall
inside the merged segment. Errors name the flag or the file.

## Consequences

- The window smoke script points `XDG_CONFIG_HOME` at a directory of its own,
  so a developer's config file cannot change what it checks; one check puts
  a file there and compares the window and the dump with the flags it stands
  for.
- Tests never read the real default path: `parse_args` takes it as an
  argument, and `config::default_path_from` is tested with a fake environment.
- New dependencies: `serde`, `toml` (without its writer feature),
  `serde_spanned`, `toml_writer` and a second `toml_datetime` and `winnow`.
- `--3d` is new, for a file that starts in 2D.
- Later steps that add start options add a key with the same name, checked by
  `dgx_app::options`.
