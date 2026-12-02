# 0002. Window library

- **Status:** accepted
- **Date:** 2026-12-01
- **Step:** 3.1 in [`docs/STEPS.md`](../STEPS.md)

## Context

`dgx-render` draws frames into a CPU buffer. The app needs a window to
present them in, plus keyboard, mouse and wheel input, resize and HiDPI
handling, and later text input for the expression editor (3.8). The plan
names two candidates:
- **`winit` + `softbuffer`:** a window and event loop, plus a CPU buffer presented to the window;
- **`minifb`:** a window and a pixel buffer in one crate.

The criteria come from the plan: small footprint, runs on slow machines,
Linux (X11 and Wayland), macOS and Windows, the web as a stretch goal, HiDPI,
and no lost input.

## What was measured

[`prototypes/window`](../../prototypes/window) has one binary per candidate.
Both render DGraphX's default surface (80,000 lit triangles) with
`dgx-render`, at 800x700. They handle resize, the display scale, the arrow
keys, left-drag, the wheel and `q`. [`drive.sh`](../../prototypes/window/drive.sh)
runs each under Xvfb, drives it with xdotool, takes screenshots and measures
idle CPU.

The versions were `winit` 0.30.13, the stable line (0.31 is in beta), `softbuffer`
0.4.8 and `minifb` 0.29.0. The machine was a 4-core container running Xvfb, with Rust 1.100
in release builds. Only X11 could be tried here; other platforms are judged from each
crate's source and documentation, and the table says so.

## Results

| | winit 0.30 + softbuffer 0.4 | minifb 0.29 |
|---|---|---|
| Presents the frame, resize re-renders at the new size | yes (screenshots) | yes (screenshots) |
| Present time per 800x700 frame | **0.3 ms** | 2.1 ms |
| CPU while idle, 5 s | **0 ticks**: sleeps until an event arrives | 2-3 ticks (~0.5%): polls at the target rate |
| Key taps (press and release within one frame) | **received**: event per key | **lost**: key state is polled once per frame; a key held 100 ms was seen |
| Drag | received | received |
| Wheel | not seen under Xvfb (1) | received (2.0 per click) |
| HiDPI | **scale factor and physical size**: at scale 2 it renders 1600x1400 for a 800x700 logical window, sharp | none: `Scale` is integer upscaling of the buffer; no DPI query (macOS code has no `backingScaleFactor`), so HiDPI screens upscale a low-resolution frame |
| Text input (3.8) | `KeyEvent::text`, IME | char callback (`set_input_callback`), no IME |
| Event loop | `winit` calls the app (`ApplicationHandler`); timers via `ControlFlow::WaitUntil`; redraw requests coalesce | the app's own loop: polls, then presents |
| Platforms (from source) | X11, Wayland, macOS, Windows, web (canvas), Android, iOS | X11, Wayland, macOS, Windows, web, Redox |
| Later GPU path ([`GPU.md`](../GPU.md)) | `wgpu` presents to a `winit` window | would need a second windowing crate |
| Extra crates beyond dgx | 69 (79 with Wayland title-bar decorations) | 32 |
| Clean release build | 49 s (53 s with decorations) | 17 s |
| Stripped binary | 2.8 MB (3.3 MB with decorations) | 1.2 MB |
| X11 libraries at run time | libX11, X11-xcb, Xcursor, Xi, Xext, xcb-xkb, **xkbcommon + xkbcommon-x11** (missing in this container; installed for the test) | libX11, Xcursor |
| Maintenance | rust-windowing org; 71M + 38M downloads; 6 stable winit releases since 2025 | one maintainer; 3M downloads; 0.29 released 2026-10 |
| MSRV | 1.70 / 1.71 | not stated; builds on 1.85 |

(1) winit reads wheel motion from XInput2 scroll valuators and ignores the
emulated wheel buttons the X server also sends. That's what XTEST produced
under Xvfb, so this path is untested here. It is winit's standard path on real
hardware.

*Correction (step 3.4):* the prototype sent its wheel clicks with `xdotool
click --window`, which makes synthetic events, and winit ignores those. Sent
through XTEST (without `--window`), the wheel does arrive, but twice per
click: XTEST has no scroll valuators, so its wheel buttons aren't emulated,
and winit 0.30 makes a wheel event of both the press and the release.
Wheels that have valuators (libinput) give one event per click.

Building the dgx crates alone takes 7 s. Render times were the same with both
(23-25 ms per frame; it's the same `dgx-render`). At scale 2 the frame takes
58 ms, because it has four times the pixels.

## Decision

Use **winit 0.30 + softbuffer 0.4**, with winit's features listed
explicitly. That means `rwh_06`, `x11`, `wayland` and `wayland-dlopen`, plus
`wayland-csd-adwaita`, so GNOME on Wayland gets a title bar.

Why:

- **No lost input.** minifb polls key state once per frame, so short taps
  disappear. That's a correctness problem for keyboard shortcuts, and for
  driving the app in tests. winit delivers every key.
- **Idle means idle.** winit sleeps until an event arrives. That matches
  "runs on slow machines", and battery use on laptops. The 30 fps cap and the
  40 ms quiet timer (3.5) map onto `ControlFlow::WaitUntil` and coalesced
  redraw requests.
- **HiDPI.** winit gives the scale factor and physical sizes, so frames are
  rendered at full resolution, and the prototype keeps the scene at the same logical
  size at scale 2. minifb cannot, so HiDPI displays, including every Retina Mac,
  would show an upscaled, blurry frame.
- **Presenting is cheaper:** 0.3 against 2.1 ms per frame here.
- **One windowing crate for the future:** IME, cursors and clipboard come with it,
  and the optional GPU backend would present to the same window.

The cost is footprint: about 2.5x the crates, 3x the clean build time and
2.4x the binary size of minifb. There's also one more runtime library on
X11, xkbcommon-x11, which desktop systems have and minimal ones may not.
minifb would be the better choice for a tool that only needs to show
pictures. DGraphX is interactive, though, and the lost taps and missing HiDPI
support would be visible to every user.

## Consequences

- **Step 3.2** adds `winit` and `softbuffer` to `dgx-app` only. The library crates stay
  free of windowing dependencies.
- **softbuffer needs an explicit surface size.** On X11 the first redraw can come
  before any `Resized` event, so size the surface at every redraw; it costs
  nothing when the size is unchanged. The prototype hit this.
- **Scaling is the shell's job.** Render at physical size; convert mouse positions and
  drag deltas to logical pixels; scale the viewport's units per pixel by the
  scale factor.
- **winit 0.31 is in beta, with API changes.** Plan a migration once it is stable.
- **Document the Linux runtime libraries** in the README, and package them in CI images:
  xkbcommon and xkbcommon-x11.
- **`prototypes/window` stays** as the record of this decision.
