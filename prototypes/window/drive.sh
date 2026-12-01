#!/usr/bin/env bash
# drive.sh <binary> <name> [env...]: run one prototype on $DISPLAY and drive it
# with xdotool (keys through XTEST, drag, wheel, resize), take screenshots
# with ImageMagick, measure idle CPU, quit with q. Writes <name>.* next to
# this script. Needs Xvfb (or any X server), xdotool and ImageMagick.
set -u
bin=$1; name=$2; shift 2
out=$(dirname "$0")/$name
rm -f $out.*.log $out.*.png
env "$@" $bin > $out.log 2>&1 &
pid=$!
for i in $(seq 1 50); do wid=$(xdotool search --name "^dgraphx" 2>/dev/null | head -1); [ -n "$wid" ] && break; sleep 0.2; done
[ -z "${wid:-}" ] && { echo "$name: no window"; kill $pid; exit 1; }
sleep 1.5
import -window root $out.start.png
xdotool windowactivate --sync $wid 2>/dev/null || xdotool windowfocus --sync $wid
xdotool windowfocus --sync $wid 2>/dev/null; sleep 0.3; xdotool key Right; sleep 0.3; xdotool key Right; sleep 0.3
eval $(xdotool getwindowgeometry --shell $wid)
xdotool mousemove --window $wid 400 350 mousedown 1; sleep 0.2
for k in 1 2 3 4 5; do xdotool mousemove --window $wid $((400 + 12*k)) $((350 - 5*k)); sleep 0.1; done
xdotool mouseup 1; sleep 0.3
xdotool click --window $wid 4; sleep 0.2; xdotool click --window $wid 4; sleep 0.5
import -window root $out.input.png
xdotool windowsize $wid 640 480; sleep 1.5
import -window root $out.resized.png
# Idle CPU over 5 s (utime + stime ticks from /proc).
t0=$(awk '{print $14+$15}' /proc/$pid/stat); sleep 5; t1=$(awk '{print $14+$15}' /proc/$pid/stat)
echo "$name: idle CPU over 5 s: $(( (t1 - t0) * 100 / $(getconf CLK_TCK) / 5 ))% of one core (ticks $((t1-t0)))"
xdotool windowfocus --sync $wid 2>/dev/null; xdotool key q; sleep 1
kill -0 $pid 2>/dev/null && { echo "$name: did not quit on q"; kill $pid; }
wait $pid 2>/dev/null
echo "$name log:"; sed 's/^/  /' $out.log | head -30
