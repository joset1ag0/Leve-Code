use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct Node {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
}

pub struct Tree {
    pub root: PathBuf,
    pub nodes: Vec<Node>,
    pub sel: usize,
    pub top: usize,
    pub expanded: BTreeSet<PathBuf>,
}

impl Tree {
    pub fn new(root: PathBuf, expanded: BTreeSet<PathBuf>) -> Self {
        let mut t = Tree { root, nodes: Vec::new(), sel: 0, top: 0, expanded };
        t.rebuild();
        t
    }

    pub fn rebuild(&mut self) {
        let keep = self.nodes.get(self.sel).map(|n| n.path.clone());
        let mut nodes = Vec::new();
        walk(&self.root, 0, &self.expanded, &mut nodes);
        self.nodes = nodes;
        self.sel = keep
            .and_then(|p| self.nodes.iter().position(|n| n.path == p))
            .unwrap_or(self.sel)
            .min(self.nodes.len().saturating_sub(1));
    }

    pub fn step(&mut self, d: isize) {
        let max = self.nodes.len().saturating_sub(1) as isize;
        self.sel = (self.sel as isize + d).clamp(0, max) as usize;
    }

    /// Abre/fecha a pasta selecionada; devolve o caminho se for arquivo.
    pub fn activate(&mut self) -> Option<PathBuf> {
        let n = self.nodes.get(self.sel)?;
        if !n.is_dir {
            return Some(n.path.clone());
        }
        let p = n.path.clone();
        if !self.expanded.remove(&p) {
            self.expanded.insert(p);
        }
        self.rebuild();
        None
    }

    pub fn collapse(&mut self) {
        let Some(n) = self.nodes.get(self.sel) else { return };
        if n.is_dir && self.expanded.remove(&n.path) {
            self.rebuild();
        } else if let Some(parent) = n.path.parent() {
            if let Some(i) = self.nodes.iter().position(|x| x.path == parent) {
                self.sel = i;
            }
        }
    }

    pub fn selected(&self) -> Option<&Node> {
        self.nodes.get(self.sel)
    }
}

fn walk(dir: &Path, depth: usize, expanded: &BTreeSet<PathBuf>, out: &mut Vec<Node>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<(bool, String, PathBuf)> = rd
        .flatten()
        .map(|e| {
            let p = e.path();
            (p.is_dir(), e.file_name().to_string_lossy().into_owned(), p)
        })
        .collect();
    items.sort_by(|a, b| {
        b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    for (is_dir, name, path) in items {
        let open = is_dir && expanded.contains(&path);
        out.push(Node { path: path.clone(), name, is_dir, depth });
        if open {
            walk(&path, depth + 1, expanded, out);
        }
    }
}
