use serde::Serialize;
use std::path::Path;

#[derive(Default)]
struct Node {
    parent: usize,
    name: String,
    children: Vec<usize>,
    direct: u64,
    total: u64,
    count: u64,
    unreadable: bool,
}

/// Parent indices precede child indices, so a single reverse pass totals the tree.
pub struct Tree {
    nodes: Vec<Node>,
    pub large: Vec<(String, u64)>,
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
        }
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
            let mut id = item.node;
            self.nodes[id].direct -= item.bytes;
            loop {
                let node = &mut self.nodes[id];
                node.total -= item.bytes;
                node.count -= 1;
                if id == 0 {
                    break;
                }
                id = node.parent;
            }
            if let Some(bytes) = item.cache_key.as_ref().and_then(|k| caches.get_mut(k)) {
                *bytes -= item.bytes;
            }
            if item.bytes >= 100 * 1024 * 1024 {
                deleted_large.insert(item.path.as_path());
            }
        }
        caches.retain(|_, bytes| *bytes > 0);
        self.large
            .retain(|(path, _)| !deleted_large.contains(Path::new(path)));
    }

    pub fn folder(&self, root: &Path, mut id: usize) -> Option<std::path::PathBuf> {
        if id == 0 {
            return None;
        }
        let mut parts = Vec::new();
        while id != 0 {
            let node = self.nodes.get(id)?;
            if node.unreadable || node.name.contains(char::REPLACEMENT_CHARACTER) {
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
        cache_key: Some("cache".into()),
        bytes,
        path: "gone.bin".into(),
        kind: "test".into(),
        rule: None,
        modified: std::time::SystemTime::now(),
        #[cfg(windows)]
        identity: [0; 3],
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
