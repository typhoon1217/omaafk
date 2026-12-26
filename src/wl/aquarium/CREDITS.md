# Aquarium pictures

The betta, the plants, the driftwood and the empty tank were generated with Google Gemini's image
model (Nano Banana), each on a plain blue backdrop, then cut out, arranged in depth and, for the
betta, animated on a mesh in Blender. They are not photographs of a real tank.

- `betta.webp`: the betta's clips, 8 frames a row: swim, hover, turn, flare
- `layer_0.webp` .. `layer_7.webp`: the plants, back to front
- `water.webp`: the empty tank
- `aux.webp`: where the driftwood's leaves are, for the shader

How they were made: `scenes/blender/cut.py`, `tank.py`, `betta.py`, then `pack.sh`.
