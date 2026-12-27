//! Wayland 화면: 모니터마다 layer-shell 표면을 띄운다.
//!
//!   scene    (Gpu 모드)   전체화면 GPU 장면. 키보드를 독점해서 입력을 받는다.
//!   catcher  (Video 모드) 영상(mpv 창) 위를 덮는 투명한 막. 입력만 받는다.
//!   widget                위젯 카드 (~/.config/omaafk/widgets/*.toml). 위젯마다 표면 하나.
//!
//! 스크린세이버 모드면 키를 누르거나 마우스를 움직이는 순간 끝난다.

mod betta;
mod fish;
mod foam;
mod gpu;
mod pieces;
mod tank;

use crate::args::Args;
use crate::config::Config;
use crate::status::{self, Herdr, Summary};
use crate::theme::{self, Theme};
use crate::widget::{self, Content, Ctx, Widget, layout, render::Renderer};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::EventLoop,
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Proxy, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use std::io;
use std::process::Child;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Gpu,
    Video,
}

struct Full {
    layer: LayerSurface,
    size: (u32, u32),
    configured: bool,
    target: Option<gpu::Target>,
    catcher_drawn: bool,
}

/// One widget on one monitor
struct WidgetSurf {
    idx: usize,
    layer: LayerSurface,
    /// The spec as laid out on this monitor (shape rules, fitted size and width)
    spec: widget::Spec,
    size: (u32, u32),
    pos: (i32, i32),
    configured: bool,
    /// Not placed yet, or does not fit on this monitor: nothing attached
    hidden: bool,
    scale: i32,
    /// What is on screen now (None = must redraw)
    last: Option<Content>,
}

/// Monitor size and the natural size of each card
type LayoutKey = ((u32, u32), Vec<(u32, u32)>);

struct PerOutput {
    output: wl_output::WlOutput,
    /// The GPU scene on this monitor
    scene: String,
    full: Option<Full>,
    widgets: Vec<WidgetSurf>,
    /// What the current layout was computed from: monitor size and natural card sizes
    layout_key: Option<LayoutKey>,
    /// The aquarium's betta on this screen, and when it last moved
    betta: Option<(betta::Betta, f32)>,
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    conn: Connection,

    mode: Mode,
    screens: Vec<PerOutput>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,

    gpu: Option<gpu::Gpu>,
    cfg: Config,
    /// --scene: on every monitor, whatever the config says
    scene: Option<String>,
    renderer: Renderer,
    owl_painter: crate::owl::Painter,
    widgets: Vec<Widget>,
    theme: Theme,
    herdr: Option<Herdr>,

    screensaver: bool,
    started: Instant,
    pointer_origin: Option<(f64, f64)>,
    exit: bool,
}

pub fn run(args: &Args, mode: Mode) -> io::Result<()> {
    run_with(args, mode, Vec::new())
}

/// `children`: 함께 끝나야 하는 프로세스 (영상 모드의 mpv). 하나라도 끝나면 같이 끝낸다.
pub fn run_with(args: &Args, mode: Mode, mut children: Vec<Child>) -> io::Result<()> {
    let cfg = crate::config::load();
    // Omarchy 의 pkill(SIGTERM) 을 받아도 mpv 같은 자식을 정리하고 끝나도록
    crate::screensaver::catch_signals();
    let conn = Connection::connect_to_env().map_err(io::Error::other)?;
    let (globals, queue) = registry_queue_init(&conn).map_err(io::Error::other)?;
    let qh: QueueHandle<App> = queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    WaylandSource::new(conn.clone(), queue).insert(event_loop.handle()).map_err(|e| io::Error::other(e.to_string()))?;

    let compositor = CompositorState::bind(&globals, &qh).map_err(io::Error::other)?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| io::Error::other("this compositor does not support wlr-layer-shell"))?;
    let shm = Shm::bind(&globals, &qh).map_err(io::Error::other)?;
    let pool = SlotPool::new(1 << 20, &shm).map_err(io::Error::other)?;

    let scale = args.num("--scale").unwrap_or(cfg.gpu_scale);
    let season = tank::season(args.value("--season").unwrap_or(&cfg.season));
    let fps: u32 = args.num("--fps").filter(|&f: &u32| f > 0).unwrap_or(cfg.gpu_fps);
    let seconds: Option<f32> = args.num("--seconds");
    let herdr = status::source(args, &cfg);

    let renderer = Renderer::new();
    let owl_painter = crate::owl::Painter::new(renderer.fonts.clone());
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        pool,
        conn: conn.clone(),
        mode,
        screens: Vec::new(),
        keyboard: None,
        pointer: None,
        gpu: (mode == Mode::Gpu).then(|| gpu::Gpu::new(scale, season)),
        cfg,
        scene: args.value("--scene").map(str::to_owned),
        renderer,
        owl_painter,
        widgets: if args.has("--no-panel") || args.has("--no-widgets") {
            Vec::new()
        } else {
            widget::load().into_iter().map(Widget::new).collect()
        },
        theme: theme::load(),
        herdr,
        screensaver: args.has("--screensaver"),
        started: Instant::now(),
        pointer_origin: None,
        exit: false,
    };

    let frame = Duration::from_secs_f64(1.0 / fps as f64);
    let mut next = Instant::now();
    let mut theme_stamp = theme::stamp();
    let mut theme_checked = Instant::now();
    while !app.exit {
        let wait = next.saturating_duration_since(Instant::now());
        if let Err(e) = event_loop.dispatch(Some(wait), &mut app) {
            let e: io::Error = e.into();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        if crate::screensaver::stopped() {
            break;
        }
        if seconds.is_some_and(|s| app.started.elapsed().as_secs_f32() > s) {
            break;
        }
        if children.iter_mut().any(|c| !matches!(c.try_wait(), Ok(None))) {
            break;
        }
        let now = Instant::now();
        if now < next {
            continue;
        }
        next = (next + frame).max(now);

        let groups = app.herdr.as_ref().map(Herdr::groups);
        if app.mode == Mode::Gpu {
            app.draw_scenes(groups.as_ref());
        }
        // Omarchy 테마가 바뀌면 위젯을 새 테마로 다시 그린다
        if theme_checked.elapsed() >= Duration::from_secs(2) {
            theme_checked = now;
            let st = theme::stamp();
            if st != theme_stamp {
                theme_stamp = st;
                app.theme = theme::load();
                app.widgets.iter().for_each(Widget::retheme);
                for scr in &mut app.screens {
                    scr.layout_key = None;
                    scr.widgets.iter_mut().for_each(|w| w.last = None);
                }
            }
        }
        app.draw_widgets(groups.as_ref());
        app.draw_catchers(&qh);
    }
    for c in &mut children {
        unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
        let _ = c.wait();
    }
    Ok(())
}

impl App {
    fn add_output(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.screens.iter().any(|s| s.output == output) {
            return;
        }
        let info = self.outputs.info(&output);
        let scale = info.as_ref().map(|i| i.scale_factor).unwrap_or(1);
        let (out_name, about) = info.map(|i| (i.name, i.description)).unwrap_or_default();
        let scene = self.scene.clone().unwrap_or_else(|| {
            self.cfg.scene_on(out_name.as_deref().unwrap_or_default(), about.as_deref().unwrap_or_default()).to_owned()
        });
        // 전체화면 표면 (GPU 장면 또는 투명 입력 막)
        let ns = if self.mode == Mode::Gpu { "omaafk-scene" } else { "omaafk-catcher" };
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(qh, surface, Layer::Overlay, Some(ns), Some(&output));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(if self.screensaver {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        });
        layer.set_size(0, 0);
        layer.commit();
        let full = Full { layer, size: (0, 0), configured: false, target: None, catcher_drawn: false };

        // 위젯 (나중에 만들어서 장면 위에 놓인다). 입력은 통과시킨다.
        let groups = self.herdr.as_ref().map(Herdr::groups);
        let cx = Ctx { groups: groups.as_ref(), afk: self.started.elapsed() };
        let mut widgets = Vec::new();
        for (idx, w) in self.widgets.iter().enumerate() {
            if !w.spec.on_output(out_name.as_deref()) {
                continue;
            }
            let surface = self.compositor.create_surface(qh);
            if let Ok(r) = Region::new(&self.compositor) {
                surface.set_input_region(Some(r.wl_region()));
            }
            surface.set_buffer_scale(scale);
            let layer = self.layer_shell.create_layer_surface(
                qh,
                surface,
                Layer::Overlay,
                Some("omaafk-widget"),
                Some(&output),
            );
            // 자리는 모니터 크기를 안 뒤 layout 이 정한다 (왼쪽 위 기준 절대 위치)
            let (w_, h_) = w.size(&self.renderer, &w.content(&cx), &self.theme, &w.spec);
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(w_, h_);
            layer.commit();
            widgets.push(WidgetSurf {
                idx,
                layer,
                spec: w.spec.clone(),
                size: (w_, h_),
                pos: (0, 0),
                configured: false,
                hidden: true,
                scale,
                last: None,
            });
        }
        self.screens.push(PerOutput { output, scene, full: Some(full), widgets, layout_key: None, betta: None });
    }

    fn draw_scenes(&mut self, groups: Option<&status::Groups>) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        let s = groups.map(Summary::of).unwrap_or_default();
        let mut agents = [0.0f32; 16];
        let each = groups.map(status::each_agent).unwrap_or_default();
        for (slot, st) in agents.iter_mut().zip(&each) {
            *slot = match st {
                status::State::Working => 2.0,
                status::State::Done => 3.0,
                status::State::Blocked => 4.0,
                _ => 1.0,
            };
        }
        let n = each.len().min(16) as f32;
        let t = self.started.elapsed().as_secs_f32();
        let mood = betta::Mood { working: s.working as u32, blocked: s.blocked as u32 };
        for (i, scr) in self.screens.iter_mut().enumerate() {
            let Some(full) = scr.full.as_mut().filter(|f| f.configured) else { continue };
            let Some(target) = full.target.as_mut() else { continue };
            let aspect = full.size.0 as f32 / full.size.1.max(1) as f32;
            let betta = if target.is_aquarium() {
                let (b, last) = scr.betta.get_or_insert_with(|| (betta::Betta::new(0x9e37_79b9 ^ i as u32), t));
                b.update(t - *last, mood, aspect);
                *last = t;
                Some(&*b)
            } else {
                None
            };
            let u = gpu::Uniforms {
                time: t,
                intensity: if s.total() == 0 { 0.5 } else { (0.35 + 0.13 * s.working as f32).min(1.0) },
                aspect: full.size.0 as f32 / full.size.1.max(1) as f32,
                alert: if s.blocked > 0 { 1.0 } else { 0.0 },
                n,
                res_y: (full.size.1 / target.scale).max(1) as f32,
                season: gpu.season() as f32,
                _pad: 0.0,
                agents,
                betta: betta.map_or([[0.0; 4]; 2], |b| b.params()),
            };
            gpu.render(target, u, betta);
        }
    }

    fn draw_widgets(&mut self, groups: Option<&status::Groups>) {
        if self.widgets.is_empty() {
            return;
        }
        let t = self.started.elapsed().as_secs_f32();
        let cx = Ctx { groups, afk: self.started.elapsed() };
        let contents: Vec<Content> = self.widgets.iter().map(|w| w.content(&cx)).collect();
        let (renderer, painter, theme, pool, widgets) =
            (&self.renderer, &self.owl_painter, &self.theme, &mut self.pool, &self.widgets);
        for scr in &mut self.screens {
            // 모니터 크기는 전체화면 표면의 크기로 안다 (회전·배율 반영된 논리 크기)
            let Some(full) = scr.full.as_ref().filter(|f| f.configured) else { continue };
            let (sw, sh) = full.size;
            let portrait = sh > sw;
            let natural: Vec<(u32, u32)> = scr
                .widgets
                .iter()
                .map(|ws| {
                    let c = &contents[ws.idx];
                    let w = &widgets[ws.idx];
                    if c.is_empty() { (0, 0) } else { w.size(renderer, c, theme, &w.spec) }
                })
                .collect();
            let key = ((sw, sh), natural);
            if scr.layout_key.as_ref() != Some(&key) {
                let specs: Vec<Option<widget::Spec>> = scr
                    .widgets
                    .iter()
                    .map(|ws| {
                        // 보여 줄 게 없는 위젯(재생 중인 곡이 없는 media 등)은 자리를 차지하지 않는다
                        if contents[ws.idx].is_empty() {
                            return None;
                        }
                        layout::for_shape(&widgets[ws.idx].spec, portrait)
                    })
                    .collect();
                let idxs: Vec<usize> = scr.widgets.iter().map(|ws| ws.idx).collect();
                let plans = layout::plan(sw as i32, sh as i32, &specs, |i, s| {
                    widgets[idxs[i]].size(renderer, &contents[idxs[i]], theme, s)
                });
                if std::env::var_os("OMAAFK_DEBUG_LAYOUT").is_some() {
                    eprintln!("omaafk: layout {sw}x{sh}");
                    for (ws, p) in scr.widgets.iter().zip(&plans) {
                        let spec = &widgets[ws.idx].spec;
                        eprintln!("  {:<16} {:?}", spec.name, p.as_ref().map(|(s, r)| (s.size, *r)));
                    }
                }
                for (ws, plan) in scr.widgets.iter_mut().zip(plans) {
                    match plan {
                        None => {
                            if !ws.hidden {
                                ws.layer.wl_surface().attach(None, 0, 0);
                                ws.layer.commit();
                                ws.hidden = true;
                            }
                        }
                        Some((spec, r)) => {
                            let size = (r.w as u32, r.h as u32);
                            let moved = ws.pos != (r.x, r.y);
                            let resized = ws.size != size;
                            ws.spec = spec;
                            ws.pos = (r.x, r.y);
                            ws.size = size;
                            if resized || moved || ws.hidden {
                                ws.layer.set_margin(r.y, 0, 0, r.x);
                                ws.layer.set_size(size.0, size.1);
                                ws.layer.commit();
                            }
                            if resized || ws.hidden {
                                ws.configured = false; // 새 크기로 configure 를 받은 뒤 그린다
                            }
                            ws.hidden = false;
                            ws.last = None;
                        }
                    }
                }
                scr.layout_key = Some(key);
            }
            for ws in &mut scr.widgets {
                if ws.hidden || !ws.configured {
                    continue;
                }
                let content = &contents[ws.idx];
                // 바뀐 게 없고 움직이는 것도 없으면 그대로 둔다
                let w = &widgets[ws.idx];
                if ws.last.as_ref() == Some(content) && !w.animating(renderer, content, theme, &ws.spec) {
                    continue;
                }
                let pm = w.paint(renderer, painter, content, theme, &ws.spec, t, ws.scale as f32);
                let (w, h) = (pm.width() as i32, pm.height() as i32);
                let Ok((buffer, canvas)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
                // tiny-skia: premultiplied RGBA -> Wayland ARGB8888 (little-endian BGRA)
                for (dst, src) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(pm.data().as_chunks::<4>().0) {
                    *dst = [src[2], src[1], src[0], src[3]];
                }
                let surf = ws.layer.wl_surface();
                surf.set_buffer_scale(ws.scale);
                surf.damage_buffer(0, 0, w, h);
                if buffer.attach_to(surf).is_ok() {
                    ws.layer.commit();
                    ws.last = Some(content.clone());
                }
            }
        }
    }

    /// 영상 모드의 투명 막: 한 번만 투명한 버퍼를 붙인다
    fn draw_catchers(&mut self, _qh: &QueueHandle<Self>) {
        if self.mode != Mode::Video {
            return;
        }
        for scr in &mut self.screens {
            let Some(full) = scr.full.as_mut().filter(|f| f.configured && !f.catcher_drawn) else { continue };
            let (w, h) = (full.size.0.max(1) as i32, full.size.1.max(1) as i32);
            let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            canvas.fill(0);
            let surf = full.layer.wl_surface();
            surf.damage_buffer(0, 0, w, h);
            if buffer.attach_to(surf).is_ok() {
                full.layer.commit();
                full.catcher_drawn = true;
            }
        }
    }

    fn activity(&mut self) {
        // 시작 직후 1초는 무시 (띄우자마자 꺼지지 않게)
        if self.screensaver && self.started.elapsed() > Duration::from_secs(1) {
            self.exit = true;
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        for ws in self.screens.iter_mut().flat_map(|s| &mut s.widgets) {
            if ws.layer.wl_surface() == surface {
                ws.scale = factor.max(1);
                ws.last = None;
            }
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_output(qh, output);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.screens.retain(|s| s.output != output);
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // 컴포지터가 전체화면 표면을 닫으면 (모니터가 빠지는 등) 그 모니터만 정리한다
        for scr in &mut self.screens {
            if scr.full.as_ref().is_some_and(|f| &f.layer == layer) {
                scr.full = None;
            }
            scr.widgets.retain(|w| &w.layer != layer);
        }
        if self.screens.iter().all(|s| s.full.is_none()) {
            self.exit = true;
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        cfg: LayerSurfaceConfigure,
        _: u32,
    ) {
        let display = self.conn.backend().display_ptr() as *mut std::ffi::c_void;
        for scr in &mut self.screens {
            if let Some(full) = scr.full.as_mut().filter(|f| &f.layer == layer) {
                let (w, h) = cfg.new_size;
                full.size = (w.max(1), h.max(1));
                full.configured = true;
                full.catcher_drawn = false;
                if let Some(gpu) = self.gpu.as_mut() {
                    if full.target.is_none() {
                        let surf = full.layer.wl_surface().id().as_ptr() as *mut std::ffi::c_void;
                        full.target = unsafe { gpu.target(&scr.scene, display, surf) };
                        if full.target.is_some() {
                            eprintln!("omaafk: {} on GPU {}", scr.scene, gpu.adapter_name());
                        }
                    }
                    if let Some(t) = full.target.as_mut() {
                        // 장면은 원래 흐릿하니 논리 크기로 충분하다 (배율 확대는 컴포지터가)
                        gpu.configure(t, full.size.0, full.size.1);
                    }
                }
            }
            for ws in scr.widgets.iter_mut().filter(|w| &w.layer == layer) {
                ws.configured = true;
                ws.last = None;
            }
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok();
        }
        if cap == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release();
        }
        if cap == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            p.release();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, ev: KeyEvent) {
        if self.screensaver {
            self.activity();
        } else if matches!(ev.keysym, Keysym::Escape | Keysym::q | Keysym::Q) {
            self.exit = true;
        }
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: u32,
    ) {
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for ev in events {
            match ev.kind {
                PointerEventKind::Enter { serial } => {
                    pointer.set_cursor(serial, None, 0, 0); // 포인터를 숨긴다
                    self.pointer_origin = Some(ev.position);
                }
                PointerEventKind::Motion { .. } => {
                    let (x, y) = ev.position;
                    let (ox, oy) = *self.pointer_origin.get_or_insert((x, y));
                    if (x - ox).abs() + (y - oy).abs() > 8.0 {
                        self.activity();
                    }
                }
                PointerEventKind::Press { .. } | PointerEventKind::Axis { .. } => self.activity(),
                _ => {}
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_keyboard!(App);
delegate_pointer!(App);
delegate_layer!(App);
delegate_registry!(App);
