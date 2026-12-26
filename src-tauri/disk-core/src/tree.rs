use super::temp::Kind;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Node {
    parent: usize,
    name: String,
    children: Vec<usize>,
    direct: u64,
    total: u64,
    count: u64,
    unreadable: bool,
    detached: bool,
}

/// Parent indices precede child indices, so a single reverse pass totals the tree.
pub struct Tree {
    nodes: Vec<Node>,
    pub large: Vec<(String, u64)>,
    // Kept out of the top-100 cache ranking and the permanent file cleanup.
    temp: BTreeMap<usize, (PathBuf, Kind)>,
}

#[derive(Serialize)]
pub struct TempFolder<'a> {
    pub id: usize,
    pub path: &'a Path,
    pub bytes: u64,
    pub count: u64,
    pub installer: bool,
    pub test: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Entry<'a> {
    pub id: usize,
    pub name: &'a str,
    pub bytes: u64,
    pub count: u64,
    pub unreadable: bool,
}
#[derive(Serialize)]
pub struct Branch<'a> {
    pub children: Vec<Entry<'a>>,
    pub direct: u64,
    pub total: u64,
    pub count: u64,
}

impl Tree {
    pub(super) fn new() -> Self {
        Self {
            nodes: vec![Node::default()],
            large: vec![],
            temp: BTreeMap::new(),
        }
    }
    pub(super) fn track_temp(&mut self, id: usize, path: &Path, kind: Kind) {
        self.temp.insert(id, (path.into(), kind));
    }
    pub(super) fn skip_temp(&mut self, id: Option<usize>) {
        if let Some(id) = id {
            self.temp.remove(&id);
        }
    }
    pub(super) fn file_scope(&self, id: usize) -> Option<&Path> {
        let (root, kind) = self.temp.get(&id)?;
        (*kind == Kind::Other).then_some(root.as_path())
    }
    #[cfg(windows)]
    pub(super) fn review_kind(&self, path: &Path) -> Option<Kind> {
        self.temp
            .values()
            .find_map(|(p, kind)| (p == path && *kind != Kind::Other).then_some(*kind))
    }
    pub fn temp_folders(&self) -> Vec<TempFolder<'_>> {
        let mut folders = Vec::new();
        for (&id, (path, kind)) in &self.temp {
            let node = &self.nodes[id];
            if (*kind == Kind::Other && node.total < 64 << 20)
                || node.detached
                || self.branch(id).is_none()
                || !kind.complete(path)
            {
                continue;
            }
            folders.push(TempFolder {
                id,
                path,
                bytes: node.total,
                count: node.count,
                installer: *kind == Kind::Installer,
                test: match kind {
                    Kind::Playwright => Some("Playwright"),
                    Kind::Pytest => Some("pytest"),
                    _ => None,
                },
            });
        }
        folders.sort_by_key(|row| std::cmp::Reverse(row.bytes));
        let mut generic = 0;
        folders.retain(|row| {
            if row.installer || row.test.is_some() {
                return true;
            }
            generic += 1;
            generic <= 100
        });
        folders
    }
    pub(super) fn add(&mut self, parent: usize, path: &Path) -> usize {
        let id = self.nodes.len();
        self.nodes[parent].children.push(id);
        self.nodes.push(Node {
            parent,
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        });
        id
    }
    pub(super) fn unreadable(&mut self, id: usize) {
        self.nodes[id].unreadable = true
    }
    pub(super) fn file(&mut self, id: usize, size: u64, path: &Path) {
        self.nodes[id].direct += size;
        self.nodes[id].count += 1;
        if size >= 100 * 1024 * 1024 {
            self.large.push((path.display().to_string(), size))
        }
    }
    pub(super) fn finish(&mut self) {
        for id in (0..self.nodes.len()).rev() {
            let node = &mut self.nodes[id];
            node.total += node.direct;
            if id != 0 {
                let (parent, total, count) = (node.parent, node.total, node.count);
                self.nodes[parent].total += total;
                self.nodes[parent].count += count;
            }
        }
        self.large.sort_unstable_by_key(|r| std::cmp::Reverse(r.1));
    }
    /// Apply only confirmed removals. Folder IDs stay stable across cleanup.
    pub fn apply_cleanup<'a>(
        &mut self,
        removed: impl Iterator<Item = &'a crate::Candidate>,
        caches: &mut std::collections::BTreeMap<String, u64>,
    ) {
        let mut deleted_large = std::collections::HashSet::new();
        for item in removed {
            let node = &mut self.nodes[item.node];
            let bytes = item.file_size.min(node.direct);
            node.direct -= bytes;
            self.adjust_totals(item.node, (bytes, 1), (0, 0));
            if let Some(bytes) = item.cache_key.as_ref().and_then(|k| caches.get_mut(k)) {
                *bytes = bytes.saturating_sub(item.file_size);
            }
            if item.file_size >= 100 * 1024 * 1024 {
                deleted_large.insert(item.path.as_path());
            }
        }
        caches.retain(|_, bytes| *bytes > 0);
        self.large
            .retain(|(path, _)| !deleted_large.contains(Path::new(path)));
    }

    fn find_dir(&self, root: &Path, path: &Path) -> Option<usize> {
        path.strip_prefix(root)
            .ok()?
            .iter()
            .try_fold(0, |id, part| {
                self.nodes[id]
                    .children
                    .iter()
                    .copied()
                    .find(|&child| self.nodes[child].name.as_str() == part)
            })
    }

    /// Entries are disjoint: None denotes an entire directory, Some the file size.
    /// Do not renumber surviving nodes, including those in an open breadcrumb.
    pub fn apply_manual(
        &mut self,
        root: &Path,
        removed: &BTreeMap<PathBuf, Option<u64>>,
        caches: &mut BTreeMap<String, u64>,
        mut read_direct: impl FnMut(usize, &Path) -> Option<(u64, u64)>,
    ) {
        if removed.is_empty() {
            return;
        }
        let mut affected = BTreeMap::new();
        for (path, file_size) in removed {
            let Some(dir) = path.parent() else { continue };
            if let Some(bytes) = file_size {
                let totals = affected.entry(dir).or_insert((0u64, 0u64));
                totals.0 += *bytes;
                totals.1 += 1;
                continue;
            }
            let Some(child) = self.find_dir(root, path).filter(|&id| id != 0) else {
                continue;
            };
            let parent = self.nodes[child].parent;
            self.nodes[parent].children.retain(|&c| c != child);
            self.nodes[child].detached = true;
            let node = &self.nodes[child];
            self.adjust_totals(parent, (node.total, node.count), (0, 0));
        }
        // The user may have selected a file created after the volume scan.
        // Read each affected directory once, without recursing into children.
        for (dir, (bytes, count)) in affected {
            let Some(id) = self.find_dir(root, dir) else {
                continue;
            };
            let node = &self.nodes[id];
            let nested: u64 = node
                .children
                .iter()
                .map(|&child| self.nodes[child].count)
                .sum();
            let old = (node.direct, node.count - nested);
            let new = read_direct(id, dir)
                .unwrap_or_else(|| (old.0.saturating_sub(bytes), old.1.saturating_sub(count)));
            self.nodes[id].direct = new.0;
            self.adjust_totals(id, old, new);
        }
        self.large
            .retain(|(path, _)| !Path::new(path).ancestors().any(|p| removed.contains_key(p)));
        caches.retain(|key, bytes| {
            let Some((_, dir)) = key.split_once(" · ") else {
                return false;
            };
            let Some(id) = self.find_dir(root, Path::new(dir)) else {
                return false;
            };
            *bytes = self.nodes[id].total;
            *bytes > 0
        });
    }

    fn adjust_totals(&mut self, mut id: usize, old: (u64, u64), new: (u64, u64)) {
        loop {
            let node = &mut self.nodes[id];
            node.total = node.total - old.0 + new.0;
            node.count = node.count.saturating_sub(old.1) + new.1;
            if id == 0 {
                break;
            }
            id = node.parent;
        }
    }

    pub fn folder(&self, root: &Path, mut id: usize) -> Option<std::path::PathBuf> {
        if id == 0 {
            return None;
        }
        let mut parts = Vec::new();
        while id != 0 {
            let node = self.nodes.get(id)?;
            if node.detached || node.unreadable || node.name.contains(char::REPLACEMENT_CHARACTER) {
                return None;
            }
            parts.push(&node.name);
            id = node.parent;
        }
        let mut path = root.to_owned();
        path.extend(parts.into_iter().rev());
        Some(path)
    }

    pub fn branch(&self, id: usize) -> Option<Branch<'_>> {
        let n = self.nodes.get(id)?;
        let mut ancestor = n;
        loop {
            if ancestor.detached {
                return None;
            }
            if ancestor.parent == 0 {
                break;
            }
            ancestor = &self.nodes[ancestor.parent];
        }
        let mut children: Vec<_> = n
            .children
            .iter()
            .map(|&id| {
                let child = &self.nodes[id];
                Entry {
                    id,
                    name: &child.name,
                    bytes: child.total,
                    count: child.count,
                    unreadable: child.unreadable,
                }
            })
            .collect();
        children.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(b.name)));
        Some(Branch {
            children,
            direct: n.direct,
            total: n.total,
            count: n.count,
        })
    }
}

#[test]
fn cleanup_preserves_folders_and_files_not_removed() {
    let mut tree = Tree::new();
    let parent = tree.add(0, Path::new("project"));
    let node = tree.add(parent, Path::new("cache"));
    let bytes = 128 * 1024 * 1024;
    let item = crate::Candidate {
        node,
        temp_scope: None,
        cache_key: Some("cache".into()),
        bytes,
        path: "gone.bin".into(),
        kind: "test".into(),
        rule: None,
        modified: std::time::SystemTime::now(),
        #[cfg(windows)]
        identity: [0; 3],
        #[cfg(windows)]
        links: 1,
        file_size: bytes,
    };
    tree.file(node, bytes, &item.path);
    tree.file(node, bytes, Path::new("busy.bin"));
    tree.file(0, 10, Path::new("keep"));
    tree.finish();
    let mut caches = std::collections::BTreeMap::from([("cache".into(), 2 * bytes)]);
    tree.apply_cleanup(std::iter::once(&item), &mut caches);
    assert_eq!(tree.branch(0).unwrap().total, bytes + 10);
    assert_eq!(tree.branch(parent).unwrap().count, 1);
    assert_eq!(tree.branch(node).unwrap().direct, bytes);
    assert_eq!(tree.large, vec![("busy.bin".into(), bytes)]);
    assert_eq!(caches["cache"], bytes);
}

#[test]
fn manual_removal_updates_ancestors_and_invalidates_only_removed_subtrees() {
    let mut tree = Tree::new();
    let root = Path::new("disk");
    let project = tree.add(0, Path::new("project"));
    let cache = tree.add(project, Path::new("cache"));
    let sub = tree.add(cache, Path::new("sub"));
    let sibling = tree.add(project, Path::new("cache2"));
    let bytes = 128 * 1024 * 1024;
    tree.file(sub, bytes, Path::new("disk/project/cache/sub/one.bin"));
    tree.file(sibling, bytes, Path::new("disk/project/cache2/keep.bin"));
    tree.file(project, bytes, Path::new("disk/project/gone.bin"));
    tree.file(project, 8, Path::new("disk/project/busy.txt"));
    tree.finish();
    let mut caches = BTreeMap::from([
        ("A · disk/project".into(), 3 * bytes + 8),
        ("B · disk/project/cache".into(), bytes),
    ]);
    tree.apply_manual(
        root,
        &BTreeMap::from([
            ("disk/project/cache".into(), None),
            ("disk/project/gone.bin".into(), Some(bytes)),
        ]),
        &mut caches,
        |_, _| None,
    );
    assert_eq!(tree.branch(0).unwrap().total, bytes + 8);
    let branch = tree.branch(project).unwrap();
    assert_eq!((branch.direct, branch.count), (8, 2));
    assert_eq!(branch.children.len(), 1);
    assert_eq!(branch.children[0].id, sibling);
    assert!(tree.folder(root, sub).is_none());
    assert!(tree.branch(cache).is_none());
    assert!(tree.branch(sub).is_none());
    assert_eq!(
        tree.large,
        vec![("disk/project/cache2/keep.bin".into(), bytes)]
    );
    assert_eq!(
        caches,
        BTreeMap::from([("A · disk/project".into(), bytes + 8)])
    );
}

#[test]
fn removing_new_files_recounts_only_their_direct_parent_once() {
    let mut tree = Tree::new();
    let dir = tree.add(0, Path::new("work"));
    let child = tree.add(dir, Path::new("sub"));
    tree.file(dir, 8, Path::new("disk/work/keep"));
    tree.file(child, 9, Path::new("disk/work/sub/keep"));
    tree.finish();
    let mut reads = 0;
    tree.apply_manual(
        Path::new("disk"),
        &BTreeMap::from([
            ("disk/work/new".into(), Some(50)),
            ("disk/work/new2".into(), Some(60)),
        ]),
        &mut BTreeMap::new(),
        |id, path| {
            assert_eq!(id, dir);
            assert_eq!(path, Path::new("disk/work"));
            reads += 1;
            Some((8, 1))
        },
    );
    assert_eq!(reads, 1);
    assert_eq!(tree.branch(0).unwrap().total, 17);
    assert_eq!(tree.branch(dir).unwrap().count, 2);
}
