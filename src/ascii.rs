//! 터미널 모드: 장면을 글자로 그리고, 바닥에 herdr 상태 줄을 얹는다.

use crate::args::Args;
use crate::canvas::Canvas;
use crate::{scene, status, term};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::io;
use std::time::{Duration, Instant};

pub fn run(args: &Args) -> io::Result<()> {
    let cfg = crate::config::load();
    let name = args.value("--scene").map(str::to_owned).unwrap_or_else(|| cfg.ascii_scene.clone());
    let Some(mut scene) = scene::by_name(&name) else {
        return Err(io::Error::other(format!("no ascii scene '{name}' (try: {})", scene::NAMES.join(", "))));
    };
    let screensaver = args.has("--screensaver");
    let herdr = status::source(args, &cfg);
    let fps: u32 = args.num("--fps").filter(|&f| f > 0).unwrap_or(18);
    let seconds: Option<f32> = args.num("--seconds");

    let mut term = term::Term::enter(screensaver)?;
    let (mut w, mut h) = term::Term::size();
    let mut floor = scene.base_floor(h);
    scene.resize(w, h, floor);
    let mut canvas = Canvas::new(w, h);

    let frame = Duration::from_secs_f64(1.0 / fps as f64);
    let started = Instant::now();
    // 시작 직후의 잔여 입력/마우스 이벤트는 무시 (실행되자마자 꺼지지 않게)
    let grace = started + Duration::from_secs(1);
    let mut last = started;

    loop {
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;
        if seconds.is_some_and(|s| started.elapsed().as_secs_f32() > s) {
            return Ok(());
        }

        let groups = herdr.as_ref().map(|hd| hd.groups()).unwrap_or_default();
        scene.set_status(&status::Summary::of(&groups));
        // 상태 줄 수에 맞춰 바닥 높이를 바꾼다 (화면의 1/3 까지)
        let want = scene.base_floor(h).max(status::floor_needed(&groups)).min(h / 3).max(1);
        if want != floor {
            floor = want;
            scene.resize(w, h, floor);
        }

        scene.step(dt);
        canvas.clear();
        scene.render(&mut canvas);
        status::draw(&mut canvas, &groups, floor, started.elapsed().as_secs_f32());
        term.draw(&canvas)?;

        // 다음 프레임까지 입력을 기다린다
        let deadline = now + frame;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            if !event::poll(left)? {
                break;
            }
            let input = match event::read()? {
                Event::Resize(..) => {
                    // 이벤트에 실린 값 대신 실제 크기를 다시 묻는다 (연달아 바뀔 때 어긋나는 경우가 있다)
                    (w, h) = term::Term::size();
                    floor = scene.base_floor(h);
                    scene.resize(w, h, floor);
                    canvas = Canvas::new(w, h);
                    term.invalidate();
                    false
                }
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    screensaver
                        || matches!(k.code, KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc)
                        || (k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL))
                }
                Event::Mouse(_) => screensaver, // 움직이기만 해도 종료
                _ => false,
            };
            if input && Instant::now() > grace {
                return Ok(());
            }
        }
    }
}
