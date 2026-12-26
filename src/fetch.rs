//! `omaafk fetch`: 실사풍 영상(Blender 렌더)을 GitHub Releases 에서 받아 둔다.
//! 영상은 크기 때문에 저장소에 넣지 않는다. 만드는 방법은 scenes/blender/ 에 있다.

use std::io;
use std::path::PathBuf;
use std::process::Command;

pub const REPO: &str = "typhoon1217/omaafk";
const ASSET_TAG: &str = "videos-v1";
const VIDEOS: &[&str] = &["fireplace.mp4"];

pub fn default_video() -> PathBuf {
    crate::config::data_dir().join("videos").join(VIDEOS[0])
}

pub fn run() -> io::Result<()> {
    let dir = crate::config::data_dir().join("videos");
    std::fs::create_dir_all(&dir)?;
    for name in VIDEOS {
        let dst = dir.join(name);
        if dst.is_file() {
            println!("already here: {}", dst.display());
            continue;
        }
        let url = format!("https://github.com/{REPO}/releases/download/{ASSET_TAG}/{name}");
        println!("downloading {url}");
        let tmp = dir.join(format!(".{name}.part"));
        let ok = Command::new("curl").args(["-fL", "--progress-bar", "-o"]).arg(&tmp).arg(&url).status()?.success();
        if !ok {
            let _ = std::fs::remove_file(&tmp);
            return Err(io::Error::other(format!("download failed: {url}")));
        }
        std::fs::rename(&tmp, &dst)?;
        println!("saved: {}", dst.display());
    }
    println!("\nTo use it as the screensaver, set mode = \"video\" in ~/.config/omaafk/config.toml");
    Ok(())
}
