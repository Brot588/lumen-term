//! Tabs and the binary split tree that lays panes out.

use eframe::egui::Rect;
use serde::{Deserialize, Serialize};

use crate::pane::Pane;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Dir {
    /// Side by side, divider is vertical.
    Vertical,
    /// Stacked, divider is horizontal.
    Horizontal,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavDir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Node {
    Leaf(u64),
    Split {
        dir: Dir,
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

pub struct Tab {
    pub panes: Vec<Pane>,
    pub root: Node,
    pub active: u64,
    /// User-provided tab name; wins over the shell title.
    pub manual_title: Option<String>,
    /// Profile id used to spawn the panes in this tab.
    pub profile: Option<String>,
}

impl Tab {
    pub fn new(pane: Pane, profile: Option<String>) -> Self {
        let id = pane.id;
        Self {
            active: id,
            panes: vec![pane],
            root: Node::Leaf(id),
            manual_title: None,
            profile,
        }
    }

    pub fn pane(&self, id: u64) -> Option<&Pane> {
        self.panes.iter().find(|p| p.id == id)
    }

    pub fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|p| p.id == id)
    }

    pub fn active_pane(&self) -> &Pane {
        self.pane(self.active).unwrap_or(&self.panes[0])
    }

    pub fn active_pane_mut(&mut self) -> &mut Pane {
        let id = self.active;
        if self.pane(id).is_none() {
            self.active = self.panes[0].id;
        }
        let active = self.active;
        self.pane_mut(active).expect("active pane")
    }

    pub fn split_active(&mut self, dir: Dir, new_pane: Pane) -> u64 {
        let new_id = new_pane.id;
        let target = self.active;
        self.panes.push(new_pane);
        if let Node::Split { .. } = self.root {
            split_node(&mut self.root, target, new_id, dir);
        } else {
            let old = std::mem::replace(&mut self.root, Node::Leaf(0));
            self.root = Node::Split {
                dir,
                ratio: 0.5,
                a: Box::new(old),
                b: Box::new(Node::Leaf(new_id)),
            };
        }
        self.active = new_id;
        new_id
    }

    /// Returns false when this was the last pane (caller should close the tab).
    pub fn close_pane(&mut self, id: u64) -> bool {
        if self.panes.len() <= 1 {
            return false;
        }
        if self.pane(id).is_none() {
            return true;
        }
        let old = std::mem::replace(&mut self.root, Node::Leaf(0));
        if let Some(root) = remove_node(old, id) {
            self.root = root;
        }
        self.panes.retain(|p| p.id != id);
        if self.active == id {
            self.active = self.panes[0].id;
        }
        true
    }

    /// Compute a rectangle for every leaf, plus the divider between splits.
    pub fn layout(&self, rect: Rect, gap: f32) -> (Vec<(u64, Rect)>, Vec<Divider>) {
        let mut panes = Vec::new();
        let mut divs = Vec::new();
        let mut path = Vec::new();
        walk(&self.root, rect, gap, &mut path, &mut panes, &mut divs);
        (panes, divs)
    }

    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        set_ratio_node(&mut self.root, path, ratio);
    }
    pub fn neighbor(&self, rects: &[(u64, Rect)], current: u64, dir: NavDir) -> Option<u64> {
        let cur = rects.iter().find(|(id, _)| *id == current)?.1.center();
        let mut best: Option<(f32, u64)> = None;
        for (id, r) in rects {
            if *id == current {
                continue;
            }
            let c = r.center();
            let (dx, dy) = (c.x - cur.x, c.y - cur.y);
            let ok = match dir {
                NavDir::Left => dx < -1.0 && dx.abs() > dy.abs() * 0.5,
                NavDir::Right => dx > 1.0 && dx.abs() > dy.abs() * 0.5,
                NavDir::Up => dy < -1.0 && dy.abs() > dx.abs() * 0.5,
                NavDir::Down => dy > 1.0 && dy.abs() > dx.abs() * 0.5,
            };
            if !ok {
                continue;
            }
            let dist = dx * dx + dy * dy;
            if best.map(|(d, _)| dist < d).unwrap_or(true) {
                best = Some((dist, *id));
            }
        }
        best.map(|(_, id)| id)
    }
}

pub fn leaves(node: &Node) -> Vec<u64> {
    let mut out = Vec::new();
    fn walk_leaves(node: &Node, out: &mut Vec<u64>) {
        match node {
            Node::Leaf(id) => out.push(*id),
            Node::Split { a, b, .. } => {
                walk_leaves(a, out);
                walk_leaves(b, out);
            }
        }
    }
    walk_leaves(node, &mut out);
    out
}

fn split_node(node: &mut Node, target: u64, new_id: u64, dir: Dir) -> bool {
    match node {
        Node::Leaf(id) if *id == target => {
            let old = Node::Leaf(*id);
            *node = Node::Split {
                dir,
                ratio: 0.5,
                a: Box::new(old),
                b: Box::new(Node::Leaf(new_id)),
            };
            true
        }
        Node::Split { a, b, .. } => {
            if split_node(a, target, new_id, dir) {
                true
            } else {
                split_node(b, target, new_id, dir)
            }
        }
        _ => false,
    }
}

fn remove_node(node: Node, target: u64) -> Option<Node> {
    match node {
        Node::Leaf(id) if id == target => None,
        Node::Leaf(id) => Some(Node::Leaf(id)),
        Node::Split { dir, ratio, a, b } => {
            let a = remove_node(*a, target);
            let b = remove_node(*b, target);
            match (a, b) {
                (Some(a), Some(b)) => Some(Node::Split {
                    dir,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
                (Some(n), None) | (None, Some(n)) => Some(n),
                (None, None) => None,
            }
        }
    }
}
#[derive(Clone, Debug)]
pub struct Divider {
    pub path: Vec<bool>,
    pub dir: Dir,
    pub area: Rect,
    pub hit: Rect,
    pub ratio: f32,
}

fn set_ratio_node(node: &mut Node, path: &[bool], ratio: f32) {
    if path.is_empty() {
        if let Node::Split { ratio: r, .. } = node {
            *r = ratio.clamp(0.12, 0.88);
        }
        return;
    }
    if let Node::Split { a, b, .. } = node {
        if path[0] {
            set_ratio_node(b, &path[1..], ratio);
        } else {
            set_ratio_node(a, &path[1..], ratio);
        }
    }
}

fn walk(
    node: &Node,
    rect: Rect,
    gap: f32,
    path: &mut Vec<bool>,
    panes: &mut Vec<(u64, Rect)>,
    divs: &mut Vec<Divider>,
) {
    match node {
        Node::Leaf(id) => panes.push((*id, rect)),
        Node::Split { dir, ratio, a, b } => {
            let r = ratio.clamp(0.1, 0.9);
            let (ra, rb, hit) = match dir {
                Dir::Vertical => {
                    let w = (rect.width() - gap) * r;
                    (
                        Rect::from_min_size(rect.min, eframe::egui::vec2(w, rect.height())),
                        Rect::from_min_size(
                            eframe::egui::pos2(rect.min.x + w + gap, rect.min.y),
                            eframe::egui::vec2(rect.width() - w - gap, rect.height()),
                        ),
                        Rect::from_min_size(
                            eframe::egui::pos2(rect.min.x + w - 3.0, rect.min.y),
                            eframe::egui::vec2(gap + 6.0, rect.height()),
                        ),
                    )
                }
                Dir::Horizontal => {
                    let h = (rect.height() - gap) * r;
                    (
                        Rect::from_min_size(rect.min, eframe::egui::vec2(rect.width(), h)),
                        Rect::from_min_size(
                            eframe::egui::pos2(rect.min.x, rect.min.y + h + gap),
                            eframe::egui::vec2(rect.width(), rect.height() - h - gap),
                        ),
                        Rect::from_min_size(
                            eframe::egui::pos2(rect.min.x, rect.min.y + h - 3.0),
                            eframe::egui::vec2(rect.width(), gap + 6.0),
                        ),
                    )
                }
            };
            divs.push(Divider {
                path: path.clone(),
                dir: *dir,
                area: rect,
                hit,
                ratio: r,
            });
            path.push(false);
            walk(a, ra, gap, path, panes, divs);
            path.pop();
            path.push(true);
            walk(b, rb, gap, path, panes, divs);
            path.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn walk_tree(root: &Node) -> (Vec<(u64, Rect)>, Vec<Divider>) {
        let mut panes = Vec::new();
        let mut divs = Vec::new();
        let mut path = Vec::new();
        walk(
            root,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0)),
            2.0,
            &mut path,
            &mut panes,
            &mut divs,
        );
        (panes, divs)
    }

    #[test]
    fn split_layout_has_two_panes_and_divider() {
        let root = Node::Split {
            dir: Dir::Vertical,
            ratio: 0.5,
            a: Box::new(Node::Leaf(1)),
            b: Box::new(Node::Leaf(2)),
        };
        let (panes, divs) = walk_tree(&root);
        assert_eq!(panes.len(), 2);
        assert_eq!(divs.len(), 1);
        assert!((panes[0].1.width() - 49.0).abs() < 1e-3);
    }

    #[test]
    fn ratio_can_be_changed() {
        let mut root = Node::Split {
            dir: Dir::Horizontal,
            ratio: 0.5,
            a: Box::new(Node::Leaf(1)),
            b: Box::new(Node::Leaf(2)),
        };
        set_ratio_node(&mut root, &[], 0.3);
        match root {
            Node::Split { ratio, .. } => assert!((ratio - 0.3).abs() < 1e-6),
            _ => panic!("not a split"),
        }
    }

    #[test]
    fn removing_a_leaf_collapses_the_split() {
        let root = Node::Split {
            dir: Dir::Vertical,
            ratio: 0.5,
            a: Box::new(Node::Leaf(1)),
            b: Box::new(Node::Leaf(2)),
        };
        let root = remove_node(root, 1).expect("remaining leaf");
        match root {
            Node::Leaf(id) => assert_eq!(id, 2),
            _ => panic!("should collapse"),
        }
    }
}
