<div align="center">

# omaafk

**Ambient AFK scenes for [Omarchy](https://omarchy.org), with your coding agents glowing on top.**

A fireplace, an aurora, an aquarium, a sleepy dog, or a Blender-rendered loop, with live [herdr](https://github.com/herdrdev/herdr) agent status on a glass panel.
It replaces Omarchy's screensaver and **never locks**, so your SSH sessions and agents keep running.

<img src="docs/media/hero.webp" alt="omaafk GPU fireplace with the glass status panel" width="100%">

[![ci](https://github.com/typhoon1217/omaafk/actions/workflows/ci.yml/badge.svg)](https://github.com/typhoon1217/omaafk/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/100%25-Rust-b7410e)
![license](https://img.shields.io/badge/license-MIT-blue)

</div>

> Unofficial community tool, not affiliated with Omarchy or herdr.

## Scenes

<table>
<tr>
<td width="50%"><img src="docs/media/video.webp" alt="Blender fireplace video"><br><b>video</b>: a Blender-rendered fireplace loop (or any video of your own)</td>
<td width="50%"><img src="docs/media/aurora.webp" alt="GPU aurora"><br><b>gpu · aurora</b>: real-time shader, about 8% iGPU</td>
</tr>
<tr>
<td><img src="docs/media/aquarium.webp" alt="ASCII aquarium"><br><b>ascii · aquarium</b>: one fish per agent</td>
<td><img src="docs/media/pet.webp" alt="ASCII dog"><br><b>ascii · pet</b>: the dog barks when an agent is blocked</td>
</tr>
<tr>
<td><img src="docs/media/ascii-fire.webp" alt="ASCII fireplace"><br><b>ascii · fire</b>: a smooth, low-flicker terminal fireplace</td>
<td><img src="docs/media/panel.png" alt="glass status panel"><br><b>glass panel</b>: clock, AFK time, agents grouped by state</td>
</tr>
</table>

## Agents at a glance

If [herdr](https://github.com/herdrdev/herdr) is installed, omaafk reads `herdr api snapshot` every 5 s and groups your agents by state: **blocked**, **working**, **done**, **idle**. Long rows scroll sideways. The scenes react too:

| | nothing running | agents working | an agent is blocked |
|---|---|---|---|
| fire | calm | burns higher | coals pulse |
| aquarium | six lazy fish | fish dart around | its fish rises and blinks red |
| pet | sleeps (`z Z z`) | chases a ball | barks `WOOF!` |
| aurora | slow drift | faster curtains | red tint |

Without herdr you get the scenes and a clock.

## Install

Needs Rust (1.85+) and Omarchy, i.e. Hyprland with the Lua config. `foot` is needed for ascii scenes and `mpv` for video, and both ship with Omarchy.

```sh
git clone https://github.com/typhoon1217/omaafk && cd omaafk
cargo install --path . --root ~/.local
omaafk install                      # take over Omarchy's screensaver
omaafk fetch                        # optional: download the Blender fireplace video
omarchy-launch-screensaver force    # try it now
```

`omaafk install` writes three things and backs up anything it replaces:

- `~/.local/bin/omarchy-launch-screensaver`, a tiny launcher that takes precedence over Omarchy's in PATH;
- `~/.config/hypr/omaafk.lua` with fullscreen and blur rules, plus one `require` line in `hyprland.lua`;
- `~/.config/omaafk/config.toml`.

`omaafk uninstall` puts everything back. Nothing under `/usr/share/omarchy` is touched.

**Screensaver without the lock.** The idle timeout is Omarchy's own (`idle.screensaver` in `~/.config/omarchy/shell.json`). Set `idle.lock` to `0` to never lock. Any key or mouse movement brings the desktop back, exactly like Omarchy's screensaver.

## Try scenes without installing

```sh
omaafk gpu --scene aurora --demo          # --demo shows fake agents
omaafk ascii --scene aquarium --demo
omaafk video --file ~/Videos/rain.mp4
```

| option | |
|---|---|
| `--scene NAME` | gpu: `fire`, `aurora` · ascii: `fire`, `aquarium`, `pet` |
| `--demo` | fake herdr status, for screenshots |
| `--no-status`, `--no-panel` | hide the agent rows or the whole glass panel |
| `--fps N`, `--scale N` | GPU frame rate and render divisor (default 30 fps at 1/4 resolution) |
| `--seconds N` | exit after N seconds |

## Config

`~/.config/omaafk/config.toml` (`omaafk config` prints the path and current values):

```toml
mode = "gpu"                     # gpu | video | ascii
gpu_scene = "fire"               # fire | aurora
ascii_scene = "fire"             # fire | aquarium | pet
video_file = ""                  # empty = the video from `omaafk fetch`
status = true                    # herdr status
panel_position = "bottom-right"  # bottom-left | top-right | top-left | bottom-center
gpu_fps = 30
gpu_scale = 4
pause_wallpaper = true           # pause Omarchy's animated wallpaper while shown
```

## Light on resources

Measured on a Ryzen 7 5800H laptop (Vega iGPU driving a 1080p panel):

| | GPU busy | CPU | notes |
|---|---|---|---|
| Omarchy desktop with animated wallpaper | 25% | | the baseline omaafk replaces |
| `gpu` scene | 8% | 3% of one core | shader at 1/4 resolution, linear upscale |
| `video` (1080p HEVC) | 11% | 5% (mpv) | hardware decode on the GPU that drives the display |
| `ascii` | | 2% | only changed cells are redrawn |

While a scene is up, the animated wallpaper is paused (`owe pause`) and resumed afterwards, so the screensaver costs **less** than the desktop it covers.

## Make your own video

Any loop that mpv plays works. Use H.264 or HEVC, since older GPUs can't decode AV1 in hardware. The bundled fireplace is made from source in [`scenes/blender`](scenes/blender/fireplace.py) with a Mantaflow fire simulation and Cycles:

```sh
cd scenes/blender
blender -b -P fireplace.py -- build out
blender -b out/fireplace.blend -P fireplace.py -- bake
blender -b out/fireplace.blend -P fireplace.py -- render
../make-loop.sh out/frames fireplace.mp4    # crossfades the seam so it loops forever
```

## How it works

- **Screensaver.** Omarchy's idle service runs `omarchy-launch-screensaver`, which calls `omaafk screensaver`. That takes a single-instance lock, pauses the wallpaper, and starts the scene. The scene process carries Omarchy's screensaver path as an argument, so Omarchy's own `pkill` on wake ends it too.
- **gpu and video modes** use Wayland layer-shell surfaces (smithay-client-toolkit). Shaders are WGSL on wgpu, rendered at a fraction of the resolution. In video mode, mpv plays fullscreen per monitor, and a transparent layer above it catches input.
- **Glass panel.** Drawn on the CPU with tiny-skia and ab_glyph, with Korean and CJK fallback through fontconfig. Hyprland's layer blur does the frosted look, the same way Omarchy's glassy bar does.
- **ascii mode.** A crossterm renderer redraws only changed cells. The fire is a cellular heat field with per-column decay and temporal smoothing, so it flickers gently instead of crackling.

The runtime is all Rust. The only external processes are herdr, mpv and foot. Blender is used only to author the video.

## License

MIT
