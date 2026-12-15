use serde::{Deserialize, Serialize};
use std::{
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,
    pub folder: PathBuf,
    pub extension: String,
    pub days: u32,
    pub mib: u32,
    pub recursive: bool,
    pub enabled: bool,
}

pub(super) fn protected(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(n) => matches!(
            n.to_string_lossy().to_ascii_lowercase().as_str(),
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "system volume information"
                | "$recycle.bin"
                | ".codex"
                | "state-generic"
                | ".git"
                | ".ssh"
                | ".gnupg"
                | ".svn"
                | ".hg"
        ),
        Component::ParentDir | Component::CurDir => true,
        _ => false,
    })
}

impl Rule {
    fn valid(&self) -> bool {
        self.folder.is_absolute()
            && self.folder.parent().is_some()
            && !protected(&self.folder)
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 40
            && !self.name.chars().any(char::is_control)
            && matches!(self.extension.as_str(), "log" | "tmp" | "cache" | "trace")
            && (1..=3650).contains(&self.days)
            && self.mib <= 1048576
    }
    pub(super) fn matches(&self, path: &Path, bytes: u64, modified: SystemTime) -> bool {
        if !self.enabled
            || bytes < u64::from(self.mib) << 20
            || !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(&self.extension))
            || !modified
                .elapsed()
                .is_ok_and(|age| age >= Duration::from_secs(u64::from(self.days) * 86400))
        {
            return false;
        }
        let Some(parent) = path.parent() else {
            return false;
        };
        // Compare components, not string prefixes: Logs and LogsBackup must stay distinct.
        let mut parts = parent.components();
        for part in self.folder.components() {
            if !parts
                .next()
                .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
            {
                return false;
            }
        }
        (self.recursive || parts.next().is_none()) && self.valid() && !protected(path)
    }
}

pub fn validate(rules: &[Rule]) -> Result<(), String> {
    if rules.len() > 32 {
        return Err("最多保存 32 条规则".into());
    }
    for (i, r) in rules.iter().enumerate() {
        if !r.valid() {
            return Err(
                "请检查规则名称、目录、文件类型、天数与大小，不能选择盘符根目录或受保护目录".into(),
            );
        }
        if rules[..i]
            .iter()
            .any(|prior| prior.name.trim().eq_ignore_ascii_case(r.name.trim()))
        {
            return Err("规则名称不能重复".into());
        }
        #[cfg(windows)]
        {
            let Some(Component::Prefix(prefix)) = r.folder.components().next() else {
                return Err("请选择本地磁盘目录".into());
            };
            if !matches!(prefix.kind(), std::path::Prefix::Disk(_)) {
                return Err("不支持网络和设备路径".into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_rules() {
        let folder = std::env::temp_dir().join("DevLogs");
        let mut rule = Rule {
            name: "日志".into(),
            folder: folder.clone(),
            extension: "log".into(),
            days: 3,
            mib: 1,
            recursive: false,
            enabled: true,
        };
        let old = SystemTime::now() - Duration::from_secs(4 * 86400);
        let path = folder.join("x.LOG");
        assert!(rule.matches(&path, 1 << 20, old));
        assert!(!rule.matches(&path, 12, old));
        assert!(!rule.matches(&path, 1 << 20, SystemTime::now()));
        assert!(!rule.matches(&folder.join("app/x.log"), 1 << 20, old));
        rule.recursive = true;
        assert!(rule.matches(&folder.join("app/x.log"), 1 << 20, old));
        assert!(!rule.matches(&folder.join(".git/x.log"), 1 << 20, old));
        assert!(!rule.matches(
            &folder.with_file_name("DevLogsBackup").join("x.log"),
            1 << 20,
            old
        ));
        assert!(!rule.matches(&folder.join("x.zip"), 1 << 20, old));
        rule.enabled = false;
        assert!(!rule.matches(&path, 1 << 20, old));
        assert!(validate(&[rule.clone(), rule.clone()]).is_err());
        rule.extension = "zip".into();
        assert!(validate(&[rule]).is_err());
    }
}
