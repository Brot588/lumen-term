//! A single terminal pane: terminal state, parser and its ConPTY session.

use crate::pty;
use crate::term::{Parser, Terminal};

#[derive(Clone, Copy)]
pub struct Selection {
    pub start: (usize, usize),
    pub end: (usize, usize),
}

impl Selection {
    pub fn ordered(&self) -> ((usize, usize), (usize, usize)) {
        let (s, e) = (self.start, self.end);
        if s.1 < e.1 || (s.1 == e.1 && s.0 <= e.0) {
            (s, e)
        } else {
            (e, s)
        }
    }
}

pub struct Pane {
    pub id: u64,
    pub term: Terminal,
    pub parser: Parser,
    pub session: Option<pty::Session>,
    pub cols: usize,
    pub rows: usize,
    pub selection: Option<Selection>,
    pub selecting: bool,
    pub error: Option<String>,
    pub exited: bool,
}

impl Pane {
    pub fn spawn(
        id: u64,
        cols: usize,
        rows: usize,
        no_profile: bool,
        run: Option<String>,
        shell: Option<String>,
        shell_args: Vec<String>,
        cwd: Option<String>,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (session, error) = match pty::Session::spawn(
            cols as u16,
            rows as u16,
            no_profile,
            run,
            shell,
            &shell_args,
            cwd,
            wake,
        ) {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(format!("无法启动 shell: {e}"))),
        };
        Self {
            id,
            term: Terminal::new(cols, rows),
            parser: Parser::new(),
            session,
            cols,
            rows,
            selection: None,
            selecting: false,
            error,
            exited: false,
        }
    }

    pub fn send(&mut self, bytes: impl AsRef<[u8]>) {
        if let Some(s) = &mut self.session {
            s.write(bytes.as_ref());
        }
    }

    /// Drain pending output. Returns true when anything was parsed.
    pub fn pump(&mut self) -> bool {
        let mut got = false;
        if self
            .session
            .as_mut()
            .map(|s| s.exited_now())
            .unwrap_or(false)
        {
            self.exited = true;
        }
        if let Some(s) = &self.session {
            while let Some(chunk) = s.try_read() {
                if chunk.is_empty() {
                    self.exited = true;
                    continue;
                }
                self.parser.advance(&mut self.term, &chunk);
                got = true;
            }
        }
        if !self.term.response.is_empty() {
            let resp = std::mem::take(&mut self.term.response);
            self.send(resp);
        }
        got
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.resize(cols, rows);
        if let Some(s) = &mut self.session {
            s.resize(cols as u16, rows as u16);
        }
    }

    pub fn title(&self) -> String {
        let t = self.term.title.trim();
        if t.is_empty() {
            return "shell".to_string();
        }
        let lower = t.to_ascii_lowercase();
        if lower.ends_with(".exe") {
            let file = t
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            return match file.as_str() {
                "pwsh.exe" | "powershell.exe" => "PowerShell".to_string(),
                _ => file.trim_end_matches(".exe").to_string(),
            };
        }
        if t.contains('\\') || t.contains('/') {
            return "PowerShell".to_string();
        }
        t.to_string()
    }

    pub fn selection_text(&self) -> Option<String> {
        let sel = self.selection?;
        let ((sx, sy), (ex, ey)) = sel.ordered();
        let cols = self.term.cols();
        let mut out = String::new();
        for y in sy..=ey {
            if y >= self.term.rows() {
                break;
            }
            let line = self.term.grid.row(y);
            let from = if y == sy { sx } else { 0 };
            let to = (if y == ey { ex } else { cols - 1 }).min(cols - 1);
            let mut s = String::new();
            for x in from..=to {
                let cell = line[x];
                if cell.wide {
                    continue;
                }
                s.push(if cell.ch == '\0' { ' ' } else { cell.ch });
            }
            out.push_str(s.trim_end());
            if y != ey {
                out.push('\n');
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}
