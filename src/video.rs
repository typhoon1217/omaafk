//! 영상 모드: 모니터마다 mpv 를 전체화면으로 띄워 반복 재생하고, 그 위에 유리 패널을 얹는다.
//!
//! GPU 가 둘인 노트북에서는 mpv 가 화면을 그리지 않는 GPU 를 잡으면 하드웨어 디코딩이
//! 실패해 CPU 를 많이 쓴다. 그래서 모니터가 연결된 GPU 의 render 노드를 찾아 넘긴다.

use crate::args::Args;
use crate::{hypr, wl};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// 출력 이름(eDP-2 등)이 연결된 GPU 의 render 노드 (/dev/dri/renderD129 등)
fn render_node_for(output: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir("/sys/class/drm").ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // card2-eDP-2 → card2
        let Some((card, conn)) = name.split_once('-') else { continue };
        if conn != output {
            continue;
        }
        let drm = Path::new("/sys/class/drm").join(card).join("device/drm");
        for d in std::fs::read_dir(drm).ok()?.flatten() {
            let n = d.file_name().to_string_lossy().into_owned();
            if n.starts_with("renderD") {
                return Some(Path::new("/dev/dri").join(n));
            }
        }
    }
    None
}

fn spawn_mpv(file: &str, output: Option<&str>) -> io::Result<Child> {
    let mut cmd = Command::new("mpv");
    cmd.args([
        "--no-config",
        "--fs",
        "--wayland-app-id=omaafk-video",
        "--title=omaafk-video",
        "--loop-file=inf",
        "--no-audio",
        "--panscan=1.0", // 화면을 꽉 채운다 (비율이 다르면 가장자리를 자른다)
        "--osc=no",
        "--osd-level=0",
        "--cursor-autohide=always",
        "--no-input-default-bindings",
        "--input-vo-keyboard=no",
        "--vo=gpu-next",
        "--gpu-api=opengl", // 화면을 그리는 GPU 에서 (Vulkan 은 다른 GPU 를 잡는 경우가 있다)
        "--hwdec=vaapi,auto-safe",
        "--really-quiet",
    ]);
    if let Some(out) = output {
        cmd.arg(format!("--fs-screen-name={out}")).arg(format!("--screen-name={out}"));
        if let Some(node) = render_node_for(out) {
            cmd.arg(format!("--vaapi-device={}", node.display()));
        }
    }
    // omaafk 가 어떻게 죽든 (SIGKILL 포함) mpv 도 함께 끝나게 한다
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    cmd.arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

pub fn run(args: &Args) -> io::Result<()> {
    let cfg = crate::config::load();
    let file = args.value("--file").map(PathBuf::from).unwrap_or_else(|| cfg.video_path());
    if !file.is_file() {
        return Err(io::Error::other(format!(
            "video not found: '{}' (run `omaafk fetch`, or pass --file / set video_file)",
            file.display()
        )));
    }
    let file = file.to_string_lossy().into_owned();
    let monitors = hypr::monitors();
    let mut children = Vec::new();
    if monitors.is_empty() {
        children.push(spawn_mpv(&file, None)?);
    } else {
        for m in &monitors {
            children.push(spawn_mpv(&file, Some(&m.name))?);
        }
    }
    // mpv 창이 뜬 뒤에 투명 막과 패널을 그 위에 띄운다
    std::thread::sleep(std::time::Duration::from_millis(400));
    wl::run_with(args, wl::Mode::Video, children)
}
