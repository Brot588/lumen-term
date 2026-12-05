//! Configuration file (TOML) and built-in colour themes.

use std::path::{Path, PathBuf};

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_families: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acrylic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acrylic_tint: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acrylic_fill: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_profile: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_blink: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scrollback_lines: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_bar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_dim: Option<u8>,
}

/// Fully resolved startup settings (config + CLI merged).
pub struct Settings {
    pub font_size: f32,
    pub font_paths: Vec<PathBuf>,
    pub background: Option<PathBuf>,
    pub acrylic: bool,
    pub acrylic_tint: u8,
    pub acrylic_fill: u8,
    pub no_profile: bool,
    pub shell: Option<String>,
    pub run: Option<String>,
    pub palette: [Color32; 16],
    pub theme_name: String,
    pub theme_config: String,
    pub cursor_shape: String,
    pub cursor_blink: bool,
    pub scrollback_lines: usize,
    pub config_path: Option<PathBuf>,
    pub tab_bar: bool,
    pub padding: f32,
    pub default_profile: String,
    pub bg_dim: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 15.0,
            font_paths: Vec::new(),
            background: None,
            acrylic: false,
            acrylic_tint: 0x40,
            acrylic_fill: 40,
            no_profile: false,
            shell: None,
            run: None,
            palette: theme("catppuccin").unwrap(),
            theme_name: "catppuccin".to_string(),
            theme_config: "catppuccin".to_string(),
            cursor_shape: "block".to_string(),
            cursor_blink: false,
            scrollback_lines: 5000,
            config_path: None,
            tab_bar: true,
            padding: 7.0,
            default_profile: "pwsh".to_string(),
            bg_dim: 90,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// `--config` wins, then `lumen.toml` next to the exe, then %APPDATA%.
    pub fn discover(explicit: Option<&Path>) -> Option<(PathBuf, Self)> {
        if let Some(path) = explicit {
            return match Self::load(path) {
                Ok(cfg) => Some((path.to_path_buf(), cfg)),
                Err(err) => {
                    eprintln!("lumen: config: {err}");
                    None
                }
            };
        }
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("lumen.toml"));
            }
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            candidates.push(PathBuf::from(appdata).join("lumen").join("config.toml"));
        }
        for path in candidates {
            if path.is_file() {
                return match Self::load(&path) {
                    Ok(cfg) => Some((path, cfg)),
                    Err(err) => {
                        eprintln!("lumen: config: {err}");
                        None
                    }
                };
            }
        }
        None
    }
}

#[derive(Debug, Deserialize)]
struct PaletteFile {
    palette: Vec<String>,
}

/// Load a custom theme from a TOML file containing 16 `palette` entries.
pub fn palette_from_file(path: &Path) -> Option<[Color32; 16]> {
    let text = std::fs::read_to_string(path).ok()?;
    let file: PaletteFile = toml::from_str(&text).ok()?;
    palette_from_hex(&file.palette)
}

pub fn palette_from_hex(items: &[String]) -> Option<[Color32; 16]> {
    if items.len() != 16 {
        return None;
    }
    let mut out = [Color32::BLACK; 16];
    for (i, item) in items.iter().enumerate() {
        let hex = item.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        out[i] = Color32::from_rgb(r, g, b);
    }
    Some(out)
}

pub fn theme(name: &str) -> Option<[Color32; 16]> {
    let n = name.to_ascii_lowercase();
    let n = n.replace([' ', '-', '_'], "");
    let hex = |v: [u32; 16]| {
        let mut out = [Color32::BLACK; 16];
        for (i, c) in v.iter().enumerate() {
            out[i] = Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8);
        }
        out
    };
    match n.as_str() {
        "catppuccin" | "catppuccinmocha" | "mocha" => Some(hex([
            0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
            0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8,
        ])),
        "tokyonight" | "tokyo" => Some(hex([
            0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
            0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
        ])),
        "nord" => Some(hex([
            0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
            0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
        ])),
        "gruvbox" | "gruvboxdark" => Some(hex([
            0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
            0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
        ])),
        "dracula" => Some(hex([
            0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
            0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
        ])),
        _ => None,
    }
}

/// Map a font family name to a file shipped with Windows where possible.
pub fn font_file(family: &str) -> Option<PathBuf> {
    let f = family.to_ascii_lowercase();
    let f = f.trim();
    let candidates: &[(&str, &str)] = &[
        ("cascadia mono", "C:/Windows/Fonts/CascadiaMono.ttf"),
        ("cascadia code", "C:/Windows/Fonts/CascadiaCode.ttf"),
        ("consolas", "C:/Windows/Fonts/consola.ttf"),
        ("courier new", "C:/Windows/Fonts/cour.ttf"),
        (
            "sarasa mono sc",
            "C:/Windows/Fonts/SarasaMonoSC-Regular.ttf",
        ),
        (
            "sarasa term sc",
            "C:/Windows/Fonts/SarasaTermSC-Regular.ttf",
        ),
        (
            "jetbrains mono",
            "C:/Windows/Fonts/JetBrainsMono-Regular.ttf",
        ),
        ("maple mono", "C:/Windows/Fonts/MapleMono-Regular.ttf"),
    ];
    for (name, path) in candidates {
        if f == *name || f.contains(name) {
            let p = PathBuf::from(path);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    registry_font(family)
}

#[cfg(windows)]
fn registry_font(family: &str) -> Option<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let key_path = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
    let mut roots = vec![(HKEY_LOCAL_MACHINE, PathBuf::from("C:/Windows/Fonts"))];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push((
            HKEY_CURRENT_USER,
            PathBuf::from(local).join("Microsoft/Windows/Fonts"),
        ));
    }
    let wanted = family.trim().to_ascii_lowercase();
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for (root, dir) in roots {
        let Ok(key) = RegKey::predef(root).open_subkey(key_path) else {
            continue;
        };
        for (name, _) in key.enum_values().flatten() {
            let base = name.split(" (").next().unwrap_or(&name).trim();
            let base_lower = base.to_ascii_lowercase();
            if !base_lower.starts_with(&wanted) {
                continue;
            }
            let Ok(value) = key.get_value::<String, _>(&name) else {
                continue;
            };
            let direct = PathBuf::from(&value);
            let path = if direct.is_file() {
                Some(direct)
            } else {
                let joined = dir.join(&value);
                joined.is_file().then_some(joined)
            };
            if let Some(path) = path {
                found.push((base_lower, path));
            }
        }
    }
    found.sort_by_key(|(name, _)| name.len());
    found
        .iter()
        .find(|(name, _)| *name == wanted)
        .or_else(|| found.first())
        .map(|(_, path)| path.clone())
}

#[cfg(not(windows))]
fn registry_font(_family: &str) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_toml_config() {
        let cfg: Config = toml::from_str(
            r#"
font_size = 16
acrylic = true
theme = "nord"
background = "C:/wall.png"
"#,
        )
        .unwrap();
        assert_eq!(cfg.font_size, Some(16.0));
        assert_eq!(cfg.acrylic, Some(true));
        assert_eq!(cfg.theme.as_deref(), Some("nord"));
        assert_eq!(cfg.background.as_deref(), Some("C:/wall.png"));
    }

    #[test]
    fn parses_hex_palette() {
        let items: Vec<String> = (0..16).map(|_| "#112233".to_string()).collect();
        let palette = palette_from_hex(&items).unwrap();
        assert_eq!(palette[0], Color32::from_rgb(0x11, 0x22, 0x33));
        assert!(palette_from_hex(&items[..15]).is_none());
    }

    #[test]
    fn finds_installed_font() {
        #[cfg(windows)]
        assert!(font_file("Arial").is_some(), "Arial should be installed");
    }

    #[test]
    fn builtin_themes_resolve() {
        for name in ["catppuccin", "tokyonight", "nord", "gruvbox", "dracula"] {
            assert!(theme(name).is_some(), "missing theme {name}");
        }
        assert!(theme("definitely-not-a-theme").is_none());
    }
}
