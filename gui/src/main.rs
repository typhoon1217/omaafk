//! omaafk's settings window: choose a scene from its picture, set how it runs, and start it.
//! Every change is saved at once to ~/.config/omaafk/config.toml, which the screensaver reads
//! when it starts. Colours follow the Omarchy theme, also while the window is open.

#[allow(dead_code)]
#[path = "../../src/hypr.rs"]
mod hypr;
mod settings;
#[allow(dead_code)]
#[path = "../../src/theme.rs"]
mod theme;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, FocusHandle, FontWeight, Image, ImageFormat, KeyDownEvent, ObjectFit,
    PathPromptOptions, Rgba, ScrollHandle, SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    img, prelude::*, px, rgba, size,
};
use hypr::Monitor;
use settings::{Config, Widget};
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use theme::Theme;

/// The window speaks Korean where the desktop does, and English elsewhere
static KOREAN: LazyLock<bool> = LazyLock::new(|| {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .is_some_and(|v| v.starts_with("ko"))
});

fn tr(en: &'static str, ko: &'static str) -> &'static str {
    if *KOREAN { ko } else { en }
}

struct Scene {
    mode: &'static str,
    name: &'static str,
    title: [&'static str; 2],
    kind: [&'static str; 2],
    picture: &'static [u8],
}

macro_rules! scene {
    ($mode:literal, $name:literal, $file:literal, $en:literal, $ko:literal, $kind:expr) => {
        Scene {
            mode: $mode,
            name: $name,
            title: [$en, $ko],
            kind: $kind,
            picture: include_bytes!(concat!("../assets/", $file, ".webp")),
        }
    };
}

const REAL: [&str; 2] = ["realistic", "실사풍"];
const TERMINAL: [&str; 2] = ["terminal", "터미널 글자"];
const SCENES: [Scene; 8] = [
    scene!("gpu", "aurora", "aurora", "Aurora", "오로라", REAL),
    scene!("gpu", "aquarium", "aquarium", "Aquarium", "베타 어항", REAL),
    scene!("gpu", "fire", "fire", "Fire", "불멍", REAL),
    scene!("gpu", "valley", "valley", "Mountain stream", "계곡", REAL),
    scene!("video", "", "video", "Video", "영상", ["your own", "내 영상"]),
    scene!("ascii", "fire", "ascii-fire", "Fire", "불멍", TERMINAL),
    scene!("ascii", "aquarium", "ascii-aquarium", "Aquarium", "어항", TERMINAL),
    scene!("ascii", "pet", "ascii-pet", "Sleepy dog", "강아지", TERMINAL),
];

fn find(mode: &str, name: &str) -> Option<usize> {
    SCENES.iter().position(|s| s.mode == mode && s.name == name)
}

/// The scene the config names, for all monitors or for one
fn chosen(c: &Config, monitor: Option<&Monitor>) -> usize {
    let mode = c.text("mode");
    let name = match (mode.as_str(), monitor) {
        ("video", _) => String::new(),
        ("gpu", Some(m)) => c.scene_on(m).0,
        _ => c.text(&format!("{mode}_scene")),
    };
    find(&mode, &name).unwrap_or(2)
}

struct Panel {
    /// or why it cannot be read
    config: Result<Config, String>,
    widgets: Vec<Widget>,
    monitors: Vec<Monitor>,
    /// The monitor scenes are being chosen for (its connector), or all of them
    only: Option<String>,
    installed: bool,
    theme: Theme,
    stamp: String,
    font: SharedString,
    pictures: Vec<Arc<Image>>,
    /// what went wrong last
    problem: Option<String>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

fn color([r, g, b]: [u8; 3], alpha: f32) -> Rgba {
    rgba(u32::from_be_bytes([r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8]))
}

/// The font the desktop uses for its own windows
fn font() -> SharedString {
    let out = Command::new("fc-match").args(["-f", "%{family[0]}", "monospace"]).output();
    let name = out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).filter(|n| !n.is_empty());
    name.unwrap_or_else(|| "monospace".into()).into()
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // the theme and the files may change under the open window
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                if this.update(cx, |p, cx| p.reload(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let config = Config::load().map_err(|e| e.to_string());
        let monitors = hypr::monitors();
        // where monitors differ already, begin with the one the window is on
        let differ = config.as_ref().is_ok_and(|c| c.text("mode") == "gpu" && monitors.iter().any(|m| c.scene_on(m).1));
        let here = monitors.iter().find(|m| m.focused).filter(|_| differ && monitors.len() > 1);
        Panel {
            only: here.map(|m| m.name.clone()),
            config,
            monitors,
            widgets: settings::widgets(),
            installed: settings::installed(),
            theme: theme::load(),
            stamp: theme::stamp(),
            font: font(),
            pictures: SCENES
                .iter()
                .map(|s| Arc::new(Image::from_bytes(ImageFormat::Webp, s.picture.to_vec())))
                .collect(),
            problem: None,
            focus,
            scroll: ScrollHandle::new(),
        }
    }

    /// Reads everything again, and draws the window anew if something is different
    fn reload(&mut self, cx: &mut Context<Self>) {
        let config = Config::load().map_err(|e| e.to_string());
        let (widgets, installed, stamp) = (settings::widgets(), settings::installed(), theme::stamp());
        if stamp != self.stamp {
            (self.theme, self.font) = (theme::load(), font());
        }
        let monitors = hypr::monitors();
        if (&config, &widgets, installed, &stamp) != (&self.config, &self.widgets, self.installed, &self.stamp)
            || !monitors.iter().map(|m| &m.name).eq(self.monitors.iter().map(|m| &m.name))
        {
            cx.notify();
        }
        self.monitors = monitors;
        (self.config, self.widgets, self.installed, self.stamp) = (config, widgets, installed, stamp);
    }

    fn done(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.problem = result.err();
        self.reload(cx);
        cx.notify();
    }

    fn set(&mut self, key: &str, value: impl Into<toml_edit::Value>, cx: &mut Context<Self>) {
        let result = match &mut self.config {
            Ok(c) => c.set(key, value).map_err(|e| e.to_string()),
            Err(e) => Err(e.clone()),
        };
        self.done(result, cx);
    }

    /// The monitor scenes are being chosen for; none if that is all of them
    fn monitor(&self) -> Option<&Monitor> {
        let only = self.only.as_ref().filter(|_| self.monitors.len() > 1)?;
        self.monitors.iter().find(|m| m.name == *only)
    }

    /// The scenes to choose from: videos and terminal scenes are for all monitors at once
    fn offered(&self) -> Vec<usize> {
        let one = self.monitor().is_some();
        (0..SCENES.len()).filter(|&i| !one || SCENES[i].mode == "gpu").collect()
    }

    fn choose(&mut self, i: usize, cx: &mut Context<Self>) {
        let s = &SCENES[i];
        if s.mode == "gpu" {
            let (one, all) = (self.monitor().cloned(), self.monitors.clone());
            let result = match (&mut self.config, one) {
                (Ok(c), Some(m)) => c.set_on(&m, s.name).map_err(|e| e.to_string()),
                (Ok(c), None) => c.set_everywhere(&all, s.name).map_err(|e| e.to_string()),
                (Err(e), _) => Err(e.clone()),
            };
            self.done(result, cx);
        } else if s.mode != "video" {
            self.set(&format!("{}_scene", s.mode), s.name, cx);
        }
        if self.problem.is_none() {
            self.set("mode", s.mode, cx);
        }
    }

    /// Starts the screensaver as Omarchy would. It ends with a key or the mouse, and never locks
    fn start(&mut self, cx: &mut Context<Self>) {
        use std::os::unix::process::CommandExt;
        let program = settings::omaafk();
        let child = Command::new(&program)
            .args(["screensaver", "force"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn();
        let result = child.map_err(|e| format!("{}: {e}", program.display())).map(|mut child| {
            std::thread::spawn(move || child.wait());
        });
        self.done(result, cx);
    }

    fn run(&mut self, args: &[&str], cx: &mut Context<Self>) {
        let program = settings::omaafk();
        let result = match Command::new(&program).args(args).stdin(Stdio::null()).output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
            Err(e) => Err(format!("{}: {e}", program.display())),
        };
        self.done(result, cx);
    }

    fn choose_video(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Choose a video", "영상 고르기").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = match answer.await {
                Ok(Ok(Some(paths))) => paths.first().and_then(|p| p.to_str().map(str::to_owned)).ok_or(None),
                Ok(Err(e)) => Err(Some(e.to_string())),
                _ => Err(None),
            };
            let _ = this.update(cx, |p, cx| match result {
                Ok(path) => p.set("video_file", path, cx),
                Err(Some(e)) => p.done(Err(e), cx),
                Err(None) => {}
            });
        })
        .detach();
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        let offered = self.offered();
        let now = self.config.as_ref().map_or(0, |c| chosen(c, self.monitor()));
        let at = offered.iter().position(|&i| i == now);
        match e.keystroke.key.as_str() {
            "left" => self.choose(offered[at.map_or(0, |n| (n + offered.len() - 1) % offered.len())], cx),
            "right" => self.choose(offered[at.map_or(0, |n| (n + 1) % offered.len())], cx),
            "enter" if !e.is_held => self.start(cx),
            "escape" | "q" => window.remove_window(),
            _ => {}
        }
    }

    // ---- how it looks ----

    fn fg(&self, alpha: f32) -> Rgba {
        color(self.theme.foreground, alpha)
    }

    fn accent(&self, alpha: f32) -> Rgba {
        color(self.theme.accent, alpha)
    }

    fn radius(&self) -> gpui::Pixels {
        px(self.theme.radius.min(12.0))
    }

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        strong: bool,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let (bg, over, ink) = if strong {
            (self.accent(1.0), self.accent(0.85), color(self.theme.background, 1.0))
        } else {
            (self.fg(0.07), self.fg(0.14), self.fg(1.0))
        };
        div()
            .id(id.into())
            .flex_none()
            .px_4()
            .py_2()
            .rounded(self.radius())
            .bg(bg)
            .text_color(ink)
            .when(strong, |d| d.font_weight(FontWeight::BOLD))
            .hover(move |d| d.bg(over))
            .active(|d| d.opacity(0.8))
            .cursor_pointer()
            .child(label.into())
            .on_click(cx.listener(move |p, _: &ClickEvent, _, cx| act(p, cx)))
            .into_any_element()
    }

    fn card(&self, i: usize, chosen: bool, cx: &mut Context<Self>) -> AnyElement {
        let s = &SCENES[i];
        let ko = *KOREAN as usize;
        let edge = if chosen { self.accent(1.0) } else { self.fg(0.10) };
        let over = if chosen { self.accent(1.0) } else { self.fg(0.40) };
        div()
            .id(("scene", i))
            .flex()
            .flex_col()
            .min_w_0()
            .rounded(self.radius())
            .overflow_hidden()
            .border_2()
            .border_color(edge)
            .bg(self.fg(0.05))
            .hover(move |d| d.border_color(over))
            .cursor_pointer()
            .child(img(self.pictures[i].clone()).flex_none().w_full().h(px(132.0)).object_fit(ObjectFit::Cover))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .when(chosen, |d| d.text_color(self.accent(1.0)))
                            .child(s.title[ko]),
                    )
                    .child(div().text_xs().text_color(self.fg(0.55)).child(s.kind[ko])),
            )
            .on_click(cx.listener(move |p, e: &ClickEvent, _, cx| {
                p.choose(i, cx);
                if e.click_count() == 2 {
                    p.start(cx);
                }
            }))
            .into_any_element()
    }

    fn switch(
        &self,
        id: impl Into<SharedString>,
        on: bool,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, bool, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        div()
            .id(id.into())
            .flex()
            .flex_none()
            .w(px(44.0))
            .h(px(24.0))
            .p(px(3.0))
            .rounded(self.radius())
            .bg(if on { self.accent(1.0) } else { self.fg(0.16) })
            .when(on, |d| d.justify_end())
            .cursor_pointer()
            .child(div().size(px(18.0)).rounded(self.radius() * 0.8).bg(if on {
                color(self.theme.background, 1.0)
            } else {
                self.fg(0.7)
            }))
            .on_click(cx.listener(move |p, _: &ClickEvent, _, cx| act(p, !on, cx)))
            .into_any_element()
    }

    /// One of a few values in a row. What the file says is offered too when it is none of them
    fn choice<T: Clone + PartialEq + ToString + 'static, L: Into<SharedString>>(
        &self,
        id: &'static str,
        now: T,
        options: Vec<(T, L)>,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, T, &mut Context<Self>) + Clone + 'static,
    ) -> AnyElement {
        let mut all: Vec<(T, SharedString)> = options.into_iter().map(|(v, l)| (v, l.into())).collect();
        if !all.iter().any(|(v, _)| *v == now) {
            all.push((now.clone(), now.to_string().into()));
        }
        div()
            .flex()
            .flex_none()
            .p(px(3.0))
            .gap(px(2.0))
            .rounded(self.radius())
            .bg(self.fg(0.07))
            .children(all.into_iter().enumerate().map(|(i, (v, label))| {
                let chosen = v == now;
                let over = self.fg(0.10);
                let act = act.clone();
                div()
                    .id((id, i))
                    .px_3()
                    .py_1()
                    .rounded(self.radius() * 0.8)
                    .cursor_pointer()
                    .map(|d| {
                        if chosen {
                            d.bg(self.accent(1.0)).text_color(color(self.theme.background, 1.0))
                        } else {
                            d.hover(move |d| d.bg(over))
                        }
                    })
                    .child(label)
                    .on_click(cx.listener(move |p, _: &ClickEvent, _, cx| act(p, v.clone(), cx)))
            }))
            .into_any_element()
    }

    fn row(&self, title: &'static str, hint: impl Into<SharedString>, control: AnyElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(self.fg(0.07))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(title)
                    .child(div().text_xs().text_color(self.fg(0.55)).child(hint.into())),
            )
            .child(control)
            .into_any_element()
    }

    fn heading(&self, text: &'static str) -> AnyElement {
        div().pt_5().pb_2().text_sm().text_color(self.fg(0.6)).child(text).into_any_element()
    }

    /// All monitors or one of them, each with the scene it shows
    fn monitor_tabs(&self, c: &Config, cx: &mut Context<Self>) -> AnyElement {
        let gpu = c.text("mode") == "gpu";
        let mut tabs = vec![(String::new(), SharedString::from(tr("All monitors", "모든 모니터")))];
        tabs.extend(self.monitors.iter().map(|m| {
            let scene = SCENES[chosen(c, Some(m))].title[*KOREAN as usize];
            let label = if gpu { format!("{} · {scene}", m.name) } else { m.name.clone() };
            (m.name.clone(), label.into())
        }));
        let now = self.monitor().map(|m| m.name.clone()).unwrap_or_default();
        let tabs = self.choice("monitor", now, tabs, cx, |p, v, cx| {
            p.only = Some(v).filter(|v| !v.is_empty());
            cx.notify();
        });
        div().flex().flex_wrap().pb_3().child(tabs).into_any_element()
    }

    fn options(&self, c: &Config, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let scene = &SCENES[chosen(c, self.monitor())];
        let mut rows = Vec::new();
        let tank = |m: &Monitor| c.scene_on(m).0 == "aquarium";
        if scene.mode == "gpu" && (scene.name == "aquarium" || self.monitors.iter().any(tank)) {
            let seasons = vec![
                ("auto".to_owned(), tr("today's", "오늘 날짜")),
                ("winter".to_owned(), tr("winter", "겨울")),
                ("spring".to_owned(), tr("spring", "봄")),
                ("summer".to_owned(), tr("summer", "여름")),
                ("autumn".to_owned(), tr("autumn", "가을")),
            ];
            let control = self.choice("season", c.text("season"), seasons, cx, |p, v, cx| p.set("season", v, cx));
            rows.push(self.row(
                tr("Season", "계절"),
                tr("What is seen through the window behind the tank", "어항 뒤 창밖 풍경"),
                control,
            ));
        }
        if scene.mode == "gpu" {
            let fps = vec![(15, "15"), (30, "30"), (60, "60")];
            let control = self.choice("fps", c.number("gpu_fps"), fps, cx, |p, v, cx| p.set("gpu_fps", v, cx));
            rows.push(self.row(
                tr("Frames per second", "초당 프레임"),
                tr("More is smoother, and works the GPU harder", "높을수록 부드럽지만 GPU를 더 씁니다"),
                control,
            ));
            let scale = vec![(2, tr("fine", "섬세")), (4, tr("normal", "보통")), (8, tr("light", "가볍게"))];
            let control = self.choice("scale", c.number("gpu_scale"), scale, cx, |p, v, cx| p.set("gpu_scale", v, cx));
            rows.push(self.row(
                tr("Detail", "세밀함"),
                tr("How finely light, fire and water are worked out", "빛·불·물을 얼마나 곱게 계산할지"),
                control,
            ));
        }
        if scene.mode == "video" {
            let file = c.text("video_file");
            let buttons = div()
                .flex()
                .gap_2()
                .when(!file.is_empty(), |d| {
                    d.child(self.button("video-default", tr("Fireplace", "벽난로로"), false, cx, |p, cx| {
                        p.set("video_file", "", cx)
                    }))
                })
                .child(self.button("video", tr("Choose…", "고르기…"), false, cx, |p, cx| p.choose_video(cx)))
                .into_any_element();
            let hint = if file.is_empty() {
                tr("The fireplace that comes with omaafk (omaafk fetch)", "omaafk 기본 벽난로 (omaafk fetch)").into()
            } else {
                SharedString::from(file)
            };
            rows.push(self.row(tr("Video", "영상 파일"), hint, buttons));
        }
        let status = self.switch("status", c.on("status"), cx, |p, on, cx| p.set("status", on, cx));
        rows.push(self.row(
            tr("Agent status", "에이전트 상태"),
            tr(
                "Scenes and widgets show what herdr's agents are doing",
                "herdr 에이전트 작업 상태를 장면과 위젯에 보여 줍니다",
            ),
            status,
        ));
        let pause = self.switch("pause", c.on("pause_wallpaper"), cx, |p, on, cx| p.set("pause_wallpaper", on, cx));
        rows.push(self.row(
            tr("Pause the animated wallpaper", "움직이는 배경화면 멈추기"),
            tr("While the screensaver is up, to save power", "화면 보호기가 떠 있는 동안 전력을 아낍니다"),
            pause,
        ));
        let auto = self.switch("auto", self.installed, cx, |p, on, cx| {
            p.run(&[if on { "install" } else { "uninstall" }], cx);
        });
        rows.push(self.row(
            tr("Start by itself when I am away", "자리를 비우면 자동으로 켜기"),
            tr(
                "Takes the place of Omarchy's screensaver. Off brings that one back",
                "Omarchy 기본 화면 보호기 대신 켜집니다. 끄면 원래대로 돌아갑니다",
            ),
            auto,
        ));
        rows
    }

    fn widget_chips(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.widgets.is_empty() {
            let label = tr("Set up the widgets", "위젯 준비하기");
            return div()
                .flex()
                .child(self.button("widgets-init", label, false, cx, |p, cx| p.run(&["widgets", "init"], cx)))
                .into_any_element();
        }
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(self.widgets.iter().enumerate().map(|(i, w)| {
                let (name, on) = (w.name.clone(), w.on);
                let over = if on { self.accent(0.30) } else { self.fg(0.12) };
                div()
                    .id(("widget", i))
                    .px_3()
                    .py_1()
                    .rounded(self.radius())
                    .border_1()
                    .border_color(if on { self.accent(1.0) } else { self.fg(0.15) })
                    .bg(if on { self.accent(0.18) } else { self.fg(0.03) })
                    .text_color(if on { self.fg(1.0) } else { self.fg(0.55) })
                    .hover(move |d| d.bg(over))
                    .cursor_pointer()
                    .child(w.name.clone())
                    .on_click(cx.listener(move |p, _: &ClickEvent, _, cx| {
                        let result = settings::set_widget(&name, !on).map_err(|e| e.to_string());
                        p.done(result, cx);
                    }))
            }))
            .into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = ((f32::from(window.viewport_size().width) - 48.0) / 215.0).clamp(1.0, 4.0) as u16;
        let mut body = div().flex().flex_none().flex_col().w_full().max_w(px(1000.0)).px_6().pb_6();
        match &self.config {
            Ok(c) => {
                let now = chosen(c, self.monitor());
                // all monitors: marked only where all of them show it
                let same = self.monitor().is_some() || self.monitors.iter().all(|m| chosen(c, Some(m)) == now);
                body = body
                    .child(self.heading(tr("Scene", "장면")))
                    .when(self.monitors.len() > 1, |d| d.child(self.monitor_tabs(c, cx)))
                    .child(div().grid().grid_cols(columns).gap_3().children(
                        self.offered().into_iter().map(|i| self.card(i, same && i == now, cx)).collect::<Vec<_>>(),
                    ))
                    .child(self.heading(tr("Options", "설정")))
                    .child(
                        div().flex().flex_col().rounded(self.radius()).bg(self.fg(0.035)).children(self.options(c, cx)),
                    );
                if SCENES[now].mode != "ascii" {
                    body = body.child(self.heading(tr("Widgets", "위젯"))).child(self.widget_chips(cx));
                }
            }
            Err(e) => {
                let file = settings::dir().join("config.toml");
                body = body.child(
                    div()
                        .mt_6()
                        .p_4()
                        .rounded(self.radius())
                        .bg(color(self.theme.red, 0.15))
                        .child(tr("The config file cannot be read:", "설정 파일을 읽을 수 없습니다:"))
                        .child(format!("{}\n{e}", file.display())),
                );
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(self.theme.background, 1.0))
            .text_color(self.fg(1.0))
            .font_family(self.font.clone())
            .text_size(px(self.theme.font_base + 2.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                div().flex().flex_none().justify_center().border_b_1().border_color(self.fg(0.10)).child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .max_w(px(1000.0))
                        .px_6()
                        .py_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_xl().font_weight(FontWeight::BOLD).child("omaafk"))
                                .child(div().text_xs().text_color(self.fg(0.55)).child(tr(
                                    "Changes are saved at once · any key ends the screensaver, it never locks",
                                    "바꾸면 바로 저장됩니다 · 아무 키나 누르면 꺼지고, 잠그지 않습니다",
                                ))),
                        )
                        .child(self.button("start", tr("Start now  ⏎", "지금 켜기  ⏎"), true, cx, |p, cx| {
                            p.start(cx)
                        })),
                ),
            )
            .when_some(self.problem.clone(), |d, problem| {
                d.child(div().flex_none().px_6().py_2().bg(color(self.theme.red, 0.2)).child(problem))
            })
            .child(
                div()
                    .id("body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(body),
            )
    }
}

const HELP: &str = "\
omaafk-gui: settings window for omaafk

  omaafk-gui                  open the window
  omaafk-gui --add-entry      put it into the app launcher
  omaafk-gui --remove-entry   take it out again
";

fn main() {
    let done = match std::env::args().nth(1).as_deref() {
        None => return open(),
        Some("--add-entry") => settings::add_entry(),
        Some("--remove-entry") => settings::remove_entry(),
        Some("-h" | "--help") => {
            print!("{HELP}");
            Ok(())
        }
        Some(other) => {
            eprint!("omaafk-gui: unknown option '{other}'\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = done {
        eprintln!("omaafk-gui: {e}");
        std::process::exit(1);
    }
}

fn open() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1080.0), px(820.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("omaafk".into()), ..Default::default() }),
                app_id: Some("omaafk-gui".into()),
                window_min_size: Some(size(px(420.0), px(360.0))),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Panel::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
