<div align="center">

# omaafk

**Ambient AFK scenes for [Omarchy](https://omarchy.org), with your coding agents glowing on top.**

A fireplace, an aquarium, a mountain stream, an aurora, a sleepy dog, or a Blender-rendered loop, with live [herdr](https://github.com/herdrdev/herdr) agent status in widgets that wear your Omarchy theme.
It replaces Omarchy's screensaver and **never locks**, so your SSH sessions and agents keep running.

<img src="docs/media/hero.webp" alt="omaafk GPU fireplace with clock and agent widgets" width="100%">

[![ci](https://github.com/typhoon1217/omaafk/actions/workflows/ci.yml/badge.svg)](https://github.com/typhoon1217/omaafk/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/100%25-Rust-b7410e)
![license](https://img.shields.io/badge/license-MIT-blue)

</div>

> Unofficial community tool, not affiliated with Omarchy or herdr.

## Scenes

<table>
<tr>
<td width="50%"><img src="docs/media/gpu-aquarium.webp" alt="GPU aquarium"><br><b>gpu · aquarium</b>: one betta in a planted tank; it patrols while agents work, builds a bubble nest, and flares at the glass when one is blocked</td>
<td width="50%"><img src="docs/media/valley.webp" alt="GPU mountain stream"><br><b>gpu · valley</b>: a forest stream from above, one leaf per agent riding the current; a blocked one is pinned on a rock</td>
</tr>
<tr>
<td width="50%"><img src="docs/media/video.webp" alt="Blender fireplace video"><br><b>video</b>: a Blender-rendered fireplace loop (or any video of your own)</td>
<td width="50%"><img src="docs/media/aurora.webp" alt="GPU aurora"><br><b>gpu · aurora</b>: curtains of light over a snowy fjord, with the Plough where it stands in the north</td>
</tr>
<tr>
<td><img src="docs/media/aquarium.webp" alt="ASCII aquarium"><br><b>ascii · aquarium</b>: the terminal version</td>
<td><img src="docs/media/pet.webp" alt="ASCII dog"><br><b>ascii · pet</b>: the dog barks when an agent is blocked</td>
</tr>
<tr>
<td><img src="docs/media/ascii-fire.webp" alt="ASCII fireplace"><br><b>ascii · fire</b>: a smooth, low-flicker terminal fireplace</td>
<td><img src="docs/media/widgets.png" alt="widgets in the Omarchy theme"><br><b>widgets</b>: clock, agents and your own commands, anywhere on screen</td>
</tr>
</table>

## Agents at a glance

If [herdr](https://github.com/herdrdev/herdr) is installed, omaafk reads `herdr-core ls --json` every 5 s, which covers every machine herdr is connected to (older herdr: `herdr api snapshot`). Agents are grouped by state: **blocked** (or error), **working**, **done**, **idle**. Repeated names collapse to `claude·api ×3`, and long rows scroll sideways. The scenes react too:

| | nothing running | agents working | an agent is blocked |
|---|---|---|---|
| fire | calm | burns higher | coals pulse |
| aquarium (gpu) | the betta rests against a leaf, with a swim now and then | it patrols the tank, faster with more agents | it comes to the front and flares |
| valley (gpu) | a few autumn leaves drift | green leaves race down a faster stream | its red leaf is pinned on a rock, trembling |
| aquarium (ascii) | six lazy fish | fish dart around | its fish rises and blinks red |
| pet | sleeps (`z Z z`) | chases a ball | barks `WOOF!` |
| aurora | faint, slow curtains | brighter curtains | it turns red |

Without herdr you get the scenes and a clock.

## Widgets

Widgets are drop-in files: one `~/.config/omaafk/widgets/*.toml` per widget. Add a file to add a widget, delete it (or set `enabled = false`) to remove it. `omaafk widgets init` writes the defaults and `omaafk widgets` lists what is loaded.

| type | shows |
|---|---|
| `clock` | big time, date, how long you have been away |
| `agents` | herdr agents, one row per state |
| `system` | CPU, memory, temperature, battery and disk as bars |
| `worldclock` | other time zones (defaults to the cities of Omarchy's own world clock) |
| `calendar` | this month, today highlighted |
| `media` | what is playing in any MPRIS player; hidden when nothing plays |
| `countdown` | time left until `"18:00"` or `"2027-01-01 00:00"` |
| `text` | fixed text |
| `command` | the output of any program (see below) |
| `owl` | an [OWL](https://github.com/SimonSchubert/omarchy-widgets) widget from Omalauncher's store (see below) |

```toml
# ~/.config/omaafk/widgets/clock.toml
type = "clock"
anchor = "bottom-left"    # top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right
margin = [48, 48]         # [x, y] from the anchored edges
size = 1.25               # type size on top of the theme's base size
style = "card"            # card | bare (text with a shadow, no card)
output = "*"              # or one monitor, e.g. "DP-2"
```

**Any monitor shape.** omaafk places the widgets itself, per monitor, from the monitor's real size (rotation and scaling included). Widgets that share an anchor stack instead of overlapping. A widget that would run into another slides out of the way. A card wider than the monitor gets narrower, and its long rows scroll. If they still do not fit, all widgets on that monitor shrink, down to 60%. Whatever still does not fit is hidden on that monitor only. So a row of cards across the top of a wide monitor turns into a stack on a portrait one. For full control per shape:

```toml
show_on = "landscape"          # any | landscape | portrait
portrait_anchor = "top"        # where it goes on portrait monitors
portrait_margin = [0, 64]
```

**Your own widget, in any language.** A `command` widget runs a program every `interval` seconds and shows what it prints, either plain lines or JSON:

```toml
# ~/.config/omaafk/widgets/builds.toml
type = "command"
anchor = "top-right"
title = "builds"
command = "~/bin/ci-status"   # run with sh
interval = 30
```

```json
{"title": "builds", "lines": [
  {"text": "api passed", "dot": "green"},
  {"text": "web failing", "dot": "red", "tone": "red", "head": "main"},
  {"text": "62%", "head": "coverage", "bar": 0.62, "bar_tone": "green"}
]}
```

Tones are `accent`, `red`, `yellow`, `green`, `blue`, `dim` or `#rrggbb`, and they come from the theme.

**Widgets from the OWL store.** omaafk runs [omarchy-widgets](https://github.com/SimonSchubert/omarchy-widgets), the store of the Omalauncher launcher, with its own OWL interpreter written in Rust: no QML, no JavaScript. Store widgets go in `~/.config/omarchy-widgets`, the same folder the launcher uses, so one install shows in both places.

```sh
omaafk widgets store dev                     # browse; a query filters by name, description, category
omaafk widgets add simonschubert/hacker-news # download, check its SHA-256, add an omaafk widget for it
omaafk widgets preview file.owl out.png      # paint one widget to a PNG
```

```toml
# ~/.config/omaafk/widgets/owl-hacker-news.toml (written by `widgets add`)
type = "owl"
file = "market-simonschubert-hacker-news.owl"   # a name in ~/.config/omarchy-widgets, or a path
anchor = "top-right"
# cells = [4, 3]                                 # tile size in launcher cells (69 dp each)
```

Layout, text, Progress, Ring, Sparkline, Canvas drawing, components, `cmd`/`http`/`stream`/`file`/`clock` sources, `android.system`/`device`/`battery`/`network` (read from Linux), `strings` and `when`/`on`/`every` handlers all work. All 581 store widgets parse and paint in the test suite. A screensaver takes no input, so taps and buttons do nothing. AGSL `Shader` nodes show their fallback colour, and 3D scenes are not drawn. A widget runs the commands it declares (`omaafk widgets add` lists them), so install only widgets you trust.

![OWL store widgets over the valley scene](docs/media/owl-widgets.jpg)

**Themed like Omarchy.** Cards use the same tokens as the Omarchy shell's popups: background and opacity, the border (including the Hyprland active-border gradient), Hyprland's corner rounding, the monospace font and the type scale, all read from `~/.local/state/omarchy/current/theme`. Switch themes with `omarchy theme set` and the widgets follow within two seconds, even mid-screensaver.

## Install

As a pacman package (x86_64, prebuilt, settings window included):

```sh
git clone https://github.com/typhoon1217/omaafk && cd omaafk/packaging/aur
makepkg -si
omaafk install                      # take over Omarchy's screensaver
omaafk fetch                        # optional: download the Blender fireplace video
omarchy-launch-screensaver force    # try it now
```

To update, run `git pull` and `makepkg -si` again. To remove it, run `omaafk uninstall` first, then `sudo pacman -R omaafk-bin`. If you installed with cargo before, delete `~/.local/bin/omaafk` and `~/.local/bin/omaafk-gui` and run `omaafk install` again, or the old copies keep running.

### From source

Needs Rust (1.88+) and Omarchy, i.e. Hyprland with the Lua config. `foot` is needed for ascii scenes and `mpv` for video, and both ship with Omarchy.

```sh
git clone https://github.com/typhoon1217/omaafk && cd omaafk
cargo install --path . --root ~/.local
omaafk install                      # take over Omarchy's screensaver
omaafk fetch                        # optional: download the Blender fireplace video
omarchy-launch-screensaver force    # try it now

cargo install --path gui --root ~/.local    # optional: the settings window
omaafk-gui --add-entry                      # and its place in the app launcher
```

`omaafk install` writes three things and backs up anything it replaces:

- `~/.local/bin/omarchy-launch-screensaver`, a tiny launcher that takes precedence over Omarchy's in PATH;
- `~/.config/hypr/omaafk.lua` with fullscreen and blur rules, plus one `require` line in `hyprland.lua`;
- `~/.config/omaafk/config.toml` and the default widgets in `~/.config/omaafk/widgets/`.

`omaafk uninstall` puts everything back. Nothing under `/usr/share/omarchy` is touched.

**Screensaver without the lock.** The idle timeout is Omarchy's own (`idle.screensaver` in `~/.config/omarchy/shell.json`). Set `idle.lock` to `0` to never lock. Any key or mouse movement brings the desktop back, exactly like Omarchy's screensaver.

## Settings window

<img src="docs/media/gui.webp" alt="omaafk's settings window" width="700">

`omaafk-gui` shows every scene as a picture. Click one to choose it, double-click to start it, or use `←` `→` and `Enter`; `Esc` closes the window. With more than one monitor, tabs above the pictures choose a scene for all of them or for a single one. Below are the season, frame rate, detail, video file, widgets, and whether omaafk starts by itself when you are away. Changes go straight into `config.toml` and keep your comments. It wears the Omarchy theme and speaks English and Korean.

It is written in Rust with [gpui](https://gpui.rs), as a program of its own, so the screensaver stays small. It needs Rust 1.100 or newer.

## Try scenes without installing

```sh
omaafk gpu --scene aurora --demo          # --demo shows fake agents
omaafk ascii --scene aquarium --demo
omaafk video --file ~/Videos/rain.mp4
```

| option | |
|---|---|
| `--scene NAME` | gpu: `fire`, `aurora`, `aquarium`, `valley` · ascii: `fire`, `aquarium`, `pet` |
| `--season NAME` | gpu aquarium: `auto` (by date), `winter`, `spring`, `summer`, `autumn` |
| `--demo` | fake herdr status, for screenshots |
| `--no-status`, `--no-widgets` | hide the agent status or every widget |
| `--fps N`, `--scale N` | GPU frame rate and render divisor (default 30 fps at 1/4 resolution) |
| `--seconds N` | exit after N seconds |

## Config

`~/.config/omaafk/config.toml` (`omaafk config` prints the path and current values):

```toml
mode = "gpu"                     # gpu | video | ascii
gpu_scene = "fire"               # fire | aurora | aquarium | valley
ascii_scene = "fire"             # fire | aquarium | pet
season = "auto"                  # aquarium window: auto | winter | spring | summer | autumn
video_file = ""                  # empty = the video from `omaafk fetch`
status = true                    # herdr status
gpu_fps = 30
gpu_scale = 4
pause_wallpaper = true           # pause Omarchy's animated wallpaper while shown

[monitors]                       # keep this part at the end of the file
HDMI-A-1 = "aquarium"            # a scene of its own, by connector
"Dell U3423WE" = "aurora"        # or by a part of the monitor's description
```

**A scene for each monitor.** With several monitors, `[monitors]` gives any of them a GPU scene of its own; the others show `gpu_scene`. `hyprctl monitors` lists connectors and descriptions. A description still fits when a dock hands out new connector names. `--scene` on the command line goes for all monitors. Videos and terminal scenes are the same everywhere.

## Light on resources

Measured on a Ryzen 7 5800H laptop (Vega iGPU driving a 1080p panel):

| | GPU busy | CPU | notes |
|---|---|---|---|
| Omarchy desktop with animated wallpaper | 25% | | the baseline omaafk replaces |
| `gpu` fire | 8–13% | 3–8% of one core | shader at 1/4 resolution, linear upscale |
| `gpu` aurora | 17% | 5% of one core | curtains at 1/4 resolution every other frame; stars, land and water at full resolution |
| `gpu` aquarium / valley | 23–25% | 2–12% of one core | water at 1/2 resolution; the aquarium's betta and tank are drawn at full resolution |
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

The aquarium's pictures were generated with Google Gemini ([credits](src/wl/aquarium/CREDITS.md)), modelled on the author's own tank and betta. The tank stands by a window, and the view follows the season: snow falls in winter, petals in spring, leaves in autumn (`season` in the config, or `--season`). Every leaf, stalk and stone is cut out on its own and stands at its own depth, sways by itself and gives way when the betta swims past. The betta is a mesh bent in real time that swims in all three dimensions: it mostly hangs still or drifts; a dart comes every few minutes, a flare or a new nest a few times an hour; it comes up to the glass and grows, goes off to the back and shrinks, and is seen from every side as it turns. It slips in among the plants by their depth, and never through one. The tank is planted like a real one, with a lawn, sword plants, stem plants and lucky bamboo that puts out leaves at its joints, and has a sponge filter, a heater and a thermometer; the air pump hangs on the outside of the side glass and is seen through it, and hose and cords go over the rim. Its spine follows its head round a turn; the long fins trail closed, open like fans in a turn, and flare. The breast fins brake, turn and hold it in place, and lie still otherwise. Its habits come from studies of real ones: it rests against a leaf, gulps air at the surface, nips at the sand, and builds a nest of bubbles that lies still until it touches it. To pack the pictures again:

```sh
python3 scenes/blender/glass.py ROOM.png PUMP.png PICTURES/room/room_tank.png   # clears the side glass, hangs the pump
python3 scenes/blender/tank.py PICTURES/room /tmp/tank src/wl/pieces.rs   # needs numpy and Pillow
python3 scenes/blender/fish.py PICTURES/mybetta_portrait.png /tmp/fish.png
python3 scenes/blender/cut.py PICTURES/pec.png /tmp/pec.png
scenes/blender/pack.sh /tmp/tank /tmp/fish.png /tmp/pec.png   # writes src/wl/aquarium/*.webp
```

## How it works

- **Screensaver.** Omarchy's idle service runs `omarchy-launch-screensaver`, which calls `omaafk screensaver`. That takes a single-instance lock, pauses the wallpaper, and starts the scene. The scene process carries Omarchy's screensaver path as an argument, so Omarchy's own `pkill` on wake ends it too.
- **aurora.** The curtains hang from 100 km up and are seen in perspective from the ground: green low down, blue and violet higher, a thin pink hem where they are strongest. Every star keeps its place and only trembles a little; now and then there is a shooting star. The still water mirrors it all.
- **gpu and video modes** use Wayland layer-shell surfaces (smithay-client-toolkit). Shaders are WGSL on wgpu, rendered at a fraction of the resolution. In video mode, mpv plays fullscreen per monitor, and a transparent layer above it catches input.
- **Widgets.** Each widget is its own layer-shell surface, so it can sit anywhere and ignores input. Cards are drawn on the CPU with tiny-skia and ab_glyph (Korean and CJK fallback through fontconfig) and are only redrawn when their content changes or a row is scrolling.
- **ascii mode.** A crossterm renderer redraws only changed cells. The fire is a cellular heat field with per-column decay and temporal smoothing, so it flickers gently instead of crackling.

The runtime, settings window included, is all Rust. The only external processes are herdr, mpv, foot and the commands of your own widgets. Blender and Python are used only to author the video and to cut out the pictures of the aquarium and the aurora's fjord.

## License

MIT. The pictures of the aquarium and the aurora's fjord were generated with Google Gemini: see the credits of the [aquarium](src/wl/aquarium/CREDITS.md) and the [aurora](src/wl/aurora/CREDITS.md).
