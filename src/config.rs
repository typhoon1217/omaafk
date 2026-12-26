//! 설정: ~/.config/omaafk/config.toml (없으면 기본값)

use serde::Deserialize;
use std::path::PathBuf;

pub const DEFAULT_TOML: &str = r#"# omaafk config. Changes apply from the next screensaver.

# How to show it: "gpu" (shader, default) | "ascii" (terminal art) | "video" (video file)
mode = "gpu"

# Scenes
gpu_scene = "fire"      # fire, aurora, aquarium, valley
ascii_scene = "fire"    # fire, aquarium, pet

# Outside the GPU aquarium's window: "auto" follows the date, or winter, spring, summer, autumn
season = "auto"

# Looping video for mode = "video" (H.264/HEVC, ideally a seamless loop).
# Empty = the Blender fireplace from `omaafk fetch`.
video_file = ""

# Show herdr agent status
status = true

# Widgets (clock, agents, your own commands) live in ~/.config/omaafk/widgets/*.toml,
# one file per widget. `omaafk widgets init` writes the defaults.

# GPU scenes: frames per second and render divisor (1/N). Lower is lighter.
gpu_fps = 30
gpu_scale = 4

# Pause Omarchy's animated wallpaper (owe) while the screensaver is up
pause_wallpaper = true
"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: String,
    pub gpu_scene: String,
    pub ascii_scene: String,
    pub season: String,
    pub video_file: String,
    pub status: bool,
    pub gpu_fps: u32,
    pub gpu_scale: u32,
    pub pause_wallpaper: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: "gpu".into(),
            gpu_scene: "fire".into(),
            ascii_scene: "fire".into(),
            season: "auto".into(),
            video_file: String::new(),
            status: true,
            gpu_fps: 30,
            gpu_scale: 4,
            pause_wallpaper: true,
        }
    }
}

pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("omaafk/config.toml")
}

/// ~/.local/share/omaafk (받은 영상 등)
pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
        .join("omaafk")
}

impl Config {
    /// 재생할 영상: 설정값, 비었으면 `omaafk fetch` 로 받은 기본 영상
    pub fn video_path(&self) -> PathBuf {
        if self.video_file.is_empty() {
            crate::fetch::default_video()
        } else if let Some(rest) = self.video_file.strip_prefix("~/") {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest)
        } else {
            PathBuf::from(&self.video_file)
        }
    }
}

pub fn load() -> Config {
    match std::fs::read_to_string(path()) {
        Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
            eprintln!("omaafk: could not read config, using defaults: {e}");
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

/// 설정 파일이 없으면 주석 달린 기본 파일을 만든다.
pub fn ensure_file() -> std::io::Result<PathBuf> {
    let p = path();
    if !p.exists() {
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(&p, DEFAULT_TOML)?;
    }
    Ok(p)
}

pub fn show() -> std::io::Result<()> {
    let p = path();
    println!("# {}{}", p.display(), if p.exists() { "" } else { " (missing: defaults)" });
    println!("{:#?}", load());
    Ok(())
}
