//! 스크린세이버 실행기: 설정대로 장면을 모든 모니터에 띄우고, 하나라도 꺼지면 전부 끈다.
//!
//! Omarchy 는 사용자가 돌아오면 `pkill -f /usr/lib/omarchy-screensaver/omarchy-screensaver`
//! 로 스크린세이버를 끈다. 그래서 자식 프로세스마다 그 경로를 표식 인자로 붙여 둔다
//! (omaafk 는 모르는 위치 인자를 무시한다). 잠금은 하지 않는다.

use crate::args::Args;
use crate::{config, hypr};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const OMARCHY_TAG: &str = "/usr/lib/omarchy-screensaver/omarchy-screensaver";

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// SIGTERM/INT/HUP 를 받으면 바로 죽지 않고 stopped() 가 true 가 된다 (자식 정리를 위해)
pub fn catch_signals() {
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe { libc::signal(sig, on_signal as *const () as libc::sighandler_t) };
    }
}

pub fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

fn home() -> std::path::PathBuf {
    std::env::var_os("HOME").map(Into::into).unwrap_or_default()
}

/// 이미 떠 있으면 두 번 띄우지 않는다 (flock 은 프로세스가 끝나면 저절로 풀린다).
fn single_instance() -> Option<File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let f = File::create(dir.join("omaafk-screensaver.lock")).ok()?;
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(f)
}

/// owe(Omarchy 움직이는 배경화면)를 멈춘다. 사용자가 직접 멈춰 둔 거면 건드리지 않는다.
struct WallpaperPause(bool);

impl WallpaperPause {
    fn start(enabled: bool) -> Self {
        if !enabled {
            return WallpaperPause(false);
        }
        let status = Command::new("owe").arg("status").output().ok();
        let Some(out) = status.filter(|o| o.status.success()) else { return WallpaperPause(false) };
        let manual = serde_json::from_slice::<serde_json::Value>(&out.stdout)
            .ok()
            .and_then(|v| v.get("manual_pause").and_then(|m| m.as_bool()))
            .unwrap_or(true);
        if manual {
            return WallpaperPause(false);
        }
        let ok = Command::new("owe").arg("pause").stdout(Stdio::null()).status().is_ok_and(|s| s.success());
        WallpaperPause(ok)
    }
}

impl Drop for WallpaperPause {
    fn drop(&mut self) {
        if self.0 {
            let _ = Command::new("owe").arg("resume").stdout(Stdio::null()).status();
        }
    }
}

pub fn run(args: &Args) -> io::Result<()> {
    let force = args.positional.iter().any(|p| p == "force") || args.has("--force");
    if !force && home().join(".local/state/omarchy/toggles/screensaver-off").exists() {
        return Ok(()); // 메뉴에서 스크린세이버를 꺼 두었다
    }
    let Some(_lock) = single_instance() else { return Ok(()) };
    let cfg = config::load();
    let exe = std::env::current_exe()?;

    catch_signals();

    let mut mode = cfg.mode.as_str();
    let video = cfg.video_path();
    if mode == "video" && !video.is_file() {
        eprintln!("omaafk: video '{}' not found, showing the gpu scene (run `omaafk fetch`)", video.display());
        mode = "gpu";
    }
    let _wall = WallpaperPause::start(cfg.pause_wallpaper);

    let mut children: Vec<Child> = Vec::new();
    match mode {
        "ascii" => children = spawn_ascii(&exe, &cfg)?,
        "video" => children
            .push(Command::new(&exe).args(["video", "--screensaver", "--file"]).arg(&video).arg(OMARCHY_TAG).spawn()?),
        _ => children.push(Command::new(&exe).args(["gpu", "--screensaver", OMARCHY_TAG]).spawn()?),
    }

    // 하나라도 끝나면(키·마우스, Omarchy 의 pkill) 나머지도 끈다
    'wait: loop {
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        for c in &mut children {
            if !matches!(c.try_wait(), Ok(None)) {
                break 'wait;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    for c in &mut children {
        unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
    }
    for c in &mut children {
        let _ = c.wait();
    }
    Ok(())
}

/// 터미널 장면: 모니터마다 foot 전체화면 창을 하나씩 (창 규칙: app-id omaafk-ascii → fullscreen)
fn spawn_ascii(exe: &std::path::Path, cfg: &config::Config) -> io::Result<Vec<Child>> {
    let monitors = hypr::monitors();
    let focused = monitors.iter().find(|m| m.focused).map(|m| m.name.clone());
    let mut out = Vec::new();
    let targets: Vec<Option<&hypr::Monitor>> =
        if monitors.is_empty() { vec![None] } else { monitors.iter().map(Some).collect() };
    for m in targets {
        let size = m.map(|m| (m.logical_height / 60).max(11)).unwrap_or(14);
        if let Some(m) = m {
            hypr::focus_monitor(&m.name);
        }
        let child = Command::new("foot")
            .args(["--app-id=omaafk-ascii", &format!("--override=font=monospace:size={size}")])
            .args(["--override=colors-dark.alpha=1.0", "--override=colors-dark.background=000000"])
            .arg(exe)
            .args(["ascii", "--screensaver", "--scene", &cfg.ascii_scene, OMARCHY_TAG])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        out.push(child);
        std::thread::sleep(Duration::from_millis(350)); // 이 모니터에 창이 뜬 뒤 다음으로
    }
    if let Some(f) = focused {
        hypr::focus_monitor(&f);
    }
    Ok(out)
}
