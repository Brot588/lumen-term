//! Saved window geometry and tab/split layout.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::layout::Node;

pub const VERSION: u32 = 2;

#[derive(Clone, Serialize, Deserialize)]
pub struct PaneState {
    pub id: u64,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TabState {
    pub active: u64,
    pub tree: Node,
    #[serde(default)]
    pub panes: Vec<PaneState>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub version: u32,
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub active_tab: usize,
    pub tabs: Vec<TabState>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: VERSION,
            width: 1120.0,
            height: 700.0,
            x: None,
            y: None,
            active_tab: 0,
            tabs: Vec::new(),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LUMEN_STATE_DIR") {
        return Some(PathBuf::from(dir).join("state.json"));
    }
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("lumen").join("state.json"))
}

pub fn load() -> State {
    let Some(path) = path() else {
        return State::default();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return State::default();
    };
    match serde_json::from_str(&text) {
        Ok(state) => state,
        Err(err) => {
            eprintln!("lumen: state: {err}");
            State::default()
        }
    }
}

pub fn crash_log_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LUMEN_STATE_DIR") {
        return Some(PathBuf::from(dir).join("crash.log"));
    }
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("lumen").join("crash.log"))
}

/// Move an existing crash log aside and return its new path, so the notice
/// is shown exactly once. New crashes append to a fresh crash.log.
pub fn take_crash_notice() -> Option<PathBuf> {
    let path = crash_log_path()?;
    if !path.is_file() {
        return None;
    }
    let archived = path.with_file_name("crash.previous.log");
    if std::fs::rename(&path, &archived).is_ok() {
        Some(archived)
    } else {
        Some(path)
    }
}

pub fn save(state: &State) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        if let Err(err) = std::fs::create_dir_all(dir) {
            eprintln!("lumen: state mkdir {}: {err}", dir.display());
        }
    }
    match serde_json::to_string_pretty(state) {
        Ok(text) => {
            if let Err(err) = std::fs::write(&path, text) {
                eprintln!("lumen: state write {}: {err}", path.display());
            }
        }
        Err(err) => eprintln!("lumen: state: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Node;

    #[test]
    fn reads_v1_state_without_panes() {
        let json = r#"{
            "width": 900.0, "height": 600.0, "x": 10.0, "y": 20.0,
            "active_tab": 0,
            "tabs": [{"active": 1, "tree": {"Leaf": 1}}]
        }"#;
        let state: State = serde_json::from_str(json).unwrap();
        assert_eq!(state.version, 0);
        assert!(state.tabs[0].panes.is_empty());
    }

    #[test]
    fn roundtrips_v2_with_cwd() {
        let state = State {
            version: VERSION,
            width: 1000.0,
            height: 700.0,
            x: Some(5.0),
            y: Some(6.0),
            active_tab: 0,
            tabs: vec![TabState {
                active: 1,
                tree: Node::Leaf(1),
                panes: vec![PaneState {
                    id: 1,
                    cwd: Some("C:/code".into()),
                }],
                title: Some("build".into()),
                profile: Some("pwsh".into()),
            }],
        };
        let text = serde_json::to_string(&state).unwrap();
        let back: State = serde_json::from_str(&text).unwrap();
        assert_eq!(back.version, 2);
        assert_eq!(back.tabs[0].panes[0].cwd.as_deref(), Some("C:/code"));
    }
}
