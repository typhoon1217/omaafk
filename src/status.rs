//! herdr 에이전트 상태: 5초마다 읽어 와서, 상태마다 한 줄씩 바닥에 그린다.
//! 줄이 화면보다 길면 그 줄만 천천히 옆으로 흘러간다.

use crate::canvas::{Canvas, Cell, Rgb, to_cols};
use serde_json::Value;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Blocked,
    Working,
    Done,
    Idle,
    Unknown,
}

impl State {
    /// 위에서부터 보여 줄 순서 (손이 필요한 것부터)
    pub const ORDER: [State; 5] = [State::Blocked, State::Working, State::Done, State::Idle, State::Unknown];

    fn parse(s: &str) -> State {
        match s {
            // herdr-core reports idle, working, done, blocked, error. An error needs you too.
            "blocked" | "error" => State::Blocked,
            "working" => State::Working,
            "done" => State::Done,
            "idle" => State::Idle,
            _ => State::Unknown,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            State::Blocked => "blocked",
            State::Working => "working",
            State::Done => "done",
            State::Idle => "idle",
            State::Unknown => "unknown",
        }
    }

    pub fn style(self) -> (char, Rgb) {
        match self {
            State::Blocked => ('!', Rgb(255, 95, 80)),
            State::Working => ('●', Rgb(255, 210, 110)),
            State::Done => ('✓', Rgb(150, 235, 150)),
            State::Idle => ('○', Rgb(190, 180, 170)),
            State::Unknown => ('?', Rgb(160, 150, 140)),
        }
    }
}

pub type Groups = Vec<(State, Vec<String>)>;

/// How many agents a label stands for ("claude·api ×3" -> 3)
pub fn label_count(label: &str) -> usize {
    label.rsplit_once(" ×").and_then(|(_, n)| n.parse().ok()).unwrap_or(1)
}

/// One state per agent, most urgent first (for scenes that draw each agent)
pub fn each_agent(groups: &Groups) -> Vec<State> {
    groups
        .iter()
        .flat_map(|(st, labels)| labels.iter().flat_map(move |l| std::iter::repeat_n(*st, label_count(l))))
        .collect()
}

/// 장면이 반응할 때 쓰는 요약 (개수만)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub blocked: usize,
    pub working: usize,
    pub done: usize,
    pub idle: usize,
}

impl Summary {
    pub fn of(groups: &Groups) -> Self {
        let mut s = Summary::default();
        for (st, v) in groups {
            let n: usize = v.iter().map(|l| label_count(l)).sum();
            match st {
                State::Blocked => s.blocked += n,
                State::Working => s.working += n,
                State::Done => s.done += n,
                State::Idle | State::Unknown => s.idle += n,
            }
        }
        s
    }

    pub fn total(&self) -> usize {
        self.blocked + self.working + self.done + self.idle
    }
}

/// 명령줄과 설정에 따라 상태 출처를 고른다 (--demo, --no-status, config.status)
pub fn source(args: &crate::args::Args, cfg: &crate::config::Config) -> Option<Herdr> {
    if args.has("--demo") {
        Some(Herdr::demo())
    } else if args.has("--no-status") || !cfg.status {
        None
    } else {
        Some(Herdr::spawn(Duration::from_secs(5)))
    }
}

/// Reads herdr in the background, read-only: `herdr-core ls --json` (every machine herdr
/// is connected to), falling back to the older `herdr api snapshot`.
pub struct Herdr {
    groups: Arc<Mutex<Groups>>,
}

impl Herdr {
    pub fn spawn(interval: Duration) -> Self {
        let groups = Arc::new(Mutex::new(Vec::new()));
        let shared = groups.clone();
        thread::spawn(move || {
            loop {
                let g = read_core().or_else(read_snapshot).unwrap_or_default();
                *shared.lock().unwrap() = g;
                thread::sleep(interval);
            }
        });
        Herdr { groups }
    }

    /// 데모용 가짜 상태 (스크린샷, 테스트)
    pub fn demo() -> Self {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut working =
            l(&["claude·frontend", "codex·api-server", "claude·문서정리", "codex·migrations", "claude·tests"]);
        working.extend((1..=4).map(|i| format!("claude·worker{i}")));
        let groups = vec![
            (State::Blocked, l(&["codex·auth-refactor"])),
            (State::Working, working),
            (State::Done, l(&["claude·docs", "codex·ci"])),
            (State::Idle, l(&["claude·scratch"])),
        ];
        Herdr { groups: Arc::new(Mutex::new(groups)) }
    }

    pub fn groups(&self) -> Groups {
        self.groups.lock().unwrap().clone()
    }
}

/// Short agent name: "claude-code" -> "claude"
fn short_agent(a: &str) -> &str {
    a.strip_suffix("-code").or(a.strip_suffix("-cli")).unwrap_or(a)
}

/// Adds a label to its state group
fn push(groups: &mut Groups, st: State, label: String) {
    match groups.iter_mut().find(|(g, _)| *g == st) {
        Some((_, v)) => v.push(label),
        None => groups.push((st, vec![label])),
    }
}

/// Collapses repeated labels ("claude·api", "claude·api" -> "claude·api ×2") and sorts the groups
fn finish(mut groups: Groups) -> Groups {
    for (_, labels) in &mut groups {
        let mut out: Vec<(String, usize)> = Vec::new();
        for l in labels.drain(..) {
            match out.iter_mut().find(|(x, _)| *x == l) {
                Some((_, n)) => *n += 1,
                None => out.push((l, 1)),
            }
        }
        *labels = out.into_iter().map(|(l, n)| if n > 1 { format!("{l} ×{n}") } else { l }).collect();
    }
    groups.sort_by_key(|(st, _)| State::ORDER.iter().position(|o| o == st));
    groups
}

/// `herdr-core ls --json`: live terminals on this machine and every connected one.
/// Plain programs (shells) carry no status and are skipped.
fn read_core() -> Option<Groups> {
    let out = Command::new("herdr-core").args(["ls", "--json"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut groups: Groups = Vec::new();
    for t in v.get("terminals")?.as_array()? {
        let s = |k: &str| t.get(k).and_then(Value::as_str);
        let Some(status) = s("status") else { continue };
        if s("state").is_some_and(|st| st != "live") {
            continue;
        }
        let who = short_agent(s("agent").unwrap_or("agent"));
        // Where it runs: its own name, else the workspace ("api / 2" -> "api"), else the folder
        let place = s("name").map(str::to_owned).or_else(|| {
            let ws = s("where")?.split(" / ").next()?.trim();
            (!ws.is_empty() && ws != "~").then(|| ws.to_owned())
        });
        let place = place.or_else(|| s("cwd").and_then(|c| c.rsplit('/').next()).map(str::to_owned));
        let label = match place {
            Some(p) if !p.is_empty() && p != who => format!("{who}·{p}"),
            _ => who.to_owned(),
        };
        push(&mut groups, State::parse(status), label);
    }
    Some(finish(groups))
}

fn read_snapshot() -> Option<Groups> {
    let out = Command::new("herdr").args(["api", "snapshot"]).output().ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let snap = v.get("result")?.get("snapshot")?;
    let label_of = |id: &str| -> Option<String> {
        snap.get("workspaces")?
            .as_array()?
            .iter()
            .find(|w| w.get("workspace_id").and_then(Value::as_str) == Some(id))?
            .get("label")?
            .as_str()
            .map(str::to_owned)
    };
    let mut groups: Groups = Vec::new();
    for a in snap.get("agents")?.as_array()? {
        let s = |k: &str| a.get(k).and_then(Value::as_str);
        let who = s("name").or(s("display_agent")).or(s("agent")).unwrap_or("agent").to_owned();
        let label = match s("workspace_id").and_then(label_of) {
            Some(ws) if ws != "~" && ws != who => format!("{who}·{ws}"),
            _ => who,
        };
        push(&mut groups, State::parse(s("agent_status").unwrap_or("unknown")), label);
    }
    Some(finish(groups))
}

/// 상태 줄 수 + 위아래 바닥 한 줄씩
pub fn floor_needed(groups: &Groups) -> usize {
    if groups.is_empty() { 0 } else { groups.len() + 2 }
}

/// 바닥 영역(맨 아래 `floor` 줄) 가운데에 상태 줄을 그린다.
pub fn draw(c: &mut Canvas, groups: &Groups, floor: usize, t: f32) {
    let n = groups.len().min(floor);
    if n == 0 {
        return;
    }
    let top = c.h - floor + (floor - n) / 2;
    let heads: Vec<String> =
        groups[..n].iter().map(|(st, labels)| format!(" {} {} {} ", st.style().0, st.name(), labels.len())).collect();
    let head_w = heads.iter().map(|h| h.chars().count()).max().unwrap_or(0) + 1;
    let bodies: Vec<Vec<Cell>> = groups[..n]
        .iter()
        .map(|(st, labels)| {
            let col = st.style().1;
            let mut body = Vec::new();
            for (i, label) in labels.iter().enumerate() {
                if i > 0 {
                    body.extend(to_cols("  ·  ", col.scale(0.55)));
                }
                body.extend(to_cols(label, col));
            }
            body
        })
        .collect();
    let widest = bodies.iter().map(Vec::len).max().unwrap_or(0);
    let box_w = (head_w + widest + 1).min(c.w.saturating_sub(4));
    let avail = box_w.saturating_sub(head_w + 1);
    let x0 = (c.w - box_w) / 2;
    const SPEED: f32 = 4.0; // 넘치는 줄이 흘러가는 속도 (칸/초)
    for (i, (((st, _), head), body)) in groups[..n].iter().zip(&heads).zip(&bodies).enumerate() {
        let y = top + i;
        let col = st.style().1;
        // 글자 둘레를 어둡게 비워서 숯불 위에서도 읽히게
        for x in x0.saturating_sub(2)..(x0 + box_w + 2).min(c.w) {
            c.put(x, y, Cell::BLANK);
        }
        c.blit(x0, y, &to_cols(head, col.scale(0.8)));
        let view: Vec<Cell> = if body.len() <= avail {
            body.clone()
        } else {
            // 넘치면 천천히 옆으로 흘러간다 (끝나면 처음부터 이어서)
            let mut lp = body.clone();
            lp.extend(to_cols("      ", col));
            let off = (t * SPEED) as usize % lp.len();
            let mut v: Vec<Cell> = lp[off..].iter().chain(&lp[..off]).take(avail).copied().collect();
            if v.first().is_some_and(|c| c.ch == Cell::CONT) {
                v[0].ch = ' '; // 넓은 글자의 뒤쪽 반으로 시작하면 비운다
            }
            if let Some(last) = v.last_mut()
                && crate::canvas::char_width(last.ch) == 2
            {
                last.ch = ' '; // 넓은 글자의 앞쪽 반으로 끝나면 비운다
            }
            v
        };
        c.blit(x0 + head_w, y, &view);
    }
}
