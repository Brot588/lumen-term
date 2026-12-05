//! Terminal state: cell grid, pen, scrollback and the ANSI/VT parser glue.

use std::collections::VecDeque;

use unicode_width::UnicodeWidthChar;
use vte::{Params, Perform};

pub const SCROLLBACK_LIMIT: usize = 5000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Attrs {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub strike: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
    /// Second half of a double-width character.
    pub wide: bool,
    /// Index into `Terminal::hyperlinks` for OSC 8 links.
    pub link: Option<u32>,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            attrs: Attrs::default(),
            wide: false,
            link: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    pub cursor_x: usize,
    pub cursor_y: usize,
    pub saved_x: usize,
    pub saved_y: usize,
    pub scroll_top: usize,
    pub scroll_bottom: usize,
    pub wrap_next: bool,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); cols * rows],
            cursor_x: 0,
            cursor_y: 0,
            saved_x: 0,
            saved_y: 0,
            scroll_top: 0,
            scroll_bottom: rows,
            wrap_next: false,
        }
    }

    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        y * self.cols + x
    }

    #[inline]
    #[allow(dead_code)]
    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[self.idx(x, y)]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, cell: Cell) {
        if x < self.cols && y < self.rows {
            let i = self.idx(x, y);
            self.cells[i] = cell;
        }
    }

    #[inline]
    pub fn row(&self, y: usize) -> &[Cell] {
        let s = y * self.cols;
        &self.cells[s..s + self.cols]
    }

    pub fn clear_row(&mut self, y: usize) {
        let s = y * self.cols;
        for cell in &mut self.cells[s..s + self.cols] {
            *cell = Cell::default();
        }
    }

    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            *cell = Cell::default();
        }
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.wrap_next = false;
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        let mut next = Grid::new(cols, rows);
        let copy_rows = rows.min(self.rows);
        let copy_cols = cols.min(self.cols);
        for y in 0..copy_rows {
            let src = y * self.cols;
            let dst = y * cols;
            next.cells[dst..dst + copy_cols].copy_from_slice(&self.cells[src..src + copy_cols]);
        }
        next.cursor_x = self.cursor_x.min(cols - 1);
        next.cursor_y = self.cursor_y.min(rows - 1);
        next.saved_x = self.saved_x.min(cols - 1);
        next.saved_y = self.saved_y.min(rows - 1);
        next.scroll_top = 0;
        next.scroll_bottom = rows;
        *self = next;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Main,
    Alt,
}

pub struct Terminal {
    pub grid: Grid,
    saved_alt: Option<Grid>,
    screen: Screen,
    pub scrollback: VecDeque<Vec<Cell>>,
    pub scrollback_limit: usize,
    pub scroll_offset: usize,
    pub cursor_visible: bool,
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub auto_wrap: bool,
    pub title: String,
    /// Current working directory reported by the shell (OSC 7 / OSC 9;9).
    pub cwd: Option<String>,
    pub hyperlinks: Vec<String>,
    pub current_link: Option<u32>,
    /// DEC mouse tracking: 0 off, 1000 button, 1002 drag, 1003 any motion.
    pub mouse_mode: u16,
    pub mouse_sgr: bool,
    pub response: Vec<u8>,
    pub dirty: bool,
    pub bell: bool,
    pen_fg: Color,
    pen_bg: Color,
    pen_attrs: Attrs,
}

impl Terminal {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            grid: Grid::new(cols, rows),
            saved_alt: None,
            screen: Screen::Main,
            scrollback: VecDeque::with_capacity(256),
            scrollback_limit: SCROLLBACK_LIMIT,
            scroll_offset: 0,
            cursor_visible: true,
            app_cursor: false,
            bracketed_paste: false,
            auto_wrap: true,
            title: String::from("Lumen"),
            cwd: None,
            hyperlinks: Vec::new(),
            current_link: None,
            mouse_mode: 0,
            mouse_sgr: false,
            response: Vec::new(),
            dirty: true,
            bell: false,
            pen_fg: Color::Default,
            pen_bg: Color::Default,
            pen_attrs: Attrs::default(),
        }
    }

    pub fn cols(&self) -> usize {
        self.grid.cols
    }

    pub fn rows(&self) -> usize {
        self.grid.rows
    }

    /// Number of lines currently kept in scrollback.
    pub fn set_scrollback_limit(&mut self, limit: usize) {
        self.scrollback_limit = limit.clamp(100, 100_000);
        while self.scrollback.len() > self.scrollback_limit {
            self.scrollback.pop_front();
        }
    }

    pub fn history_len(&self) -> usize {
        self.scrollback.len()
    }

    /// A line in absolute history coordinates (scrollback first, then the grid).
    pub fn line_at(&self, index: usize) -> &[Cell] {
        if index < self.scrollback.len() {
            &self.scrollback[index]
        } else {
            self.grid
                .row((index - self.scrollback.len()).min(self.grid.rows - 1))
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.grid.resize(cols, rows);
        if let Some(alt) = &mut self.saved_alt {
            alt.resize(cols, rows);
        }
        self.scroll_offset = 0;
        self.dirty = true;
    }

    pub fn scroll(&mut self, delta: isize) {
        let max = self.scrollback.len();
        let next = (self.scroll_offset as isize + delta).clamp(0, max as isize) as usize;
        if next != self.scroll_offset {
            self.scroll_offset = next;
            self.dirty = true;
        }
    }

    /// A rendered line: `row` is 0..rows, `offset` lines scrolled back into history.
    pub fn visible_line(&self, row: usize, offset: usize) -> &[Cell] {
        let history = self.scrollback.len();
        let offset = offset.min(history);
        let start = history - offset;
        let idx = start + row;
        if idx < history {
            &self.scrollback[idx]
        } else {
            self.grid.row((idx - history).min(self.grid.rows - 1))
        }
    }

    pub fn cursor(&self, offset: usize) -> Option<(usize, usize)> {
        if offset != 0 || self.scroll_offset != 0 || !self.cursor_visible {
            return None;
        }
        Some((self.grid.cursor_x, self.grid.cursor_y))
    }

    fn push_scrollback(&mut self, row: &[Cell]) {
        if self.screen == Screen::Alt {
            return;
        }
        self.scrollback.push_back(row.to_vec());
        while self.scrollback.len() > self.scrollback_limit {
            self.scrollback.pop_front();
        }
    }

    pub fn scroll_up_region(&mut self, n: usize) {
        let top = self.grid.scroll_top;
        let bottom = self.grid.scroll_bottom.min(self.grid.rows);
        if bottom <= top {
            return;
        }
        for _ in 0..n.min(bottom - top) {
            if self.grid.scroll_top == 0 {
                let row: Vec<Cell> = self.grid.row(top).to_vec();
                self.push_scrollback(&row);
            }
            let cols = self.grid.cols;
            let start = top * cols;
            let end = (bottom - 1) * cols;
            self.grid
                .cells
                .copy_within((top + 1) * cols..bottom * cols, start);
            for cell in &mut self.grid.cells[end..end + cols] {
                *cell = Cell::default();
            }
        }
        self.grid.wrap_next = false;
        self.dirty = true;
    }

    pub fn scroll_down_region(&mut self, n: usize) {
        let top = self.grid.scroll_top;
        let bottom = self.grid.scroll_bottom.min(self.grid.rows);
        if bottom <= top {
            return;
        }
        for _ in 0..n.min(bottom - top) {
            let cols = self.grid.cols;
            self.grid
                .cells
                .copy_within(top * cols..(bottom - 1) * cols, (top + 1) * cols);
            for cell in &mut self.grid.cells[top * cols..top * cols + cols] {
                *cell = Cell::default();
            }
        }
        self.grid.wrap_next = false;
        self.dirty = true;
    }

    fn linefeed(&mut self) {
        if self.grid.cursor_y + 1 == self.grid.scroll_bottom {
            self.scroll_up_region(1);
        } else if self.grid.cursor_y + 1 < self.grid.rows {
            self.grid.cursor_y += 1;
        }
        self.grid.wrap_next = false;
        self.dirty = true;
    }

    fn reverse_index(&mut self) {
        if self.grid.cursor_y == self.grid.scroll_top {
            self.scroll_down_region(1);
        } else if self.grid.cursor_y > 0 {
            self.grid.cursor_y -= 1;
        }
        self.grid.wrap_next = false;
        self.dirty = true;
    }

    fn print(&mut self, c: char) {
        let width = c.width().unwrap_or(1);
        if width == 0 {
            return;
        }
        if self.grid.wrap_next && self.auto_wrap {
            self.grid.cursor_x = 0;
            self.linefeed();
        }
        self.grid.wrap_next = false;
        if width == 2 && self.grid.cursor_x + 1 >= self.grid.cols {
            if self.auto_wrap {
                self.grid.cursor_x = 0;
                self.linefeed();
            } else {
                return;
            }
        }
        let x = self.grid.cursor_x.min(self.grid.cols - 1);
        let y = self.grid.cursor_y.min(self.grid.rows - 1);
        let cell = Cell {
            ch: c,
            fg: self.pen_fg,
            bg: self.pen_bg,
            attrs: self.pen_attrs,
            wide: false,
            link: self.current_link,
        };
        self.grid.set(x, y, cell);
        if width == 2 {
            self.grid.set(
                x + 1,
                y,
                Cell {
                    ch: '\0',
                    wide: true,
                    ..cell
                },
            );
        }
        let nx = x + width;
        if nx >= self.grid.cols {
            self.grid.cursor_x = self.grid.cols - 1;
            self.grid.wrap_next = true;
        } else {
            self.grid.cursor_x = nx;
        }
        self.dirty = true;
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell = true,
            0x08 => {
                if self.grid.wrap_next {
                    self.grid.wrap_next = false;
                } else if self.grid.cursor_x > 0 {
                    self.grid.cursor_x -= 1;
                }
                self.dirty = true;
            }
            0x09 => {
                let x = (self.grid.cursor_x / 8 + 1) * 8;
                self.grid.cursor_x = x.min(self.grid.cols - 1);
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            0x0a | 0x0b | 0x0c => self.linefeed(),
            0x0d => {
                self.grid.cursor_x = 0;
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn reset_pen(&mut self) {
        self.pen_fg = Color::Default;
        self.pen_bg = Color::Default;
        self.pen_attrs = Attrs::default();
    }

    fn full_reset(&mut self) {
        self.grid.clear();
        self.scrollback.clear();
        self.scroll_offset = 0;
        self.reset_pen();
        self.cursor_visible = true;
        self.auto_wrap = true;
        self.app_cursor = false;
        self.bracketed_paste = false;
        if self.screen == Screen::Alt {
            self.screen = Screen::Main;
            self.saved_alt = None;
        }
        self.dirty = true;
    }

    fn erase_display(&mut self, mode: u16) {
        match mode {
            0 => {
                let (cx, cy) = (self.grid.cursor_x, self.grid.cursor_y);
                for x in cx..self.grid.cols {
                    self.grid.set(x, cy, Cell::default());
                }
                for y in cy + 1..self.grid.rows {
                    self.grid.clear_row(y);
                }
            }
            1 => {
                let (cx, cy) = (self.grid.cursor_x, self.grid.cursor_y);
                for y in 0..cy {
                    self.grid.clear_row(y);
                }
                for x in 0..=cx.min(self.grid.cols - 1) {
                    self.grid.set(x, cy, Cell::default());
                }
            }
            2 | 3 => {
                for y in 0..self.grid.rows {
                    self.grid.clear_row(y);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn erase_line(&mut self, mode: u16) {
        let y = self.grid.cursor_y;
        match mode {
            0 => {
                for x in self.grid.cursor_x..self.grid.cols {
                    self.grid.set(x, y, Cell::default());
                }
            }
            1 => {
                for x in 0..=self.grid.cursor_x.min(self.grid.cols - 1) {
                    self.grid.set(x, y, Cell::default());
                }
            }
            2 => self.grid.clear_row(y),
            _ => {}
        }
        self.dirty = true;
    }

    fn set_alt_screen(&mut self, on: bool, clear: bool) {
        if on && self.screen == Screen::Main {
            let mut alt = Grid::new(self.grid.cols, self.grid.rows);
            if !clear {
                alt.cells.copy_from_slice(&self.grid.cells);
            }
            let main = std::mem::replace(&mut self.grid, alt);
            self.saved_alt = Some(main);
            self.screen = Screen::Alt;
        } else if !on && self.screen == Screen::Alt {
            if let Some(main) = self.saved_alt.take() {
                self.grid = main;
            }
            self.screen = Screen::Main;
        }
        self.dirty = true;
    }

    fn sgr(&mut self, params: &Params) {
        let groups: Vec<Vec<u16>> = params.iter().map(|g| g.to_vec()).collect();
        if groups.is_empty() {
            self.reset_pen();
            return;
        }
        let mut i = 0;
        while i < groups.len() {
            let g = &groups[i];
            let code = g[0];
            match code {
                0 => self.reset_pen(),
                1 => self.pen_attrs.bold = true,
                2 => self.pen_attrs.dim = true,
                3 => self.pen_attrs.italic = true,
                4 => self.pen_attrs.underline = true,
                7 => self.pen_attrs.inverse = true,
                9 => self.pen_attrs.strike = true,
                21 | 22 => {
                    self.pen_attrs.bold = false;
                    self.pen_attrs.dim = false;
                }
                23 => self.pen_attrs.italic = false,
                24 => self.pen_attrs.underline = false,
                27 => self.pen_attrs.inverse = false,
                29 => self.pen_attrs.strike = false,
                30..=37 => self.pen_fg = Color::Indexed((code - 30) as u8),
                39 => self.pen_fg = Color::Default,
                40..=47 => self.pen_bg = Color::Indexed((code - 40) as u8),
                49 => self.pen_bg = Color::Default,
                90..=97 => self.pen_fg = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => self.pen_bg = Color::Indexed((code - 100 + 8) as u8),
                38 | 48 | 58 => {
                    // Extended colour: 38;5;n, 38;2;r;g;b or the colon form 38:2::r:g:b
                    let mut color = Color::Default;
                    if g.len() >= 2 {
                        match g[1] {
                            5 if g.len() >= 3 => color = Color::Indexed(g[2] as u8),
                            2 if g.len() >= 5 => {
                                color = Color::Rgb(g[2] as u8, g[3] as u8, g[4] as u8)
                            }
                            _ => {}
                        }
                    } else if i + 1 < groups.len() {
                        match groups[i + 1][0] {
                            5 if i + 2 < groups.len() => {
                                color = Color::Indexed(groups[i + 2][0] as u8);
                                i += 2;
                            }
                            2 if i + 4 < groups.len() => {
                                color = Color::Rgb(
                                    groups[i + 2][0] as u8,
                                    groups[i + 3][0] as u8,
                                    groups[i + 4][0] as u8,
                                );
                                i += 4;
                            }
                            _ => {}
                        }
                    }
                    if code == 38 {
                        self.pen_fg = color;
                    } else if code == 48 {
                        self.pen_bg = color;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        self.dirty = true;
    }

    fn csi(&mut self, params: &Params, intermediates: &[u8], action: char) {
        let private = intermediates.first() == Some(&b'?');
        let groups: Vec<Vec<u16>> = params.iter().map(|g| g.to_vec()).collect();
        let p = |i: usize, default: u16| -> u16 {
            groups
                .get(i)
                .and_then(|g| g.first())
                .copied()
                .unwrap_or(default)
        };
        let p1 = p(0, 1).max(1);
        match action {
            'm' => self.sgr(params),
            'H' | 'f' => {
                let row = p1 as usize - 1;
                let col = p(1, 1).max(1) as usize - 1;
                self.grid.cursor_y = (row + self.grid.scroll_top).min(self.grid.rows - 1);
                self.grid.cursor_x = col.min(self.grid.cols - 1);
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            'A' => {
                self.grid.cursor_y = self.grid.cursor_y.saturating_sub(p1 as usize);
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            'B' => {
                self.grid.cursor_y = (self.grid.cursor_y + p1 as usize).min(self.grid.rows - 1);
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            'C' => {
                self.grid.cursor_x = (self.grid.cursor_x + p1 as usize).min(self.grid.cols - 1);
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            'D' => {
                self.grid.cursor_x = self.grid.cursor_x.saturating_sub(p1 as usize);
                self.grid.wrap_next = false;
                self.dirty = true;
            }
            'E' => {
                self.grid.cursor_y = (self.grid.cursor_y + p1 as usize).min(self.grid.rows - 1);
                self.grid.cursor_x = 0;
                self.dirty = true;
            }
            'F' => {
                self.grid.cursor_y = self.grid.cursor_y.saturating_sub(p1 as usize);
                self.grid.cursor_x = 0;
                self.dirty = true;
            }
            'G' | '`' => {
                self.grid.cursor_x = (p1 as usize - 1).min(self.grid.cols - 1);
                self.dirty = true;
            }
            'd' => {
                self.grid.cursor_y = (p1 as usize - 1).min(self.grid.rows - 1);
                self.dirty = true;
            }
            'J' => self.erase_display(p(0, 0)),
            'K' => self.erase_line(p(0, 0)),
            'L' => {
                let n = p1 as usize;
                let y = self.grid.cursor_y;
                if y >= self.grid.scroll_top && y < self.grid.scroll_bottom {
                    let cols = self.grid.cols;
                    let bottom = self.grid.scroll_bottom;
                    self.grid
                        .cells
                        .copy_within(y * cols..(bottom - 1) * cols, (y + 1) * cols);
                    for cell in &mut self.grid.cells[y * cols..y * cols + cols] {
                        *cell = Cell::default();
                    }
                    let _ = n;
                }
                self.dirty = true;
            }
            'M' => {
                let n = p1 as usize;
                let y = self.grid.cursor_y;
                if y >= self.grid.scroll_top && y < self.grid.scroll_bottom {
                    let cols = self.grid.cols;
                    let bottom = self.grid.scroll_bottom;
                    self.grid
                        .cells
                        .copy_within((y + 1) * cols..bottom * cols, y * cols);
                    for cell in &mut self.grid.cells[(bottom - 1) * cols..bottom * cols] {
                        *cell = Cell::default();
                    }
                    let _ = n;
                }
                self.dirty = true;
            }
            'P' => {
                let n = p1 as usize;
                let y = self.grid.cursor_y;
                let x = self.grid.cursor_x;
                let cols = self.grid.cols;
                if x < cols {
                    let end = cols;
                    let from = (x + n).min(end);
                    let count = end - from;
                    self.grid
                        .cells
                        .copy_within(y * cols + from..y * cols + end, y * cols + x);
                    for cell in &mut self.grid.cells[y * cols + x + count..y * cols + end] {
                        *cell = Cell::default();
                    }
                }
                self.dirty = true;
            }
            '@' => {
                let n = p1 as usize;
                let y = self.grid.cursor_y;
                let x = self.grid.cursor_x;
                let cols = self.grid.cols;
                if x < cols {
                    let mov = n.min(cols - x);
                    self.grid
                        .cells
                        .copy_within(y * cols + x..y * cols + cols - mov, y * cols + x + mov);
                    for cell in &mut self.grid.cells[y * cols + x..y * cols + x + mov] {
                        *cell = Cell::default();
                    }
                }
                self.dirty = true;
            }
            'X' => {
                let n = p1 as usize;
                let y = self.grid.cursor_y;
                let start = self.grid.cursor_x;
                let end = (start + n).min(self.grid.cols);
                for x in start..end {
                    self.grid.set(x, y, Cell::default());
                }
                self.dirty = true;
            }
            'S' => self.scroll_up_region(p1 as usize),
            'T' => self.scroll_down_region(p1 as usize),
            'r' => {
                let top = p1 as usize - 1;
                let bottom = p(1, self.grid.rows as u16) as usize;
                if top < bottom && bottom <= self.grid.rows {
                    self.grid.scroll_top = top;
                    self.grid.scroll_bottom = bottom;
                    self.grid.cursor_x = 0;
                    self.grid.cursor_y = top;
                }
                self.dirty = true;
            }
            's' => {
                self.grid.saved_x = self.grid.cursor_x;
                self.grid.saved_y = self.grid.cursor_y;
            }
            'u' => {
                self.grid.cursor_x = self.grid.saved_x.min(self.grid.cols - 1);
                self.grid.cursor_y = self.grid.saved_y.min(self.grid.rows - 1);
                self.dirty = true;
            }
            'h' | 'l' => {
                let on = action == 'h';
                if private {
                    for g in &groups {
                        match g.first().copied().unwrap_or(0) {
                            25 => self.cursor_visible = on,
                            1 => self.app_cursor = on,
                            1049 | 1047 | 47 => self.set_alt_screen(on, true),
                            2004 => self.bracketed_paste = on,
                            1000 | 1002 | 1003 => {
                                self.mouse_mode = if on {
                                    g.first().copied().unwrap_or(0)
                                } else {
                                    0
                                };
                            }
                            1006 => self.mouse_sgr = on,
                            7 => self.auto_wrap = on,
                            _ => {}
                        }
                    }
                    self.dirty = true;
                }
            }
            'n' => {
                let mode = p(0, 0);
                if mode == 6 {
                    let row = self.grid.cursor_y + 1;
                    let col = self.grid.cursor_x + 1;
                    let s = format!("\x1b[{row};{col}R");
                    self.response.extend_from_slice(s.as_bytes());
                }
            }
            'c' => {
                if p(0, 0) == 0 {
                    self.response.extend_from_slice(b"\x1b[?1;2c");
                }
            }
            _ => {}
        }
    }
}

struct Performer<'a> {
    term: &'a mut Terminal,
}

impl Perform for Performer<'_> {
    fn print(&mut self, c: char) {
        self.term.print(c);
    }

    fn execute(&mut self, byte: u8) {
        self.term.execute(byte);
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        self.term.csi(params, intermediates, action);
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        match (intermediates.first().copied(), byte) {
            (None, b'7') => {
                self.term.grid.saved_x = self.term.grid.cursor_x;
                self.term.grid.saved_y = self.term.grid.cursor_y;
            }
            (None, b'8') => {
                self.term.grid.cursor_x = self.term.grid.saved_x.min(self.term.grid.cols - 1);
                self.term.grid.cursor_y = self.term.grid.saved_y.min(self.term.grid.rows - 1);
                self.term.dirty = true;
            }
            (None, b'D') => self.term.linefeed(),
            (None, b'E') => {
                self.term.grid.cursor_x = 0;
                self.term.linefeed();
            }
            (None, b'M') => self.term.reverse_index(),
            (None, b'c') => self.term.full_reset(),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if params.len() >= 2 && (params[0] == b"0" || params[0] == b"2") {
            let title = String::from_utf8_lossy(params[1]).trim().to_string();
            if !title.is_empty() {
                self.term.title = title;
            }
        }
        // OSC 8 ; params ; URI — hyperlink for subsequent cells.
        if params.len() >= 2 && params[0] == b"8" {
            if params.len() >= 3 {
                let uri = String::from_utf8_lossy(params[2]).trim().to_string();
                if uri.is_empty() {
                    self.term.current_link = None;
                } else {
                    let id = self.term.hyperlinks.len() as u32;
                    self.term.hyperlinks.push(uri);
                    self.term.current_link = Some(id);
                }
            } else {
                self.term.current_link = None;
            }
        }
        // OSC 7 ; file://host/path  — the usual shell cwd report.
        if params.len() >= 2 && params[0] == b"7" {
            let uri = String::from_utf8_lossy(params[1]);
            if let Some(path) = parse_file_uri(uri.trim()) {
                self.term.cwd = Some(path);
            }
        }
        // OSC 9 ; 9 ; C:\path  — Windows Terminal's cwd convention.
        if params.len() >= 3 && params[0] == b"9" && params[1] == b"9" {
            let path = String::from_utf8_lossy(params[2]).trim().to_string();
            if !path.is_empty() {
                self.term.cwd = Some(path);
            }
        }
    }
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_file_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let path = match rest.find('/') {
        Some(0) => rest.to_string(),
        Some(i) => rest[i..].to_string(),
        None => return None,
    };
    let decoded = percent_decode(&path);
    // Windows: file://host/C:/dir -> C:/dir
    let decoded = if decoded.len() > 2 && decoded.starts_with('/') && decoded.as_bytes()[2] == b':'
    {
        decoded[1..].to_string()
    } else {
        decoded
    };
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

pub struct Parser {
    inner: vte::Parser,
}

impl Parser {
    pub fn new() -> Self {
        Self {
            inner: vte::Parser::new(),
        }
    }

    pub fn advance(&mut self, term: &mut Terminal, bytes: &[u8]) {
        let mut performer = Performer { term };
        self.inner.advance(&mut performer, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_sets_colours() {
        let mut t = Terminal::new(20, 3);
        let mut p = Parser::new();
        p.advance(&mut t, b"\x1b[32mG\x1b[31mR\x1b[0mD");
        assert_eq!(t.grid.get(0, 0).fg, Color::Indexed(2), "green");
        assert_eq!(t.grid.get(1, 0).fg, Color::Indexed(1), "red");
        assert_eq!(t.grid.get(2, 0).fg, Color::Default, "default");
    }

    #[test]
    fn plain_text_is_default() {
        let mut t = Terminal::new(20, 3);
        let mut p = Parser::new();
        p.advance(&mut t, b"PS C:\\>");
        assert_eq!(t.grid.get(0, 0).fg, Color::Default);
        assert_eq!(t.grid.get(0, 0).ch, 'P');
    }

    #[test]
    fn dec_mouse_modes() {
        let mut t = Terminal::new(20, 3);
        let mut p = Parser::new();
        p.advance(&mut t, b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(t.mouse_mode, 1000);
        assert!(t.mouse_sgr);
        p.advance(&mut t, b"\x1b[?1002h");
        assert_eq!(t.mouse_mode, 1002);
        p.advance(&mut t, b"\x1b[?1000l");
        assert_eq!(t.mouse_mode, 0);
    }

    #[test]
    fn osc8_hyperlinks_cells() {
        let mut t = Terminal::new(20, 3);
        let mut p = Parser::new();
        p.advance(&mut t, b"\x1b]8;;https://example.com\x07A\x1b]8;;\x07B");
        assert_eq!(t.hyperlinks.len(), 1);
        assert_eq!(t.grid.get(0, 0).link, Some(0));
        assert_eq!(t.grid.get(1, 0).link, None);
    }

    #[test]
    fn truecolor_sets_rgb() {
        let mut t = Terminal::new(20, 3);
        let mut p = Parser::new();
        p.advance(&mut t, b"\x1b[38;2;255;140;0mX");
        assert_eq!(t.grid.get(0, 0).fg, Color::Rgb(255, 140, 0));
    }
}

#[cfg(test)]
mod osc_tests {
    use super::*;

    #[test]
    fn osc7_sets_cwd() {
        let mut term = Terminal::new(20, 5);
        let mut parser = Parser::new();
        parser.advance(
            &mut term,
            b"\x1b]7;file://HOST/C:/Users/me%20x/\xe9\xa1\xb9\xe7\x9b\xae\x07",
        );
        assert_eq!(term.cwd.as_deref(), Some("C:/Users/me x/项目"));
    }

    #[test]
    fn osc99_sets_cwd() {
        let mut term = Terminal::new(20, 5);
        let mut parser = Parser::new();
        parser.advance(&mut term, b"\x1b]9;9;C:\\Users\\me\x07");
        assert_eq!(term.cwd.as_deref(), Some("C:\\Users\\me"));
    }

    #[test]
    fn osc7_unix_path_stays_absolute() {
        let mut term = Terminal::new(20, 5);
        let mut parser = Parser::new();
        parser.advance(&mut term, b"\x1b]7;file://host/home/me/code\x07");
        assert_eq!(term.cwd.as_deref(), Some("/home/me/code"));
    }
}
