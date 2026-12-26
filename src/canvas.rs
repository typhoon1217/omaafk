//! 화면 한 장: 칸마다 글자와 색.

use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);

    pub fn lerp(self, o: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        Rgb(m(self.0, o.0), m(self.1, o.1), m(self.2, o.2))
    }

    pub fn scale(self, k: f32) -> Rgb {
        let f = |c: u8| (c as f32 * k).clamp(0.0, 255.0) as u8;
        Rgb(f(self.0), f(self.1), f(self.2))
    }
}

/// `ch == '\0'` 은 바로 왼쪽 넓은 글자(한글 등)가 차지한 두 번째 칸.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub bg: Rgb,
}

impl Cell {
    pub const BLANK: Cell = Cell { ch: ' ', fg: Rgb::BLACK, bg: Rgb::BLACK };
    pub const CONT: char = '\0';
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Canvas { w, h, cells: vec![Cell::BLANK; w * h] }
    }

    pub fn clear(&mut self) {
        self.cells.fill(Cell::BLANK);
    }

    /// 글자와 글자색을 쓴다. 배경색은 그대로 둔다.
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, ch: char, fg: Rgb) {
        if x < self.w && y < self.h {
            let c = &mut self.cells[y * self.w + x];
            c.ch = ch;
            c.fg = fg;
        }
    }

    #[inline]
    pub fn set_bg(&mut self, x: usize, y: usize, bg: Rgb) {
        if x < self.w && y < self.h {
            self.cells[y * self.w + x].bg = bg;
        }
    }

    /// 글자 하나를 배경색까지 통째로 쓴다.
    #[inline]
    pub fn put(&mut self, x: usize, y: usize, cell: Cell) {
        if x < self.w && y < self.h {
            self.cells[y * self.w + x] = cell;
        }
    }

    /// 여러 줄짜리 그림을 (x, y) 에 그린다. `transparent` 글자는 건너뛴다.
    pub fn sprite(&mut self, x: i32, y: i32, lines: &[&str], fg: Rgb, transparent: char) {
        for (dy, line) in lines.iter().enumerate() {
            for (dx, ch) in line.chars().enumerate() {
                let (px, py) = (x + dx as i32, y + dy as i32);
                if ch != transparent && px >= 0 && py >= 0 {
                    self.set(px as usize, py as usize, ch, fg);
                }
            }
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.w + x]
    }

    pub fn row(&self, y: usize) -> &[Cell] {
        &self.cells[y * self.w..(y + 1) * self.w]
    }

    /// 칸 목록을 (x, y) 부터 그린다. 화면 밖은 잘린다.
    pub fn blit(&mut self, x: usize, y: usize, cols: &[Cell]) {
        for (i, c) in cols.iter().enumerate() {
            self.put(x + i, y, *c);
        }
    }
}

pub fn char_width(ch: char) -> usize {
    ch.width().unwrap_or(0).max(1)
}

/// 문자열 → 화면 칸 목록. 넓은 글자는 (글자, CONT) 두 칸.
pub fn to_cols(text: &str, fg: Rgb) -> Vec<Cell> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        out.push(Cell { ch, fg, bg: Rgb::BLACK });
        if char_width(ch) == 2 {
            out.push(Cell { ch: Cell::CONT, fg, bg: Rgb::BLACK });
        }
    }
    out
}
