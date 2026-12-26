//! Wayland 화면: 모니터마다 layer-shell 표면을 띄운다.
//!
//!   scene    (Gpu 모드)   전체화면 GPU 장면. 키보드를 독점해서 입력을 받는다.
//!   catcher  (Video 모드) 영상(mpv 창) 위를 덮는 투명한 막. 입력만 받는다.
//!   panel                 유리 패널 위젯 (시계 + herdr 상태). Hyprland 가 뒤를 흐리게 한다.
//!
//! 스크린세이버 모드면 키를 누르거나 마우스를 움직이는 순간 끝난다.

mod gpu;

use crate::args::Args;
use crate::panel::Painter;
use crate::status::{self, Herdr, Summary};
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

struct Panel {
    layer: LayerSurface,
    size: (u32, u32),
    configured: bool,
    scale: i32,
}

struct PerOutput {
    output: wl_output::WlOutput,
    full: Option<Full>,
    panel: Option<Panel>,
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
    painter: Painter,
    herdr: Option<Herdr>,
    show_panel: bool,
    panel_anchor: Anchor,

    screensaver: bool,
    started: Instant,
    pointer_origin: Option<(f64, f64)>,
    exit: bool,
}

fn panel_anchor(pos: &str) -> Anchor {
    match pos {
        "bottom-left" => Anchor::BOTTOM | Anchor::LEFT,
        "top-right" => Anchor::TOP | Anchor::RIGHT,
        "top-left" => Anchor::TOP | Anchor::LEFT,
        "bottom-center" => Anchor::BOTTOM,
        _ => Anchor::BOTTOM | Anchor::RIGHT,
    }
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

    let scene = args.value("--scene").unwrap_or(&cfg.gpu_scene).to_owned();
    let scale = args.num("--scale").unwrap_or(cfg.gpu_scale);
    let fps: u32 = args.num("--fps").filter(|&f: &u32| f > 0).unwrap_or(cfg.gpu_fps);
    let seconds: Option<f32> = args.num("--seconds");
    let herdr = status::source(args, &cfg);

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
        gpu: (mode == Mode::Gpu).then(|| gpu::Gpu::new(&scene, scale)),
        painter: Painter::new(),
        show_panel: !args.has("--no-panel"),
        herdr,
        panel_anchor: panel_anchor(&cfg.panel_position),
        screensaver: args.has("--screensaver"),
        started: Instant::now(),
        pointer_origin: None,
        exit: false,
    };

    let frame = Duration::from_secs_f64(1.0 / fps as f64);
    let mut next = Instant::now();
    let mut last_panel = Instant::now() - Duration::from_secs(10);
    let mut last_groups: Option<status::Groups> = None;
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
            app.draw_scenes(groups.as_ref().map(Summary::of).unwrap_or_default());
        }
        // 패널: 넘치는 줄이 흐를 때는 매 프레임, 아니면 상태가 바뀌거나 1초마다(시계)
        let animating = app.painter.animating(groups.as_ref());
        if app.show_panel && (animating || groups != last_groups || last_panel.elapsed() >= Duration::from_secs(1)) {
            app.draw_panels(groups.as_ref(), &qh);
            last_panel = now;
            last_groups = groups;
        }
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
        let scale = self.outputs.info(&output).map(|i| i.scale_factor).unwrap_or(1);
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

        // 유리 패널 (나중에 만들어서 위에 놓인다). 입력은 통과시킨다.
        let panel = self.show_panel.then(|| {
            let surface = self.compositor.create_surface(qh);
            if let Ok(r) = Region::new(&self.compositor) {
                surface.set_input_region(Some(r.wl_region()));
            }
            surface.set_buffer_scale(scale);
            let layer =
                self.layer_shell.create_layer_surface(qh, surface, Layer::Overlay, Some("omaafk-panel"), Some(&output));
            let empty = Vec::new();
            let (w, h) = self.painter.size(self.herdr.as_ref().map(|_| &empty));
            layer.set_anchor(self.panel_anchor);
            layer.set_margin(36, 40, 40, 40);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(w, h);
            layer.commit();
            Panel { layer, size: (w, h), configured: false, scale }
        });
        self.screens.push(PerOutput { output, full: Some(full), panel });
    }

    fn draw_scenes(&mut self, s: Summary) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        let t = self.started.elapsed().as_secs_f32();
        for scr in &mut self.screens {
            let Some(full) = scr.full.as_mut().filter(|f| f.configured) else { continue };
            let Some(target) = full.target.as_mut() else { continue };
            let u = gpu::Uniforms {
                time: t,
                intensity: if s.total() == 0 { 0.5 } else { (0.35 + 0.13 * s.working as f32).min(1.0) },
                aspect: full.size.0 as f32 / full.size.1.max(1) as f32,
                alert: if s.blocked > 0 { 1.0 } else { 0.0 },
            };
            gpu.render(target, u);
        }
    }

    fn draw_panels(&mut self, groups: Option<&status::Groups>, _qh: &QueueHandle<Self>) {
        for scr in &mut self.screens {
            let Some(p) = scr.panel.as_mut().filter(|p| p.configured) else { continue };
            let want = self.painter.size(groups);
            if want != p.size {
                p.size = want;
                p.layer.set_size(want.0, want.1);
                p.layer.commit();
                p.configured = false; // 새 크기로 configure 를 받은 뒤 그린다
                continue;
            }
            let pm = self.painter.paint(groups, p.scale as f32);
            let (w, h) = (pm.width() as i32, pm.height() as i32);
            let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            // tiny-skia: premultiplied RGBA -> Wayland ARGB8888 (little-endian BGRA)
            for (dst, src) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(pm.data().as_chunks::<4>().0) {
                *dst = [src[2], src[1], src[0], src[3]];
            }
            let surf = p.layer.wl_surface();
            surf.set_buffer_scale(p.scale);
            surf.damage_buffer(0, 0, w, h);
            if buffer.attach_to(surf).is_ok() {
                p.layer.commit();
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
        for scr in &mut self.screens {
            if let Some(p) = scr.panel.as_mut().filter(|p| p.layer.wl_surface() == surface) {
                p.scale = factor.max(1);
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
            if scr.panel.as_ref().is_some_and(|p| &p.layer == layer) {
                scr.panel = None;
            }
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
                        full.target = unsafe { gpu.target(display, surf) };
                        if full.target.is_some() {
                            eprintln!("omaafk: GPU {}", gpu.adapter_name());
                        }
                    }
                    if let Some(t) = full.target.as_mut() {
                        // 장면은 원래 흐릿하니 논리 크기로 충분하다 (배율 확대는 컴포지터가)
                        gpu.configure(t, full.size.0, full.size.1);
                    }
                }
            }
            if let Some(p) = scr.panel.as_mut().filter(|p| &p.layer == layer) {
                p.configured = true;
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
