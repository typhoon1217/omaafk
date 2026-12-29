//! 아주 작은 명령줄 파서. 모르는 위치 인자는 무시한다:
//! 스크린세이버 런처가 Omarchy 의 pkill 패턴에 걸리도록 표식 인자를 붙이기 때문.

use std::collections::HashMap;

const COMMANDS: &[&str] = &[
    "ascii",
    "gpu",
    "video",
    "screensaver",
    "install",
    "uninstall",
    "config",
    "widgets",
    "fetch",
    "help",
    "-h",
    "--help",
    "-V",
    "--version",
];
const VALUE_FLAGS: &[&str] = &["--scene", "--fps", "--scale", "--seconds", "--file", "--season"];

#[derive(Debug, Default)]
pub struct Args {
    pub command: Option<String>,
    flags: HashMap<String, Option<String>>,
    pub positional: Vec<String>,
}

impl Args {
    pub fn from_env() -> Self {
        Self::parse(std::env::args().skip(1))
    }

    pub fn parse(it: impl IntoIterator<Item = String>) -> Self {
        let mut a = Args::default();
        let mut it = it.into_iter().peekable();
        if let Some(first) = it.peek()
            && COMMANDS.contains(&first.as_str())
        {
            a.command = it.next();
        }
        while let Some(s) = it.next() {
            if let Some((k, v)) = s.split_once('=').filter(|_| s.starts_with("--")) {
                a.flags.insert(k.to_owned(), Some(v.to_owned()));
            } else if VALUE_FLAGS.contains(&s.as_str()) {
                a.flags.insert(s, it.next());
            } else if s.starts_with('-') {
                a.flags.insert(s, None);
            } else {
                a.positional.push(s);
            }
        }
        a
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }

    pub fn value(&self, flag: &str) -> Option<&str> {
        self.flags.get(flag).and_then(|v| v.as_deref())
    }

    pub fn num<T: std::str::FromStr>(&self, flag: &str) -> Option<T> {
        self.value(flag).and_then(|v| v.parse().ok())
    }
}
