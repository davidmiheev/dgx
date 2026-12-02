#!/usr/bin/env bash
# Regenerate tests/golden from a DGraphX checkout.
#
#   scripts/sync-goldens.sh <path-to-DGraphX> [--allow-dirty]
#
# Builds DGraphX, runs its headless dump (DGRAPHX_DUMP) under Xvfb, replaces
# tests/golden/{numeric,images,fb,scenes.txt}, copies the data.txt the dump
# read and records the commit in tests/golden/SOURCE. Needs make, a C compiler, the X11 headers and xvfb-run
# (Debian/Ubuntu: build-essential libx11-dev xvfb xfonts-base).
#
# Images and rasterizer dumps (fb/) are not committed (see .gitignore); run
# this to get them locally.
set -euo pipefail

usage() {
  echo "usage: $0 <path-to-DGraphX> [--allow-dirty]" >&2
  exit 2
}

[[ $# -ge 1 && $# -le 2 ]] || usage
allow_dirty=0
if [[ $# -eq 2 ]]; then
  [[ $2 == --allow-dirty ]] || usage
  allow_dirty=1
fi

src=$(cd "$1" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
dest="$root/tests/golden"

command -v xvfb-run >/dev/null || { echo "error: xvfb-run not found (install xvfb)" >&2; exit 1; }
[[ -f "$src/dump-scenes.txt" ]] || { echo "error: $src has no dump-scenes.txt; is it a DGraphX checkout with the headless dump?" >&2; exit 1; }

commit=$(git -C "$src" rev-parse HEAD)
if ! git -C "$src" diff --quiet HEAD --; then
  if [[ $allow_dirty -eq 0 ]]; then
    echo "error: $src has uncommitted changes; commit them or pass --allow-dirty" >&2
    exit 1
  fi
  commit="$commit-dirty"
fi

make -C "$src" >/dev/null

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Run from the checkout: the dump reads dump-scenes.txt and data.txt from there.
(cd "$src" && xvfb-run -a -s "-screen 0 1024x768x24" env DGRAPHX_DUMP="$tmp/out" ./DGraphX)

rm -rf "$dest/numeric" "$dest/images" "$dest/fb" "$dest/scenes.txt" "$dest/data.txt"
mkdir -p "$dest"
cp -R "$tmp/out/numeric" "$tmp/out/images" "$tmp/out/fb" "$tmp/out/scenes.txt" "$dest/"
# The polyhedron of 3D variant 4: the port reads it for the same scenes.
cp "$src/data.txt" "$dest/data.txt"
echo "$commit" > "$dest/SOURCE"
echo "tests/golden updated from DGraphX $commit"
