# Optional GPU backend

**Status: not planned.** The [migration plan][plan] makes GPU rendering a
non-goal until parity: software rendering is part of what DGraphX is (small,
no dependencies to speak of, runs on machines without a GPU). This document
says when a GPU backend would be worth it, what to do now so it stays cheap to
add, and the steps if the answer becomes yes.

[plan]: https://github.com/davidmiheev/DGraphX/blob/master/RUST-MIGRATION.md

## When to start

Only after Phase 4 (parity), and only with numbers. Reasons that would justify
the work:

- **Speed.** The parity benchmark (step 4.8: at least 30 fps at full quality
  for variants 1 and 3 at 800x700 on 4 cores) still fails after CPU work
  (tighter binning, SIMD edge functions, lower-resolution coarse frames).
- **Resolution.** Full-quality interaction on HiDPI or 4K screens: 3840x2160 is
  about 15 times the pixels of the 800x700 benchmark frame, and raster cost
  grows with pixels.
- **Web.** In the browser, a parallel software rasterizer needs wasm threads,
  and those need cross-origin isolation. WebGPU (or WebGL2) avoids that.

If none applies, stay CPU-only.

## Ground rules

1. **The CPU renderer stays the default and the reference.** Golden tests run
   against it. The GPU backend is checked against the CPU backend, never the
   other way round.
2. **Opt in twice.** A cargo feature (`gpu`, off by default) and a runtime
   choice (`--renderer auto|cpu|gpu`). `auto` falls back to the CPU, and says
   why, when no adapter is found or the surface cannot be created.
3. **One scene description.** Both backends consume the same draw list and the
   same cached meshes. `dgraphx-plot` never knows which backend runs.
4. **Same picture.** GPU images pass the same tolerance as the C-to-Rust image
   goldens (about 1% of pixels off by more than 8 levels, text masked).

## Do now, at no cost

These choices are right for the software renderer anyway, and they are what
makes a second backend a contained piece of work later:

- **Draw list as plain data** (step 2.1). No closures in commands: a shader is
  an enum (`Phong`, `Flat`, `Height`) plus parameters. A GPU backend maps the
  enum to a pipeline.
- **Indexed meshes cached per epoch** (`dgraphx-plot`). Tessellation produces
  positions, normals and attributes once per geometry change. On the CPU, a
  camera move then only re-projects; on the GPU the same mesh is a vertex and
  index buffer uploaded once per epoch.
- **Camera as data.** `Camera` is a rotation, two distances and a centre: one
  small uniform buffer.
- **Shading table as a table.** The 64x32 palette is a small texture as is.
- **Colour as `0x00RRGGBB`.** Converting a GPU readback to a `Canvas` is a
  byte shuffle, so one comparison helper serves both backends.

## How the CPU pipeline maps to a GPU

| CPU (C and Rust) | GPU (`wgpu`) |
|---|---|
| Tessellation cached per `epoch` | Vertex and index buffers, re-uploaded only when `epoch` changes |
| Rotation `M`, `camera_pos`, `screen_pos`, `centre` | One uniform buffer; camera moves update only this |
| Scene coordinates `(t.x, t.z) * focal / w`, then the viewport map (`mapX`, `mapY`) | One 4x4 matrix, below |
| Near-plane clip at `w >= near_w = focal + 0.1` | Hardware clipping against `z <= w` (below) |
| Depth `q = 1/w`, larger is nearer, cleared to 0 | Reversed Z: `z_ndc = near_w / w`, compare `Greater`, clear to 0 |
| Perspective-correct attributes | The default interpolation |
| 64x32 shading table | 64x32 texture, nearest sampling, no mipmaps |
| `shadePhong`, `flatShade`, `shadeHeight` | WGSL fragment shaders computing the same table indices; flat via `@interpolate(flat)` or per-face normals |
| Segments (`FB_Seg`, 1 px) | Line lists (always 1 px wide; quads if wider lines are ever wanted) |
| 32-row bands on `rayon` | Not needed |
| Coarse frames while interacting | Still useful for tessellation (expression evaluation) cost; no longer needed for raster cost |
| Text and the 2D mode's lines | Rasterize on the CPU into an overlay texture and composite it, or draw textured quads |

**The projection is linear in homogeneous coordinates**, so a single matrix
reproduces the C projection. With camera-space `t = M (p - centre)`,
`w = camera_pos - t.y`, `f = camera_pos - screen_pos`, and the viewport offsets
`ox = width * (-xmin) / (xmax - xmin)`, `oy = height * ymax / (ymax - ymin)`:

```
pixel x = f * t.x / (xc * w) + ox
pixel y = -f * t.z / (yc * w) + oy

clip.x = (2 / width)  * (f * t.x / xc + ox * w) - w
clip.y = w - (2 / height) * (-f * t.z / yc + oy * w)
clip.z = near_w          (a constant)
clip.w = w
```

Then `z_ndc = near_w / w`: 1 on the near plane, falling towards 0 far away,
in the same order as the C depth `1/w`. A point is clipped exactly when
`z > w`, that is when `w < near_w`, which is the C near-plane test. No far
plane is needed.

**Pixel centres match.** The C rasterizer samples at `x + 0.5, y + 0.5`, as
GPUs do. It accepts pixels lying exactly on an edge for both triangles, where
GPUs apply a top-left rule, so shared edges can differ by a pixel; the image
tolerance absorbs that.

**Lines on surfaces.** The C segment test is a strict `q >` with no bias, and
the iso-curves drawn on the variant-1 surface rely on that exact ordering. The
GPU depth path will order them differently. Apply a small depth offset to line
vertices in the vertex shader (pipeline depth bias may not apply to line
topologies, notably on WebGPU), and tune it on the variant-1 golden.

## Steps

Each step ends with something testable. G1 belongs in Phase 2 whatever is
decided; the rest starts only after G0 says yes.

- [ ] **G0. Decision record** (`docs/decisions/NNNN-gpu-backend.md`). Frame times
  from step 4.8 and after CPU optimisation, at 800x700 and 4K; target platforms
  (desktop, web); budget for build time and binary size, measured with and
  without the `gpu` feature. Decide yes or no.
- [ ] **G1. Backend seam** (in Phase 2). The draw list and cached meshes from
  "Do now" above, plus a small `Backend` trait implemented by the CPU renderer:
  given the meshes, the draw list and the camera, produce a frame in a target.
  *Exit:* the CPU renderer goes through the trait with no change to the goldens.
- [ ] **G2. `dgraphx-gpu` crate, headless.** Behind the `gpu` feature: create a
  `wgpu` device without a window, render to an offscreen texture, read it back
  into a `Canvas`. CI: Linux installs Mesa's software Vulkan driver (lavapipe,
  package `mesa-vulkan-drivers`) and requests the fallback adapter; Windows can
  use WARP. GPU tests must fail, not skip, in CI when no adapter is found.
  *Exit:* a cleared frame round-trips on CI.
- [ ] **G3. Triangles.** Mesh upload per epoch, camera uniform, the projection
  matrix above, reversed-Z depth, the palette texture, Phong, flat and height
  shaders in WGSL. *Exit:* GPU images of the Phase 2 test meshes match the CPU
  images within tolerance.
- [ ] **G4. Lines and overlays.** Segments, axes, floor grid, floor contours and
  surface iso-curves with the depth offset; text and 2D overlays.
  *Exit:* every 3D variant matches its CPU image within tolerance.
- [ ] **G5. In the app.** `--renderer auto|cpu|gpu` with fallback; present
  through a `wgpu` surface instead of `softbuffer` (one presenter per window,
  so switching renderers recreates the surface); resize and scale factor; vsync
  against the 30 fps cap; keep coarse tessellation during interaction.
  *Exit:* the keyboard, mouse and behaviour rows of the parity checklist pass
  with `--renderer gpu`.
- [ ] **G6. Performance check.** Frame times per variant, CPU and GPU, at
  800x700 and 4K. Camera-only frames must upload nothing but the uniform;
  measure upload cost on epoch changes (expression edits, grid size).
  *Exit:* the gain G0 asked for, or remove the backend.
- [ ] **G7. Web (optional).** WebGPU, with WebGL2 as a fallback within its
  downlevel limits; check shaders and texture formats against those limits.
  On the web, the GPU path drops the need for wasm threads in the rasterizer.

## Costs and risks

- **Dependency footprint.** `wgpu` (with `naga` and the platform backends) is
  far larger than the rest of the project put together: longer builds, a larger
  binary. This is why it is opt-in and off by default.
- **Two renderers to maintain.** Mitigated by the shared draw list, one golden
  suite, and the rule that the CPU renderer is the reference.
- **CI has no GPU.** Software adapters (lavapipe, WARP) test correctness, not
  speed; benchmarks need real hardware, run by hand.
- **Driver differences.** Line rasterization and edge rules vary by driver;
  the tolerance covers small differences, and masks cover text.
- **Start-up time.** Device creation can take noticeably longer than opening a
  software window. `auto` could show the first frame on the CPU and switch once
  the device is ready, at the cost of the surface switch in G5.

## Alternatives

- **Faster CPU rendering.** Try first; it keeps the project's character and
  costs no dependencies.
- **GPU only to present.** Upload the CPU frame as a texture each frame and draw
  one full-screen quad. Gets cheap scaling to HiDPI and vsync, nothing else;
  worth it only if presenting, not rasterizing, is the bottleneck.
- **Compute-shader rasterizer.** Port the banded rasterizer to compute shaders
  for output closest to the CPU path. The most work of all options, for little
  gain over G3 and G4; not recommended.
