use super::*;
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct Scope {
    pub id: usize,
    #[cfg(windows)]
    pub root: PathBuf,
    #[cfg(windows)]
    updated: Option<std::sync::Arc<BTreeMap<PathBuf, SystemTime>>>,
}

impl Scope {
    pub fn new(id: usize, _root: &Path) -> Self {
        Self {
            id,
            #[cfg(windows)]
            root: _root.to_owned(),
            #[cfg(windows)]
            updated: None,
        }
    }

    // Deleting a file changes its parent directory's write time. Only that
    // exact timestamp may pass a later batch's idle check in this preview.
    #[cfg(windows)]
    pub fn record_deletion(&mut self, parent: &Path) {
        let times = std::sync::Arc::make_mut(self.updated.get_or_insert_with(Default::default));
        if let Ok(modified) = fs::symlink_metadata(parent).and_then(|m| m.modified()) {
            times.insert(parent.to_owned(), modified);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Installer,
    Playwright,
    Pytest,
    Other,
}

fn pytest_root(name: &str) -> bool {
    name.strip_prefix("pytest-of-")
        .is_some_and(|s| !s.is_empty())
}

pub(crate) fn classify(temp: &Path, path: &Path) -> Option<Kind> {
    let parent = path.parent()?;
    let name = path.file_name()?.to_str()?;
    if parent != temp {
        if parent.parent()? != temp || !pytest_root(parent.file_name()?.to_str()?) {
            return None;
        }
        let number = name.strip_prefix("pytest-")?;
        return (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
            .then_some(Kind::Pytest);
    }
    if pytest_root(name) {
        return None;
    }
    if name.starts_with("playwright_") {
        let suffix = name.strip_prefix("playwright_chromiumdev_profile-")?;
        return (suffix.len() == 6 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then_some(Kind::Playwright);
    }
    if name.split_once('.').is_some_and(|(a, b)| {
        a.len() == 8
            && b.len() == 3
            && a.bytes()
                .chain(b.bytes())
                .all(|v| v.is_ascii_alphanumeric())
    }) && ["vs_installer.version.json", "vs_installer.exe", "setup.exe"]
        .iter()
        .all(|f| fs::symlink_metadata(path.join(f)).is_ok_and(|m| m.is_file() && plain(&m)))
        && fs::symlink_metadata(path.join("resources/app/ServiceHub"))
            .is_ok_and(|m| m.is_dir() && plain(&m))
    {
        return Some(Kind::Installer);
    }
    Some(Kind::Other)
}

impl Kind {
    pub(crate) fn allows(self, path: &Path, meta: &fs::Metadata, now: SystemTime) -> bool {
        self.allows_after_cleanup(path, meta, now, None)
    }

    fn allows_after_cleanup(
        self,
        path: &Path,
        meta: &fs::Metadata,
        now: SystemTime,
        updated: Option<&SystemTime>,
    ) -> bool {
        let days = match self {
            Self::Playwright | Self::Pytest => 7,
            Self::Installer | Self::Other => 2,
        };
        let cutoff = now - Duration::from_secs(days * 86400);
        if !meta
            .modified()
            .is_ok_and(|t| t <= cutoff || (meta.is_dir() && updated == Some(&t)))
            || !meta.created().map_or(cfg!(not(windows)), |t| t <= cutoff)
            || path.to_str().is_none()
            || rules::protected(path)
        {
            return false;
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "target"
                | ".cargo-lock"
                | "cargo.toml"
                | "pyproject.toml"
                | "cmakelists.txt"
                | ".venv"
                | ".idea"
                | ".vscode"
        ) {
            return false;
        }
        let ext = name.rsplit_once('.').map_or("", |p| p.1);
        if matches!(
            ext,
            "rs" | "py"
                | "cpp"
                | "c"
                | "h"
                | "go"
                | "sln"
                | "csproj"
                | "bak"
                | "old"
                | "sql"
                | "vhdx"
        ) {
            return false;
        }
        self == Self::Installer
            || (!matches!(
                name.as_str(),
                "lock" | "singletonlock" | "package.json" | "reports" | "backups"
            ) && !matches!(
                ext,
                "lock"
                    | "ts"
                    | "js"
                    | "vue"
                    | "db"
                    | "sqlite"
                    | "sqlite3"
                    | "zip"
                    | "docx"
                    | "xlsx"
                    | "pdf"
            ))
    }

    pub(crate) fn complete(self, path: &Path) -> bool {
        self != Self::Playwright
            || fs::symlink_metadata(path.join("Local State"))
                .is_ok_and(|m| m.is_file() && plain(&m))
            || fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
    }
}

// Recheck the entire temporary subtree before the first deletion in a batch.
// A sibling lock or source file may have appeared since the scan.
#[cfg(windows)]
pub(crate) fn permits_files(scope: &Scope) -> bool {
    let root = &scope.root;
    let Some(parent) = root.parent() else {
        return false;
    };
    if classify(parent, root) != Some(Kind::Other) {
        return false;
    }
    let now = SystemTime::now();
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return false;
        };
        let updated = scope.updated.as_ref().and_then(|times| times.get(&path));
        if !plain(&meta) || !Kind::Other.allows_after_cleanup(&path, &meta, now, updated) {
            return false;
        }
        if meta.is_dir() {
            let Ok(entries) = fs::read_dir(&path) else {
                return false;
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    return false;
                };
                stack.push(entry.path());
            }
        }
    }
    true
}
