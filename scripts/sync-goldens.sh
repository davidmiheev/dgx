#!/usr/bin/env bash
# Regenerate tests/golden from a DGraphX checkout.
#
#   scripts/sync-goldens.sh <path-to-DGraphX> [--allow-dirty] [--new-source]
#
# The set is frozen at DGraphX's tag c-final, the commit in tests/golden/SOURCE
# (step 4.9): check that commit out to get the images and rasterizer dumps,
# which are not committed. Another commit is refused unless given --new-source.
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
  echo "usage: $0 <path-to-DGraphX> [--allow-dirty] [--new-source]" >&2
  exit 2
}

[[ $# -ge 1 && $# -le 3 ]] || usage
allow_dirty=0
new_source=0
for flag in "${@:2}"; do
  case $flag in
    --allow-dirty) allow_dirty=1 ;;
    --new-source) new_source=1 ;;
    *) usage ;;
  esac
done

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
pinned=$(cat "$dest/SOURCE" 2>/dev/null || true)
if [[ $commit != "$pinned" && $new_source -eq 0 ]]; then
  echo "error: tests/golden is frozen at DGraphX ${pinned:-?} (c-final), not $commit;" >&2
  echo "  check it out (git -C $src checkout c-final), or pass --new-source to replace the set" >&2
  exit 1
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
