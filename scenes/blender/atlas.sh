#!/bin/sh
# Packs fish.py's frames into src/wl/fish.png: 8 columns, two rows per species (16 frames), 256x128 cells.
#   blender -b -P scenes/blender/fish.py -- /tmp/fish && scenes/blender/atlas.sh /tmp/fish
set -e
dir=${1:-/tmp/fish}
out=$(dirname "$0")/../../src/wl/fish.png
files=$(for k in 0 1 2 3; do for f in $(seq -w 0 15); do printf '%s/%s_%s.png ' "$dir" "$k" "$f"; done; done)
# shellcheck disable=SC2086
magick montage $files -tile 8x -geometry 256x128+0+0 -background none PNG32:"$out"
command -v oxipng >/dev/null && oxipng -q -o 4 --strip safe "$out" || true
echo "$out"
