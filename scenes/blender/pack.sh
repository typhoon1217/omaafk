#!/bin/sh
# Packs the aquarium pictures (tank.py, fish.py, cut.py; their sources are in CREDITS.md) into src/wl/aquarium/ (needs ImageMagick with WebP):
#   scenes/blender/pack.sh TANK_DIR FISH_PNG FIN_PNG
set -eu
tank=$1 fish=$2 fin=$3
out=$(dirname "$0")/../../src/wl/aquarium
mkdir -p "$out"
for i in winter spring summer autumn; do
  magick "$tank/$i.png" -quality 86 -define webp:method=6 -define webp:exact=true "$out/$i.webp"
done
magick "$tank/things.png" -quality 88 -define webp:method=6 "$out/things.webp"
magick "$fish" -resize 1536x1152 -quality 93 -define webp:method=6 "$out/betta.webp"
magick "$fin" -resize 768x576 -quality 90 -define webp:method=6 "$out/fin.webp"
ls -l "$out"
