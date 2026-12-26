//! Omarchy 연결: 스크린세이버 런처를 omaafk 로 바꾸고, Hyprland 창·레이어 규칙을 넣는다.
//! 원래 파일은 백업해 두고 `omaafk uninstall` 로 되돌린다.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MARK: &str = "# omaafk-launcher";
const RULES_REQUIRE: &str = "require(\"hypr.omaafk\") -- omaafk screensaver rules";
/// 예전 버전이 넣은 줄도 알아보도록 앞부분만으로 찾는다
const REQUIRE_PREFIX: &str = "require(\"hypr.omaafk\")";

const RULES_LUA: &str = r#"-- omaafk screensaver rules (written by `omaafk install`, removed by `omaafk uninstall`)

-- Terminal scenes (foot) and videos (mpv): fullscreen, no animation
o.window("^omaafk-(ascii|video)$", { fullscreen = true, no_anim = true })

-- The settings window
o.window("^omaafk-gui$", { float = true, center = true, size = { 1080, 820 } })

-- Widgets: Hyprland blurs the scene behind translucent cards
hl.layer_rule({ match = { namespace = "^omaafk-widget$" }, blur = true, ignore_alpha = 0.02, no_anim = true, animation = "none" })

-- GPU scene and the transparent input catcher: appear instantly
hl.layer_rule({ match = { namespace = "^omaafk-(scene|catcher)$" }, no_anim = true, animation = "none" })
"#;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(Into::into).unwrap_or_default()
}

fn launcher() -> PathBuf {
    home().join(".local/bin/omarchy-launch-screensaver")
}

fn backup_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".omaafk-backup");
    s.into()
}

pub fn install() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let l = launcher();
    fs::create_dir_all(l.parent().unwrap())?;

    // 1) 스크린세이버 런처. Omarchy 는 이 이름의 명령을 부르고, ~/.local/bin 이 PATH 앞에 있다.
    let existing = fs::read_to_string(&l).ok();
    if let Some(old) = &existing
        && !old.contains(MARK)
        && !backup_of(&l).exists()
    {
        fs::copy(&l, backup_of(&l))?;
        println!("backup:   {}", backup_of(&l).display());
    }
    fs::write(
        &l,
        format!(
            "#!/bin/sh\n{MARK}\n# Runs omaafk instead of the Omarchy screensaver. Undo: omaafk uninstall\nexec \"{}\" screensaver \"$@\"\n",
            exe.display()
        ),
    )?;
    set_executable(&l)?;
    println!("launcher: {}", l.display());

    // 2) Hyprland 규칙
    let hypr = home().join(".config/hypr");
    fs::write(hypr.join("omaafk.lua"), RULES_LUA)?;
    let main = hypr.join("hyprland.lua");
    if let Ok(text) = fs::read_to_string(&main) {
        if !text.contains(REQUIRE_PREFIX) {
            if !backup_of(&main).exists() {
                fs::copy(&main, backup_of(&main))?;
            }
            let mut t = text;
            if !t.ends_with('\n') {
                t.push('\n');
            }
            t.push_str(RULES_REQUIRE);
            t.push('\n');
            fs::write(&main, t)?;
        }
        println!("rules:    {} (required from hyprland.lua)", hypr.join("omaafk.lua").display());
    } else {
        println!("rules:    {} (no hyprland.lua found: require it yourself)", hypr.join("omaafk.lua").display());
    }

    // 3) 설정 파일
    let cfg = crate::config::ensure_file()?;
    println!("config:   {}", cfg.display());
    crate::widget::init()?;
    println!("\nTry it: omarchy-launch-screensaver force");
    Ok(())
}

pub fn uninstall() -> io::Result<()> {
    let l = launcher();
    if fs::read_to_string(&l).is_ok_and(|t| t.contains(MARK)) {
        if backup_of(&l).exists() {
            fs::rename(backup_of(&l), &l)?;
            println!("restored launcher: {}", l.display());
        } else {
            fs::remove_file(&l)?;
            println!("removed launcher (back to the Omarchy screensaver)");
        }
    }
    let hypr = home().join(".config/hypr");
    let main = hypr.join("hyprland.lua");
    if let Ok(text) = fs::read_to_string(&main)
        && text.contains(REQUIRE_PREFIX)
    {
        let cleaned: String =
            text.lines().filter(|l| !l.trim_start().starts_with(REQUIRE_PREFIX)).map(|l| format!("{l}\n")).collect();
        fs::write(&main, cleaned)?;
    }
    let _ = fs::remove_file(hypr.join("omaafk.lua"));
    let _ = fs::remove_file(backup_of(&main));
    println!("removed Hyprland rules. Config kept: {}", crate::config::path().display());
    Ok(())
}

fn set_executable(p: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perm = fs::metadata(p)?.permissions();
    perm.set_mode(0o755);
    fs::set_permissions(p, perm)
}
