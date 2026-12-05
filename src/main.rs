#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::too_many_arguments,
    clippy::needless_range_loop,
    clippy::manual_range_patterns,
    clippy::collapsible_match,
    clippy::redundant_locals,
    clippy::chunks_exact_to_as_chunks,
    clippy::manual_c_str_literals
)]

//! Lumen — a small, good looking terminal written in Rust.
//!
//! Windows-first: ConPTY + PowerShell, tabs, splits, borderless window,
//! optional wallpaper or acrylic backdrop, IME aware.

mod config;
mod layout;
mod links;
mod pane;
mod pty;
mod state;
mod term;

use std::path::PathBuf;

use eframe::egui;
use egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Pos2, Rect, Stroke, TextureHandle, Vec2,
};

use config::{Config, Settings};
use layout::{Dir, Divider, NavDir, Tab};
use pane::{Pane, Selection};
use term::{Color, Terminal};

const PAD_TOP: f32 = 34.0;
const CHROME_H: f32 = 34.0;
const TAB_H: f32 = 26.0;
const RESIZE_EDGE: f32 = 6.0;
const GAP: f32 = 2.0;

const FG_DEFAULT: Color32 = Color32::from_rgb(0xd8, 0xde, 0xe9);
const BG_DEFAULT: Color32 = Color32::from_rgb(0x0f, 0x0f, 0x14);
const ACCENT: Color32 = Color32::from_rgb(0x89, 0xb4, 0xfa);
const LINK: Color32 = Color32::from_rgb(0x89, 0xb4, 0xfa);

#[derive(Clone)]
struct SpawnOpts {
    no_profile: bool,
    run: Option<String>,
    shell: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CursorStyle {
    Block,
    Bar,
    Underline,
}

fn parse_cursor(name: &str) -> CursorStyle {
    match name {
        "bar" | "beam" => CursorStyle::Bar,
        "underline" => CursorStyle::Underline,
        _ => CursorStyle::Block,
    }
}

#[derive(Clone, Copy)]
struct SearchMatch {
    pane: u64,
    line: usize,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BgMode {
    Dark,
    Lumen,
    Wallpaper,
    Acrylic,
}

#[derive(Clone, Copy)]
enum SettingsAction {
    Theme(usize),
    BgDark,
    BgWallpaper,
    BgLumen,
    BgAcrylic,
    FontUp,
    FontDown,
    Cursor(usize),
    DimUp,
    DimDown,
    ToggleBar,
    ScrollUp,
    ScrollDown,
    PadUp,
    PadDown,
    ProfileToggle,
    ShellCycle,
    Close,
}

struct TabDrag {
    index: usize,
    start_x: f32,
    moved: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BarMenuAction {
    NewTab,
    ToggleBar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabMenuAction {
    Close,
    CloseOthers,
    CloseRight,
    Rename,
}

struct PaneMenu {
    pane: u64,
    pos: Pos2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaneMenuAction {
    Copy,
    Paste,
    SelectAll,
    Clear,
    NewTab,
    SplitV,
    SplitH,
    ToggleBar,
}

struct TabMenu {
    index: usize,
    pos: Pos2,
    rename: Option<String>,
}

const THEMES: [&str; 5] = ["catppuccin", "tokyonight", "nord", "gruvbox", "dracula"];
const CURSORS: [&str; 3] = ["block", "bar", "underline"];

#[derive(Clone, Debug)]
struct Profile {
    id: String,
    name: String,
    program: PathBuf,
    args: Vec<String>,
}

fn decode_wsl_output(bytes: &[u8]) -> String {
    let zeros = bytes.iter().filter(|b| **b == 0).count();
    if bytes.len() >= 4 && zeros * 4 >= bytes.len() {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_start_matches('\u{feff}')
            .to_string()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(windows)]
fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(program);
    cmd.creation_flags(0x0800_0000);
    cmd
}

#[cfg(not(windows))]
fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    std::process::Command::new(program)
}

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let output = hidden_command("where.exe").arg(exe).output().ok()?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let path = PathBuf::from(line.trim());
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn wsl_home(program: &std::path::Path, distro: Option<&str>) -> Option<String> {
    let mut cmd = hidden_command(program);
    if let Some(distro) = distro {
        cmd.args(["-d", distro]);
    }
    let output = cmd.args(["-e", "sh", "-c", "echo $HOME"]).output().ok()?;
    let text = decode_wsl_output(&output.stdout);
    let home = text.lines().next()?.trim();
    home.starts_with('/').then(|| home.to_string())
}

fn basic_profiles() -> Vec<Profile> {
    let mut out = Vec::new();
    let mut push = |id: &str, name: &str, program: &str, args: &[&str]| {
        let path = PathBuf::from(program);
        if path.is_file() {
            out.push(Profile {
                id: id.to_string(),
                name: name.to_string(),
                program: path,
                args: args.iter().map(|a| a.to_string()).collect(),
            });
        }
    };
    let pwsh = {
        let fixed = PathBuf::from("C:/Program Files/PowerShell/7/pwsh.exe");
        if fixed.is_file() {
            Some(fixed)
        } else {
            find_on_path("pwsh.exe").or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .map(|p| p.join("Microsoft/WindowsApps/pwsh.exe"))
                    .filter(|p| p.is_file())
            })
        }
    };
    if let Some(path) = pwsh {
        push("pwsh", "PowerShell 7", path.to_string_lossy().as_ref(), &[]);
    }
    push(
        "powershell",
        "Windows PowerShell",
        "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe",
        &[],
    );
    push("cmd", "命令提示符", "C:/Windows/System32/cmd.exe", &[]);
    out
}

fn wsl_profiles() -> Vec<Profile> {
    let mut out: Vec<Profile> = Vec::new();
    let wsl = PathBuf::from("C:/Windows/System32/wsl.exe");
    if wsl.is_file() {
        if let Ok(output) = hidden_command(&wsl).args(["-l", "-q"]).output() {
            let text = decode_wsl_output(&output.stdout);
            let mut any = false;
            for line in text.lines() {
                let name = line
                    .trim()
                    .trim_matches(|c| c == '\0' || c == '\u{feff}')
                    .trim();
                if name.is_empty()
                    || name.len() > 48
                    || !name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
                {
                    continue;
                }
                if out.iter().any(|p| p.id == format!("wsl:{name}")) {
                    continue;
                }
                any = true;
                let mut args = vec!["-d".to_string(), name.to_string()];
                if let Some(home) = wsl_home(&wsl, Some(name)) {
                    args.push("--cd".to_string());
                    args.push(home);
                }
                out.push(Profile {
                    id: format!("wsl:{name}"),
                    name: format!("WSL · {name}"),
                    program: wsl.clone(),
                    args,
                });
            }
            if !any {
                let mut args = Vec::new();
                if let Some(home) = wsl_home(&wsl, None) {
                    args.push("--cd".to_string());
                    args.push(home);
                }
                out.push(Profile {
                    id: "wsl:default".to_string(),
                    name: "WSL 默认发行版".to_string(),
                    program: wsl.clone(),
                    args,
                });
            }
        }
    }
    out
}

#[cfg(test)]
fn detect_profiles() -> Vec<Profile> {
    let mut out = basic_profiles();
    out.extend(wsl_profiles());
    out
}

struct App {
    tabs: Vec<Tab>,
    active_tab: usize,
    next_id: u64,
    opts: SpawnOpts,
    font_size: f32,
    palette: [Color32; 16],
    acrylic_fill: u8,
    bg: Option<TextureHandle>,
    bg_refresh_at: f64,
    bg_wallpaper_path: Option<PathBuf>,
    bg_wallpaper_mtime: Option<std::time::SystemTime>,
    acrylic: bool,
    acrylic_applied: bool,
    cell_w: f32,
    cell_h: f32,
    tab_hits: Vec<(usize, Rect)>,
    tab_close_hits: Vec<(usize, Rect)>,
    plus_rect: Rect,
    plus_menu_rect: Rect,
    tab_scroll: f32,
    tab_scroll_max: f32,
    pane_rects: Vec<(u64, Rect)>,
    dividers: Vec<Divider>,
    drag_divider: Option<Divider>,
    links: Vec<(Rect, String)>,
    restart_hits: Vec<(u64, Rect)>,
    last_outer: Option<Rect>,
    last_inner: Vec2,
    crash_notice: Option<String>,
    crash_until: f64,
    search_open: bool,
    search_query: String,
    search_matches: Vec<SearchMatch>,
    search_index: usize,
    search_dirty: bool,
    search_pane: u64,
    tab_drag: Option<TabDrag>,
    tab_menu: Option<TabMenu>,
    bar_menu: Option<Pos2>,
    bar_menu_items: Vec<(Rect, BarMenuAction)>,
    bar_menu_box: Rect,
    menu_items: Vec<(Rect, TabMenuAction)>,
    menu_box: Rect,
    font_paths: Vec<PathBuf>,
    bg_path: Option<PathBuf>,
    config_path: Option<PathBuf>,
    config_mtime: Option<std::time::SystemTime>,
    last_config_check: f64,
    cli: Args,
    profiles: Vec<Profile>,
    profile_rx: Option<std::sync::mpsc::Receiver<Vec<Profile>>>,
    restore_queue: Vec<state::TabState>,
    restore_active: usize,
    restore_next_at: f64,
    default_profile: String,
    bg_dim: u8,
    new_menu: Option<Pos2>,
    new_menu_items: Vec<(Rect, usize)>,
    new_menu_box: Rect,
    cursor_shape: CursorStyle,
    cursor_blink: bool,
    pane_menu: Option<PaneMenu>,
    pane_menu_items: Vec<(Rect, PaneMenuAction)>,
    pane_menu_box: Rect,
    bell_pending: bool,
    bell_until: f64,
    frame_ms_sum: f64,
    frame_count: u32,
    safe_mode: bool,
    safe_until: f64,
    settings_open: bool,
    settings_actions: Vec<(Rect, SettingsAction)>,
    settings_panel: Rect,
    theme_name: String,
    theme_config: String,
    bg_mode: BgMode,
    settings_note: Option<String>,
    settings_note_until: f64,
    tab_bar_hidden: bool,
    padding: f32,
    scrollback: usize,
    mouse_pane: Option<u64>,
    mouse_button: Option<u8>,
    mouse_cell: Option<(usize, usize)>,
    window_checked: bool,
    hwnd: isize,
    ppp: f32,
    show_chrome: bool,
    ime_preedit: String,
    ime_rect: Rect,
    ime_allowed_sent: bool,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        saved: state::State,
        crash_notice: Option<String>,
        cli: Args,
        safe_mode: bool,
    ) -> Self {
        #[cfg(debug_assertions)]
        if std::env::var_os("LUMEN_CRASH_TEST").is_some() {
            panic!("LUMEN_CRASH_TEST");
        }
        install_fonts(&cc.egui_ctx, &settings.font_paths);
        let accent_ok = settings.acrylic && enable_acrylic(cc, settings.acrylic_tint);
        if settings.acrylic && !accent_ok {
            eprintln!("lumen: acrylic unavailable, falling back to opaque background");
        }

        let mut profiles = basic_profiles();
        if let Some(shell) = &settings.shell {
            let path = PathBuf::from(shell);
            if path.is_file() && !profiles.iter().any(|p| p.program == path) {
                profiles.push(Profile {
                    id: "custom".to_string(),
                    name: "自定义 Shell".to_string(),
                    program: path,
                    args: vec!["--cd".to_string(), "~".to_string()],
                });
            }
        }
        if profiles.is_empty() {
            profiles.push(Profile {
                id: "default".to_string(),
                name: "系统默认".to_string(),
                program: PathBuf::new(),
                args: Vec::new(),
            });
        }
        let (profile_tx, profile_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = profile_tx.send(wsl_profiles());
        });
        let default_profile = if profiles.iter().any(|p| p.id == settings.default_profile) {
            settings.default_profile.clone()
        } else {
            profiles[0].id.clone()
        };

        let mut app = Self {
            tabs: Vec::new(),
            active_tab: 0,
            next_id: 1,
            opts: SpawnOpts {
                no_profile: settings.no_profile,
                run: settings.run.clone(),
                shell: settings.shell.clone(),
            },
            font_size: settings.font_size,
            palette: settings.palette,
            acrylic_fill: settings.acrylic_fill,
            bg: settings
                .background
                .as_ref()
                .and_then(|p| load_background(&cc.egui_ctx, p)),
            bg_refresh_at: 0.0,
            bg_wallpaper_path: None,
            bg_wallpaper_mtime: None,
            acrylic: settings.acrylic && accent_ok,
            acrylic_applied: false,
            cell_w: 9.0,
            cell_h: 18.0,
            tab_hits: Vec::new(),
            tab_close_hits: Vec::new(),
            tab_scroll: 0.0,
            tab_scroll_max: 0.0,
            plus_rect: Rect::NOTHING,
            plus_menu_rect: Rect::NOTHING,
            pane_rects: Vec::new(),
            dividers: Vec::new(),
            drag_divider: None,
            links: Vec::new(),
            restart_hits: Vec::new(),
            last_outer: None,
            last_inner: Vec2::ZERO,
            crash_notice,
            crash_until: 0.0,
            search_open: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            search_dirty: false,
            search_pane: 0,
            tab_drag: None,
            tab_menu: None,
            bar_menu: None,
            bar_menu_items: Vec::new(),
            bar_menu_box: Rect::NOTHING,
            menu_items: Vec::new(),
            menu_box: Rect::NOTHING,
            font_paths: settings.font_paths.clone(),
            bg_path: settings.background.clone(),
            config_path: settings.config_path.clone(),
            config_mtime: settings
                .config_path
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .and_then(|m| m.modified().ok()),
            last_config_check: 0.0,
            cli,
            profiles,
            profile_rx: Some(profile_rx),
            restore_queue: Vec::new(),
            restore_active: 0,
            restore_next_at: 0.0,
            default_profile,
            bg_dim: settings.bg_dim,
            new_menu: None,
            new_menu_items: Vec::new(),
            new_menu_box: Rect::NOTHING,
            cursor_shape: parse_cursor(&settings.cursor_shape),
            cursor_blink: settings.cursor_blink,
            pane_menu: None,
            pane_menu_items: Vec::new(),
            pane_menu_box: Rect::NOTHING,
            bell_pending: false,
            bell_until: 0.0,
            frame_ms_sum: 0.0,
            frame_count: 0,
            safe_mode,
            safe_until: 0.0,
            settings_open: false,
            settings_actions: Vec::new(),
            settings_panel: Rect::NOTHING,
            theme_name: settings.theme_name.clone(),
            theme_config: settings.theme_config.clone(),
            bg_mode: if settings.acrylic {
                BgMode::Acrylic
            } else if settings.background.as_deref() == Some(std::path::Path::new("lumen")) {
                BgMode::Lumen
            } else if settings.background.is_some() {
                BgMode::Wallpaper
            } else {
                BgMode::Dark
            },
            settings_note: None,
            settings_note_until: 0.0,
            tab_bar_hidden: !settings.tab_bar,
            padding: settings.padding,
            scrollback: settings.scrollback_lines,
            mouse_pane: None,
            mouse_button: None,
            mouse_cell: None,
            window_checked: false,
            hwnd: window_hwnd(cc),
            ppp: 1.0,
            show_chrome: false,
            ime_preedit: String::new(),
            ime_rect: Rect::NOTHING,
            ime_allowed_sent: false,
        };
        let restore_active = saved.active_tab;
        let mut restore_queue = Vec::new();
        if !saved.tabs.is_empty() {
            let mut iter = saved.tabs.into_iter();
            if let Some(first) = iter.next() {
                app.restore_tab_from_state(&cc.egui_ctx, first);
            }
            restore_queue.extend(iter);
        }
        if restore_queue.is_empty() && !app.tabs.is_empty() {
            app.active_tab = restore_active.min(app.tabs.len() - 1);
        }
        app.restore_queue = restore_queue;
        app.restore_active = restore_active;
        if app.tabs.is_empty() {
            let pane = app.spawn_pane(&cc.egui_ctx, 120, 34);
            let profile = Some(app.default_profile.clone());
            app.tabs.push(Tab::new(pane, profile));
        }
        // The initial command only applies to the first pane.
        app.opts.run = None;
        for tab in &mut app.tabs {
            for pane in &mut tab.panes {
                pane.term.set_scrollback_limit(settings.scrollback_lines);
            }
        }
        app
    }

    fn apply_config(&mut self, ctx: &egui::Context, cfg: &Config) {
        let s = merge_settings(cfg, &self.cli);
        if s.font_size != self.font_size || s.font_paths != self.font_paths {
            install_fonts(ctx, &s.font_paths);
            self.font_size = s.font_size;
            self.font_paths = s.font_paths;
        }
        self.palette = s.palette;
        self.theme_name = s.theme_name.clone();
        self.theme_config = s.theme_config.clone();
        if s.background != self.bg_path {
            let mode = if s.acrylic {
                BgMode::Acrylic
            } else if s.background.as_deref() == Some(std::path::Path::new("lumen")) {
                BgMode::Lumen
            } else if s.background.is_some() {
                BgMode::Wallpaper
            } else {
                BgMode::Dark
            };
            self.bg = s.background.as_ref().and_then(|p| load_background(ctx, p));
            self.bg_path = s.background;
            self.bg_mode = mode;
        }
        self.cursor_shape = parse_cursor(&s.cursor_shape);
        self.cursor_blink = s.cursor_blink;
        self.scrollback = s.scrollback_lines;
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                pane.term.set_scrollback_limit(s.scrollback_lines);
            }
        }
        ctx.request_repaint();
    }

    fn restore_tab_from_state(&mut self, ctx: &egui::Context, ts: state::TabState) {
        let ids = layout::leaves(&ts.tree);
        if ids.is_empty() {
            return;
        }
        let panes_cwd: std::collections::HashMap<u64, Option<String>> =
            ts.panes.iter().map(|p| (p.id, p.cwd.clone())).collect();
        let profile_id = ts.profile.clone();
        let mut panes = Vec::new();
        for id in &ids {
            let cwd = panes_cwd.get(id).cloned().flatten();
            panes.push(self.spawn_pane_with_id(ctx, *id, 120, 34, profile_id.as_deref(), cwd));
        }
        let active = if ids.contains(&ts.active) {
            ts.active
        } else {
            ids[0]
        };
        let profile = profile_id.or_else(|| Some(self.default_profile.clone()));
        self.tabs.push(Tab {
            panes,
            root: ts.tree,
            active,
            manual_title: ts.title,
            profile,
        });
    }

    fn spawn_pane(&mut self, ctx: &egui::Context, cols: usize, rows: usize) -> Pane {
        let profile = self.default_profile.clone();
        self.spawn_pane_profile(ctx, cols, rows, Some(profile))
    }

    fn spawn_pane_profile(
        &mut self,
        ctx: &egui::Context,
        cols: usize,
        rows: usize,
        profile: Option<String>,
    ) -> Pane {
        let id = self.next_id;
        self.next_id += 1;
        let cwd = self
            .tabs
            .get(self.active_tab)
            .and_then(|t| t.pane(t.active))
            .and_then(|p| p.term.cwd.clone());
        self.spawn_pane_with_id(ctx, id, cols, rows, profile.as_deref(), cwd)
    }

    fn spawn_pane_with_id(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        cols: usize,
        rows: usize,
        profile: Option<&str>,
        cwd: Option<String>,
    ) -> Pane {
        self.next_id = self.next_id.max(id + 1);
        let profile = profile
            .and_then(|id| self.profiles.iter().find(|p| p.id == id))
            .or_else(|| self.profiles.iter().find(|p| p.id == self.default_profile));
        let shell = profile
            .as_ref()
            .filter(|p| !p.program.as_os_str().is_empty())
            .map(|p| p.program.to_string_lossy().into_owned())
            .or_else(|| self.opts.shell.clone());
        let args = profile.as_ref().map(|p| p.args.clone()).unwrap_or_default();
        let title = profile
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Lumen".to_string());
        let wake_ctx = ctx.clone();
        let mut pane = Pane::spawn(
            id,
            cols,
            rows,
            self.opts.no_profile,
            self.opts.run.clone(),
            shell,
            args,
            cwd,
            move || wake_ctx.request_repaint(),
        );
        pane.term.title = title;
        pane
    }

    fn active_tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    fn active_tab_mut(&mut self) -> &mut Tab {
        let i = self.active_tab;
        &mut self.tabs[i]
    }

    fn active_pane(&self) -> &Pane {
        self.active_tab().active_pane()
    }

    fn active_pane_mut(&mut self) -> &mut Pane {
        self.active_tab_mut().active_pane_mut()
    }

    fn snapshot(&self) -> state::State {
        let mut width = self.last_inner.x.max(520.0);
        let mut height = self.last_inner.y.max(340.0);
        let mut x = self.last_outer.map(|r| r.min.x);
        let mut y = self.last_outer.map(|r| r.min.y);
        if let Some((wx, wy, ww, wh)) = window_rect(self.hwnd) {
            let ppp = self.ppp.max(1.0);
            if ww > 0.0 && wh > 0.0 {
                width = (ww / ppp).max(520.0);
                height = (wh / ppp).max(340.0);
                x = Some(wx / ppp);
                y = Some(wy / ppp);
            }
        }
        state::State {
            version: state::VERSION,
            width,
            height,
            x,
            y,
            active_tab: self.active_tab,
            tabs: self
                .tabs
                .iter()
                .map(|t| state::TabState {
                    active: t.active,
                    tree: t.root.clone(),
                    panes: t
                        .panes
                        .iter()
                        .map(|p| state::PaneState {
                            id: p.id,
                            cwd: p.term.cwd.clone(),
                        })
                        .collect(),
                    title: t.manual_title.clone(),
                    profile: t.profile.clone(),
                })
                .collect(),
        }
    }

    fn save_state(&self) {
        if !self.tabs.is_empty() {
            state::save(&self.snapshot());
        }
    }

    fn commit_tab_rename(&mut self) {
        let Some(menu) = self.tab_menu.take() else {
            return;
        };
        let Some(text) = menu.rename else {
            return;
        };
        let trimmed = text.trim().to_string();
        if let Some(tab) = self.tabs.get_mut(menu.index) {
            tab.manual_title = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }
        self.save_state();
    }

    fn update_tab_drag(&mut self, pos: Pos2, down: bool, released: bool) -> bool {
        let Some((idx, moved, start_x)) = self
            .tab_drag
            .as_ref()
            .map(|d| (d.index, d.moved, d.start_x))
        else {
            return false;
        };
        if down {
            let moved = moved || (pos.x - start_x).abs() > 6.0;
            if let Some(d) = self.tab_drag.as_mut() {
                d.moved = moved;
            }
            if moved {
                let next = self
                    .tab_hits
                    .iter()
                    .find(|(i, _)| *i == idx + 1)
                    .map(|(_, r)| *r);
                let prev = self
                    .tab_hits
                    .iter()
                    .find(|(i, _)| *i + 1 == idx)
                    .map(|(_, r)| *r);
                let mut target = idx;
                if let Some(n) = next {
                    if pos.x > n.center().x {
                        target = idx + 1;
                    }
                }
                if let Some(p) = prev {
                    if pos.x < p.center().x {
                        target = idx.saturating_sub(1);
                    }
                }
                if target != idx {
                    self.tabs.swap(idx, target);
                    if self.active_tab == idx {
                        self.active_tab = target;
                    } else if self.active_tab == target {
                        self.active_tab = idx;
                    }
                    if let Some(d) = self.tab_drag.as_mut() {
                        d.index = target;
                    }
                    self.save_state();
                }
            }
            true
        } else if released {
            if let Some(d) = self.tab_drag.take() {
                if !d.moved {
                    self.active_tab = d.index;
                }
                return true;
            }
            false
        } else {
            false
        }
    }

    fn apply_bar_menu(&mut self, action: BarMenuAction, ctx: &egui::Context) {
        self.bar_menu = None;
        match action {
            BarMenuAction::NewTab => self.new_tab(ctx),
            BarMenuAction::ToggleBar => self.toggle_tab_bar(ctx),
        }
    }

    fn paint_new_menu(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        self.new_menu_items.clear();
        let Some(mut pos) = self.new_menu else {
            self.new_menu_box = Rect::NOTHING;
            return;
        };
        let w = 250.0;
        let h = self.profiles.len() as f32 * 30.0 + 10.0;
        pos.x = pos.x.min(rect.right() - w - 8.0).max(rect.left() + 8.0);
        pos.y = pos.y.min(rect.bottom() - h - 8.0).max(rect.top() + 8.0);
        let box_rect = Rect::from_min_size(pos, Vec2::new(w, h));
        self.new_menu_box = box_rect;
        painter.rect_filled(
            box_rect,
            9.0,
            Color32::from_rgba_unmultiplied(18, 18, 26, 247),
        );
        painter.rect_stroke(
            box_rect,
            9.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(30)),
        );
        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        for (i, profile) in self.profiles.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    box_rect.left() + 4.0,
                    box_rect.top() + 5.0 + 30.0 * i as f32,
                ),
                Vec2::new(w - 8.0, 28.0),
            );
            if r.contains(hover) {
                painter.rect_filled(r, 5.0, Color32::from_white_alpha(14));
            }
            let label = if profile.id == self.default_profile {
                format!("{}  ·  默认", profile.name)
            } else {
                profile.name.clone()
            };
            painter.text(
                Pos2::new(r.left() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.5),
                Color32::from_rgb(0xd8, 0xde, 0xe9),
            );
            self.new_menu_items.push((r, i));
        }
    }

    fn paint_bar_menu(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        self.bar_menu_items.clear();
        let Some(mut pos) = self.bar_menu else {
            self.bar_menu_box = Rect::NOTHING;
            return;
        };
        let items = [
            (BarMenuAction::NewTab, "新建标签"),
            (BarMenuAction::ToggleBar, "隐藏标签栏"),
        ];
        let w = 150.0;
        let h = items.len() as f32 * 30.0 + 10.0;
        pos.x = pos.x.min(rect.right() - w - 8.0).max(rect.left() + 8.0);
        pos.y = pos.y.min(rect.bottom() - h - 8.0).max(rect.top() + 8.0);
        let box_rect = Rect::from_min_size(pos, Vec2::new(w, h));
        self.bar_menu_box = box_rect;
        painter.rect_filled(
            box_rect,
            9.0,
            Color32::from_rgba_unmultiplied(18, 18, 26, 246),
        );
        painter.rect_stroke(
            box_rect,
            9.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
        );
        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        for (i, (action, label)) in items.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    box_rect.left() + 4.0,
                    box_rect.top() + 5.0 + 30.0 * i as f32,
                ),
                Vec2::new(w - 8.0, 28.0),
            );
            if r.contains(hover) {
                painter.rect_filled(r, 5.0, Color32::from_white_alpha(14));
            }
            painter.text(
                Pos2::new(r.left() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                *label,
                FontId::proportional(12.5),
                Color32::from_rgb(0xd8, 0xde, 0xe9),
            );
            self.bar_menu_items.push((r, *action));
        }
    }

    fn apply_tab_menu(&mut self, action: TabMenuAction) {
        let Some(menu) = self.tab_menu.take() else {
            return;
        };
        let idx = menu.index;
        match action {
            TabMenuAction::Close => {
                if self.tabs.len() > 1 {
                    self.close_tab(idx);
                }
            }
            TabMenuAction::CloseOthers => {
                if self.tabs.len() > 1 {
                    let keep = self.tabs.remove(idx);
                    self.tabs = vec![keep];
                    self.active_tab = 0;
                    self.save_state();
                }
            }
            TabMenuAction::CloseRight => {
                if idx + 1 < self.tabs.len() {
                    self.tabs.truncate(idx + 1);
                    self.active_tab = self.active_tab.min(self.tabs.len() - 1);
                    self.save_state();
                }
            }
            TabMenuAction::Rename => {
                self.search_open = false;
                self.tab_menu = Some(TabMenu {
                    index: idx,
                    pos: menu.pos,
                    rename: Some(String::new()),
                });
            }
        }
    }

    fn open_search(&mut self) {
        self.search_open = true;
        self.search_query.clear();
        self.search_matches.clear();
        self.search_index = 0;
        self.search_dirty = false;
        self.search_pane = self.active_pane().id;
    }

    fn close_search(&mut self) {
        self.search_open = false;
        self.search_matches.clear();
        self.search_query.clear();
    }

    fn jump_to_match(&mut self, index: usize) {
        if self.search_matches.is_empty() {
            return;
        }
        let len = self.search_matches.len();
        self.search_index = index % len;
        let m = self.search_matches[self.search_index];
        let history = self.active_pane().term.history_len();
        let offset = history.saturating_sub(m.line).min(history);
        if let Some(p) = self.tabs[self.active_tab].pane_mut(m.pane) {
            p.term.scroll_offset = offset;
        }
    }

    fn step_search(&mut self, back: bool) {
        if self.search_matches.is_empty() {
            return;
        }
        let len = self.search_matches.len();
        let next = if back {
            (self.search_index + len - 1) % len
        } else {
            (self.search_index + 1) % len
        };
        self.jump_to_match(next);
    }

    fn refresh_search(&mut self) {
        self.search_matches.clear();
        self.search_index = 0;
        if !self.search_open {
            self.search_dirty = false;
            return;
        }
        let needle = self.search_query.to_ascii_lowercase();
        if needle.is_empty() {
            self.search_dirty = false;
            return;
        }
        let (pane_id, history, rows) = {
            let p = self.active_pane();
            (p.id, p.term.history_len(), p.term.rows())
        };
        let total = history + rows;
        'outer: for abs in 0..total {
            let found: Vec<(usize, usize)> = {
                let cells = self.active_pane().term.line_at(abs);
                let mut text = String::new();
                let mut col_at = Vec::new();
                for (i, cell) in cells.iter().enumerate() {
                    if cell.wide {
                        continue;
                    }
                    let ch = if cell.ch == '\0' { ' ' } else { cell.ch };
                    let start = text.len();
                    text.push(ch);
                    for _ in start..text.len() {
                        col_at.push(i);
                    }
                }
                col_at.push(cells.len());
                let lower = text.to_ascii_lowercase();
                let mut spans = Vec::new();
                let mut pos = 0;
                while pos < lower.len() {
                    let Some(found) = lower[pos..].find(&needle) else {
                        break;
                    };
                    let start = pos + found;
                    let end = start + needle.len();
                    if end <= text.len()
                        && text.is_char_boundary(start)
                        && text.is_char_boundary(end)
                    {
                        spans.push((col_at[start], col_at[end - 1]));
                    }
                    pos = end.max(start + 1);
                }
                spans
            };
            for (start, end) in found {
                self.search_matches.push(SearchMatch {
                    pane: pane_id,
                    line: abs,
                    start,
                    end,
                });
                if self.search_matches.len() >= 1000 {
                    break 'outer;
                }
            }
        }
        self.search_dirty = false;
        if !self.search_matches.is_empty() {
            self.jump_to_match(0);
        }
    }

    fn new_tab(&mut self, ctx: &egui::Context) {
        let (cols, rows) = {
            let p = self.active_pane();
            (p.cols, p.rows)
        };
        let pane = self.spawn_pane(ctx, cols, rows);
        let profile = Some(self.default_profile.clone());
        self.tabs.push(Tab::new(pane, profile));
        self.active_tab = self.tabs.len() - 1;
        if self.tab_bar_hidden {
            self.tab_bar_hidden = false;
            let now = ctx.input(|i| i.time);
            self.save_config(now);
        }
        self.save_state();
    }

    fn new_tab_with_profile(&mut self, ctx: &egui::Context, profile: usize) {
        let Some(profile) = self.profiles.get(profile).map(|p| p.id.clone()) else {
            self.new_tab(ctx);
            return;
        };
        let (cols, rows) = {
            let p = self.active_pane();
            (p.cols, p.rows)
        };
        let pane = self.spawn_pane_profile(ctx, cols, rows, Some(profile.clone()));
        self.tabs.push(Tab::new(pane, Some(profile)));
        self.active_tab = self.tabs.len() - 1;
        self.save_state();
    }

    fn split_active(&mut self, ctx: &egui::Context, dir: Dir) {
        let (cols, rows) = {
            let p = self.active_pane();
            (p.cols / 2, p.rows / 2)
        };
        let profile = self.tabs[self.active_tab].profile.clone();
        let pane = self.spawn_pane_profile(ctx, cols.max(20), rows.max(6), profile);
        let tab = self.active_tab_mut();
        tab.split_active(dir, pane);
        self.save_state();
    }

    fn close_active_pane(&mut self, ctx: &egui::Context) {
        let id = self.active_pane().id;
        let tab = self.active_tab_mut();
        if !tab.close_pane(id) {
            if self.tabs.len() <= 1 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.close_tab(self.active_tab);
                ctx.request_repaint();
            }
        } else {
            self.save_state();
        }
    }

    fn restart_pane(&mut self, id: u64, ctx: &egui::Context) {
        let Some((cols, rows, cwd)) = self.tabs[self.active_tab]
            .pane(id)
            .map(|p| (p.cols, p.rows, p.term.cwd.clone()))
        else {
            return;
        };
        let profile = self.tabs[self.active_tab]
            .profile
            .as_deref()
            .and_then(|pid| self.profiles.iter().find(|p| p.id == pid))
            .cloned();
        let shell = profile
            .as_ref()
            .filter(|p| !p.program.as_os_str().is_empty())
            .map(|p| p.program.to_string_lossy().into_owned())
            .or_else(|| self.opts.shell.clone());
        let args = profile.as_ref().map(|p| p.args.clone()).unwrap_or_default();
        let wake_ctx = ctx.clone();
        let pane = Pane::spawn(
            id,
            cols,
            rows,
            self.opts.no_profile,
            None,
            shell,
            args,
            cwd,
            move || wake_ctx.request_repaint(),
        );
        if let Some(slot) = self.tabs[self.active_tab].pane_mut(id) {
            *slot = pane;
        }
        self.save_state();
    }

    fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            return;
        }
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if index < self.active_tab {
            self.active_tab -= 1;
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.tab_hits.clear();
        self.tab_close_hits.clear();
        self.plus_rect = Rect::NOTHING;
        self.save_state();
    }

    fn pump_all(&mut self) -> bool {
        let mut got = false;
        let mut bell = false;
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                got |= pane.pump();
                if pane.term.bell {
                    pane.term.bell = false;
                    bell = true;
                }
            }
        }
        if bell {
            self.bell_pending = true;
        }
        got
    }

    fn compute_metrics(&mut self, ctx: &egui::Context) {
        let font = FontId::new(self.font_size, FontFamily::Monospace);
        let (w, h) = ctx.fonts(|f| {
            let w = f
                .layout_no_wrap("M".to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x;
            (w, f.row_height(&font))
        });
        self.cell_w = w.max(4.0);
        self.cell_h = h.max(6.0);
    }

    fn layout_active_tab(&mut self, rect: Rect) {
        let pad_top = if self.tab_bar_hidden { 0.0 } else { PAD_TOP };
        let content = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + pad_top),
            Pos2::new(rect.right(), rect.bottom()),
        );
        let pad = self.padding;
        let tab = &mut self.tabs[self.active_tab];
        let (mut hits, divs) = tab.layout(content, GAP);
        self.dividers = divs;
        // keep leaves faithful in case the tree references a removed pane
        hits.retain(|(id, _)| tab.pane(*id).is_some());
        let (cw, ch) = (self.cell_w, self.cell_h);
        for (id, outer) in &hits {
            let inner = padded(*outer, pad);
            let cols = (inner.width() / cw).floor().max(10.0) as usize;
            let rows = (inner.height() / ch).floor().max(4.0) as usize;
            if let Some(p) = tab.pane_mut(*id) {
                p.resize(cols, rows);
            }
        }
        self.pane_rects = hits;
    }

    fn tab_titles(&self) -> Vec<String> {
        self.tabs
            .iter()
            .map(|tab| {
                tab.manual_title
                    .clone()
                    .unwrap_or_else(|| tab.active_pane().title())
            })
            .collect()
    }
    fn compute_tab_bar(&mut self, rect: Rect) {
        self.tab_hits.clear();
        self.tab_close_hits.clear();
        self.plus_rect = Rect::NOTHING;
        if self.tab_bar_hidden {
            return;
        }

        let titles = self.tab_titles();
        let widths: Vec<f32> = titles
            .iter()
            .map(|t| ((t.chars().count() as f32) * 7.0 + 44.0).clamp(96.0, 200.0))
            .collect();
        let total: f32 = widths.iter().map(|w| w + 4.0).sum();
        let max_right = rect.right() - 186.0;
        let available = (max_right - 12.0).max(0.0);
        self.tab_scroll_max = (total - available).max(0.0);
        self.tab_scroll = self.tab_scroll.clamp(0.0, self.tab_scroll_max);

        let mut x = 12.0 - self.tab_scroll;
        for (i, w) in widths.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(rect.left() + x, rect.top() + 4.0),
                Vec2::new(*w, TAB_H),
            );
            if r.right() > rect.left() + 12.0 && r.left() < max_right {
                self.tab_hits.push((i, r));
                let close = Rect::from_min_size(
                    Pos2::new(r.right() - 22.0, r.top() + 5.0),
                    Vec2::new(16.0, 16.0),
                );
                self.tab_close_hits.push((i, close));
            }
            x += *w + 4.0;
        }
        let plus_x = (rect.left() + x + 6.0).min(max_right + 6.0);
        self.plus_rect =
            Rect::from_min_size(Pos2::new(plus_x, rect.top() + 6.0), Vec2::new(24.0, 22.0));
        self.plus_menu_rect = Rect::from_min_size(
            Pos2::new(self.plus_rect.right() + 2.0, rect.top() + 6.0),
            Vec2::new(16.0, 22.0),
        );
    }
    fn handle_input(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());

        for event in events {
            if self.new_menu.is_some() {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = &event
                {
                    if *key == egui::Key::Escape {
                        self.new_menu = None;
                        continue;
                    }
                }
            }
            if self.bar_menu.is_some() {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = &event
                {
                    if *key == egui::Key::Escape {
                        self.bar_menu = None;
                        continue;
                    }
                }
            }
            if self.settings_open {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = &event
                {
                    if *key == egui::Key::Escape
                        || (*key == egui::Key::Comma && (modifiers.ctrl || modifiers.command))
                    {
                        self.settings_open = false;
                    }
                }
                continue;
            }
            let mut in_rename = false;
            let mut commit_rename = false;
            let mut cancel_rename = false;
            if let Some(menu) = &mut self.tab_menu {
                if let Some(text) = &mut menu.rename {
                    in_rename = true;
                    match &event {
                        egui::Event::Text(t) => text.push_str(t),
                        egui::Event::Key {
                            key: egui::Key::Backspace,
                            pressed: true,
                            ..
                        } => {
                            text.pop();
                        }
                        egui::Event::Key {
                            key: egui::Key::Enter,
                            pressed: true,
                            ..
                        } => commit_rename = true,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            ..
                        } => cancel_rename = true,
                        _ => {}
                    }
                }
            }
            if commit_rename {
                self.commit_tab_rename();
            }
            if cancel_rename {
                self.tab_menu = None;
            }
            if in_rename {
                continue;
            }
            if self.tab_menu.is_some()
                && matches!(
                    &event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            {
                self.tab_menu = None;
                continue;
            }
            if self.search_open {
                match event {
                    egui::Event::Text(text) => {
                        if !text.is_empty() {
                            self.search_query.push_str(&text);
                            self.search_dirty = true;
                        }
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                        if !text.is_empty() {
                            self.search_query.push_str(&text);
                            self.search_dirty = true;
                        }
                    }
                    egui::Event::Key {
                        key: egui::Key::Backspace,
                        pressed: true,
                        ..
                    } => {
                        self.search_query.pop();
                        self.search_dirty = true;
                    }
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    } => self.close_search(),
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } => self.step_search(modifiers.shift),
                    _ => {}
                }
                continue;
            }
            match event {
                egui::Event::Text(text) => {
                    let m = ctx.input(|i| i.modifiers);
                    if m.ctrl || m.command || m.alt {
                        continue;
                    }
                    if !text.is_empty() {
                        self.active_pane_mut().send(text.as_bytes());
                    }
                }
                egui::Event::Paste(text) => {
                    let text = text.replace("\r\n", "\r").replace('\n', "\r");
                    let pane = self.active_pane_mut();
                    if pane.term.bracketed_paste {
                        let mut buf = Vec::new();
                        buf.extend_from_slice(b"\x1b[200~");
                        buf.extend_from_slice(text.as_bytes());
                        buf.extend_from_slice(b"\x1b[201~");
                        pane.send(buf);
                    } else {
                        pane.send(text.as_bytes());
                    }
                }
                egui::Event::Ime(ime) => match ime {
                    egui::ImeEvent::Commit(text) => {
                        self.ime_preedit.clear();
                        if !text.is_empty() {
                            self.active_pane_mut().send(text.as_bytes());
                        }
                    }
                    egui::ImeEvent::Preedit(text) => {
                        self.ime_preedit = text;
                    }
                    egui::ImeEvent::Enabled | egui::ImeEvent::Disabled => {
                        self.ime_preedit.clear();
                    }
                },
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let ctrl = modifiers.ctrl || modifiers.command;
                    let shift = modifiers.shift;
                    let alt = modifiers.alt;

                    if key == egui::Key::F1 {
                        self.toggle_settings();
                        continue;
                    }
                    if ctrl && key == egui::Key::Comma {
                        self.toggle_settings();
                        continue;
                    }
                    if ctrl && !shift && key == egui::Key::F {
                        self.open_search();
                        continue;
                    }
                    if ctrl && shift && key == egui::Key::B {
                        self.toggle_tab_bar(ctx);
                        continue;
                    }
                    if ctrl && shift && key == egui::Key::T {
                        self.new_tab(ctx);
                        continue;
                    }
                    if ctrl && shift && key == egui::Key::W {
                        self.close_active_pane(ctx);
                        continue;
                    }
                    if ctrl && shift && key == egui::Key::D {
                        self.split_active(ctx, Dir::Vertical);
                        continue;
                    }
                    if ctrl && shift && key == egui::Key::E {
                        self.split_active(ctx, Dir::Horizontal);
                        continue;
                    }
                    if ctrl && shift && key == egui::Key::C {
                        self.copy_selection(ctx);
                        continue;
                    }
                    if ctrl && !shift && key == egui::Key::V {
                        continue;
                    }
                    if ctrl && key == egui::Key::Tab {
                        let n = self.tabs.len();
                        if n > 1 {
                            self.active_tab = if shift {
                                (self.active_tab + n - 1) % n
                            } else {
                                (self.active_tab + 1) % n
                            };
                        }
                        continue;
                    }
                    if alt && !ctrl {
                        let dir = match key {
                            egui::Key::ArrowLeft => Some(NavDir::Left),
                            egui::Key::ArrowRight => Some(NavDir::Right),
                            egui::Key::ArrowUp => Some(NavDir::Up),
                            egui::Key::ArrowDown => Some(NavDir::Down),
                            _ => None,
                        };
                        if let Some(dir) = dir {
                            let current = self.active_pane().id;
                            if let Some(next) =
                                self.active_tab().neighbor(&self.pane_rects, current, dir)
                            {
                                self.active_tab_mut().active = next;
                            }
                            continue;
                        }
                    }
                    if let Some(bytes) = encode_key(key, ctrl, alt, shift, &self.active_pane().term)
                    {
                        self.active_pane_mut().send(bytes);
                    }
                }
                egui::Event::MouseWheel { unit, delta, .. } => {
                    let pos = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
                    if let Some(id) = pane_at(&self.pane_rects, pos) {
                        let shift = ctx.input(|i| i.modifiers.shift);
                        let mode = self.tabs[self.active_tab]
                            .pane(id)
                            .map(|p| p.term.mouse_mode)
                            .unwrap_or(0);
                        if mode > 0 && !shift {
                            let outer = self
                                .pane_rects
                                .iter()
                                .find(|(pid, _)| *pid == id)
                                .map(|(_, r)| *r)
                                .unwrap_or(Rect::NOTHING);
                            let cell = cell_at(
                                self.tabs[self.active_tab].pane(id).unwrap(),
                                outer,
                                pos,
                                self.cell_w,
                                self.cell_h,
                                self.padding,
                            )
                            .unwrap_or((0, 0));
                            let button = if delta.y >= 0.0 { 64 } else { 65 };
                            self.send_mouse_event(id, cell, button, false, false, true);
                            continue;
                        }
                        let lines = match unit {
                            egui::MouseWheelUnit::Line => delta.y.round() as isize,
                            egui::MouseWheelUnit::Page => (delta.y * 3.0).round() as isize,
                            egui::MouseWheelUnit::Point => (delta.y / 40.0).round() as isize,
                        };
                        let lines = if lines == 0 && delta.y != 0.0 {
                            delta.y.signum() as isize
                        } else {
                            lines
                        };
                        if lines != 0 {
                            if let Some(p) = self.tabs[self.active_tab].pane_mut(id) {
                                p.term.scroll(lines * 3);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn copy_selection(&mut self, ctx: &egui::Context) {
        if let Some(text) = self.active_pane().selection_text() {
            ctx.copy_text(text);
        }
    }

    fn handle_pointer(&mut self, ctx: &egui::Context, rect: Rect) {
        let pointer = ctx.input(|i| i.pointer.clone());
        if let Some(pid) = self.mouse_pane {
            let mode = self.tabs[self.active_tab]
                .pane(pid)
                .map(|p| p.term.mouse_mode)
                .unwrap_or(0);
            if mode > 0 {
                for (btn, code) in [
                    (egui::PointerButton::Primary, 0u8),
                    (egui::PointerButton::Middle, 1),
                    (egui::PointerButton::Secondary, 2),
                ] {
                    if pointer.button_released(btn) {
                        let cell = self.mouse_cell.unwrap_or((0, 0));
                        self.send_mouse_event(pid, cell, code, true, false, false);
                        self.mouse_pane = None;
                        self.mouse_button = None;
                        self.mouse_cell = None;
                        return;
                    }
                }
            }
        }
        let Some(pos) = pointer.interact_pos() else {
            return;
        };

        if !self.tab_bar_hidden && pos.y < PAD_TOP && self.tab_scroll_max > 0.0 {
            let dy = ctx.input(|i| i.raw_scroll_delta.y);
            if dy != 0.0 {
                self.tab_scroll = (self.tab_scroll - dy).clamp(0.0, self.tab_scroll_max);
                return;
            }
        }

        if self.settings_open {
            if pointer.primary_pressed() {
                if let Some((_, action)) =
                    self.settings_actions.iter().find(|(r, _)| r.contains(pos))
                {
                    let action = *action;
                    self.apply_settings(action, ctx);
                    return;
                }
                if !self.settings_panel.contains(pos) {
                    self.settings_open = false;
                }
            }
            return;
        }

        if let Some(dir) = resize_direction(pos, rect) {
            ctx.set_cursor_icon(resize_cursor(dir));
            if pointer.primary_pressed() {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
            return;
        }

        self.show_chrome = self.show_chrome || pos.y < CHROME_H + 10.0;
        if pos.y > CHROME_H + 40.0 {
            self.show_chrome = false;
        }

        if self.show_chrome {
            let (gear_r, min_r, max_r, close_r) = chrome_buttons(rect);
            if pointer.primary_pressed() {
                if gear_r.contains(pos) {
                    self.toggle_settings();
                    return;
                }
                if min_r.contains(pos) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    return;
                }
                if max_r.contains(pos) {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                    return;
                }
                if close_r.contains(pos) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }

        let restart = self
            .restart_hits
            .iter()
            .find(|(_, r)| r.contains(pos))
            .map(|(id, _)| *id);
        if let Some(id) = restart {
            if pointer.primary_pressed() {
                self.restart_pane(id, ctx);
                return;
            }
        }

        // Dragging a split divider.
        if let Some(d) = self.drag_divider.clone() {
            if pointer.primary_down() {
                let r = match d.dir {
                    Dir::Vertical => (pos.x - d.area.left()) / (d.area.width() - GAP),
                    Dir::Horizontal => (pos.y - d.area.top()) / (d.area.height() - GAP),
                };
                self.active_tab_mut().set_ratio(&d.path, r);
                ctx.request_repaint();
            }
            if pointer.primary_released() {
                self.drag_divider = None;
                self.save_state();
            }
            return;
        }
        if let Some(d) = self.dividers.iter().find(|d| d.hit.contains(pos)).cloned() {
            ctx.set_cursor_icon(match d.dir {
                Dir::Vertical => CursorIcon::ResizeHorizontal,
                Dir::Horizontal => CursorIcon::ResizeVertical,
            });
            if pointer.button_double_clicked(egui::PointerButton::Primary) {
                self.active_tab_mut().set_ratio(&d.path, 0.5);
                return;
            }
            if pointer.primary_pressed() {
                self.drag_divider = Some(d);
                return;
            }
        }

        if self.tab_menu.is_some() {
            if pointer.primary_pressed() {
                if let Some((_, action)) = self.menu_items.iter().find(|(r, _)| r.contains(pos)) {
                    let action = *action;
                    self.apply_tab_menu(action);
                    return;
                }
                if !self.menu_box.contains(pos) {
                    self.tab_menu = None;
                }
                return;
            }
            return;
        }

        if self.pane_menu.is_some() {
            if pointer.primary_pressed() {
                if let Some((_, action)) =
                    self.pane_menu_items.iter().find(|(r, _)| r.contains(pos))
                {
                    let action = *action;
                    self.apply_pane_menu(action, ctx);
                    return;
                }
                if !self.pane_menu_box.contains(pos) {
                    self.pane_menu = None;
                }
                return;
            }
            if pointer.secondary_pressed() {
                self.pane_menu = None;
            }
            return;
        }

        if self.new_menu.is_some() {
            if pointer.primary_pressed() {
                if let Some((_, index)) = self.new_menu_items.iter().find(|(r, _)| r.contains(pos))
                {
                    let index = *index;
                    self.new_menu = None;
                    self.new_tab_with_profile(ctx, index);
                    return;
                }
                if !self.new_menu_box.contains(pos) {
                    self.new_menu = None;
                }
                return;
            }
            if pointer.secondary_pressed() {
                self.new_menu = None;
            }
            return;
        }

        if self.bar_menu.is_some() {
            if pointer.primary_pressed() {
                if let Some((_, action)) = self.bar_menu_items.iter().find(|(r, _)| r.contains(pos))
                {
                    let action = *action;
                    self.apply_bar_menu(action, ctx);
                    return;
                }
                if !self.bar_menu_box.contains(pos) {
                    self.bar_menu = None;
                }
                return;
            }
            if pointer.secondary_pressed() {
                self.bar_menu = None;
            }
            return;
        }

        // Tab strip.
        if pointer.secondary_pressed() {
            if let Some((i, _)) = self.tab_hits.iter().find(|(_, r)| r.contains(pos)) {
                let index = *i;
                self.tab_menu = Some(TabMenu {
                    index,
                    pos,
                    rename: None,
                });
                self.search_open = false;
                return;
            }
            if pos.y < PAD_TOP && !self.plus_rect.contains(pos) && !chrome_pill(rect).contains(pos)
            {
                self.bar_menu = Some(pos);
                self.tab_menu = None;
                self.pane_menu = None;
                return;
            }
        }
        if pointer.button_pressed(egui::PointerButton::Middle) {
            if let Some((i, _)) = self.tab_hits.iter().find(|(_, r)| r.contains(pos)) {
                let index = *i;
                self.close_tab(index);
                return;
            }
        }
        if let Some((i, _)) = self.tab_close_hits.iter().find(|(_, r)| r.contains(pos)) {
            if pointer.primary_pressed() {
                let i = *i;
                self.close_tab(i);
                return;
            }
        }
        if pointer.primary_pressed() {
            if let Some((i, _)) = self.tab_hits.iter().find(|(_, r)| r.contains(pos)) {
                let index = *i;
                self.tab_drag = Some(TabDrag {
                    index,
                    start_x: pos.x,
                    moved: false,
                });
                return;
            }
        }
        if self.update_tab_drag(pos, pointer.primary_down(), pointer.primary_released()) {
            return;
        }
        if self.plus_menu_rect.contains(pos) && pointer.primary_pressed() {
            self.new_menu = Some(Pos2::new(
                self.plus_rect.left(),
                self.plus_rect.bottom() + 4.0,
            ));
            self.bar_menu = None;
            self.tab_menu = None;
            self.pane_menu = None;
            return;
        }
        if self.plus_rect.contains(pos) && pointer.primary_pressed() {
            self.new_menu = None;
            self.new_tab(ctx);
            return;
        }

        let strip = if self.tab_bar_hidden { 12.0 } else { CHROME_H };
        if pos.y < strip {
            if pointer.primary_pressed() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            return;
        }

        if pointer.secondary_pressed() {
            if let Some(id) = pane_at(&self.pane_rects, pos) {
                let mouse_mode = self.tabs[self.active_tab]
                    .pane(id)
                    .map(|p| p.term.mouse_mode)
                    .unwrap_or(0);
                let shift = ctx.input(|i| i.modifiers.shift);
                if mouse_mode == 0 || shift {
                    self.active_tab_mut().active = id;
                    self.pane_menu = Some(PaneMenu { pane: id, pos });
                    self.tab_menu = None;
                    return;
                }
            }
        }

        let ctrl = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        if let Some((_, url)) = self.links.iter().find(|(r, _)| r.contains(pos)) {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            if ctrl && pointer.primary_pressed() {
                crate::links::open(url);
                return;
            }
        }

        if let Some(pid) = self.mouse_pane {
            if self.tabs[self.active_tab]
                .pane(pid)
                .map(|p| p.term.mouse_mode)
                .unwrap_or(0)
                > 0
            {
                for (btn, code) in [
                    (egui::PointerButton::Primary, 0u8),
                    (egui::PointerButton::Middle, 1),
                    (egui::PointerButton::Secondary, 2),
                ] {
                    if pointer.button_released(btn) {
                        let cell = self.mouse_cell.unwrap_or((0, 0));
                        self.send_mouse_event(pid, cell, code, true, false, false);
                        self.mouse_pane = None;
                        self.mouse_button = None;
                        self.mouse_cell = None;
                        return;
                    }
                }
            }
        }

        let pane_id = pane_at(&self.pane_rects, pos);
        if let Some(id) = pane_id {
            let outer = self
                .pane_rects
                .iter()
                .find(|(pid, _)| *pid == id)
                .map(|(_, r)| *r)
                .unwrap_or(Rect::NOTHING);
            let (cw, ch) = (self.cell_w, self.cell_h);
            let shift = ctx.input(|i| i.modifiers.shift);
            let mouse_mode = self.tabs[self.active_tab]
                .pane(id)
                .map(|p| p.term.mouse_mode)
                .unwrap_or(0);
            if mouse_mode > 0 && !shift {
                if let Some(cell) = cell_at(
                    self.tabs[self.active_tab].pane(id).unwrap(),
                    outer,
                    pos,
                    cw,
                    ch,
                    self.padding,
                ) {
                    let press = if pointer.button_pressed(egui::PointerButton::Primary) {
                        Some(0u8)
                    } else if pointer.button_pressed(egui::PointerButton::Middle) {
                        Some(1)
                    } else if pointer.button_pressed(egui::PointerButton::Secondary) {
                        Some(2)
                    } else {
                        None
                    };
                    if let Some(button) = press {
                        self.send_mouse_event(id, cell, button, false, false, false);
                        self.mouse_pane = Some(id);
                        self.mouse_button = Some(button);
                        self.mouse_cell = Some(cell);
                        return;
                    }
                    if pointer.delta() != Vec2::ZERO
                        && (mouse_mode == 1003
                            || (mouse_mode == 1002 && self.mouse_button.is_some()))
                    {
                        self.send_mouse_event(
                            id,
                            cell,
                            self.mouse_button.unwrap_or(3),
                            false,
                            true,
                            false,
                        );
                        self.mouse_cell = Some(cell);
                        return;
                    }
                }
            }
            if pointer.button_triple_clicked(egui::PointerButton::Primary) {
                if let Some((_, y)) = cell_at(
                    self.tabs[self.active_tab].pane(id).unwrap(),
                    outer,
                    pos,
                    cw,
                    ch,
                    self.padding,
                ) {
                    if let Some(p) = self.tabs[self.active_tab].pane_mut(id) {
                        p.selection = Some(Selection {
                            start: (0, y),
                            end: (p.cols.saturating_sub(1), y),
                        });
                        p.term.scroll_offset = 0;
                    }
                }
                return;
            }
            if pointer.button_double_clicked(egui::PointerButton::Primary) {
                if let Some((x, y)) = cell_at(
                    self.tabs[self.active_tab].pane(id).unwrap(),
                    outer,
                    pos,
                    cw,
                    ch,
                    self.padding,
                ) {
                    if let Some(p) = self.tabs[self.active_tab].pane_mut(id) {
                        select_word_at(p, x, y);
                        p.term.scroll_offset = 0;
                    }
                }
                return;
            }
            if pointer.primary_pressed() {
                let pad = self.padding;
                let tab = self.active_tab_mut();
                tab.active = id;
                if let Some(p) = tab.pane_mut(id) {
                    if let Some(cell) = cell_at(p, outer, pos, cw, ch, pad) {
                        p.term.scroll_offset = 0;
                        p.selection = Some(Selection {
                            start: cell,
                            end: cell,
                        });
                        p.selecting = true;
                    }
                }
            } else if pointer.primary_down() {
                let pad = self.padding;
                let tab = self.active_tab_mut();
                if let Some(p) = tab.pane_mut(id) {
                    if p.selecting {
                        if let Some(cell) = cell_at(p, outer, pos, cw, ch, pad) {
                            if let Some(sel) = &mut p.selection {
                                sel.end = cell;
                            }
                        }
                    }
                }
            }
        }
        if pointer.primary_released() {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                for p in &mut tab.panes {
                    p.selecting = false;
                }
            }
        }
    }

    fn paint(&mut self, ctx: &egui::Context, rect: Rect) {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("lumen-bg"),
        ));

        if !self.acrylic {
            painter.rect_filled(rect, 0.0, Color32::from_rgb(0x0b, 0x0b, 0x10));
            if let Some(tex) = &self.bg {
                let uv = cover_uv(rect, tex.size_vec2());
                painter.image(tex.id(), rect, uv, Color32::WHITE);
                painter.rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(0, 0, 0, self.bg_dim),
                );
            }
        } else {
            painter.rect_filled(
                rect,
                0.0,
                Color32::from_rgba_unmultiplied(10, 10, 14, self.acrylic_fill),
            );
        }

        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("lumen-ui"),
        ));
        painter.rect_stroke(
            rect.shrink(0.5),
            0.0,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
        );

        let font = FontId::new(self.font_size, FontFamily::Monospace);
        self.paint_tab_bar(&painter, rect);

        self.links.clear();
        self.restart_hits.clear();
        let tab = &self.tabs[self.active_tab];
        let multi = tab.panes.len() > 1;
        let history = tab.active_pane().term.history_len();
        let now = ctx.input(|i| i.time);
        let cursor_on = !self.cursor_blink || (now % 1.0) < 0.55;
        let mut ime_pos = None;
        for (id, prect) in self.pane_rects.clone() {
            let Some(pane) = tab.pane(id) else { continue };
            let focused = id == tab.active;
            let cursor = paint_pane(
                &painter,
                pane,
                prect,
                focused,
                multi,
                self.cell_w,
                self.cell_h,
                self.padding,
                &font,
                &self.palette,
                &mut self.links,
                &mut self.restart_hits,
                &self.search_matches,
                self.search_index,
                history,
                self.cursor_shape,
                cursor_on,
                &self.ime_preedit,
            );
            if focused {
                ime_pos = cursor;
            }
        }
        self.ime_rect = ime_pos
            .map(|p| Rect::from_min_size(p, Vec2::new(18.0, self.cell_h)))
            .unwrap_or(Rect::NOTHING);

        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        for d in &self.dividers {
            let active = self
                .drag_divider
                .as_ref()
                .map(|x| x.path == d.path)
                .unwrap_or(false);
            let hot = active || d.hit.contains(hover);
            let color = if hot {
                ACCENT.gamma_multiply(0.85)
            } else {
                Color32::from_white_alpha(24)
            };
            let line = match d.dir {
                Dir::Vertical => {
                    let x = d.area.left() + (d.area.width() - GAP) * d.ratio + GAP * 0.5;
                    Rect::from_min_size(
                        Pos2::new(x - 0.5, d.area.top()),
                        Vec2::new(1.0, d.area.height()),
                    )
                }
                Dir::Horizontal => {
                    let y = d.area.top() + (d.area.height() - GAP) * d.ratio + GAP * 0.5;
                    Rect::from_min_size(
                        Pos2::new(d.area.left(), y - 0.5),
                        Vec2::new(d.area.width(), 1.0),
                    )
                }
            };
            painter.rect_filled(line, 0.0, color);
        }

        self.paint_chrome(ctx, &painter, rect);

        if self.search_open {
            self.paint_search(&painter, rect);
        }
        self.paint_tab_menu(ctx, &painter, rect);
        self.paint_bar_menu(ctx, &painter, rect);
        self.paint_new_menu(ctx, &painter, rect);
        self.paint_pane_menu(ctx, &painter, rect);

        if let Some((_, url)) = self.links.iter().find(|(r, _)| r.contains(hover)) {
            let mut text: String = url.chars().take(96).collect();
            if url.chars().count() > 96 {
                text.push('…');
            }
            let w = (text.chars().count() as f32 * 6.8 + 20.0).min(640.0);
            let mut pos = Pos2::new(hover.x + 12.0, hover.y + 20.0);
            pos.x = pos.x.min(rect.right() - w - 8.0).max(rect.left() + 8.0);
            pos.y = pos.y.min(rect.bottom() - 34.0).max(rect.top() + 8.0);
            let tip = Rect::from_min_size(pos, Vec2::new(w, 26.0));
            painter.rect_filled(tip, 6.0, Color32::from_rgba_unmultiplied(18, 18, 26, 246));
            painter.rect_stroke(
                tip,
                6.0,
                Stroke::new(1.0_f32, Color32::from_white_alpha(30)),
            );
            painter.text(
                Pos2::new(tip.left() + 10.0, tip.center().y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(12.0),
                Color32::from_rgb(0xd8, 0xde, 0xe9),
            );
        }

        self.paint_settings(ctx, &painter, rect);

        if now < self.bell_until {
            let t = ((self.bell_until - now) / 0.35).clamp(0.0, 1.0);
            painter.rect_stroke(
                rect.shrink(1.0),
                0.0,
                Stroke::new(
                    3.0_f32,
                    Color32::from_rgba_unmultiplied(243, 139, 168, (170.0 * t) as u8),
                ),
            );
        }

        if self.safe_mode && !self.settings_open && now < self.safe_until {
            let w = (rect.width() - 40.0).min(760.0);
            let banner = Rect::from_min_size(
                Pos2::new(rect.center().x - w * 0.5, rect.bottom() - 44.0),
                Vec2::new(w, 30.0),
            );
            painter.rect_filled(
                banner,
                8.0,
                Color32::from_rgba_unmultiplied(60, 48, 18, 230),
            );
            painter.rect_stroke(
                banner,
                8.0,
                Stroke::new(1.0_f32, Color32::from_rgb(0xf9, 0xe2, 0xaf)),
            );
            painter.text(
                banner.center(),
                Align2::CENTER_CENTER,
                "受限权限：AppData 不可写，已进入安全模式（不加载 PowerShell 配置）",
                FontId::proportional(12.0),
                Color32::from_rgb(0xff, 0xf1, 0xcc),
            );
        }

        if let Some(path) = &self.crash_notice {
            let now = ctx.input(|i| i.time);
            if !self.settings_open && now < self.crash_until {
                let w = (rect.width() - 40.0).min(680.0);
                let banner = Rect::from_min_size(
                    Pos2::new(rect.center().x - w * 0.5, rect.top() + 42.0),
                    Vec2::new(w, 30.0),
                );
                painter.rect_filled(
                    banner,
                    8.0,
                    Color32::from_rgba_unmultiplied(70, 24, 30, 225),
                );
                painter.rect_stroke(
                    banner,
                    8.0,
                    Stroke::new(1.0_f32, Color32::from_rgb(0xe8, 0x4a, 0x5f)),
                );
                let mut msg = format!("上次运行异常退出 · 日志：{path}");
                if msg.chars().count() > 90 {
                    msg = msg.chars().take(90).collect::<String>() + "…";
                }
                painter.text(
                    banner.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(12.0),
                    Color32::from_rgb(0xff, 0xd9, 0xdd),
                );
            }
        }
    }

    fn paint_tab_bar(&self, painter: &egui::Painter, _rect: Rect) {
        if self.tab_hits.is_empty() {
            return;
        }
        let hover = painter
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .unwrap_or(Pos2::ZERO);
        let titles = self.tab_titles();
        for (i, r) in &self.tab_hits {
            if *i >= titles.len() {
                continue;
            }
            let active = *i == self.active_tab;
            let bg = if active {
                Color32::from_rgba_unmultiplied(255, 255, 255, 20)
            } else if r.contains(hover) {
                Color32::from_rgba_unmultiplied(255, 255, 255, 10)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 5)
            };
            painter.rect_filled(*r, 7.0, bg);
            let title = &titles[*i];
            let max_chars = (((r.width() - 40.0) / 7.0).max(4.0)) as usize;
            let mut text: String = title.chars().take(max_chars).collect();
            if title.chars().count() > max_chars {
                text.push('…');
            }
            painter.text(
                Pos2::new(r.left() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(12.5),
                if active {
                    Color32::from_rgb(0xe6, 0xe6, 0xee)
                } else {
                    Color32::from_rgba_unmultiplied(200, 205, 220, 150)
                },
            );
            if let Some((_, cr)) = self.tab_close_hits.iter().find(|(ti, _)| ti == i) {
                let hot = cr.contains(hover);
                painter.text(
                    cr.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(12.0),
                    Color32::from_white_alpha(if hot {
                        235
                    } else if active {
                        140
                    } else {
                        80
                    }),
                );
            }
        }
        if !self.tab_hits.is_empty() {
            painter.text(
                self.plus_rect.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(15.0),
                Color32::from_white_alpha(160),
            );
            let hot = self.plus_menu_rect.contains(
                painter
                    .ctx()
                    .input(|i| i.pointer.hover_pos())
                    .unwrap_or(Pos2::ZERO),
            );
            if hot {
                painter.rect_filled(self.plus_menu_rect, 5.0, Color32::from_white_alpha(14));
            }
            let c = self.plus_menu_rect.center();
            let color = Color32::from_white_alpha(if hot { 220 } else { 140 });
            painter.line_segment(
                [Pos2::new(c.x - 4.0, c.y - 2.0), Pos2::new(c.x, c.y + 2.0)],
                Stroke::new(1.2_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y + 2.0), Pos2::new(c.x + 4.0, c.y - 2.0)],
                Stroke::new(1.2_f32, color),
            );
        }
    }

    fn toggle_tab_bar(&mut self, ctx: &egui::Context) {
        self.tab_bar_hidden = !self.tab_bar_hidden;
        let now = ctx.input(|i| i.time);
        let msg = if self.tab_bar_hidden {
            "标签栏已收起，Ctrl+Shift+B 恢复"
        } else {
            "标签栏已显示"
        };
        self.note(msg, now);
        self.save_config(now);
    }

    fn send_mouse_event(
        &mut self,
        id: u64,
        cell: (usize, usize),
        button: u8,
        release: bool,
        motion: bool,
        wheel: bool,
    ) {
        let Some(pane) = self.tabs[self.active_tab].pane_mut(id) else {
            return;
        };
        let x = (cell.0 + 1) as u32;
        let y = (cell.1 + 1) as u32;
        let b = if wheel {
            button
        } else if motion {
            32 + button
        } else {
            button
        };
        let seq = if pane.term.mouse_sgr {
            if release {
                format!("\x1b[<{};{};{}m", button, x, y)
            } else {
                format!("\x1b[<{};{};{}M", b, x, y)
            }
        } else {
            let cb = if release { 3 } else { b };
            let bytes = [
                27,
                b'[',
                b'M',
                32u8.saturating_add(cb),
                32u8.saturating_add(x.min(223) as u8),
                32u8.saturating_add(y.min(223) as u8),
            ];
            String::from_utf8_lossy(&bytes).to_string()
        };
        pane.send(seq.as_bytes());
    }

    fn note(&mut self, msg: &str, now: f64) {
        self.settings_note = Some(msg.to_string());
        self.settings_note_until = now + 4.0;
    }

    fn toggle_settings(&mut self) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            self.search_open = false;
            self.tab_menu = None;
            self.pane_menu = None;
            self.bar_menu = None;
        }
    }

    fn apply_settings(&mut self, action: SettingsAction, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        match action {
            SettingsAction::Theme(i) => {
                if let Some(name) = THEMES.get(i) {
                    if let Some(palette) = config::theme(name) {
                        self.palette = palette;
                        self.theme_name = name.to_string();
                        self.theme_config = name.to_string();
                        self.note("主题已应用", now);
                        self.save_config(now);
                    }
                }
            }
            SettingsAction::BgDark => {
                let was_acrylic = self.acrylic;
                self.bg = None;
                self.bg_path = None;
                self.bg_mode = BgMode::Dark;
                self.acrylic = false;
                if was_acrylic {
                    self.note("已切到深色；Acrylic 模糊下次启动完全移除", now);
                }
                self.save_config(now);
            }
            SettingsAction::BgLumen => {
                self.bg = load_background(ctx, &PathBuf::from("lumen"));
                self.bg_path = Some(PathBuf::from("lumen"));
                self.bg_mode = BgMode::Lumen;
                self.acrylic = false;
                self.save_config(now);
            }
            SettingsAction::BgWallpaper => {
                let current = self
                    .bg_path
                    .as_ref()
                    .filter(|p| p.is_file())
                    .cloned()
                    .or_else(desktop_wallpaper);
                if let Some(path) = pick_image_file(self.hwnd, current.as_deref()) {
                    let was_acrylic = self.acrylic;
                    self.bg = load_background(ctx, &path);
                    self.bg_path = Some(path);
                    self.bg_mode = BgMode::Wallpaper;
                    self.acrylic = false;
                    if was_acrylic {
                        self.note("已切到壁纸；Acrylic 模糊下次启动完全移除", now);
                    }
                    self.save_config(now);
                }
            }
            SettingsAction::BgAcrylic => {
                self.bg_path = None;
                self.bg_mode = BgMode::Acrylic;
                self.note("Acrylic 需要重启后生效", now);
                self.save_config(now);
            }
            SettingsAction::FontUp => {
                self.font_size = (self.font_size + 1.0).clamp(8.0, 40.0);
                install_fonts(ctx, &self.font_paths);
                self.save_config(now);
            }
            SettingsAction::FontDown => {
                self.font_size = (self.font_size - 1.0).clamp(8.0, 40.0);
                install_fonts(ctx, &self.font_paths);
                self.save_config(now);
            }

            SettingsAction::DimUp => {
                if self.bg_mode == BgMode::Acrylic {
                    self.acrylic_fill = self.acrylic_fill.saturating_add(10).min(230);
                } else {
                    self.bg_dim = self.bg_dim.saturating_add(10).min(230);
                }
                self.save_config(now);
            }
            SettingsAction::DimDown => {
                if self.bg_mode == BgMode::Acrylic {
                    self.acrylic_fill = self.acrylic_fill.saturating_sub(10);
                } else {
                    self.bg_dim = self.bg_dim.saturating_sub(10);
                }
                self.save_config(now);
            }
            SettingsAction::ToggleBar => self.toggle_tab_bar(ctx),
            SettingsAction::ScrollUp => {
                self.scrollback = (self.scrollback + 1000).clamp(1000, 100_000);
                for tab in &mut self.tabs {
                    for pane in &mut tab.panes {
                        pane.term.set_scrollback_limit(self.scrollback);
                    }
                }
                self.save_config(now);
            }
            SettingsAction::ScrollDown => {
                self.scrollback = self.scrollback.saturating_sub(1000).max(1000);
                for tab in &mut self.tabs {
                    for pane in &mut tab.panes {
                        pane.term.set_scrollback_limit(self.scrollback);
                    }
                }
                self.save_config(now);
            }
            SettingsAction::PadUp => {
                self.padding = (self.padding + 1.0).clamp(0.0, 40.0);
                self.save_config(now);
            }
            SettingsAction::PadDown => {
                self.padding = (self.padding - 1.0).clamp(0.0, 40.0);
                self.save_config(now);
            }
            SettingsAction::ProfileToggle => {
                self.opts.no_profile = !self.opts.no_profile;
                self.note("PowerShell 配置开关：新标签/重启生效", now);
                self.save_config(now);
            }
            SettingsAction::ShellCycle => {
                if !self.profiles.is_empty() {
                    let current = self
                        .profiles
                        .iter()
                        .position(|p| p.id == self.default_profile)
                        .unwrap_or(0);
                    let next = (current + 1) % self.profiles.len();
                    self.default_profile = self.profiles[next].id.clone();
                    self.note("默认配置已切换：新标签生效", now);
                    self.save_config(now);
                }
            }
            SettingsAction::Cursor(i) => {
                self.cursor_shape = match i {
                    1 => CursorStyle::Bar,
                    2 => CursorStyle::Underline,
                    _ => CursorStyle::Block,
                };
                self.save_config(now);
            }
            SettingsAction::Close => self.settings_open = false,
        }
    }

    fn save_config(&mut self, now: f64) {
        let mut candidates = Vec::new();
        if let Some(path) = &self.config_path {
            candidates.push(path.clone());
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("lumen.toml"));
            }
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            candidates.push(PathBuf::from(appdata).join("lumen").join("config.toml"));
        }
        if candidates.is_empty() {
            self.note("无法保存配置（权限不足）", now);
            return;
        }

        let existing = candidates
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        let mut text = if existing.trim().is_empty() {
            "# Lumen 配置\n".to_string()
        } else {
            existing
        };
        text = remove_key(&text, "acrylic");
        text = upsert_key(&text, "font_size", &format!("{}", self.font_size));
        text = upsert_key(&text, "theme", &toml_string(&self.theme_config));
        text = upsert_key(
            &text,
            "cursor_shape",
            &format!(
                "\"{}\"",
                match self.cursor_shape {
                    CursorStyle::Block => "block",
                    CursorStyle::Bar => "bar",
                    CursorStyle::Underline => "underline",
                }
            ),
        );
        text = upsert_key(&text, "cursor_blink", &self.cursor_blink.to_string());
        text = upsert_key(&text, "tab_bar", &(!self.tab_bar_hidden).to_string());
        text = upsert_key(&text, "scrollback_lines", &self.scrollback.to_string());
        text = upsert_key(&text, "padding", &format!("{}", self.padding.round()));
        text = upsert_key(&text, "no_profile", &self.opts.no_profile.to_string());
        if let Some(shell) = &self.opts.shell {
            text = upsert_key(&text, "shell", &toml_string(shell));
        } else {
            text = remove_key(&text, "shell");
        }
        text = upsert_key(
            &text,
            "default_profile",
            &toml_string(&self.default_profile),
        );
        let background = match self.bg_mode {
            BgMode::Dark => "dark".to_string(),
            BgMode::Lumen => "lumen".to_string(),
            BgMode::Acrylic => "acrylic".to_string(),
            BgMode::Wallpaper => self
                .bg_path
                .as_ref()
                .and_then(|p| p.to_str())
                .unwrap_or("desktop")
                .to_string(),
        };
        text = upsert_key(&text, "background", &toml_string(&background));
        text = upsert_key(&text, "background_dim", &self.bg_dim.to_string());
        text = upsert_key(&text, "acrylic_fill", &self.acrylic_fill.to_string());

        for path in candidates {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&path, &text).is_ok() {
                self.config_path = Some(path.clone());
                self.config_mtime = std::fs::metadata(&path)
                    .ok()
                    .and_then(|m| m.modified().ok());
                self.note("设置已保存到 lumen.toml", now);
                return;
            }
        }
        self.note("无法保存配置（权限不足）", now);
    }
    fn apply_pane_menu(&mut self, action: PaneMenuAction, ctx: &egui::Context) {
        let Some(menu) = self.pane_menu.take() else {
            return;
        };
        let id = menu.pane;
        match action {
            PaneMenuAction::Copy => {
                if let Some(p) = self.tabs[self.active_tab].pane(id) {
                    if let Some(text) = p.selection_text() {
                        ctx.copy_text(text);
                    }
                }
            }
            PaneMenuAction::Paste => {
                if let Some(text) = clipboard_text() {
                    let text = text.replace("\r\n", "\r").replace('\n', "\r");
                    if let Some(p) = self.tabs[self.active_tab].pane_mut(id) {
                        if p.term.bracketed_paste {
                            let mut buf = Vec::new();
                            buf.extend_from_slice(b"\x1b[200~");
                            buf.extend_from_slice(text.as_bytes());
                            buf.extend_from_slice(b"\x1b[201~");
                            p.send(buf);
                        } else {
                            p.send(text.as_bytes());
                        }
                    }
                }
            }
            PaneMenuAction::SelectAll => {
                if let Some(p) = self.tabs[self.active_tab].pane_mut(id) {
                    p.selection = Some(Selection {
                        start: (0, 0),
                        end: (p.cols.saturating_sub(1), p.rows.saturating_sub(1)),
                    });
                    p.term.scroll_offset = 0;
                }
            }
            PaneMenuAction::Clear => {
                if let Some(p) = self.tabs[self.active_tab].pane_mut(id) {
                    p.term.scrollback.clear();
                    p.term.grid.clear();
                    p.term.scroll_offset = 0;
                    p.selection = None;
                }
            }
            PaneMenuAction::NewTab => self.new_tab(ctx),
            PaneMenuAction::SplitV => self.split_active(ctx, Dir::Vertical),
            PaneMenuAction::SplitH => self.split_active(ctx, Dir::Horizontal),
            PaneMenuAction::ToggleBar => self.toggle_tab_bar(ctx),
        }
    }

    fn paint_settings(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        self.settings_actions.clear();
        if !self.settings_open {
            self.settings_panel = Rect::NOTHING;
            return;
        }
        let w = (rect.width() - 40.0).min(680.0);
        let h = (rect.height() - 40.0).min(660.0);
        let panel = Rect::from_center_size(rect.center(), Vec2::new(w, h));
        self.settings_panel = panel;
        let k = (h / 660.0).clamp(0.55, 1.0);
        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        painter.rect_filled(
            panel,
            12.0,
            Color32::from_rgba_unmultiplied(18, 18, 26, 250),
        );
        painter.rect_stroke(
            panel,
            12.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(34)),
        );
        painter.text(
            Pos2::new(panel.left() + 22.0, panel.top() + 20.0),
            Align2::LEFT_TOP,
            "设置",
            FontId::proportional(16.0),
            Color32::from_rgb(0xe6, 0xe6, 0xee),
        );
        let close = Rect::from_min_size(
            Pos2::new(panel.right() - 42.0, panel.top() + 12.0),
            Vec2::new(28.0, 28.0),
        );
        if close.contains(hover) {
            painter.rect_filled(close, 6.0, Color32::from_white_alpha(18));
        }
        painter.text(
            close.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(15.0),
            Color32::from_white_alpha(190),
        );
        self.settings_actions.push((close, SettingsAction::Close));

        let label_x = panel.left() + 24.0;
        let row = |y: f32, label: &str| {
            painter.text(
                Pos2::new(label_x, panel.top() + y * k),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.5),
                Color32::from_white_alpha(160),
            );
        };

        row(70.0, "主题");
        for (i, name) in THEMES.iter().enumerate() {
            let btn_w = ((w - 140.0 - 32.0) / 5.0).max(64.0);
            let r = Rect::from_min_size(
                Pos2::new(
                    panel.left() + 110.0 + (btn_w + 8.0) * i as f32,
                    panel.top() + 56.0 * k,
                ),
                Vec2::new(btn_w, (28.0 * k).max(20.0)),
            );
            settings_button(
                painter,
                r,
                name,
                self.theme_name.eq_ignore_ascii_case(name),
                hover,
                &mut self.settings_actions,
                SettingsAction::Theme(i),
            );
        }

        row(122.0, "背景");
        for (i, (label, action)) in [
            ("深色", SettingsAction::BgDark),
            ("Lumen", SettingsAction::BgLumen),
            ("壁纸…", SettingsAction::BgWallpaper),
            ("Acrylic", SettingsAction::BgAcrylic),
        ]
        .iter()
        .enumerate()
        {
            let btn_w = ((w - 140.0 - 24.0) / 4.0).max(80.0);
            let r = Rect::from_min_size(
                Pos2::new(
                    panel.left() + 110.0 + (btn_w + 8.0) * i as f32,
                    panel.top() + 108.0 * k,
                ),
                Vec2::new(btn_w, (28.0 * k).max(20.0)),
            );
            let active = match action {
                SettingsAction::BgDark => self.bg_mode == BgMode::Dark,
                SettingsAction::BgLumen => self.bg_mode == BgMode::Lumen,
                SettingsAction::BgWallpaper => self.bg_mode == BgMode::Wallpaper,
                _ => self.bg_mode == BgMode::Acrylic,
            };
            settings_button(
                painter,
                r,
                label,
                active,
                hover,
                &mut self.settings_actions,
                *action,
            );
        }

        let dim_label = if self.bg_mode == BgMode::Acrylic {
            "不透明度"
        } else {
            "壁纸暗度"
        };
        row(174.0, dim_label);
        let dim_minus = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 160.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        let dim_plus = Rect::from_min_size(
            Pos2::new(panel.left() + 200.0, panel.top() + 160.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            dim_minus,
            "−",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::DimDown,
        );
        settings_button(
            painter,
            dim_plus,
            "+",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::DimUp,
        );
        let dim_value = if self.bg_mode == BgMode::Acrylic {
            self.acrylic_fill
        } else {
            self.bg_dim
        };
        painter.text(
            Pos2::new(panel.left() + 166.0, panel.top() + 174.0 * k),
            Align2::CENTER_CENTER,
            format!("{dim_value}"),
            FontId::proportional(13.0),
            Color32::from_rgb(0xe6, 0xe6, 0xee),
        );

        row(226.0, "字号");
        let minus = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 212.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        let plus = Rect::from_min_size(
            Pos2::new(panel.left() + 200.0, panel.top() + 212.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            minus,
            "−",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::FontDown,
        );
        settings_button(
            painter,
            plus,
            "+",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::FontUp,
        );
        painter.text(
            Pos2::new(panel.left() + 166.0, panel.top() + 226.0 * k),
            Align2::CENTER_CENTER,
            format!("{:.0}", self.font_size),
            FontId::proportional(13.0),
            Color32::from_rgb(0xe6, 0xe6, 0xee),
        );

        row(278.0, "光标");
        for (i, name) in CURSORS.iter().enumerate() {
            let btn_w = ((w - 140.0 - 16.0) / 3.0).max(90.0);
            let r = Rect::from_min_size(
                Pos2::new(
                    panel.left() + 110.0 + (btn_w + 8.0) * i as f32,
                    panel.top() + 264.0 * k,
                ),
                Vec2::new(btn_w, (28.0 * k).max(20.0)),
            );
            let active = (i == 0 && self.cursor_shape == CursorStyle::Block)
                || (i == 1 && self.cursor_shape == CursorStyle::Bar)
                || (i == 2 && self.cursor_shape == CursorStyle::Underline);
            settings_button(
                painter,
                r,
                name,
                active,
                hover,
                &mut self.settings_actions,
                SettingsAction::Cursor(i),
            );
        }

        row(330.0, "标签栏");
        let bar_btn = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 316.0 * k),
            Vec2::new(180.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            bar_btn,
            if self.tab_bar_hidden {
                "已收起 · 点击显示"
            } else {
                "显示中 · 点击收起"
            },
            !self.tab_bar_hidden,
            hover,
            &mut self.settings_actions,
            SettingsAction::ToggleBar,
        );

        row(382.0, "回滚");
        let sb_minus = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 368.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        let sb_plus = Rect::from_min_size(
            Pos2::new(panel.left() + 220.0, panel.top() + 368.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            sb_minus,
            "−",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::ScrollDown,
        );
        settings_button(
            painter,
            sb_plus,
            "+",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::ScrollUp,
        );
        painter.text(
            Pos2::new(panel.left() + 186.0, panel.top() + 330.0 * k),
            Align2::CENTER_CENTER,
            format!("{}", self.scrollback),
            FontId::proportional(12.0),
            Color32::from_rgb(0xe6, 0xe6, 0xee),
        );

        row(434.0, "内边距");
        let pad_minus = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 420.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        let pad_plus = Rect::from_min_size(
            Pos2::new(panel.left() + 200.0, panel.top() + 420.0 * k),
            Vec2::new(32.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            pad_minus,
            "−",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::PadDown,
        );
        settings_button(
            painter,
            pad_plus,
            "+",
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::PadUp,
        );
        painter.text(
            Pos2::new(panel.left() + 166.0, panel.top() + 382.0 * k),
            Align2::CENTER_CENTER,
            format!("{:.0}", self.padding),
            FontId::proportional(13.0),
            Color32::from_rgb(0xe6, 0xe6, 0xee),
        );

        row(486.0, "配置");
        let profile = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 472.0 * k),
            Vec2::new(250.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            profile,
            if self.opts.no_profile {
                "PowerShell 配置：关闭"
            } else {
                "PowerShell 配置：加载"
            },
            self.opts.no_profile,
            hover,
            &mut self.settings_actions,
            SettingsAction::ProfileToggle,
        );

        row(538.0, "Shell");
        let shell_name = self
            .profiles
            .iter()
            .find(|p| p.id == self.default_profile)
            .map(|p| p.name.as_str())
            .unwrap_or("默认");
        let shell = Rect::from_min_size(
            Pos2::new(panel.left() + 110.0, panel.top() + 524.0 * k),
            Vec2::new(300.0, (28.0 * k).max(20.0)),
        );
        settings_button(
            painter,
            shell,
            &format!("默认配置：{shell_name}"),
            false,
            hover,
            &mut self.settings_actions,
            SettingsAction::ShellCycle,
        );

        let note = if let Some(text) = &self.settings_note {
            if ctx.input(|i| i.time) < self.settings_note_until {
                Some(text.clone())
            } else {
                None
            }
        } else {
            None
        };
        if let Some(text) = note {
            painter.text(
                Pos2::new(panel.left() + 24.0, panel.top() + 566.0 * k),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(12.0),
                Color32::from_rgb(0xa6, 0xe3, 0xa1),
            );
        }

        painter.text(
            Pos2::new(panel.left() + 24.0, panel.bottom() - 34.0),
            Align2::LEFT_TOP,
            "F1 / Ctrl+, 开关设置 · Esc 关闭 · 修改自动写入 lumen.toml",
            FontId::proportional(11.5),
            Color32::from_white_alpha(120),
        );
    }

    fn paint_pane_menu(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        self.pane_menu_items.clear();
        let Some((_id, mut pos)) = self.pane_menu.as_ref().map(|m| (m.pane, m.pos)) else {
            self.pane_menu_box = Rect::NOTHING;
            return;
        };
        let items = [
            (PaneMenuAction::Copy, "复制"),
            (PaneMenuAction::Paste, "粘贴"),
            (PaneMenuAction::SelectAll, "全选"),
            (PaneMenuAction::Clear, "清屏"),
            (PaneMenuAction::NewTab, "新建标签"),
            (PaneMenuAction::SplitV, "左右分屏"),
            (PaneMenuAction::SplitH, "上下分屏"),
            (
                PaneMenuAction::ToggleBar,
                if self.tab_bar_hidden {
                    "显示标签栏"
                } else {
                    "隐藏标签栏"
                },
            ),
        ];
        let w = 190.0;
        let h = items.len() as f32 * 30.0 + 10.0;
        pos.x = pos.x.min(rect.right() - w - 8.0).max(rect.left() + 8.0);
        pos.y = pos.y.min(rect.bottom() - h - 8.0).max(rect.top() + 8.0);
        let box_rect = Rect::from_min_size(pos, Vec2::new(w, h));
        self.pane_menu_box = box_rect;
        painter.rect_filled(
            box_rect,
            9.0,
            Color32::from_rgba_unmultiplied(18, 18, 26, 246),
        );
        painter.rect_stroke(
            box_rect,
            9.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
        );
        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        for (i, (action, label)) in items.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    box_rect.left() + 4.0,
                    box_rect.top() + 5.0 + 30.0 * i as f32,
                ),
                Vec2::new(w - 8.0, 28.0),
            );
            if r.contains(hover) {
                painter.rect_filled(r, 5.0, Color32::from_white_alpha(14));
            }
            painter.text(
                Pos2::new(r.left() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                *label,
                FontId::proportional(12.5),
                Color32::from_rgb(0xd8, 0xde, 0xe9),
            );
            self.pane_menu_items.push((r, *action));
        }
    }

    fn paint_tab_menu(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        self.menu_items.clear();
        let Some((index, mut pos, rename)) = self
            .tab_menu
            .as_ref()
            .map(|m| (m.index, m.pos, m.rename.clone()))
        else {
            self.menu_box = Rect::NOTHING;
            return;
        };
        let _ = index;
        let w = 190.0;
        let h = if rename.is_some() {
            96.0
        } else {
            4.0 * 30.0 + 10.0
        };
        pos.x = pos.x.min(rect.right() - w - 8.0).max(rect.left() + 8.0);
        pos.y = pos.y.min(rect.bottom() - h - 8.0).max(rect.top() + 8.0);
        let menu_rect = Rect::from_min_size(pos, Vec2::new(w, h));
        self.menu_box = menu_rect;
        painter.rect_filled(
            menu_rect,
            9.0,
            Color32::from_rgba_unmultiplied(18, 18, 26, 246),
        );
        painter.rect_stroke(
            menu_rect,
            9.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
        );
        if let Some(text) = &rename {
            painter.text(
                Pos2::new(menu_rect.left() + 12.0, menu_rect.top() + 12.0),
                Align2::LEFT_TOP,
                "重命名标签",
                FontId::proportional(12.0),
                Color32::from_white_alpha(150),
            );
            let input = Rect::from_min_size(
                Pos2::new(menu_rect.left() + 10.0, menu_rect.top() + 34.0),
                Vec2::new(w - 20.0, 30.0),
            );
            painter.rect_filled(input, 6.0, Color32::from_rgb(30, 30, 40));
            painter.text(
                Pos2::new(input.left() + 8.0, input.center().y),
                Align2::LEFT_CENTER,
                format!("{text}|"),
                FontId::monospace(13.0),
                Color32::from_rgb(0xe6, 0xe6, 0xee),
            );
            painter.text(
                Pos2::new(menu_rect.left() + 12.0, menu_rect.top() + 74.0),
                Align2::LEFT_TOP,
                "Enter 确认 · Esc 取消",
                FontId::proportional(11.0),
                Color32::from_white_alpha(120),
            );
            return;
        }
        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        let items = [
            (TabMenuAction::Close, "关闭标签"),
            (TabMenuAction::CloseOthers, "关闭其他"),
            (TabMenuAction::CloseRight, "关闭右侧"),
            (TabMenuAction::Rename, "重命名…"),
        ];
        for (i, (action, label)) in items.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    menu_rect.left() + 4.0,
                    menu_rect.top() + 5.0 + 30.0 * i as f32,
                ),
                Vec2::new(w - 8.0, 28.0),
            );
            if r.contains(hover) {
                painter.rect_filled(r, 5.0, Color32::from_white_alpha(14));
            }
            painter.text(
                Pos2::new(r.left() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                *label,
                FontId::proportional(12.5),
                Color32::from_rgb(0xd8, 0xde, 0xe9),
            );
            self.menu_items.push((r, *action));
        }
    }

    fn paint_search(&self, painter: &egui::Painter, rect: Rect) {
        let w = (rect.width() - 80.0).min(640.0);
        let bar = Rect::from_min_size(
            Pos2::new(rect.center().x - w * 0.5, rect.bottom() - 58.0),
            Vec2::new(w, 40.0),
        );
        painter.rect_filled(bar, 10.0, Color32::from_rgba_unmultiplied(12, 12, 18, 236));
        painter.rect_stroke(bar, 10.0, Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.55)));
        let empty = self.search_query.is_empty();
        let text = if empty {
            "搜索当前窗格…".to_string()
        } else {
            self.search_query.clone()
        };
        let icon = Pos2::new(bar.left() + 18.0, bar.center().y - 1.0);
        painter.circle_stroke(
            icon,
            5.0,
            Stroke::new(1.2_f32, Color32::from_white_alpha(150)),
        );
        painter.line_segment(
            [icon + Vec2::new(3.6, 3.6), icon + Vec2::new(7.2, 7.2)],
            Stroke::new(1.4_f32, Color32::from_white_alpha(150)),
        );
        painter.text(
            Pos2::new(bar.left() + 32.0, bar.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(13.5),
            if empty {
                Color32::from_white_alpha(110)
            } else {
                Color32::from_rgb(0xe6, 0xe6, 0xee)
            },
        );
        let count = if self.search_matches.is_empty() {
            "0 / 0".to_string()
        } else {
            format!("{} / {}", self.search_index + 1, self.search_matches.len())
        };
        painter.text(
            Pos2::new(bar.right() - 14.0, bar.center().y),
            Align2::RIGHT_CENTER,
            count,
            FontId::proportional(12.0),
            Color32::from_white_alpha(150),
        );
    }

    fn paint_chrome(&self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        if !self.show_chrome {
            return;
        }
        let hover = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO);
        let (gear_r, min_r, max_r, close_r) = chrome_buttons(rect);
        let pill = chrome_pill(rect);

        painter.rect_filled(pill, 9.0, Color32::from_rgba_unmultiplied(12, 12, 18, 205));
        painter.rect_stroke(
            pill,
            9.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
        );

        let gear_hot = gear_r.contains(hover);
        if gear_hot {
            painter.rect_filled(gear_r, 6.0, Color32::from_white_alpha(20));
        }
        let gc = gear_r.center();
        for i in -1..=1 {
            let y = gc.y + i as f32 * 5.0;
            painter.line_segment(
                [Pos2::new(gc.x - 6.0, y), Pos2::new(gc.x + 6.0, y)],
                Stroke::new(
                    1.4_f32,
                    Color32::from_white_alpha(if gear_hot { 235 } else { 180 }),
                ),
            );
        }
        for (r, glyph, hover_color) in [
            (min_r, "–", Color32::from_white_alpha(20)),
            (max_r, "□", Color32::from_white_alpha(20)),
            (close_r, "×", Color32::from_rgb(0xe8, 0x4a, 0x5f)),
        ] {
            let hot = r.contains(hover);
            if hot {
                painter.rect_filled(r, 6.0, hover_color);
            }
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(12.0),
                Color32::from_white_alpha(if hot { 240 } else { 185 }),
            );
        }
    }
}

fn padded(outer: Rect, pad: f32) -> Rect {
    let px = pad.clamp(0.0, 40.0);
    let py = (px * 0.7).clamp(0.0, 40.0);
    Rect::from_min_max(
        Pos2::new(outer.left() + px, outer.top() + py),
        Pos2::new(outer.right() - px, outer.bottom() - py),
    )
}

fn pane_at(rects: &[(u64, Rect)], pos: Pos2) -> Option<u64> {
    rects
        .iter()
        .find(|(_, r)| r.contains(pos))
        .map(|(id, _)| *id)
}

fn settings_button(
    painter: &egui::Painter,
    r: Rect,
    label: &str,
    active: bool,
    hover: Pos2,
    actions: &mut Vec<(Rect, SettingsAction)>,
    action: SettingsAction,
) {
    let hot = r.contains(hover);
    let bg = if active {
        ACCENT.gamma_multiply(0.85)
    } else if hot {
        Color32::from_white_alpha(20)
    } else {
        Color32::from_white_alpha(7)
    };
    painter.rect_filled(r, 6.0, bg);
    let fg = if active {
        Color32::from_rgb(0x11, 0x11, 0x16)
    } else {
        Color32::from_rgb(0xd8, 0xde, 0xe9)
    };
    painter.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        fg,
    );
    actions.push((r, action));
}

fn paint_powerline_glyph(painter: &egui::Painter, r: Rect, ch: char, color: Color32) -> bool {
    let x0 = r.left();
    let x1 = r.right();
    let y0 = r.top();
    let y1 = r.bottom();
    let cy = (y0 + y1) * 0.5;
    let points = match ch {
        '\u{E0B0}' => vec![Pos2::new(x0, y0), Pos2::new(x0, y1), Pos2::new(x1, cy)],
        '\u{E0B2}' => vec![Pos2::new(x1, y0), Pos2::new(x1, y1), Pos2::new(x0, cy)],
        '\u{E0B1}' => vec![
            Pos2::new(x0, y0),
            Pos2::new(x0, y1),
            Pos2::new(x0 + (x1 - x0) * 0.6, cy),
        ],
        '\u{E0B3}' => vec![
            Pos2::new(x1, y0),
            Pos2::new(x1, y1),
            Pos2::new(x1 - (x1 - x0) * 0.6, cy),
        ],
        _ => return false,
    };
    painter.add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    true
}

fn paint_box_glyph(painter: &egui::Painter, r: Rect, ch: char, color: Color32) -> bool {
    let x0 = r.left();
    let x1 = r.right();
    let y0 = r.top();
    let y1 = r.bottom();
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let w = 1.0 / painter.ctx().pixels_per_point().max(1.0);
    let ext = w * 0.5;
    let stroke = egui::Stroke::new(w, color);
    let mut segs: Vec<[Pos2; 2]> = Vec::new();
    let horizontal = |y: f32| [Pos2::new(x0 - ext, y), Pos2::new(x1 + ext, y)];
    let vertical = |x: f32| [Pos2::new(x, y0 - ext), Pos2::new(x, y1 + ext)];
    match ch {
        '─' | '━' | '╌' | '╍' | '┄' | '┅' | '┈' | '┉' => segs.push(horizontal(cy)),
        '│' | '┃' | '╎' | '╏' | '┆' | '┇' | '┊' | '┋' => segs.push(vertical(cx)),
        '┌' | '┏' | '╭' => {
            segs.push([Pos2::new(cx, y0), Pos2::new(cx, cy)]);
            segs.push([Pos2::new(cx, cy), Pos2::new(x1, cy)]);
        }
        '┐' | '┓' | '╮' => {
            segs.push([Pos2::new(x0, cy), Pos2::new(cx, cy)]);
            segs.push([Pos2::new(cx, cy), Pos2::new(cx, y1)]);
        }
        '└' | '┗' | '╰' => {
            segs.push([Pos2::new(cx, cy), Pos2::new(cx, y1)]);
            segs.push([Pos2::new(cx, cy), Pos2::new(x1, cy)]);
        }
        '┘' | '┛' | '╯' => {
            segs.push([Pos2::new(x0, cy), Pos2::new(cx, cy)]);
            segs.push([Pos2::new(cx, y0), Pos2::new(cx, cy)]);
        }
        '├' | '┣' => {
            segs.push([Pos2::new(x0, cy), Pos2::new(x1, cy)]);
            segs.push(vertical(cx));
        }
        '┤' | '┫' => {
            segs.push([Pos2::new(x0, cy), Pos2::new(x1, cy)]);
            segs.push(vertical(cx));
        }
        '┬' | '┳' => {
            segs.push(horizontal(cy));
            segs.push([Pos2::new(cx, cy), Pos2::new(cx, y1)]);
        }
        '┴' | '┻' => {
            segs.push(horizontal(cy));
            segs.push([Pos2::new(cx, y0), Pos2::new(cx, cy)]);
        }
        '┼' | '╋' => {
            segs.push(horizontal(cy));
            segs.push(vertical(cx));
        }
        '╴' => segs.push([Pos2::new(cx, cy), Pos2::new(x0, cy)]),
        '╵' => segs.push([Pos2::new(cx, cy), Pos2::new(cx, y1)]),
        '╶' => segs.push([Pos2::new(cx, cy), Pos2::new(x1, cy)]),
        '╷' => segs.push([Pos2::new(cx, cy), Pos2::new(cx, y0)]),
        _ => return false,
    }
    for seg in segs {
        painter.line_segment(seg, stroke);
    }
    true
}

fn select_word_at(pane: &mut Pane, x: usize, y: usize) {
    let row = pane.term.grid.row(y).to_vec();
    if row.is_empty() {
        return;
    }
    let is_word = |c: char| {
        c.is_alphanumeric()
            || matches!(
                c,
                '_' | '-' | '.' | '/' | '\\' | ':' | '~' | '@' | '+' | '%' | '?' | '&' | '='
            )
    };
    let mut start = x.min(row.len() - 1);
    while start > 0 && is_word(row[start - 1].ch) {
        start -= 1;
    }
    let mut end = x.min(row.len() - 1);
    while end + 1 < row.len() && is_word(row[end + 1].ch) {
        end += 1;
    }
    pane.selection = Some(Selection {
        start: (start, y),
        end: (end, y),
    });
}

#[cfg(windows)]
fn clipboard_text() -> Option<String> {
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn GetClipboardData(format: u32) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalLock(mem: isize) -> *const u16;
        fn GlobalUnlock(mem: isize) -> i32;
    }
    unsafe {
        if OpenClipboard(0) == 0 {
            return None;
        }
        let mut out = None;
        if IsClipboardFormatAvailable(13) != 0 {
            let handle = GetClipboardData(13);
            if handle != 0 {
                let ptr = GlobalLock(handle);
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                        ptr, len,
                    )));
                    GlobalUnlock(handle);
                }
            }
        }
        CloseClipboard();
        out
    }
}

#[cfg(not(windows))]
fn clipboard_text() -> Option<String> {
    None
}

fn cell_at(
    pane: &Pane,
    outer: Rect,
    pos: Pos2,
    cw: f32,
    ch: f32,
    pad: f32,
) -> Option<(usize, usize)> {
    let inner = padded(outer, pad);
    if !inner.contains(pos) {
        return None;
    }
    let x =
        (((pos.x - inner.left()) / cw).floor() as isize).clamp(0, pane.cols as isize - 1) as usize;
    let y =
        (((pos.y - inner.top()) / ch).floor() as isize).clamp(0, pane.rows as isize - 1) as usize;
    Some((x, y))
}

/// Paint one pane. Returns the cursor position when it was drawn.
#[allow(clippy::too_many_arguments)]
fn paint_pane(
    painter: &egui::Painter,
    pane: &Pane,
    outer: Rect,
    focused: bool,
    multi: bool,
    cell_w: f32,
    cell_h: f32,
    pad: f32,
    font: &FontId,
    palette: &[Color32; 16],
    links: &mut Vec<(Rect, String)>,
    restart_hits: &mut Vec<(u64, Rect)>,
    search: &[SearchMatch],
    search_index: usize,
    history: usize,
    cursor_style: CursorStyle,
    cursor_on: bool,
    preedit: &str,
) -> Option<Pos2> {
    let inner = padded(outer, pad);
    let offset = pane.term.scroll_offset;
    let origin = inner.min;

    if multi {
        painter.rect_filled(outer, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 20));
        if focused {
            painter.rect_stroke(
                outer.shrink(0.5),
                4.0,
                Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.35)),
            );
        }
    }

    if let Some(sel) = &pane.selection {
        let ((sx, sy), (ex, ey)) = sel.ordered();
        let color = Color32::from_rgba_unmultiplied(137, 180, 250, 64);
        for y in sy..=ey {
            let (a, b) = if sy == ey {
                (sx, ex)
            } else if y == sy {
                (sx, pane.cols - 1)
            } else if y == ey {
                (0, ex)
            } else {
                (0, pane.cols - 1)
            };
            let r = Rect::from_min_max(
                Pos2::new(origin.x + a as f32 * cell_w, origin.y + y as f32 * cell_h),
                Pos2::new(
                    origin.x + (b + 1) as f32 * cell_w,
                    origin.y + (y + 1) as f32 * cell_h,
                ),
            );
            painter.rect_filled(r, 0.0, color);
        }
    }

    let cursor = if focused && !pane.exited {
        pane.term.cursor(offset)
    } else {
        None
    };

    for row in 0..pane.rows {
        let cells = pane.term.visible_line(row, offset);
        let spans = crate::links::find_links(cells, &pane.term.hyperlinks);
        let y = origin.y + row as f32 * cell_h;
        let abs_line = history.saturating_sub(offset) + row;
        let style = |col: usize| -> (Color32, Color32, bool) {
            let in_link = spans.iter().any(|s| col >= s.start && col <= s.end);
            let cell = cells[col];
            let is_cursor =
                cursor_on && cursor_style == CursorStyle::Block && cursor == Some((col, row));
            let mut fg = resolve(cell.fg, FG_DEFAULT, palette);
            let mut bg = resolve(cell.bg, BG_DEFAULT, palette);
            let mut has_bg = !matches!(cell.bg, Color::Default) || cell.attrs.inverse;
            if cell.attrs.inverse {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.attrs.dim {
                fg = fg.gamma_multiply(0.65);
            }
            if in_link && matches!(cell.fg, Color::Default) {
                fg = LINK;
            }
            if is_cursor {
                bg = ACCENT;
                fg = Color32::from_rgb(0x11, 0x11, 0x16);
                has_bg = true;
            }
            (fg, bg, has_bg)
        };

        let cols = pane.cols.min(cells.len());
        let mut run: Option<(usize, Color32)> = None;
        for col in 0..cols {
            let (_, bg, has_bg) = style(col);
            if has_bg {
                if let Some((start, color)) = run {
                    if color == bg {
                        continue;
                    }
                    let r = Rect::from_min_max(
                        Pos2::new(origin.x + start as f32 * cell_w, y),
                        Pos2::new(origin.x + col as f32 * cell_w, y + cell_h),
                    );
                    painter.rect_filled(r, 0.0, color.gamma_multiply(0.94));
                }
                run = Some((col, bg));
            } else if let Some((start, color)) = run.take() {
                let r = Rect::from_min_max(
                    Pos2::new(origin.x + start as f32 * cell_w, y),
                    Pos2::new(origin.x + col as f32 * cell_w, y + cell_h),
                );
                painter.rect_filled(r, 0.0, color.gamma_multiply(0.94));
            }
        }
        if let Some((start, color)) = run {
            let r = Rect::from_min_max(
                Pos2::new(origin.x + start as f32 * cell_w, y),
                Pos2::new(origin.x + cols as f32 * cell_w, y + cell_h),
            );
            painter.rect_filled(r, 0.0, color.gamma_multiply(0.94));
        }

        for (mi, m) in search.iter().enumerate() {
            if m.pane != pane.id || m.line != abs_line {
                continue;
            }
            let r = Rect::from_min_max(
                Pos2::new(origin.x + m.start as f32 * cell_w, y),
                Pos2::new(origin.x + (m.end + 1) as f32 * cell_w, y + cell_h),
            );
            let color = if mi == search_index {
                Color32::from_rgba_unmultiplied(250, 179, 135, 95)
            } else {
                Color32::from_rgba_unmultiplied(249, 226, 175, 60)
            };
            painter.rect_filled(r, 2.0, color);
        }

        for col in 0..cols {
            let (fg, _, _) = style(col);
            let cell = cells[col];
            let cell_rect = Rect::from_min_size(
                Pos2::new(origin.x + col as f32 * cell_w, y),
                Vec2::new(cell_w, cell_h),
            );
            if cell.ch != ' ' && cell.ch != '\0' {
                let pos = cell_rect.min;
                if !paint_powerline_glyph(painter, cell_rect, cell.ch, fg)
                    && !paint_box_glyph(painter, cell_rect, cell.ch, fg)
                {
                    painter.text(pos, Align2::LEFT_TOP, cell.ch.to_string(), font.clone(), fg);
                }
                let is_graphic = matches!(
                    cell.ch,
                    '\u{2500}'..='\u{257F}' | '\u{2580}'..='\u{259F}' | '\u{2800}'..='\u{28FF}'
                );
                if cell.attrs.bold && !is_graphic {
                    painter.text(
                        pos + Vec2::new(0.5, 0.0),
                        Align2::LEFT_TOP,
                        cell.ch.to_string(),
                        font.clone(),
                        fg,
                    );
                }
                if cell.attrs.underline || spans.iter().any(|s| col >= s.start && col <= s.end) {
                    let y2 = cell_rect.bottom() - 1.5;
                    let color = if spans.iter().any(|s| col >= s.start && col <= s.end) {
                        LINK
                    } else {
                        fg
                    };
                    painter.line_segment(
                        [
                            Pos2::new(cell_rect.left(), y2),
                            Pos2::new(cell_rect.right(), y2),
                        ],
                        Stroke::new(1.0_f32, color),
                    );
                }
            }
        }
        for s in &spans {
            let r = Rect::from_min_max(
                Pos2::new(origin.x + s.start as f32 * cell_w, y),
                Pos2::new(origin.x + (s.end + 1) as f32 * cell_w, y + cell_h),
            );
            links.push((r, s.url.clone()));
        }
    }

    if pane.exited {
        painter.rect_filled(inner, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
        painter.text(
            inner.center() - Vec2::new(0.0, 22.0),
            Align2::CENTER_CENTER,
            "进程已退出",
            FontId::proportional(15.0),
            Color32::from_rgb(0xd8, 0xde, 0xe9),
        );
        let btn = Rect::from_center_size(
            inner.center() + Vec2::new(0.0, 16.0),
            Vec2::new(132.0, 32.0),
        );
        painter.rect_filled(btn, 7.0, ACCENT);
        painter.text(
            btn.center(),
            Align2::CENTER_CENTER,
            "重启",
            FontId::proportional(13.0),
            Color32::from_rgb(0x11, 0x11, 0x16),
        );
        restart_hits.push((pane.id, btn));
    }

    if let Some(err) = &pane.error {
        painter.text(
            inner.center(),
            Align2::CENTER_CENTER,
            err,
            FontId::proportional(14.0),
            Color32::from_rgb(0xf3, 0x8b, 0xa8),
        );
    }

    if let Some((cx, cy)) = cursor {
        let pos = Pos2::new(origin.x + cx as f32 * cell_w, origin.y + cy as f32 * cell_h);
        if cursor_on {
            match cursor_style {
                CursorStyle::Block => {}
                CursorStyle::Bar => {
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(pos.x + 1.0, pos.y + 2.0),
                            Vec2::new(2.0, cell_h - 4.0),
                        ),
                        1.0,
                        ACCENT,
                    );
                }
                CursorStyle::Underline => {
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(pos.x, pos.y + cell_h - 2.0),
                            Vec2::new(cell_w, 2.0),
                        ),
                        1.0,
                        ACCENT,
                    );
                }
            }
            if !pane.term.cursor_visible {
                painter.rect_stroke(
                    Rect::from_min_size(pos, Vec2::new(cell_w, cell_h)),
                    0.0,
                    Stroke::new(1.0_f32, ACCENT),
                );
            }
        }
        // IME preedit, drawn inline at the cursor.
        if !preedit.is_empty() {
            let pw = (preedit.chars().count() as f32 * cell_w).max(cell_w * 1.2);
            let prect = Rect::from_min_size(pos, Vec2::new(pw, cell_h));
            painter.rect_filled(
                prect,
                3.0,
                Color32::from_rgba_unmultiplied(137, 180, 250, 200),
            );
            painter.text(
                Pos2::new(pos.x + 2.0, pos.y),
                Align2::LEFT_TOP,
                preedit,
                font.clone(),
                Color32::from_rgb(0x11, 0x11, 0x16),
            );
        }
        if offset > 0 {
            let frac = offset as f32 / (offset + pane.rows) as f32;
            let h = (inner.height() * frac.max(0.06)).max(18.0);
            let x = outer.right() - 5.0;
            let y = inner.bottom() - h;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(3.0, h)),
                2.0,
                ACCENT.gamma_multiply(0.7),
            );
        }
        return Some(pos);
    }
    None
}

fn resolve(color: Color, default: Color32, palette: &[Color32; 16]) -> Color32 {
    match color {
        Color::Default => default,
        Color::Indexed(i) => indexed(i, palette),
        Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

fn indexed(i: u8, palette: &[Color32; 16]) -> Color32 {
    match i {
        0..=15 => palette[i as usize],
        16..=231 => {
            let i = i - 16;
            let levels = [0u8, 95, 135, 175, 215, 255];
            Color32::from_rgb(
                levels[(i / 36) as usize],
                levels[((i % 36) / 6) as usize],
                levels[(i % 6) as usize],
            )
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
    }
}

fn encode_key(
    key: egui::Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
    term: &Terminal,
) -> Option<Vec<u8>> {
    use egui::Key::*;
    let app = term.app_cursor;
    let mut out: Vec<u8> = Vec::new();
    if alt {
        out.push(0x1b);
    }
    let cursor = |c: u8| {
        let mut out = if app {
            b"\x1bO".to_vec()
        } else {
            b"\x1b[".to_vec()
        };
        out.push(c);
        out
    };
    match key {
        Enter => out.push(b'\r'),
        Tab => {
            if shift {
                out.extend_from_slice(b"\x1b[Z");
            } else {
                out.push(b'\t');
            }
        }
        Backspace => out.push(0x7f),
        Escape => out.push(0x1b),
        ArrowUp => out.extend_from_slice(&cursor(b'A')),
        ArrowDown => out.extend_from_slice(&cursor(b'B')),
        ArrowRight => out.extend_from_slice(&cursor(b'C')),
        ArrowLeft => out.extend_from_slice(&cursor(b'D')),
        Home => out.extend_from_slice(if app { b"\x1bOH" } else { b"\x1b[H" }),
        End => out.extend_from_slice(if app { b"\x1bOF" } else { b"\x1b[F" }),
        Insert => out.extend_from_slice(b"\x1b[2~"),
        Delete => out.extend_from_slice(b"\x1b[3~"),
        PageUp => out.extend_from_slice(b"\x1b[5~"),
        PageDown => out.extend_from_slice(b"\x1b[6~"),
        F1 => out.extend_from_slice(b"\x1bOP"),
        F2 => out.extend_from_slice(b"\x1bOQ"),
        F3 => out.extend_from_slice(b"\x1bOR"),
        F4 => out.extend_from_slice(b"\x1bOS"),
        F5 => out.extend_from_slice(b"\x1b[15~"),
        F6 => out.extend_from_slice(b"\x1b[17~"),
        F7 => out.extend_from_slice(b"\x1b[18~"),
        F8 => out.extend_from_slice(b"\x1b[19~"),
        F9 => out.extend_from_slice(b"\x1b[20~"),
        F10 => out.extend_from_slice(b"\x1b[21~"),
        F11 => out.extend_from_slice(b"\x1b[23~"),
        F12 => out.extend_from_slice(b"\x1b[24~"),
        _ => {
            if ctrl {
                let name = format!("{key:?}");
                let mut chars = name.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    if c.is_ascii_alphabetic() {
                        out.push((c.to_ascii_uppercase() as u8) - b'@');
                        return Some(out);
                    }
                }
            }
            return None;
        }
    }
    Some(out)
}

fn cover_uv(rect: Rect, tex: Vec2) -> Rect {
    let scale = (rect.width() / tex.x).max(rect.height() / tex.y);
    let w = rect.width() / scale / tex.x;
    let h = rect.height() / scale / tex.y;
    Rect::from_min_max(
        Pos2::new((1.0 - w) * 0.5, (1.0 - h) * 0.5),
        Pos2::new((1.0 + w) * 0.5, (1.0 + h) * 0.5),
    )
}

fn resize_direction(pos: Pos2, rect: Rect) -> Option<egui::ResizeDirection> {
    let e = RESIZE_EDGE;
    let left = pos.x < rect.left() + e;
    let right = pos.x > rect.right() - e;
    let top = pos.y < rect.top() + e;
    let bottom = pos.y > rect.bottom() - e;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(egui::ResizeDirection::NorthWest),
        (_, true, true, _) => Some(egui::ResizeDirection::NorthEast),
        (true, _, _, true) => Some(egui::ResizeDirection::SouthWest),
        (_, true, _, true) => Some(egui::ResizeDirection::SouthEast),
        (true, _, _, _) => Some(egui::ResizeDirection::West),
        (_, true, _, _) => Some(egui::ResizeDirection::East),
        (_, _, true, _) => Some(egui::ResizeDirection::North),
        (_, _, _, true) => Some(egui::ResizeDirection::South),
        _ => None,
    }
}

fn resize_cursor(dir: egui::ResizeDirection) -> CursorIcon {
    use egui::ResizeDirection::*;
    match dir {
        West | East => CursorIcon::ResizeHorizontal,
        North | South => CursorIcon::ResizeVertical,
        NorthWest | SouthEast => CursorIcon::ResizeNwSe,
        NorthEast | SouthWest => CursorIcon::ResizeNeSw,
    }
}

fn chrome_buttons(rect: Rect) -> (Rect, Rect, Rect, Rect) {
    let w = 34.0;
    let h = 24.0;
    let top = rect.top() + 8.0;
    let right = rect.right() - 10.0;
    let close = Rect::from_min_size(Pos2::new(right - w, top), Vec2::new(w, h));
    let max = Rect::from_min_size(Pos2::new(right - w * 2.0, top), Vec2::new(w, h));
    let min = Rect::from_min_size(Pos2::new(right - w * 3.0, top), Vec2::new(w, h));
    let gear = Rect::from_min_size(Pos2::new(right - w * 4.0, top), Vec2::new(w, h));
    (gear, min, max, close)
}

fn chrome_pill(rect: Rect) -> Rect {
    let (gear, _, _, close) = chrome_buttons(rect);
    Rect::from_min_max(
        Pos2::new(gear.left() - 5.0, gear.top() - 5.0),
        Pos2::new(close.right() + 5.0, close.bottom() + 5.0),
    )
}

fn install_fonts(ctx: &egui::Context, custom: &[PathBuf]) {
    let mut fonts = egui::FontDefinitions::default();

    let mut added = 0usize;
    for (i, path) in custom.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let name = format!("lumen-mono-{i}");
        fonts
            .font_data
            .insert(name.clone(), egui::FontData::from_owned(bytes));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(added, name);
        added += 1;
    }
    if added == 0 {
        if let Some(bytes) = read_first(&[
            "C:/Windows/Fonts/CascadiaMono.ttf",
            "C:/Windows/Fonts/consola.ttf",
        ]) {
            fonts
                .font_data
                .insert("lumen-mono".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "lumen-mono".to_owned());
        }
    }

    push_fallback(
        &mut fonts,
        "lumen-symbol-mono",
        &[
            "C:/Windows/Fonts/CascadiaMono.ttf",
            "C:/Windows/Fonts/CascadiaCode.ttf",
            "C:/Windows/Fonts/consola.ttf",
        ],
        true,
    );

    push_fallback(
        &mut fonts,
        "lumen-nerd",
        &[
            "C:/Windows/Fonts/CaskaydiaCoveNerdFontMono-Regular.ttf",
            "C:/Windows/Fonts/CaskaydiaCoveNerdFont-Regular.ttf",
            "C:/Windows/Fonts/JetBrainsMonoNLNerdFontMono-Regular.ttf",
            "C:/Windows/Fonts/JetBrainsMonoNerdFontMono-Regular.ttf",
            "C:/Windows/Fonts/SymbolsNerdFontMono-Regular.ttf",
            "C:/Windows/Fonts/SymbolsNerdFont-Regular.ttf",
        ],
        true,
    );

    if let Some(bytes) = read_first(&["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/simhei.ttf"]) {
        let mut data = egui::FontData::from_owned(bytes);
        data.index = 0;
        fonts.font_data.insert("lumen-cjk".to_owned(), data);
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("lumen-cjk".to_owned());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("lumen-cjk".to_owned());
    }

    push_fallback(
        &mut fonts,
        "lumen-symbol",
        &["C:/Windows/Fonts/seguisym.ttf"],
        true,
    );
    push_fallback(
        &mut fonts,
        "lumen-emoji",
        &["C:/Windows/Fonts/seguiemj.ttf"],
        true,
    );

    ctx.set_fonts(fonts);
}

fn push_fallback(fonts: &mut egui::FontDefinitions, key: &str, paths: &[&str], proportional: bool) {
    let mut candidates: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("Microsoft/Windows/Fonts");
        for path in paths {
            if let Some(name) = std::path::Path::new(path).file_name() {
                candidates.push(dir.join(name));
            }
        }
    }
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        return;
    };
    fonts
        .font_data
        .insert(key.to_string(), egui::FontData::from_owned(bytes));
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push(key.to_string());
    if proportional {
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push(key.to_string());
    }
}

fn read_first(paths: &[&str]) -> Option<Vec<u8>> {
    for p in paths {
        if let Ok(bytes) = std::fs::read(p) {
            return Some(bytes);
        }
    }
    None
}

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/logo.png"))
        .ok()?
        .to_rgba8();
    Some(egui::IconData {
        rgba: img.as_raw().clone(),
        width: img.width(),
        height: img.height(),
    })
}

#[cfg(windows)]
fn desktop_wallpaper() -> Option<PathBuf> {
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            data: *mut std::ffi::c_void,
            win_ini: u32,
        ) -> i32;
    }
    let mut buf = [0u16; 1024];
    let ok = unsafe {
        SystemParametersInfoW(
            0x0073, // SPI_GETDESKWALLPAPER
            buf.len() as u32,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn desktop_wallpaper() -> Option<PathBuf> {
    None
}

fn load_background(ctx: &egui::Context, path: &PathBuf) -> Option<TextureHandle> {
    let img = if path.as_os_str() == "lumen" {
        image::load_from_memory(include_bytes!("../assets/wallpaper.jpg"))
            .ok()?
            .to_rgba8()
    } else {
        let path = if path.as_os_str() == "desktop" {
            &desktop_wallpaper()?
        } else {
            path
        };
        image::open(path).ok()?.to_rgba8()
    };
    let (w, h) = img.dimensions();
    const MAX_SIDE: u32 = 2000;
    let scale = (MAX_SIDE as f32 / w as f32)
        .min(MAX_SIDE as f32 / h as f32)
        .min(1.0);
    let img = if scale < 1.0 {
        let nw = (w as f32 * scale) as u32;
        let nh = (h as f32 * scale) as u32;
        image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let (w, h) = img.dimensions();
    let mut pixels = img.into_raw();
    for px in pixels.chunks_exact_mut(4) {
        px[0] = (px[0] as f32 * 0.68) as u8;
        px[1] = (px[1] as f32 * 0.68) as u8;
        px[2] = (px[2] as f32 * 0.72) as u8;
    }
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
    Some(ctx.load_texture("lumen-bg", color, egui::TextureOptions::LINEAR))
}

#[cfg(windows)]
fn pick_image_file(owner: isize, initial: Option<&std::path::Path>) -> Option<PathBuf> {
    #[repr(C)]
    struct OpenFileNameW {
        struct_size: u32,
        owner: isize,
        instance: isize,
        filter: *const u16,
        custom_filter: *mut u16,
        max_custom_filter: u32,
        filter_index: u32,
        file: *mut u16,
        max_file: u32,
        file_title: *mut u16,
        max_file_title: u32,
        initial_dir: *const u16,
        title: *const u16,
        flags: u32,
        file_offset: u16,
        file_extension: u16,
        default_ext: *const u16,
        custom_data: isize,
        hook: isize,
        template: *const u16,
        reserved: *mut std::ffi::c_void,
        reserved2: u32,
        flags_ex: u32,
    }
    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    }
    let filter: Vec<u16> = "图片\0*.png;*.jpg;*.jpeg;*.bmp;*.webp\0所有文件\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "选择壁纸"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut buffer = [0u16; 1024];
    let mut initial_dir: Option<Vec<u16>> = None;
    if let Some(path) = initial {
        let text: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .take(buffer.len() - 2)
            .collect();
        buffer[..text.len()].copy_from_slice(&text);
        if let Some(parent) = path.parent() {
            initial_dir = Some(
                parent
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect(),
            );
        }
    }
    let mut ofn = OpenFileNameW {
        struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        owner,
        instance: 0,
        filter: filter.as_ptr(),
        custom_filter: std::ptr::null_mut(),
        max_custom_filter: 0,
        filter_index: 1,
        file: buffer.as_mut_ptr(),
        max_file: buffer.len() as u32,
        file_title: std::ptr::null_mut(),
        max_file_title: 0,
        initial_dir: initial_dir
            .as_ref()
            .map_or(std::ptr::null(), |d| d.as_ptr()),
        title: title.as_ptr(),
        flags: 0x0000_1000 | 0x0000_0800 | 0x0008_0000 | 0x0000_0008,
        file_offset: 0,
        file_extension: 0,
        default_ext: std::ptr::null(),
        custom_data: 0,
        hook: 0,
        template: std::ptr::null(),
        reserved: std::ptr::null_mut(),
        reserved2: 0,
        flags_ex: 0,
    };
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

#[cfg(not(windows))]
fn pick_image_file(_owner: isize, _initial: Option<&std::path::Path>) -> Option<PathBuf> {
    None
}

fn window_hwnd(cc: &eframe::CreationContext<'_>) -> isize {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = handle.as_raw() {
                return w.hwnd.get();
            }
        }
    }
    0
}

#[cfg(windows)]
fn window_rect(hwnd: isize) -> Option<(f32, f32, f32, f32)> {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
    }
    if hwnd == 0 {
        return None;
    }
    let mut r = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe { GetWindowRect(hwnd, &mut r) };
    if ok == 0 {
        None
    } else {
        Some((
            r.left as f32,
            r.top as f32,
            (r.right - r.left) as f32,
            (r.bottom - r.top) as f32,
        ))
    }
}

#[cfg(not(windows))]
fn window_rect(_hwnd: isize) -> Option<(f32, f32, f32, f32)> {
    None
}

#[cfg(windows)]
fn ensure_window_on_screen(hwnd: isize, ppp: f32) -> Option<(f32, f32)> {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn MonitorFromRect(rect: *const Rect, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }
    let (left, top, width, height) = window_rect(hwnd)?;
    let rect = Rect {
        left: left as i32,
        top: top as i32,
        right: (left + width) as i32,
        bottom: (top + height) as i32,
    };
    let monitor = unsafe { MonitorFromRect(&rect, 2) };
    if monitor == 0 {
        return None;
    }
    let mut info = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
        rc_monitor: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rc_work: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        flags: 0,
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let ix = (rect.right.min(info.rc_work.right) - rect.left.max(info.rc_work.left)).max(0);
    let iy = (rect.bottom.min(info.rc_work.bottom) - rect.top.max(info.rc_work.top)).max(0);
    if ix >= 120 && iy >= 50 {
        return None;
    }
    let ppp = ppp.max(0.5);
    let x = (info.rc_work.left as f32 + 40.0) / ppp;
    let y = (info.rc_work.top as f32 + 40.0) / ppp;
    Some((x, y))
}

#[cfg(not(windows))]
fn ensure_window_on_screen(_hwnd: isize, _ppp: f32) -> Option<(f32, f32)> {
    None
}

fn enable_acrylic(cc: &eframe::CreationContext<'_>, tint: u8) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = cc.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(w) = handle.as_raw() else {
        return false;
    };
    let hwnd = w.hwnd.get();
    unsafe {
        let dark: i32 = 1;
        dwm_set(hwnd, 20, &dark);
        let corners: i32 = 2;
        dwm_set(hwnd, 33, &corners);
        if std::env::var_os("LUMEN_NO_ACCENT").is_some() {
            return false;
        }
        apply_accent(hwnd, tint)
    }
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct Wcad {
    attribute: u32,
    data: *mut std::ffi::c_void,
    size: usize,
}

unsafe fn apply_accent(hwnd: isize, tint: u8) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> *const std::ffi::c_void;
    }
    let name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
    let module = GetModuleHandleW(name.as_ptr());
    if module == 0 {
        return false;
    }
    let proc = GetProcAddress(module, b"SetWindowCompositionAttribute\0".as_ptr());
    if proc.is_null() {
        return false;
    }
    let f: extern "system" fn(isize, *mut Wcad) -> i32 = std::mem::transmute(proc);
    // ACCENT_ENABLE_ACRYLICBLURBEHIND + a dark tint (AABBGGRR).
    let mut policy = AccentPolicy {
        state: 4,
        flags: 2,
        gradient_color: ((tint as u32) << 24) | 0x00121218,
        animation_id: 0,
    };
    let mut data = Wcad {
        attribute: 19,
        data: &mut policy as *mut _ as *mut std::ffi::c_void,
        size: std::mem::size_of::<AccentPolicy>(),
    };
    f(hwnd, &mut data) != 0
}

unsafe fn dwm_set(hwnd: isize, attr: u32, value: &i32) {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attr: u32,
            value: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    DwmSetWindowAttribute(
        hwnd,
        attr,
        value as *const i32 as *const std::ffi::c_void,
        4,
    );
}

#[cfg(windows)]
fn acquire_single_instance() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attr: *const std::ffi::c_void, owner: i32, name: *const u16) -> isize;
        fn GetLastError() -> u32;
        fn SetLastError(err: u32);
    }
    let name: Vec<u16> = "Local\\LumenSingleInstance"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe { SetLastError(0) };
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle == 0 {
        return true;
    }
    unsafe { GetLastError() != 183 }
}

#[cfg(not(windows))]
fn acquire_single_instance() -> bool {
    true
}

#[cfg(windows)]
fn focus_existing_window() {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }
    let class: Vec<u16> = "Window Class"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let title: Vec<u16> = "Lumen".encode_utf16().chain(std::iter::once(0)).collect();
    let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    if hwnd != 0 {
        unsafe {
            ShowWindow(hwnd, 9);
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(not(windows))]
fn focus_existing_window() {}

fn toml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn toml_key_matches(line: &str, key: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return false;
    }
    match trimmed.split_once('=') {
        Some((k, _)) => k.trim() == key,
        None => false,
    }
}

fn remove_key(text: &str, key: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        if toml_key_matches(line, key) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn upsert_key(text: &str, key: &str, value: &str) -> String {
    let mut out = String::new();
    let mut replaced = false;
    for line in text.lines() {
        if toml_key_matches(line, key) {
            if !replaced {
                out.push_str(&format!("{} = {}\n", key, value));
                replaced = true;
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !replaced {
        out.push_str(&format!("{} = {}\n", key, value));
    }
    out
}

fn appdata_writable() -> bool {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("lumen");
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-test");
    match std::fs::write(&probe, b"x") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = state::crash_log_path() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                use std::io::Write;
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let bt = std::backtrace::Backtrace::force_capture();
                let _ = writeln!(
                    file,
                    "==== lumen {} ts={} ====\n{}\n{}",
                    env!("CARGO_PKG_VERSION"),
                    ts,
                    info,
                    bt
                );
            }
        }
        previous(info);
    }));
}

#[derive(Default, Clone)]
struct Args {
    config: Option<PathBuf>,
    bg: Option<PathBuf>,
    font_size: Option<f32>,
    font_path: Option<PathBuf>,
    no_profile: bool,
    run: Option<String>,
    acrylic: bool,
    theme: Option<String>,
    shell: Option<String>,
}

fn parse_args() -> Args {
    let mut out = Args::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => out.config = args.next().map(PathBuf::from),
            "--bg" => out.bg = args.next().map(PathBuf::from),
            "--font-size" => {
                out.font_size = args.next().and_then(|v| v.parse::<f32>().ok());
            }
            "--font-path" => out.font_path = args.next().map(PathBuf::from),
            "--no-profile" => out.no_profile = true,
            "--run" => out.run = args.next(),
            "--acrylic" => out.acrylic = true,
            "--theme" => out.theme = args.next(),
            "--shell" => out.shell = args.next(),
            "--version" | "-V" => {
                println!("lumen {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("Lumen — a small terminal in Rust");
                println!("  --config <path>    TOML config file");
                println!("  --bg <path>        wallpaper background image");
                println!("  --acrylic          blur the desktop behind the window (Win11)");
                println!("  --theme <name>     catppuccin | tokyonight | nord | gruvbox | dracula");
                println!("  --font-size <pt>   monospace font size (default 15)");
                println!("  --font-path <ttf>  custom monospace font file");
                println!("  --shell <path>     shell to run instead of PowerShell");
                println!("  --no-profile       start PowerShell without loading the profile");
                println!("  --run <command>    run a command right after startup");
                std::process::exit(0);
            }
            _ => {}
        }
    }
    out
}

fn normalize_background(background: Option<PathBuf>, acrylic: bool) -> (Option<PathBuf>, bool) {
    let mut bg = background;
    let mut ac = acrylic;
    if let Some(s) = bg.as_ref().and_then(|p| p.to_str()) {
        match s.to_ascii_lowercase().as_str() {
            "dark" | "none" => {
                bg = None;
                ac = false;
            }
            "acrylic" => {
                bg = None;
                ac = true;
            }
            "desktop" => {
                bg = Some(PathBuf::from("desktop"));
            }
            "lumen" | "builtin" | "default" => {
                bg = Some(PathBuf::from("lumen"));
                ac = false;
            }
            _ => {}
        }
    }
    (bg, ac)
}

fn merge_settings(cfg: &Config, args: &Args) -> Settings {
    let mut s = Settings::default();

    if let Some(v) = cfg.font_size {
        s.font_size = v;
    }
    if let Some(v) = args.font_size {
        s.font_size = v;
    }
    s.font_size = s.font_size.clamp(8.0, 40.0);

    let mut font_paths = Vec::new();
    if let Some(path) = args.font_path.clone() {
        font_paths.push(path);
    } else if let Some(families) = cfg.font_families.as_ref() {
        for name in families {
            if let Some(path) = config::font_file(name) {
                font_paths.push(path);
            }
        }
    }
    if font_paths.is_empty() {
        if let Some(path) = cfg.font_path.as_deref() {
            font_paths.push(PathBuf::from(path));
        } else if let Some(family) = cfg.font_family.as_deref() {
            if let Some(path) = config::font_file(family) {
                font_paths.push(path);
            }
        }
    }
    s.font_paths = font_paths;

    s.background = args
        .bg
        .clone()
        .or_else(|| cfg.background.as_deref().map(PathBuf::from));
    s.acrylic = args.acrylic || cfg.acrylic.unwrap_or(false);
    let (bg, acrylic) = normalize_background(s.background.take(), s.acrylic);
    s.background = bg;
    s.acrylic = acrylic;
    if let Some(v) = cfg.acrylic_tint {
        s.acrylic_tint = v;
    }
    if let Some(v) = cfg.acrylic_fill {
        s.acrylic_fill = v;
    }
    s.no_profile = args.no_profile || cfg.no_profile.unwrap_or(false);
    s.run = args.run.clone().or(cfg.run.clone());
    s.shell = args.shell.clone().or(cfg.shell.clone());
    if let Some(v) = cfg.cursor_shape.as_deref() {
        s.cursor_shape = v.to_ascii_lowercase();
    }
    if let Some(v) = cfg.cursor_blink {
        s.cursor_blink = v;
    }
    if let Some(v) = cfg.scrollback_lines {
        s.scrollback_lines = (v as usize).clamp(100, 100_000);
    }
    if let Some(v) = cfg.tab_bar {
        s.tab_bar = v;
    }
    if let Some(v) = cfg.padding {
        s.padding = (v as f32).clamp(0.0, 40.0);
    }
    if let Some(v) = &cfg.default_profile {
        s.default_profile = v.clone();
    }
    if let Some(v) = cfg.background_dim {
        s.bg_dim = v.min(230);
    }

    if let Some(name) = args.theme.as_deref().or(cfg.theme.as_deref()) {
        if let Some(p) = config::theme(name) {
            s.palette = p;
            s.theme_name = name.to_string();
            s.theme_config = name.to_string();
        } else if let Some(p) = config::palette_from_file(std::path::Path::new(name)) {
            s.palette = p;
            s.theme_name = "custom".to_string();
            s.theme_config = name.to_string();
        } else {
            eprintln!("lumen: theme not found: {name}");
        }
    }
    s
}

fn build_settings(args: &Args) -> Settings {
    let discovered = Config::discover(args.config.as_deref());
    let (path, cfg) = match discovered {
        Some((path, cfg)) => (Some(path), cfg),
        None => (None, Config::default()),
    };
    let mut settings = merge_settings(&cfg, args);
    settings.config_path = path;
    settings
}
fn main() -> eframe::Result {
    install_panic_hook();
    let args = parse_args();
    let mut settings = build_settings(&args);
    let safe_mode = !appdata_writable();

    if safe_mode {
        settings.no_profile = true;
        std::env::set_var("LUMEN_NO_HISTORY", "1");
    }
    if std::env::var_os("LUMEN_MULTI_INSTANCE").is_none() && !acquire_single_instance() {
        focus_existing_window();
        return Ok(());
    }
    let saved = state::load();
    let crash_notice = state::take_crash_notice().map(|p| p.display().to_string());
    let acrylic = settings.acrylic;

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([saved.width.max(520.0), saved.height.max(340.0)])
        .with_min_inner_size([520.0, 420.0])
        .with_decorations(false)
        .with_transparent(acrylic)
        .with_title("Lumen");
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    if let (Some(x), Some(y)) = (saved.x, saved.y) {
        viewport = viewport.with_position(egui::pos2(x, y));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Lumen",
        options,
        Box::new(move |cc| {
            Ok(Box::new(App::new(
                cc,
                settings,
                saved,
                crash_notice,
                args,
                safe_mode,
            )))
        }),
    )
}
impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_state();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.acrylic {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.04, 0.04, 0.05, 1.0]
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_start = std::time::Instant::now();
        let rect = ctx.input(|i| i.screen_rect);
        if self.search_open && self.active_pane().id != self.search_pane {
            self.close_search();
        }
        let now = ctx.input(|i| i.time);
        if self.bg_mode == BgMode::Wallpaper
            && self.bg_path.as_deref() == Some(std::path::Path::new("desktop"))
            && now > self.bg_refresh_at
        {
            self.bg_refresh_at = now + 3.0;
            if let Some(path) = desktop_wallpaper() {
                let mtime = std::fs::metadata(&path)
                    .ok()
                    .and_then(|m| m.modified().ok());
                if self.bg_wallpaper_path.as_ref() != Some(&path)
                    || self.bg_wallpaper_mtime != mtime
                {
                    self.bg_wallpaper_path = Some(path);
                    self.bg_wallpaper_mtime = mtime;
                    self.bg = load_background(ctx, &PathBuf::from("desktop"));
                }
            }
        }
        if !self.window_checked {
            self.window_checked = true;
            if let Some((x, y)) = ensure_window_on_screen(self.hwnd, ctx.pixels_per_point()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
            }
        }
        if !self.restore_queue.is_empty() {
            if self.restore_next_at == 0.0 {
                self.restore_next_at = now + 1.2;
            } else if now >= self.restore_next_at {
                let ts = self.restore_queue.remove(0);
                self.restore_tab_from_state(ctx, ts);
                self.restore_next_at = now + 1.2;
                if self.restore_queue.is_empty() {
                    self.active_tab = self.restore_active.min(self.tabs.len() - 1);
                    self.save_state();
                }
                ctx.request_repaint();
            }
        }
        let incoming = self.profile_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(list) = incoming {
            for profile in list {
                if !self.profiles.iter().any(|p| p.id == profile.id) {
                    self.profiles.push(profile);
                }
            }
            self.profile_rx = None;
            ctx.request_repaint();
        }
        if self.safe_mode && self.safe_until == 0.0 {
            self.safe_until = now + 14.0;
        }
        if self.bell_pending {
            self.bell_pending = false;
            self.bell_until = now + 0.35;
            ctx.request_repaint();
        }
        if self.config_path.is_some() && now - self.last_config_check > 1.0 {
            self.last_config_check = now;
            let path = self.config_path.clone().unwrap();
            let modified = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok());
            if modified.is_some() && modified != self.config_mtime {
                self.config_mtime = modified;
                if let Ok(cfg) = Config::load(&path) {
                    self.apply_config(ctx, &cfg);
                }
            }
        }
        if self.crash_notice.is_some() && self.crash_until == 0.0 {
            self.crash_until = ctx.input(|i| i.time) + 12.0;
        }
        self.last_inner = rect.size();
        self.last_outer = ctx.input(|i| i.viewport().outer_rect);
        self.ppp = ctx.pixels_per_point();
        self.compute_metrics(ctx);
        self.compute_tab_bar(rect);
        self.layout_active_tab(rect);

        let got = self.pump_all();
        self.handle_input(ctx);
        if self.search_dirty {
            self.refresh_search();
        }
        self.handle_pointer(ctx, rect);
        self.paint(ctx, rect);

        if !self.ime_allowed_sent {
            if std::env::var_os("LUMEN_NO_IME").is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
            }
            self.ime_allowed_sent = true;
        }
        if self.ime_rect.width() > 0.0 && self.ime_rect.height() > 0.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::IMERect(self.ime_rect));
        }
        if !ctx.input(|i| i.focused) {
            self.ime_preedit.clear();
        }
        if !self.acrylic_applied && self.acrylic {
            let _ = _frame;
            self.acrylic_applied = true;
        }
        if got {
            ctx.request_repaint();
        }
        // Poll pane liveness even when the shell produces no more output.
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        if std::env::var_os("LUMEN_FRAME_LOG").is_some() {
            self.frame_ms_sum += frame_start.elapsed().as_secs_f64() * 1000.0;
            self.frame_count += 1;
            if self.frame_count >= 60 {
                eprintln!(
                    "lumen frame avg {:.2} ms over {} frames",
                    self.frame_ms_sum / self.frame_count as f64,
                    self.frame_count
                );
                self.frame_ms_sum = 0.0;
                self.frame_count = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detected_profiles_have_clean_names() {
        for profile in detect_profiles() {
            assert!(!profile.name.is_empty());
            assert!(!profile.name.contains('\0'));
            assert!(!profile.name.to_ascii_lowercase().contains("http"));
        }
    }

    #[test]
    fn arrow_keys_use_escape_sequences() {
        let term = crate::term::Terminal::new(10, 3);
        assert_eq!(
            encode_key(egui::Key::ArrowUp, false, false, false, &term),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_key(egui::Key::ArrowLeft, false, false, false, &term),
            Some(b"\x1b[D".to_vec())
        );
    }

    #[test]
    fn decodes_utf16_wsl_output() {
        let bytes: Vec<u8> = "Ubuntu\r\n"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(decode_wsl_output(&bytes), "Ubuntu\r\n");
    }

    #[test]
    fn toml_upsert_preserves_comments() {
        let text = "# top comment\nshell = \"pwsh\"\nfont_size = 11 # old\nacrylic = true\n";
        let text = remove_key(text, "acrylic");
        let out = upsert_key(&text, "font_size", "15");
        assert!(out.contains("# top comment"));
        assert!(out.contains("shell = \"pwsh\""));
        assert!(out.contains("font_size = 15"));
        assert!(!out.contains("acrylic"));
    }

    #[test]
    fn background_mode_strings() {
        assert_eq!(
            normalize_background(Some(PathBuf::from("dark")), false),
            (None, false)
        );
        assert_eq!(
            normalize_background(Some(PathBuf::from("none")), true),
            (None, false)
        );
        assert_eq!(
            normalize_background(Some(PathBuf::from("acrylic")), false),
            (None, true)
        );
        assert_eq!(
            normalize_background(Some(PathBuf::from("desktop")), false),
            (Some(PathBuf::from("desktop")), false)
        );
        assert_eq!(
            normalize_background(Some(PathBuf::from("C:/x.jpg")), false),
            (Some(PathBuf::from("C:/x.jpg")), false)
        );
    }
}
