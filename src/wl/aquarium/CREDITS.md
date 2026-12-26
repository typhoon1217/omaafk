# Aquarium pictures

The betta, the plants, the driftwood and the empty tank were generated with Google Gemini's image
model (Nano Banana), each on a plain blue backdrop, then cut out, and arranged in depth. The
betta is laid on a mesh that the program bends as it swims. They are not photographs of a real
tank, but the betta is modelled on one the author kept: black in front, silvered with age toward
the tail.

- `betta.webp`: the betta, without its breast fins
- `fin.webp`: a breast fin
- `layer_0.webp` .. `layer_7.webp`: the plants, back to front
- `water.webp`: the empty tank
- `aux.webp`: where the driftwood's leaves are, for the shader

How they were made: `scenes/blender/cut.py`, `fish.py`, `tank.py`, then `pack.sh`.
