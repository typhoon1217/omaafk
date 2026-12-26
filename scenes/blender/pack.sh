#!/bin/sh
# Packs the aquarium pictures (tank.py, betta.py) into src/wl/aquarium/ (needs ImageMagick with WebP):
#   scenes/blender/pack.sh TANK_DIR BETTA_DIR
set -eu
tank=$1 betta=$2
out=$(dirname "$0")/../../src/wl/aquarium
mkdir -p "$out"
for i in 0 1 2 3 4 5 6 7; do
  magick "$tank/layer_$i.png" -quality 86 -define webp:method=6 "$out/layer_$i.webp"
done
magick "$tank/water.png" -alpha off -quality 88 -define webp:method=6 "$out/water.webp"
magick "$tank/aux.png" -alpha off -quality 90 -define webp:method=6 "$out/aux.webp"
# betta.rs counts on this order: swim 0-15, hover 16-31, turn 32-55, flare 56-67
cd "$betta"
magick montage swim_*.png hover_*.png turn_*.png flare_*.png -tile 8x -geometry +0+0 -background none PNG32:atlas.png
cd - >/dev/null
magick "$betta/atlas.png" -quality 86 -define webp:method=6 "$out/betta.webp"
rm "$betta/atlas.png"
ls -l "$out"
