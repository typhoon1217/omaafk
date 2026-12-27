//! Hyprland IPC: 소켓에 직접 붙어 모니터 목록을 읽고 명령을 보낸다 (hyprctl 없이).

use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

fn socket() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    Some(PathBuf::from(rt).join("hypr").join(sig).join(".socket.sock"))
}

pub fn request(cmd: &str) -> Option<String> {
    let mut s = UnixStream::connect(socket()?).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

#[derive(Debug, Clone)]
pub struct Monitor {
    pub name: String,
    /// Maker, model and serial number (for the settings window)
    #[allow(dead_code)]
    pub description: String,
    pub logical_height: u32,
    pub focused: bool,
}

/// Which of these config keys means this monitor: its connector, or else the longest one that is
/// a part of its description
pub fn entry_for<'a>(keys: impl Iterator<Item = &'a str> + Clone, name: &str, description: &str) -> Option<&'a str> {
    let about = description.to_lowercase();
    keys.clone()
        .find(|k| *k == name)
        .or_else(|| keys.filter(|k| !k.is_empty() && about.contains(&k.to_lowercase())).max_by_key(|k| k.len()))
}

pub fn monitors() -> Vec<Monitor> {
    let Some(json) = request("j/monitors") else { return vec![] };
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&json) else { return vec![] };
    list.iter()
        .filter_map(|m| {
            let h = m.get("height")?.as_f64()?;
            let scale = m.get("scale").and_then(Value::as_f64).unwrap_or(1.0).max(0.1);
            Some(Monitor {
                name: m.get("name")?.as_str()?.to_owned(),
                description: m.get("description").and_then(Value::as_str).unwrap_or_default().to_owned(),
                logical_height: (h / scale) as u32,
                focused: m.get("focused").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

/// 모니터에 포커스를 옮긴다. Lua 설정(0.55+) 문법을 먼저, 안 되면 예전 문법.
pub fn focus_monitor(name: &str) {
    let lua = format!("dispatch hl.dsp.focus({{ monitor = \"{name}\" }})");
    if request(&lua).is_some_and(|r| r.trim() == "ok") {
        return;
    }
    let _ = request(&format!("dispatch focusmonitor {name}"));
}
