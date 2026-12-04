#!/usr/bin/env bash
# bench.sh <DGraphX checkout>: frame times of every variant at 800x700, full
# and coarse, of the C version and of dgx, side by side, on this machine.
#
#   scripts/bench.sh ../DGraphX
#
# Builds the C version and runs its `bench-scenes.txt` through its headless
# dump (`bench` lines time frames), under Xvfb as the golden dump runs; then
# replays the same script with dgx's `bench` example in the C checkout (for
# its data.txt). Each time is the median of the frames timed, in ms. C's
# frames include handing the pixels to the X server and waiting for it to
# draw them (XSync); dgx's end when the frame is in memory. 2D frames have no
# coarse quality. Needs make, gcc and libX11's headers, and xvfb-run unless a
# display is set.
set -euo pipefail
c=${1:?usage: scripts/bench.sh <DGraphX checkout>}
c=$(cd "$c" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

make -s -C "$c" > /dev/null
cargo build -q --release --manifest-path "$root/Cargo.toml" -p dgx-app --example bench

xvfb=()
if [ -z "${DISPLAY:-}" ]; then
    xvfb=(xvfb-run -a -s "-screen 0 1280x1024x24")
fi
if ! (cd "$c" && DGRAPHX_DUMP="$tmp/c" DGRAPHX_DUMP_SCENES=bench-scenes.txt \
    "${xvfb[@]}" ./DGraphX > "$tmp/c.log" 2>&1); then
    echo "the C bench failed:"
    tail -5 "$tmp/c.log"
    exit 1
fi
(cd "$c" && "$root/target/release/examples/bench" bench-scenes.txt) > "$tmp/dgx.txt"

echo "# Median frame times in ms, 800x700, $(getconf _NPROCESSORS_ONLN) processors"
awk '
    FNR == 1 { file++ }
    /^#/ { next }
    file == 1 { full[$1] = $3; coarse[$1] = $5; next }
    {
        if (!header++) {
            printf "%-6s %18s %18s\n", "", "full: C   dgx", "coarse: C   dgx"
        }
        printf "%-6s %11.1f %6.1f %11.1f %6.1f\n", $1, full[$1], $3, coarse[$1], $5
    }
' "$tmp/c/bench.txt" "$tmp/dgx.txt"
