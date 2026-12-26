//! 터미널 출력: 바뀐 줄만 다시 그리고, 한 프레임을 한 번에 쓴다.

use crate::canvas::{Canvas, Cell, Rgb};
use crossterm::{cursor, event, execute, terminal};
use std::io::{self, Write};

pub struct Term {
    out: io::Stdout,
    prev: Option<Canvas>,
    buf: Vec<u8>,
    mouse: bool,
}

impl Term {
    /// `mouse`: 마우스 움직임까지 받는다 (스크린세이버 모드에서 움직이면 종료하려고).
    pub fn enter(mouse: bool) -> io::Result<Self> {
        let mut out = io::stdout();
        terminal::enable_raw_mode()?;
        execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
        if mouse {
            execute!(out, event::EnableMouseCapture)?;
        }
        // 줄 끝 자동 줄바꿈을 끈다: 크기가 어긋나도 글자가 다음 줄로 밀리지 않게
        out.write_all(b"\x1b[?7l\x1b[48;2;0;0;0m\x1b[2J")?;
        out.flush()?;
        Ok(Term { out, prev: None, buf: Vec::with_capacity(1 << 16), mouse })
    }

    pub fn size() -> (usize, usize) {
        terminal::size().map(|(w, h)| (w as usize, h as usize)).unwrap_or((100, 30))
    }

    /// 크기가 바뀌면 다음 프레임은 전부 다시 그린다.
    pub fn invalidate(&mut self) {
        self.prev = None;
        self.buf.extend_from_slice(b"\x1b[48;2;0;0;0m\x1b[2J");
    }

    pub fn draw(&mut self, c: &Canvas) -> io::Result<()> {
        let buf = &mut self.buf;
        let mut last: Option<Rgb> = None;
        let mut last_bg: Option<Rgb> = None;
        let same_size = self.prev.as_ref().is_some_and(|p| p.w == c.w && p.h == c.h);
        for y in 0..c.h {
            let row = c.row(y);
            if same_size && self.prev.as_ref().unwrap().row(y) == row {
                continue;
            }
            write!(buf, "\x1b[{};1H", y + 1)?;
            for cell in row {
                if cell.ch == Cell::CONT {
                    continue; // 넓은 글자가 이미 두 칸을 차지했다
                }
                if last_bg != Some(cell.bg) {
                    let Rgb(r, g, b) = cell.bg;
                    write!(buf, "\x1b[48;2;{r};{g};{b}m")?;
                    last_bg = Some(cell.bg);
                }
                if last != Some(cell.fg) {
                    let Rgb(r, g, b) = cell.fg;
                    write!(buf, "\x1b[38;2;{r};{g};{b}m")?;
                    last = Some(cell.fg);
                }
                let mut tmp = [0u8; 4];
                buf.extend_from_slice(cell.ch.encode_utf8(&mut tmp).as_bytes());
            }
        }
        self.out.write_all(buf)?;
        self.out.flush()?;
        buf.clear();
        match &mut self.prev {
            Some(p) if same_size => p.cells.copy_from_slice(&c.cells),
            _ => self.prev = Some(Canvas { w: c.w, h: c.h, cells: c.cells.clone() }),
        }
        Ok(())
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        if self.mouse {
            let _ = execute!(self.out, event::DisableMouseCapture);
        }
        let _ = self.out.write_all(b"\x1b[0m\x1b[2J\x1b[?7h");
        let _ = execute!(self.out, cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}
