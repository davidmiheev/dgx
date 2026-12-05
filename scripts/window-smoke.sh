#!/usr/bin/env bash
# window-smoke.sh [path/to/dgraphx]: drive the real window on an X server and
# compare what it shows with `dgraphx --dump`, pixel for pixel.
#
#   xvfb-run -a -s "-screen 0 1280x1024x24" scripts/window-smoke.sh target/debug/dgraphx
#
# Checks, in order:
#   1. it starts on the title screen, exactly the dumped one (800x700), and
#      `1` shows exactly the dumped variant 1;
#   2. resized to 640x480, it shows exactly the dump at that size;
#   3. keys reach the app: `2` shows variant 2 (the tube), `3` variant 3 (the
#      parametric surface), `4` variant 4 (the polyhedron of `--data`), `4`
#      with the file made bad the title screen with the error under the help,
#      also on stderr, `5` the exact solution on the solver grid, `6`
#      Seidel-Gauss's (all but the line with the time the solve took, which
#      differs from run to run), and `1` variant 1;
#   4. the keymap: after a sequence of keys (rotation, colour mode, toggles,
#      distances), the window shows exactly `--dump --keys` with the same keys;
#   5. the mouse, each against `--dump --script` with the same drags: a
#      left-drag turns the view as a turntable;
#   6. after `t`, a left-drag turns it as a trackball (the dumps of the two
#      modes differ);
#   7. a right-drag and wheel clicks change the camera distance;
#   8. frame pacing, from the frames `DGRAPHX_TRACE` logs: a flood of wheel
#      clicks gets fewer frames than clicks, at least 33 ms apart, coarse, and
#      then a full frame 40 ms after the last coarse one; the window ends up
#      showing exactly the dump;
#   9. after `R`, the same flood gets full frames only;
#  10. the expression editor: `i`, clearing the field and typing an
#      expression with a parenthesis missing shows the error marked and the
#      surface unchanged; adding it shows the new surface (the keys typed, `s`
#      and `c` among them, act on nothing else);
#  11. 2D mode: `Ctrl` and `1` show the interpolation, with the grid lines
#      (`x`) and the node marks (`Enter`); zoomed out (`v`), `4` shows the
#      curve and `5` the boundary value problem; a left-drag pans;
#  12. idle, it uses no CPU;
#  13. `q` quits with status 0;
#  14. at scale factor 2, a 400x350 window is 800x700 pixels and shows exactly
#      `--dump --size 400x350 --scale 2`: the title screen, then variant 1;
#  15. and a drag there turns the view by its logical pixels; and 2D mode
#      draws at that scale too;
#  16. the start-up flags: `--2d --variant 1 --nodes 10 --spacing chebyshev`
#      dumps exactly what `--keys "Control_L 1 9 n n n n"` does, and the
#      window started with them shows it; `Ctrl` twice and `1` keep the node
#      count and reset the spacing, as `--2d --variant 1 --nodes 10` dumps;
#      `--set u=...` dumps what the editor gives for the same text, and the
#      window started with it shows it; a config file in the config
#      directory, standing for the flags above, dumps and shows the same as
#      they do (the script's own directory: a developer's file plays no part);
#      nodes given by hand, `--nodes-at 0` and `n n`, dump the five evenly
#      spaced nodes, and the window started on another segment shows what
#      `--segment` dumps;
#  17. `e` saves the frame to the next numbered file in the window's working
#      directory, exactly the dump, and says so on stderr and in a bar at the
#      bottom; the next `e` takes the bar away before saving the next file,
#      again exactly the dump; any key takes the bar away; at scale factor 2,
#      the file has the window's 800x700 pixels, as `--dump --scale 2`;
#  18. without a display it exits with status 1 and says why;
#  19. so it does without libxkbcommon-x11 (winit panics; the app reports it).
# Needs xdotool and ImageMagick (import, compare), and libxkbcommon-x11 for
# winit. Keys and the mouse go through XTEST (keys to the focused window):
# winit ignores the synthetic events of `xdotool key --window`.
set -uo pipefail
bin=$(realpath "${1:-target/debug/dgraphx}") || exit 1
tmp=$(mktemp -d)
# Where the windows that save frames run (physical, as getcwd gives it).
shots="$(cd "$tmp" && pwd -P)/shots"
mkdir "$shots"
# A config directory of the script's own, empty but for one check.
export XDG_CONFIG_HOME="$tmp/config"
config="$XDG_CONFIG_HOME/dgraphx/config.toml"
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

# start_in <dir> <args...>: start, in <dir> as the working directory.
start_in() {
    local dir=$1
    shift
    pushd "$dir" > /dev/null || exit 1
    start "$@"
    popd > /dev/null || exit 1
}

# shows <name> <expected.png> [<x0,y0 x1,y1>]: wait up to 20 s for the window
# to show exactly the expected image (debug builds render slowly), but for
# the rectangle given, if any, blacked out in both.
shows() {
    local name=$1 expected=$2 mask=${3:-} diff=
    if [ -n "$mask" ]; then
        convert "$expected" -fill black -draw "rectangle $mask" "$tmp/expected.png"
        expected=$tmp/expected.png
    fi
    for _ in $(seq 1 40); do
        import -window "$wid" "$tmp/shot.png" 2> /dev/null &&
            { [ -z "$mask" ] || convert "$tmp/shot.png" -fill black -draw "rectangle $mask" "$tmp/shot.png"; } &&
            diff=$(compare -metric AE "$tmp/shot.png" "$expected" null: 2>&1) &&
            { pass "$name"; return; }
        sleep 0.5
    done
    fail "$name: window differs from the dump ($diff pixels)"
    cp "$tmp/shot.png" "window-smoke-$name.png"
}

# saved <name> <file> <expected.png>: wait up to 20 s for the window to say on
# stderr that it saved <file>, then compare the file with the dump.
saved() {
    local name=$1 file=$2 expected=$3
    for _ in $(seq 1 40); do
        grep -qF "dgraphx: saved $file" "$tmp/log" && break
        sleep 0.5
    done
    if grep -qF "dgraphx: saved $file" "$tmp/log"; then
        same "$name" "$expected" "$file"
    else
        fail "$name: no \"saved $file\" on stderr"
        sed 's/^/  /' "$tmp/log"
    fi
}

# bar <name> <expected.png> <x0,y0 x1,y1>: wait up to 20 s for the window to
# show the expected image but in the rectangle, the bar, where it differs.
bar() {
    local name=$1 expected=$2 mask=$3
    for _ in $(seq 1 40); do
        if import -window "$wid" "$tmp/shot.png" 2> /dev/null &&
            ! compare -metric AE "$tmp/shot.png" "$expected" null: > /dev/null 2>&1; then
            shows "$name" "$expected" "$mask"
            return
        fi
        sleep 0.5
    done
    fail "$name: no bar"
}

# key <keysym>...: press keys in the window, one at a time.
key() {
    xdotool windowfocus --sync "$wid" 2> /dev/null
    xdotool key --delay 20 "$@"
}

# drag <button> <x> <y> <dx> <dy>: press at (x, y) in the window (physical
# pixels), move by (dx, dy) in one motion, release.
drag() {
    xdotool mousemove --window "$wid" --sync "$2" "$3"
    xdotool mousedown "$1"
    xdotool mousemove --window "$wid" --sync $(($2 + $4)) $(($3 + $5))
    xdotool mouseup "$1"
}

dump() {
    local out=$1
    shift
    "$bin" --dump "$out" "$@" || { echo "dump failed: $*"; exit 1; }
}

# flood <button>: 20 quick clicks of wheel button 4 (up) or 5 (down): 40
# wheel events, as winit counts XTEST's clicks (see the distance check).
flood() {
    xdotool mousemove --window "$wid" --sync 300 200
    xdotool click --repeat 20 --delay 1 "$1"
}

# paced <name> <line> <coarse|full>: the frames the trace logged after <line>,
# for a flood, were paced: fewer than 20, at least 33 ms apart, coarse during
# the flood or full throughout, and the last one full, at least 40 ms after a
# coarse frame before it ended.
paced() {
    local name=$1 from=$2 want=$3 verdict
    verdict=$(tail -n +"$((from + 1))" "$tmp/log" | awk -v want="$want" '
        $1 == "frame" { n++; start[n] = $2; q[n] = $3; end[n] = $2 + $4 }
        END {
            if (n == 0) { print "no frames"; exit }
            if (n >= 20) { print n " frames for 20 clicks"; exit }
            for (i = 2; i <= n; i++)
                if (start[i] - start[i - 1] < 32.5) { print "frames " start[i] - start[i - 1] " ms apart"; exit }
            if (q[n] != "full") { print "left coarse"; exit }
            if (n > 1 && q[n - 1] == "coarse" && start[n] - end[n - 1] < 39.5) {
                print "the full frame came " start[n] - end[n - 1] " ms after the coarse one"; exit
            }
            for (i = 1; i <= n; i++) if (q[i] == "coarse") c++
            if (want == "coarse" && c == 0) { print "no coarse frame"; exit }
            if (want == "full" && c > 0) { print c " coarse frames"; exit }
            print "ok " n " frames for 20 clicks, " c + 0 " coarse"
        }')
    case $verdict in
        ok*) pass "$name: ${verdict#ok }" ;;
        *) fail "$name: $verdict"; sed 's/^/  /' "$tmp/log" | tail -n +"$((from + 1))" ;;
    esac
}

# distinct <name> <a.png> <b.png>: the two dumps differ, so a check telling
# them apart means something.
distinct() {
    if compare -metric AE "$2" "$3" null: > /dev/null 2>&1; then
        fail "$1: the dumps are the same"
    fi
}

# same <name> <a.png> <b.png>: the two dumps are the same, pixel for pixel.
same() {
    local diff
    if diff=$(compare -metric AE "$2" "$3" null: 2>&1); then
        pass "$1"
    else
        fail "$1: the dumps differ ($diff pixels)"
    fi
}

dump "$tmp/title.png"
dump "$tmp/title-hidpi.png" --size 400x350 --scale 2
dump "$tmp/v1.png" --variant 1
dump "$tmp/v1-small.png" --variant 1 --size 640x480
dump "$tmp/v2-small.png" --variant 2 --size 640x480
dump "$tmp/v3-small.png" --variant 3 --size 640x480
# The polyhedron's file, and the same file made bad: the notice names it.
data="$tmp/data.txt"
printf '1\n3  0 0 0  1 0 0  0 1 x\n' > "$data"
dump "$tmp/bad-data-small.png" --variant 4 --size 640x480 --data "$data" 2> /dev/null
cp tests/golden/data.txt "$data"
dump "$tmp/v4-small.png" --variant 4 --size 640x480 --data "$data"
dump "$tmp/v5-small.png" --variant 5 --size 640x480
dump "$tmp/v6-small.png" --variant 6 --size 640x480
# The solver's time: baseline 80, from x = 20.
time_line="20,68 639,83"
dump "$tmp/v1-hidpi.png" --variant 1 --size 400x350 --scale 2
# Shift (L, plus) and Ctrl included; the second Control_L returns to 3D, and
# `1` places the camera again, before the rest.
keys="c Control_L Control_L 1 x Right Right y Left Left Left Return P G L f Up Up s Down plus Tab"
dump "$tmp/v1-keys.png" --variant 1 --size 640x480 --keys "$keys"
# The mouse, after the keys.
echo "drag 1 300 200 60 -24 1" > "$tmp/turn.txt"
echo "drag 1 300 200 -40 30 1" > "$tmp/turn-again.txt"
printf 'key t\n%s\n' "$(cat "$tmp/turn-again.txt")" > "$tmp/trackball.txt"
# One xdotool click is two wheel clicks: see the check.
printf 'drag 3 300 200 0 25 1\nscroll up 2\n' > "$tmp/distance.txt"
mouse=(--variant 1 --size 640x480 --keys "$keys" --script "$tmp/turn.txt")
dump "$tmp/turn.png" "${mouse[@]}"
dump "$tmp/turntable.png" "${mouse[@]}" --script "$tmp/turn-again.txt"
mouse+=(--script "$tmp/trackball.txt")
dump "$tmp/trackball.png" "${mouse[@]}"
dump "$tmp/distance.png" "${mouse[@]}" --script "$tmp/distance.txt"
mouse+=(--script "$tmp/distance.txt")
echo "scroll down 40" > "$tmp/flood.txt"
dump "$tmp/flood.png" "${mouse[@]}" --script "$tmp/flood.txt"
distinct drag "$tmp/v1-keys.png" "$tmp/turn.png"
distinct trackball "$tmp/turntable.png" "$tmp/trackball.png"
distinct distance "$tmp/trackball.png" "$tmp/distance.png"
distinct flood "$tmp/distance.png" "$tmp/flood.png"
# The editor, where the flood back up ends: replace u, first without the
# closing parenthesis.
printf 'key i\nkey BackSpace 60\ntype sin(x)*cos(y\nkey Return\n' > "$tmp/edit.txt"
dump "$tmp/edit-error.png" "${mouse[@]}" --script "$tmp/edit.txt"
printf 'type )\nkey Return\n' > "$tmp/edit-fix.txt"
dump "$tmp/edit-fixed.png" "${mouse[@]}" --script "$tmp/edit.txt" --script "$tmp/edit-fix.txt"
distinct editor "$tmp/distance.png" "$tmp/edit-error.png"
distinct "editor fixed" "$tmp/edit-error.png" "$tmp/edit-fixed.png"
# --set gives the expression the editor does, before the keys.
dump "$tmp/set.png" "${mouse[@]}" --set "u=sin(x)*cos(y)"
same "set flag as the editor" "$tmp/edit-fixed.png" "$tmp/set.png"
set_flags=(--size 640x480 --variant 1 --set "u=sin(x)*cos(y)")
dump "$tmp/set-small.png" "${set_flags[@]}"
distinct "set flag" "$tmp/v1-small.png" "$tmp/set-small.png"
# Nodes given by hand: 0 between the ends, then two more, are 5 evenly.
dump "$tmp/given.png" --size 640x480 --2d --variant 1 --nodes-at 0 --keys "n n"
dump "$tmp/five.png" --size 640x480 --2d --variant 1 --nodes 5
same "nodes given by hand" "$tmp/five.png" "$tmp/given.png"
segment=(--size 640x480 --2d --variant 1 --segment 0,10 --nodes-at 1,2,6)
dump "$tmp/segment.png" "${segment[@]}"
distinct segment "$tmp/five.png" "$tmp/segment.png"
# 2D mode, where the editor leaves off: nine zooms out take the grid to its
# next level, a step a frame in the window, one an event in the dump (the
# same level either way); `Tab` above picked the second equation.
plane=("${mouse[@]}" --script "$tmp/edit.txt" --script "$tmp/edit-fix.txt")
plane+=(--keys "Control_L 1 x Return")
dump "$tmp/2d-1.png" "${plane[@]}"
plane+=(--keys "v v v v v v v v v 4")
dump "$tmp/2d-4.png" "${plane[@]}"
plane+=(--keys "5")
dump "$tmp/2d-5.png" "${plane[@]}"
dump "$tmp/2d-5-pan.png" "${plane[@]}" --script "$tmp/turn.txt"
distinct 2d "$tmp/edit-fixed.png" "$tmp/2d-1.png"
distinct 2d-4 "$tmp/2d-1.png" "$tmp/2d-4.png"
distinct 2d-5 "$tmp/2d-4.png" "$tmp/2d-5.png"
distinct 2d-pan "$tmp/2d-5.png" "$tmp/2d-5-pan.png"
# At scale 2: logical (100, 100) is physical (200, 200).
echo "drag 1 100 100 60 -24 1" > "$tmp/turn-hidpi.txt"
dump "$tmp/turn-hidpi.png" --variant 1 --size 400x350 --scale 2 --script "$tmp/turn-hidpi.txt"
dump "$tmp/2d-hidpi.png" --size 400x350 --scale 2 --keys "Control_L 1 x Return"
# The start-up flags start where keys lead: 6 nodes at first, 4 more.
flags=(--size 640x480 --2d --variant 1 --nodes 10 --spacing chebyshev)
dump "$tmp/flags.png" "${flags[@]}"
dump "$tmp/flags-keys.png" --size 640x480 --keys "Control_L 1 9 n n n n"
dump "$tmp/flags-ctrl.png" --size 640x480 --2d --variant 1 --nodes 10
same "flags as keys" "$tmp/flags.png" "$tmp/flags-keys.png"
distinct "flags spacing" "$tmp/flags.png" "$tmp/flags-ctrl.png"

distinct title "$tmp/title.png" "$tmp/v1.png"
distinct key-2 "$tmp/v1-small.png" "$tmp/v2-small.png"
distinct key-3 "$tmp/v2-small.png" "$tmp/v3-small.png"
distinct key-4 "$tmp/v3-small.png" "$tmp/v4-small.png"
dump "$tmp/title-small.png" --size 640x480
distinct "bad data" "$tmp/title-small.png" "$tmp/bad-data-small.png"
distinct key-5 "$tmp/v4-small.png" "$tmp/v5-small.png"
distinct key-6 "$tmp/v5-small.png" "$tmp/v6-small.png"

DGRAPHX_TRACE=1 start --data "$data"
shows title "$tmp/title.png"
key 1
shows variant-1 "$tmp/v1.png"
xdotool windowsize "$wid" 640 480
shows resized "$tmp/v1-small.png"
key 2
shows key-2 "$tmp/v2-small.png"
key 3
shows key-3 "$tmp/v3-small.png"
key 4
shows key-4 "$tmp/v4-small.png"
printf '1\n3  0 0 0  1 0 0  0 1 x\n' > "$data"
key 4
shows "bad data" "$tmp/bad-data-small.png"
if grep -q "^dgraphx: bad $data: line 2: expected z of vertex 3 of face 1" "$tmp/log"; then
    pass "bad data on stderr"
else
    fail "bad data on stderr"
fi
key 5
shows key-5 "$tmp/v5-small.png"
key 6
shows key-6 "$tmp/v6-small.png" "$time_line"
key 1
shows key-1 "$tmp/v1-small.png"
# shellcheck disable=SC2086 # one word per key
key $keys
shows keymap "$tmp/v1-keys.png"
drag 1 300 200 60 -24
shows drag "$tmp/turn.png"
key t
drag 1 300 200 -40 30
shows trackball "$tmp/trackball.png"
drag 3 300 200 0 25
# winit 0.30 makes a wheel event of both the press and the release of wheel
# button 4 when the device has no smooth-scroll valuators, as XTEST has not;
# wheels that have them (libinput) give one event a click.
xdotool click 4
shows distance "$tmp/distance.png"
# The camera distance moves by 0.5 a click, exactly, so the flood back up
# after `R` ends where the distance check did.
lines=$(wc -l < "$tmp/log")
flood 5
shows flood "$tmp/flood.png"
paced pacing "$lines" coarse
key R
sleep 0.5
lines=$(wc -l < "$tmp/log")
flood 4
shows flood-back "$tmp/distance.png"
paced "pacing after R" "$lines" full
key i
xdotool key --delay 5 --repeat 60 BackSpace
xdotool type --delay 20 'sin(x)*cos(y'
key Return
shows editor-error "$tmp/edit-error.png"
xdotool type --delay 20 ')'
key Return
shows editor "$tmp/edit-fixed.png"
key Control_L 1 x Return
shows 2d-1 "$tmp/2d-1.png"
key v v v v v v v v v 4
shows 2d-4 "$tmp/2d-4.png"
key 5
shows 2d-5 "$tmp/2d-5.png"
drag 1 300 200 60 -24
shows 2d-pan "$tmp/2d-5-pan.png"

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

WINIT_X11_SCALE_FACTOR=2 start_in "$shots" --size 400x350
shows title-scale-2 "$tmp/title-hidpi.png"
key 1
shows scale-2 "$tmp/v1-hidpi.png"
key e
saved "e at scale 2" "$shots/dgraphx-0001.png" "$tmp/v1-hidpi.png"
drag 1 200 200 120 -48
shows drag-scale-2 "$tmp/turn-hidpi.png"
key Control_L 1 x Return
shows 2d-scale-2 "$tmp/2d-hidpi.png"
key q
wait "$pid"
pid=

start "${flags[@]}"
shows flags "$tmp/flags.png"
key Control_L Control_L 1
shows "flags after Ctrl" "$tmp/flags-ctrl.png"
key q
wait "$pid"
pid=

start "${set_flags[@]}"
shows "set flag" "$tmp/set-small.png"
key q
wait "$pid"
pid=

start "${segment[@]}"
shows segment "$tmp/segment.png"
key q
wait "$pid"
pid=

# The config file, standing for the start-up flags above.
mkdir -p "$(dirname "$config")"
printf 'size = "640x480"\n2d = true\nvariant = 1\nnodes = 10\nspacing = "chebyshev"\n' > "$config"
dump "$tmp/config.png"
same "config file" "$tmp/flags.png" "$tmp/config.png"
start
shows "config file" "$tmp/flags.png"
key q
wait "$pid"
pid=
rm "$config"

# Saving frames, after the one at scale 2 above: the bar is one line, 21
# pixels high.
save_flags=(--size 640x480 --variant 1 --keys "Right Right")
dump "$tmp/save.png" "${save_flags[@]}"
start_in "$shots" "${save_flags[@]}"
shows "before saving" "$tmp/save.png"
key e
saved "e saves the frame" "$shots/dgraphx-0002.png" "$tmp/save.png"
bar "the bar says where" "$tmp/save.png" "0,459 639,479"
key e
saved "the bar is not saved" "$shots/dgraphx-0003.png" "$tmp/save.png"
key k
shows "a key takes the bar away" "$tmp/save.png"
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
