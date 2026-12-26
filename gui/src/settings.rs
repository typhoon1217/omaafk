//! omaafk's files as the window sees them: config.toml and the widgets. Changes are made in place,
//! so comments and anything the window does not know stay as they are.

use std::path::{Path, PathBuf};
use std::{env, fs, io};
use toml_edit::{DocumentMut, Item, Value};

const DEFAULT: &str = include_str!("../../src/default.toml");

pub fn home() -> PathBuf {
    env::var_os("HOME").map(Into::into).unwrap_or_default()
}

pub fn dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("omaafk")
}

/// Sets a key and keeps the comment behind its value
fn put(doc: &mut DocumentMut, key: &str, value: impl Into<Value>) {
    let mut value = value.into();
    if let Some(old) = doc.get(key).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    doc[key] = Item::Value(value);
}

/// Writes the whole file at once; where it is a link, what it points to
fn write(path: &Path, text: &str) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("toml.new");
    fs::write(&new, text)?;
    fs::rename(new, path)
}

fn parse(text: &str) -> io::Result<DocumentMut> {
    text.parse().map_err(|e: toml_edit::TomlError| io::Error::new(io::ErrorKind::InvalidData, e.message().to_owned()))
}

pub struct Config {
    path: PathBuf,
    doc: DocumentMut,
    default: DocumentMut,
}

impl PartialEq for Config {
    fn eq(&self, other: &Self) -> bool {
        self.doc.to_string() == other.doc.to_string()
    }
}

impl Config {
    pub fn load() -> io::Result<Self> {
        Self::open(dir().join("config.toml"))
    }

    fn open(path: PathBuf) -> io::Result<Self> {
        let default = parse(DEFAULT)?;
        let doc = match fs::read_to_string(&path) {
            Ok(text) => parse(&text)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => default.clone(),
            Err(e) => return Err(e),
        };
        Ok(Config { path, doc, default })
    }

    fn get<T>(&self, key: &str, read: impl Fn(&Item) -> Option<T>) -> Option<T> {
        self.doc.get(key).and_then(&read).or_else(|| self.default.get(key).and_then(&read))
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key, |v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    pub fn number(&self, key: &str) -> i64 {
        self.get(key, Item::as_integer).unwrap_or_default()
    }

    pub fn on(&self, key: &str) -> bool {
        self.get(key, Item::as_bool).unwrap_or_default()
    }

    /// Changes a key and saves. What else was changed in the file meanwhile is kept
    pub fn set(&mut self, key: &str, value: impl Into<Value>) -> io::Result<()> {
        *self = Self::open(self.path.clone())?;
        put(&mut self.doc, key, value);
        write(&self.path, &self.doc.to_string())
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Widget {
    pub name: String,
    pub on: bool,
}

fn widget_file(name: &str) -> PathBuf {
    dir().join("widgets").join(format!("{name}.toml"))
}

/// The widgets there are files for, by name
pub fn widgets() -> Vec<Widget> {
    let Ok(files) = fs::read_dir(dir().join("widgets")) else { return Vec::new() };
    let mut out: Vec<Widget> = files
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().to_str()?.strip_suffix(".toml")?.to_owned();
            let doc = parse(&fs::read_to_string(f.path()).ok()?).ok()?;
            Some(Widget { name, on: doc.get("enabled").and_then(Item::as_bool).unwrap_or(true) })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn set_widget(name: &str, on: bool) -> io::Result<()> {
    let path = widget_file(name);
    let mut doc = parse(&fs::read_to_string(&path)?)?;
    put(&mut doc, "enabled", on);
    write(&path, &doc.to_string())
}

/// Whether Omarchy starts omaafk when nobody is at the computer (see omaafk's install.rs)
pub fn installed() -> bool {
    fs::read_to_string(home().join(".local/bin/omarchy-launch-screensaver"))
        .is_ok_and(|text| text.contains("# omaafk-launcher"))
}

/// The screensaver itself: beside this program, in ~/.local/bin, or on the path
pub fn omaafk() -> PathBuf {
    let beside = env::current_exe().ok().and_then(|p| Some(p.parent()?.join("omaafk")));
    [beside, Some(home().join(".local/bin/omaafk")), Some(home().join(".cargo/bin/omaafk"))]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
        .unwrap_or_else(|| "omaafk".into())
}

const ICON: &str = include_str!("../assets/omaafk.svg");

fn data() -> PathBuf {
    env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"))
}

fn entry() -> [PathBuf; 2] {
    [data().join("applications/omaafk-gui.desktop"), data().join("icons/hicolor/scalable/apps/omaafk.svg")]
}

/// Puts the window into the app launcher
pub fn add_entry() -> io::Result<()> {
    let [desktop, icon] = entry();
    for p in [&desktop, &icon] {
        fs::create_dir_all(p.parent().unwrap())?;
    }
    fs::write(&icon, ICON)?;
    let exe = env::current_exe()?;
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=omaafk\nGenericName=Screensaver\nGenericName[ko]=화면 보호기\n\
         Comment=Choose and start the screensaver\nComment[ko]=화면 보호기를 고르고 켭니다\nExec=\"{}\"\nIcon={}\n\
         StartupWMClass=omaafk-gui\nCategories=Settings;DesktopSettings;\nKeywords=screensaver;afk;aurora;aquarium;화면보호기;\n",
        exe.display(),
        icon.display()
    );
    fs::write(&desktop, text)?;
    println!("{}\n{}", desktop.display(), icon.display());
    Ok(())
}

pub fn remove_entry() -> io::Result<()> {
    for p in entry() {
        match fs::remove_file(&p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => println!("removed {}", p.display()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_what_it_should() {
        let dir = env::temp_dir().join(format!("omaafk-gui-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        // no file yet: the defaults, with their comments
        let mut c = Config::open(path.clone()).unwrap();
        assert_eq!((c.text("mode").as_str(), c.number("gpu_fps"), c.on("status")), ("gpu", 30, true));
        c.set("gpu_scene", "aurora").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, DEFAULT.replace("gpu_scene = \"fire\" ", "gpu_scene = \"aurora\" "));
        // someone else's change and an unknown key survive; what is missing is a default
        fs::write(&path, "mine = 7 # keep\ngpu_fps = 60\n").unwrap();
        c.set("status", false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine = 7 # keep\ngpu_fps = 60\nstatus = false\n");
        assert_eq!((c.number("gpu_fps"), c.number("gpu_scale")), (60, 4));
        // a file it cannot read is left alone
        fs::write(&path, "gpu_fps = = 3").unwrap();
        assert!(c.set("status", true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "gpu_fps = = 3");
        // a link stays a link
        let real = dir.join("real.toml");
        fs::write(&real, "status = true\n").unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        c.set("status", false).unwrap();
        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "status = false\n");
        fs::remove_dir_all(&dir).unwrap();
    }
}
