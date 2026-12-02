#!/usr/bin/env bash
# window-smoke.sh [path/to/dgraphx]: drive the real window on an X server and
# compare what it shows with `dgraphx --dump`, pixel for pixel.
#
#   xvfb-run -a -s "-screen 0 1280x1024x24" scripts/window-smoke.sh target/debug/dgraphx
#
# Checks, in order:
#   1. `--variant 1` shows exactly the dumped frame (800x700);
#   2. resized to 640x480, it shows exactly the dump at that size;
#   3. keys reach the app: `2` shows variant 2 (blank for now), `1` variant 1;
#   4. the keymap: after a sequence of keys (rotation, colour mode, toggles,
#      distances), the window shows exactly `--dump --keys` with the same keys;
#   5. idle, it uses no CPU;
#   6. `q` quits with status 0;
#   7. at scale factor 2, a 400x350 window is 800x700 pixels and shows exactly
#      `--dump --size 400x350 --scale 2`;
#   8. without a display it exits with status 1 and says why;
#   9. so it does without libxkbcommon-x11 (winit panics; the app reports it).
# Needs xdotool and ImageMagick (import, compare), and libxkbcommon-x11 for
# winit. Keys go through XTEST to the focused window: winit ignores the
# synthetic events of `xdotool key --window`.
set -uo pipefail
bin=${1:-target/debug/dgraphx}
tmp=$(mktemp -d)
pid=
cleanup() {
    [ -n "$pid" ] && kill "$pid" 2>/dev/null
    rm -rf "$tmp"
}
trap cleanup EXIT
failures=0
pass() { echo "ok   $*"; }
fail() { echo "FAIL $*"; failures=$((failures + 1)); }

# start <args...>: run the binary in the background and wait for its window.
start() {
    "$bin" "$@" > "$tmp/log" 2>&1 &
    pid=$!
    wid=
    for _ in $(seq 1 100); do
        wid=$(xdotool search --name '^DGraphX$' 2> /dev/null | head -1)
        [ -n "$wid" ] && return 0
        kill -0 "$pid" 2> /dev/null || break
        sleep 0.1
    done
    echo "no window for: $bin $*"
    sed 's/^/  /' "$tmp/log"
    exit 1
}

# shows <name> <expected.png>: wait up to 20 s for the window to show exactly
# the expected image (debug builds render slowly).
shows() {
    local name=$1 expected=$2 diff=
    for _ in $(seq 1 40); do
        import -window "$wid" "$tmp/shot.png" 2> /dev/null &&
            diff=$(compare -metric AE "$tmp/shot.png" "$expected" null: 2>&1) &&
            { pass "$name"; return; }
        sleep 0.5
    done
    fail "$name: window differs from the dump ($diff pixels)"
    cp "$tmp/shot.png" "window-smoke-$name.png"
}

# key <keysym>...: press keys in the window, one at a time.
key() {
    xdotool windowfocus --sync "$wid" 2> /dev/null
    xdotool key --delay 20 "$@"
}

dump() {
    local out=$1
    shift
    "$bin" --dump "$out" "$@" || { echo "dump failed: $*"; exit 1; }
}

dump "$tmp/v1.png" --variant 1
dump "$tmp/v1-small.png" --variant 1 --size 640x480
dump "$tmp/v2-small.png" --variant 2 --size 640x480
dump "$tmp/v1-hidpi.png" --variant 1 --size 400x350 --scale 2
# Shift (L, plus) and Ctrl included; the second Control_L returns to 3D, and
# `1` places the camera again, before the rest.
keys="c Control_L Control_L 1 x Right Right y Left Left Left Return P G L f Up Up s Down plus Tab"
dump "$tmp/v1-keys.png" --variant 1 --size 640x480 --keys "$keys"

start --variant 1
shows variant-1 "$tmp/v1.png"
xdotool windowsize "$wid" 640 480
shows resized "$tmp/v1-small.png"
key 2
shows key-2 "$tmp/v2-small.png"
key 1
shows key-1 "$tmp/v1-small.png"
# shellcheck disable=SC2086 # one word per key
key $keys
shows keymap "$tmp/v1-keys.png"

ticks() { awk '{print $14 + $15}' "/proc/$pid/stat"; }
t0=$(ticks)
sleep 3
t1=$(ticks)
if [ $((t1 - t0)) -le 2 ]; then
    pass "idle: $((t1 - t0)) CPU ticks in 3 s"
else
    fail "idle: $((t1 - t0)) CPU ticks in 3 s"
fi

key q
for _ in $(seq 1 50); do kill -0 "$pid" 2> /dev/null || break; sleep 0.1; done
if kill -0 "$pid" 2> /dev/null; then
    fail "q: still running"
    kill "$pid"
else
    wait "$pid"
    status=$?
    [ "$status" -eq 0 ] && pass "q: exit status 0" || fail "q: exit status $status"
fi
pid=

WINIT_X11_SCALE_FACTOR=2 start --variant 1 --size 400x350
shows scale-2 "$tmp/v1-hidpi.png"
key q
wait "$pid"
pid=

env -u DISPLAY -u WAYLAND_DISPLAY "$bin" --variant 1 > "$tmp/log" 2>&1
status=$?
if [ "$status" -eq 1 ] && grep -q "cannot connect to a display" "$tmp/log"; then
    pass "no display: exit status 1, \"$(head -1 "$tmp/log")\""
else
    fail "no display: exit status $status"
    sed 's/^/  /' "$tmp/log"
fi

# An empty file where the dynamic loader looks first stands for a missing library.
mkdir "$tmp/lib" && : > "$tmp/lib/libxkbcommon-x11.so.0"
LD_LIBRARY_PATH="$tmp/lib" "$bin" --variant 1 > "$tmp/log" 2>&1
status=$?
if [ "$status" -eq 1 ] && grep -q "libxkbcommon-x11" "$tmp/log"; then
    pass "no libxkbcommon-x11: exit status 1, \"$(head -1 "$tmp/log")\""
else
    fail "no libxkbcommon-x11: exit status $status"
    sed 's/^/  /' "$tmp/log"
fi

[ "$failures" -eq 0 ] && echo "all checks passed" || echo "$failures checks failed"
exit "$failures"
