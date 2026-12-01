# Window prototypes

The evidence for [decision 0002](../../docs/decisions/0002-window-library.md).
This crate is standalone, not a workspace member.

Both binaries do the same work:
- they render DGraphX's default surface (80,000 lit triangles) with `dgx-render`;
- they handle resize, the display scale, the arrow keys, left-drag, the wheel, and `q`/Esc;
- they log what they receive.

```sh
cargo build --release --features winit  --bin winit-softbuffer
cargo build --release --features minifb --bin minifb
target/release/winit-softbuffer --frames 100   # time render and present, then exit
```

`--features winit` builds winit without Wayland client-side decorations. Add
`winit-csd` or `winit-csd-notitle` to compare their cost.

Under Xvfb:

```sh
Xvfb :99 -screen 0 1920x1600x24 & export DISPLAY=:99
./drive.sh target/release/winit-softbuffer winit
./drive.sh target/release/minifb minifb
WINIT_X11_SCALE_FACTOR=2 target/release/winit-softbuffer --frames 50   # HiDPI
```

`drive.sh` needs `xdotool` and ImageMagick.

On X11, winit needs `libxkbcommon-x11` at run time. Desktop systems have it,
but a minimal container may not (`apt-get install libxkbcommon-x11-0`).
