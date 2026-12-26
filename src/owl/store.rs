//! The omarchy-widgets store, as Omalauncher reads it: `omaafk widgets store [query]` lists it and
//! `omaafk widgets add author/name` installs one into ~/.config/omarchy-widgets (the folder the
//! launcher shares), checked against the reviewed file's SHA-256, plus an omaafk widget entry for it.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::process::{Command, Stdio};

const STORE: &str = "https://simonschubert.github.io/omarchy-widgets";

#[derive(Deserialize)]
struct Index {
    widgets: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    author: String,
    #[serde(default)]
    description: String,
    path: String,
    sha256: String,
    #[serde(default)]
    size: Vec<f32>,
    #[serde(default)]
    commands: Vec<String>,
    #[serde(default)]
    category: String,
}

fn fetch(url: &str) -> std::io::Result<Vec<u8>> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-filesize", "8388608", "--max-time", "30", "-A", "omaafk", "--", url])
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    Ok(out.stdout)
}

fn index() -> std::io::Result<Index> {
    let raw = fetch(&format!("{STORE}/index.json"))?;
    serde_json::from_slice(&raw).map_err(std::io::Error::other)
}

/// The widget's folder name in the store: its id after the author
fn slug(e: &Entry) -> &str {
    e.id.split_once('/').map(|(_, n)| n).unwrap_or(&e.name)
}

/// The launcher's file name for a store widget
fn file_name(e: &Entry) -> String {
    format!("market-{}-{}.owl", e.author, slug(e))
}

pub fn list(query: Option<&str>) -> std::io::Result<()> {
    let ix = index()?;
    let q = query.map(str::to_lowercase);
    let dir = super::dir();
    let mut n = 0;
    for e in &ix.widgets {
        let hay = format!("{} {} {}", e.id, e.description, e.category).to_lowercase();
        if q.as_ref().is_some_and(|q| !hay.contains(q.as_str())) {
            continue;
        }
        let have = if dir.join(file_name(e)).exists() { "*" } else { " " };
        let size = match e.size.as_slice() {
            [w, h, ..] => format!("{w}x{h}"),
            _ => String::new(),
        };
        let mut desc: String = e.description.chars().take(70).collect();
        if e.description.chars().count() > 70 {
            desc.push('…');
        }
        println!("{have} {:<40} {:<5} {desc}", e.id, size);
        n += 1;
    }
    println!(
        "# {n} widgets{}; * installed. `omaafk widgets add AUTHOR/NAME` installs one",
        if q.is_some() { " found" } else { "" }
    );
    Ok(())
}

pub fn add(id: &str) -> std::io::Result<()> {
    let ix = index()?;
    let Some(e) = ix.widgets.iter().find(|e| e.id == id || slug(e) == id) else {
        return Err(std::io::Error::other(format!("no widget '{id}' in the store (see `omaafk widgets store`)")));
    };
    let body = fetch(&format!("{STORE}/{}", e.path))?;
    let sum: String = Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
    if !sum.eq_ignore_ascii_case(&e.sha256) {
        return Err(std::io::Error::other(format!("{}: checksum differs from the reviewed file, not installed", e.id)));
    }
    let dir = super::dir();
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(file_name(e));
    std::fs::write(&file, &body)?;
    println!("installed {}", file.display());
    if !e.commands.is_empty() {
        println!("it runs:");
        for c in &e.commands {
            println!("  - {c}");
        }
    }
    // an omaafk widget that shows it on the screensaver
    let wdir = crate::widget::dir();
    std::fs::create_dir_all(&wdir)?;
    let toml = wdir.join(format!("owl-{}.toml", slug(e)));
    if !toml.exists() {
        std::fs::write(
            &toml,
            format!(
                "# {} from the omarchy-widgets store ({})\ntype = \"owl\"\nfile = \"{}\"\nanchor = \"top-right\"\n# cells = [{}, {}]   # tile size in launcher cells\n# size = 1.0         # zoom\n",
                e.name,
                e.id,
                file_name(e),
                e.size.first().unwrap_or(&3.0),
                e.size.get(1).unwrap_or(&2.0),
            ),
        )?;
        println!("widget   {}", toml.display());
    }
    Ok(())
}
