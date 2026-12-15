// Only scoped, recognizable output paths. These are opt-in, never quick selections.
use super::{rules, Path};

pub fn category(dir: &Path) -> Option<&'static str> {
    let name = dir.file_name()?.to_str()?;
    let parent = dir.parent()?;
    match name {
        "pc" if parent.ends_with("reports") && parent.parent()?.ends_with("hmtest") => {
            Some("历史测试报告")
        }
        "runs" if parent.ends_with(".cache/local-build") => Some("本地构建记录"),
        "device-logs" if parent.ends_with(".cache") => Some("设备日志"),
        n if parent.ends_with(".cache")
            && n.strip_prefix("device-logs-sid")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) =>
        {
            Some("设备日志")
        }
        "playwright-report" | "test-results" | "allure-results" => Some("测试报告"),
        _ => None,
    }
}
pub fn classify(path: &Path, temp: &Path, local: Option<&Path>) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let ext = extension.as_str();
    let dir = path.parent()?;
    if !matches!(
        ext,
        "log"
            | "dmp"
            | "etl"
            | "png"
            | "jpg"
            | "html"
            | "webm"
            | "xml"
            | "json"
            | "obj"
            | "cache"
            | "body"
            | "bin"
            | "trace"
            | "lastupdated"
    ) {
        return None;
    }
    if rules::protected(path)
        || path.iter().any(|s| {
            s.eq_ignore_ascii_case("target")
                || s.eq_ignore_ascii_case(".codex")
                || s.eq_ignore_ascii_case("node_modules")
        })
    {
        return None;
    }
    if path
        .strip_prefix(temp)
        .ok()
        .and_then(|p| p.iter().next())
        .and_then(|s| s.to_str())
        .is_some_and(|s| {
            s.strip_prefix("MoxuNativeTests-")
                .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        && matches!(ext, "log" | "dmp" | "etl" | "trace")
    {
        return Some("临时诊断文件");
    }
    if dir == temp && matches!(ext, "log" | "dmp" | "etl") {
        return Some("临时诊断文件");
    }
    if dir.ends_with("XYHMApp/.cache") && ext == "log" {
        return Some("设备日志");
    }
    if let Some(local) = local {
        if let Some(home) = local
            .parent()
            .filter(|p| p.ends_with("AppData"))
            .and_then(Path::parent)
        {
            for app in ["Code", "Cursor", "Antigravity"] {
                let root = local.parent()?.join("Roaming").join(app);
                if ext == "log" && path.starts_with(root.join("logs")) {
                    return Some("编辑器日志");
                }
                if dir == root.join("Cache/Cache_Data")
                    && path.file_stem()?.to_str()?.len() == 16
                    && ext == "bin"
                {
                    return Some("编辑器缓存");
                }
            }
            if ext == "log"
                && (path.starts_with(local.join("JetBrains")) && dir.ends_with("log")
                    || path.starts_with(home.join(".gradle/daemon"))
                        && path.file_name()?.to_str()?.starts_with("daemon-"))
            {
                return Some("开发工具日志");
            }
            if ext == "lastupdated" && path.starts_with(home.join(".m2/repository")) {
                return Some("Maven 下载记录");
            }
        }
        if ext == "body"
            && path.starts_with(local.join("pip/Cache/http-v2"))
            && path.file_stem()?.to_str()?.len() == 56
            && path
                .file_stem()?
                .to_str()?
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            return Some("Python 下载缓存");
        }
    }
    for ancestor in dir.ancestors() {
        if let Some(kind) = category(ancestor) {
            let file = path.file_name()?.to_str()?;
            let matches = match kind {
                "设备日志" => matches!(ext, "log" | "etl" | "trace"),
                "本地构建记录" => matches!(ext, "log" | "obj" | "cache" | "trace"),
                _ => {
                    matches!(ext, "png" | "jpg" | "webm" | "log")
                        || matches!(
                            file,
                            "index.html" | "report.html" | "junit.xml" | "results.json"
                        )
                        || file.ends_with("-result.json")
                }
            };
            return matches.then_some(kind);
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn narrow_generated_outputs() {
        let classify = |p: &str| {
            classify(
                Path::new(p),
                Path::new("Temp"),
                Some(Path::new("user/AppData/Local")),
            )
        };
        for p in [
            "hmtest/reports/pc/run1/report.html",
            "XYHMApp/.cache/device-logs-sid106/1.log",
            "XYHMApp/.cache/local-build/runs/1/test.obj",
            "Temp/debug.etl",
            "user/AppData/Roaming/Code/logs/2026/main.log",
        ] {
            assert!(classify(p).is_some(), "{p}")
        }
        for p in [
            "reports/pc/report.html",
            "hmtest/reports/pc/data.db",
            "app/.cache/device-logs-sidabc/private.log",
            "hmtest/reports/pc/source.ts",
            "Temp/work/debug.log",
            "app/.git/test-results/1.png",
            "app/.cache/private.log",
            "user/AppData/Roaming/Code/User/settings.json",
        ] {
            assert!(classify(p).is_none(), "{p}")
        }
    }
}
