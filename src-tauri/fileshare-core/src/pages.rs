//! 渲染独立传输网页，并统一转义要插入模板的动态值。

use crate::config::ThemeStamp;
use crate::http_util::{html_escape, url_encode};
use crate::icons::icon;

const WORKSPACE: &str = include_str!("templates/workspace.css");
const LIBRARY: &str = include_str!("templates/library.js");
const HOME: &str = include_str!("templates/home.html");
const LOGIN: &str = include_str!("templates/login.html");
const TOKENS: &str = include_str!("templates/tokens.css");
const CHROME: &str = include_str!("templates/chrome.css");
const APPEARANCE: &str = include_str!("templates/appearance.js");

pub const PARTIAL_SEP: &str = "\n---PARTIAL---\n";

const SLOT_MARK: &str = "%%I:";

fn html_attrs(stamp: &ThemeStamp) -> String {
    let theme = if stamp.base == "dark" { "dark" } else { "light" };
    format!(r#"data-theme="{theme}""#)
}

/// 把模板里的 `%%I:名字:尺寸%%` 换成现成 SVG。必须在填数据之前跑，
/// 否则一个叫 `%%I:x:14%%` 的文件名会被当真图标展开。
fn fill_icons(html: &str) -> String {
    let mut slots: Vec<&str> = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find(SLOT_MARK) {
        match rest[pos + SLOT_MARK.len()..].find("%%") {
            Some(end) => {
                let slot = &rest[pos..pos + SLOT_MARK.len() + end + 2];
                if !slots.contains(&slot) {
                    slots.push(slot);
                }
                rest = &rest[pos + SLOT_MARK.len() + end + 2..];
            }
            None => break,
        }
    }
    let mut out = html.to_string();
    for slot in slots {
        let body = &slot[SLOT_MARK.len()..slot.len() - 2];
        let (name, size) = body.rsplit_once(':').unwrap_or((body, "16"));
        let size = size.parse::<u16>().unwrap_or(16);
        out = out.replace(slot, &icon(name, size));
    }
    out
}

fn split_segs(path: &str) -> Vec<&str> {
    path.split(|c: char| c == '/' || c == '\\')
        .filter(|s| !s.is_empty())
        .collect()
}

/// 路径只留尾部两段：行宽有限，盘符和上层目录是噪音，完整路径放 title。
/// 与 App 的 FileShortcutsModule.pathTail 同规则。
fn path_tail(path: &str) -> String {
    let segs = split_segs(path);
    match segs.len() {
        0 => String::new(),
        1 | 2 => segs.join("/"),
        n => format!("…/{}", segs[n - 2..].join("/")),
    }
}

/// 末段名字，给「落点 docs」这种短提示用
fn path_name(path: &str) -> String {
    split_segs(path).pop().map(str::to_string).unwrap_or_default()
}

/// `<script>` 里的字符串字面量：除了引号反斜杠，`< > &` 一律转 \u，
/// 目录名里出现 `</script>` 也炸不出标签。
fn js_str(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\\"),
            '"' => out.push_str(r#"\""#),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            '\t' => out.push_str(r"\t"),
            '<' => out.push_str(r"\u003C"),
            '>' => out.push_str(r"\u003E"),
            '&' => out.push_str(r"\u0026"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, r"\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn download_href(share_index: usize, name: &str) -> String {
    format!("/download?share={}&name={}", share_index, url_encode(name))
}

pub struct RowData {
    pub name: String,
    pub share_index: usize,
    pub size: String,
    pub modified: String,
    pub share_dir: String,
}

pub fn render_rows(rows: &[RowData], search: &str) -> String {
    if rows.is_empty() {
        let text = if search.is_empty() {
            "共享目录里还没有文件".to_string()
        } else {
            format!("没有文件名含「{}」的文件", html_escape(search))
        };
        return format!(r#"<p class="empty">{text}</p>"#);
    }
    rows.iter()
        .map(|r| {
            format!(
                r#"<div class="t-row frow"><span class="fmain">{avatar}<span class="fname" title="{name}">{name}</span></span><span class="fdir mono" title="{full}">{tail}</span><span class="fsize mono" title="{modified}">{size}</span><a class="btn btn-primary row-action" href="{href}" download="{name}" aria-label="下载 {name}">下载</a></div>"#,
                avatar = file_avatar(&r.name),
                name = html_escape(&r.name),
                full = html_escape(&r.share_dir),
                tail = html_escape(&path_tail(&r.share_dir)),
                size = html_escape(&r.size),
                modified = html_escape(&r.modified),
                href = html_escape(&download_href(r.share_index, &r.name)),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_directory_filters(dirs: &[String], counts: &[usize], selected: Option<usize>) -> String {
    let all_count: usize = counts.iter().sum();
    let all_selected = selected.is_none();
    let mut html = format!(
        r#"<button class="chip" type="button" data-directory="" aria-pressed="{all_selected}">全部目录 <span class="mono">{all_count}</span></button>"#
    );
    for (idx, dir) in dirs.iter().enumerate() {
        let count = counts.get(idx).copied().unwrap_or(0);
        let pressed = selected == Some(idx);
        html.push_str(&format!(
            r#"<button class="chip" type="button" data-directory="{idx}" aria-pressed="{pressed}" title="{full}"><span class="directory-label mono">{tail}</span><span class="mono">{count}</span></button>"#,
            full = html_escape(dir),
            tail = html_escape(&path_tail(dir)),
        ));
    }
    html
}

/// 滚动续加哨兵行：还有下一页时挂在列表尾部，data-page 即下一页号；没有则空串
pub fn render_more(next_page: usize, search: &str) -> String {
    format!(
        r#"<div class="more" data-page="{}" data-q="{}"><span class="spin"></span>加载更多</div>"#,
        next_page,
        html_escape(search),
    )
}

/// 行尾拼哨兵：next_page 为 0 表示已到末页，不挂
pub fn render_more_and(next_page: usize, search: &str, rows_html: &str) -> String {
    if next_page == 0 {
        rows_html.to_string()
    } else {
        format!("{}\n{}", rows_html, render_more(next_page, search))
    }
}

/// 齿轮里的目录清单：第一个是上传落点，其余只读并标出自己的文件数
fn render_dir_rows(dirs: &[String], counts: &[usize]) -> String {
    if dirs.is_empty() {
        return r#"<div class="dir-row"><span class="p">还没有共享目录，在下方填路径后保存</span></div>"#
            .to_string();
    }
    dirs.iter()
        .enumerate()
        .map(|(i, d)| {
            let badge = if i == 0 {
                r#"<span class="badge ok">上传落点</span>"#.to_string()
            } else {
                let n = counts.get(i).copied().unwrap_or(0);
                format!(r#"<span class="badge mono">{n} 个</span>"#)
            };
            format!(
                r#"<div class="dir-row">{glyph}<span class="p mono" title="{full}">{full}</span>{badge}</div>"#,
                glyph = icon("folder", 16),
                full = html_escape(d),
                badge = badge,
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 网页一屏最多摊这么多条：再往回翻就翻到"上次传的那批"里去了，
/// 不是这轮对话的内容；旧记录在 desko 那一侧翻（那边是一列可滚动的气泡）
const WEB_STREAM_LIMIT: usize = 40;

/// 方向按网页访问者的视角计算。文件仍在共享目录时才渲染下载入口。
fn render_message(entry: &crate::messages::Message, share_dirs: &[std::path::PathBuf]) -> String {
    let mine = entry.dir == crate::messages::DIR_WEB;
    let side = if mine { "me" } else { "peer" };
    let who = if mine { "网页发出" } else { "电脑发出" };
    let direction = if mine { "chip mdir" } else { "chip mdir active" };
    let time = html_escape(&entry.time());
    let id = html_escape(&entry.id);
    let size = if entry.is_file() { entry.size } else { entry.text.len() as u64 };
    let size = crate::messages::short_size(size);
    let (kind, avatar, body, actions) = if entry.is_file() {
        let index = entry.share_index(share_dirs);
        let download = match index.filter(|&i| share_dirs[i].join(&entry.name).is_file()) {
            Some(i) => format!(
                r#"<a class="btn btn-primary row-action" href="{}" download="{}">下载</a>"#,
                html_escape(&download_href(i, &entry.name)),
                html_escape(&entry.name),
            ),
            None => r#"<span class="mgone">已不在共享目录</span>"#.to_string(),
        };
        let body = format!(
            r#"<span class="mname" title="{name}">{name}</span>"#,
            name = html_escape(&entry.name),
        );
        ("file", file_avatar(&entry.name), body, download)
    } else {
        (
            "text",
            r#"<span class="avatar" aria-hidden="true">TXT</span>"#.to_string(),
            format!(r#"<p class="mtext mono">{}</p>"#, html_escape(&entry.text)),
            r#"<button class="btn btn-ghost row-action mact" type="button" data-copy="1">复制</button>"#.to_string(),
        )
    };
    let expand = if kind == "text" {
        r#"<button class="mmore" type="button" hidden>展开全文</button>"#
    } else {
        ""
    };
    let more = icon("dots", 19);
    format!(
        r#"<article class="msg" data-dir="{side}" data-kind="{kind}" data-id="{id}">{avatar}<div class="mcontent"><div class="mline">{body}</div>{expand}<div class="mmeta"><span class="{direction}">{who}</span> · {size} · {time}</div></div><div class="mactions">{actions}<button class="btn mact record-delete" type="button" data-del="1" aria-haspopup="dialog" aria-label="更多操作" title="更多操作">{more}</button></div></article>"#
    )
}

fn file_avatar(name: &str) -> String {
    let ext = file_ext(name);
    let kind = crate::files::file_type_icon(name);
    let glyph = match kind {
        "img" => "image", "vid" => "video", "audio" => "audio", "arch" => "archive",
        "code" => "code", "sheet" => "bulletlist", "unk" => "file", _ => "doc",
    };
    format!(r#"<span class="avatar {kind}" aria-hidden="true">{}<span class="sr-only">{}</span></span>"#,
        icon(glyph, 20), html_escape(&ext))
}

/// 记录中的文件类型取扩展名，没有扩展名时显示「文件」。
fn file_ext(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.len() <= 4 => {
            ext.to_ascii_uppercase()
        }
        _ => "文件".to_string(),
    }
}

/// 传输记录按从新到旧的顺序显示。
pub fn render_stream(entries: &[crate::messages::Message], share_dirs: &[std::path::PathBuf]) -> String {
    if entries.is_empty() {
        return r#"<p class="sempty">还没有消息。发送或收到的内容会显示在这里。</p>"#.to_string();
    }
    let shown = entries.len().min(WEB_STREAM_LIMIT);
    let mut out = entries.iter().take(shown)
        .map(|entry| render_message(entry, share_dirs))
        .collect::<Vec<_>>()
        .join("\n");
    if entries.len() > shown {
        out.push_str(&format!(
            "\n<p class=\"sempty\">更早的 {} 条在 desko 的局域网传输页里</p>",
            entries.len() - shown
        ));
    }
    out
}

fn replace_all(source: &str, pairs: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find("%%") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        // 只从模板取占位符。插入的值已按上下文转义，不再参与展开。
        if let Some((key, value)) = pairs.iter().find(|(key, _)| rest.starts_with(*key)) {
            out.push_str(value);
            rest = &rest[key.len()..];
        } else {
            out.push_str("%%");
            rest = &rest[2..];
        }
    }
    out.push_str(rest);
    out
}

pub struct HomePage<'a> {
    pub stamp: &'a ThemeStamp,
    pub toast: Option<&'a str>,
    pub search_q: &'a str,
    pub count_text: String,
    pub rows_html: String,
    /// 已渲染的传输记录，包含空态。
    pub stream: String,
    pub stream_count: usize,
    pub share_index: usize,
    pub share_dirs: &'a [String],
    pub selected_dir: Option<usize>,
    pub lock_available: bool,
    pub public: bool,
    pub read_only: bool,
    pub dir_counts: &'a [usize],
}

pub fn home_page(ctx: &HomePage) -> String {
    let upload_full = ctx.share_dirs.first().cloned().unwrap_or_default();
    let no_dir = upload_full.is_empty();
    let upload_name = if no_dir { "（未设置）".to_string() } else { path_name(&upload_full) };
    let upload_tail = if no_dir { "还没有共享目录".to_string() } else { path_tail(&upload_full) };
    let upload_hint = if no_dir {
        "还没有共享目录，请先设置共享目录".to_string()
    } else if ctx.share_dirs.len() > 1 {
        format!("{} 个目录可读 · 只有第一个收文件", ctx.share_dirs.len())
    } else {
        "只有这一个目录收文件".to_string()
    };

    replace_all(
        &fill_icons(HOME),
        &[
            ("%%HTML_ATTRS%%", html_attrs(ctx.stamp)),
            ("%%TOKENS%%", TOKENS.to_string()),
            ("%%CHROME%%", CHROME.to_string()),
            ("%%APPEARANCE%%", APPEARANCE.to_string()),
            (
                "%%TOAST%%",
                match ctx.toast {
                    Some(m) => format!(r#"<div class="toast">{}</div>"#, html_escape(m)),
                    None => String::new(),
                },
            ),
            ("%%WORKSPACE%%", WORKSPACE.to_string()),
            ("%%LIBRARY%%", LIBRARY.to_string()),
            ("%%SEARCH_Q%%", html_escape(ctx.search_q)),
            ("%%COUNT%%", html_escape(&ctx.count_text)),
            ("%%TOTAL_FILES%%", ctx.dir_counts.iter().sum::<usize>().to_string()),
            ("%%ROWS%%", ctx.rows_html.clone()),
            ("%%STREAM%%", ctx.stream.clone()),
            ("%%STREAM_COUNT%%", ctx.stream_count.to_string()),
            ("%%SHARE_INDEX%%", ctx.share_index.to_string()),
            ("%%CHUNK_BYTES%%", crate::resumable::CHUNK_BYTES.to_string()),
            ("%%DIR_COUNT%%", ctx.share_dirs.len().to_string()),
            ("%%DIR_FILTERS%%", render_directory_filters(ctx.share_dirs, ctx.dir_counts, ctx.selected_dir)),
            ("%%LOCK_HIDDEN%%", if ctx.lock_available { String::new() } else { "hidden".to_string() }),
            ("%%PUBLIC_HIDDEN%%", hidden(ctx.public)),
            ("%%READ_ONLY_ATTR%%", if ctx.read_only { "data-read-only".to_string() } else { String::new() }),
            ("%%READ_ONLY_HIDDEN%%", hidden(ctx.read_only)),
            ("%%DIR_ROWS%%", if ctx.public { String::new() } else { render_dir_rows(ctx.share_dirs, ctx.dir_counts) }),
            ("%%DIRS_TEXTAREA%%", if ctx.public { String::new() } else { html_escape(&ctx.share_dirs.join("\n")) }),
            ("%%UPLOAD_DIR_TAIL%%", html_escape(&upload_tail)),
            ("%%UPLOAD_LABEL%%", if no_dir { upload_tail.clone() } else { format!("保存到 {}", html_escape(&upload_name)) }),
            ("%%NO_UPLOAD%%", if no_dir { "disabled".into() } else { String::new() }),
            ("%%UPLOAD_HINT%%", html_escape(&upload_hint)),
            ("%%UPLOAD_NAME_JSON%%", js_str(&upload_name)),
        ],
    )
}

fn hidden(hide: bool) -> String {
    if hide { "hidden".to_string() } else { String::new() }
}

pub fn partial_response(count_text: &str, rows_html: &str) -> String {
    format!("{}{}{}", count_text, PARTIAL_SEP, rows_html)
}

pub struct LoginContext<'a> {
    pub stamp: &'a ThemeStamp,
    pub upload_dir: Option<&'a std::path::Path>,
    pub public: bool,
}

pub fn login_page(err: Option<&str>, next: &str, ctx: &LoginContext) -> String {
    let connection = if ctx.public {
        "远端连接".to_string()
    } else {
        let destination = ctx.upload_dir.map(|dir| path_tail(&dir.to_string_lossy()));
        let destination = destination.as_deref().filter(|s| !s.is_empty()).unwrap_or("未设置");
        format!("接收目录：{} · 局域网直连", html_escape(destination))
    };
    replace_all(
        &fill_icons(LOGIN),
        &[
            ("%%HTML_ATTRS%%", html_attrs(ctx.stamp)),
            ("%%TOKENS%%", TOKENS.to_string()),
            ("%%CHROME%%", CHROME.to_string()),
            ("%%APPEARANCE%%", APPEARANCE.to_string()),
            (
                "%%ERROR%%",
                match err {
                    Some(msg) => html_escape(msg),
                    None => String::new(),
                },
            ),
            ("%%NEXT%%", html_escape(next)),
            ("%%CONNECTION%%", connection),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, dir: &str) -> RowData {
        RowData {
            name: name.to_string(),
            share_index: 0,
            size: "1 B".to_string(),
            modified: "2026-01-01 00:00:00".to_string(),
            share_dir: dir.to_string(),
        }
    }

    #[test]
    fn tail_and_name_follow_the_app_rules() {
        assert_eq!(path_tail(r"D:\share\docs"), r"…/share/docs");
        assert_eq!(path_tail("/home/u/music"), "…/u/music");
        assert_eq!(path_tail(r"C:\x"), r"C:/x");
        assert_eq!(path_tail(""), "");
        assert_eq!(path_name(r"D:\share\docs"), "docs");
        assert_eq!(path_name("photos/"), "photos");
    }

    #[test]
    fn js_string_cannot_break_out_of_the_script() {
        assert_eq!(js_str(r#"a\b"c"#), r#""a\\b\"c""#);
        assert_eq!(js_str("</script>"), r#""\u003C/script\u003E""#);
        assert_eq!(js_str("日常"), r#""日常""#);
    }

    #[test]
    fn rows_escape_xss_vectors() {
        let rows = vec![RowData {
            name: "<img src=x onerror=alert(1)>.txt".to_string(),
            share_index: 0,
            size: "1 B".to_string(),
            modified: "2026-01-01 00:00:00".to_string(),
            share_dir: r"C:\a&b".to_string(),
        }];
        let html = render_rows(&rows, "");
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("&lt;img"));
        // title 给全路径，目录列给尾两段。
        assert!(html.contains(r#"title="C:\a&amp;b""#));
        assert!(html.contains("C:/a&amp;b"));
        assert!(html.contains("name=%3Cimg"));
        assert!(html.contains(r#"class="avatar mark" aria-hidden="true">"#));
    }

    #[test]
    fn rows_show_extension_badges() {
        let html = render_rows(&[row("release.msi", "D:/share"), row("README", "D:/share")], "");
        assert!(html.contains(r#"class="sr-only">MSI</span>"#));
        assert!(html.contains(r#"class="sr-only">文件</span>"#));
    }

    #[test]
    fn empty_rows_render_empty_state() {
        assert!(render_rows(&[], "").contains(r#"<p class="empty">共享目录里还没有文件</p>"#));
    }

    #[test]
    fn empty_rows_after_search_say_so() {
        let html = render_rows(&[], "周报<a>");
        assert!(html.contains("没有文件名含「周报&lt;a&gt;」的文件"));
        assert!(!html.contains("周报<a>"));
    }

    #[test]
    fn more_sentinel_carries_page_and_query() {
        let html = render_more(3, "照片&x");
        assert!(html.contains(r#"data-page="3""#));
        assert!(html.contains(r#"data-q="照片&amp;x""#));
        assert!(html.contains("more"));
    }

    #[test]
    fn partial_protocol_matches_js_splitter() {
        let out = partial_response("7 个文件", "<div>x</div>");
        let sep_pos = out.find(PARTIAL_SEP).unwrap();
        assert_eq!(&out[..sep_pos], "7 个文件");
        // 前端按 indexOf(sep)+SEP.len() 取正文，确保分隔符恰为 15 字符
        assert_eq!(PARTIAL_SEP.len(), 15);
        assert_eq!(&out[sep_pos + 15..], "<div>x</div>");
    }

    #[test]
    fn html_attrs_puts_the_stamp_on_the_root() {
        let stamp = ThemeStamp::normalize("ink", "dark", "teal", "on");
        let attrs = html_attrs(&stamp);
        assert_eq!(attrs, r#"data-theme="dark""#);
        assert_eq!(html_attrs(&ThemeStamp::default()), r#"data-theme="light""#);
    }

    #[test]
    fn fill_icons_leaves_no_slot_and_only_uses_the_table() {
        let out = fill_icons(r#"<b>%%I:gear:16%%</b><i>%%I:search:14%%</i><u>%%I:gear:16%%</u>"#);
        assert!(!out.contains(SLOT_MARK), "{out}");
        assert_eq!(out.matches(r#"<svg width="16""#).count(), 2);
        assert_eq!(out.matches(r#"<svg width="14""#).count(), 1);
    }

    #[test]
    fn stream_marks_direction_and_escapes_content() {
        let now = crate::messages::now_ms();
        let entries = vec![
            crate::messages::Message {
                id: "a".to_string(),
                dir: crate::messages::DIR_WEB.to_string(),
                kind: crate::messages::KIND_TEXT.to_string(),
                text: "<b>x</b>\n第二行".to_string(),
                created_ms: now,
                ..Default::default()
            },
            crate::messages::Message {
                id: "b".to_string(),
                dir: crate::messages::DIR_APP.to_string(),
                kind: crate::messages::KIND_TEXT.to_string(),
                text: "发出去的".to_string(),
                created_ms: now,
                ..Default::default()
            },
        ];
        let html = render_stream(&entries, &[]);
        assert!(html.contains(r#"data-dir="me""#), "{html}");
        assert!(html.contains(r#"data-dir="peer""#), "{html}");
        assert!(html.contains(r#"<span class="chip mdir">网页发出</span>"#));
        assert!(html.contains(r#"<span class="chip mdir active">电脑发出</span>"#));
        assert!(!html.contains(r#"class="bubble""#));
        // 全文进 DOM 且过转义：复制靠 textContent，XSS 不能从这儿进
        assert!(html.contains("&lt;b&gt;x&lt;/b&gt;"));
        assert!(!html.contains("<b>x</b>"));
        assert!(html.contains("第二行"));
        assert!(html.contains(r#"data-id="a""#));
        assert!(html.contains(r#"data-del="1""#), "网页上读完能直接删掉");
        assert!(render_stream(&[], &[]).contains("还没有消息"));
    }

    #[test]
    fn file_message_links_to_download_or_flags_missing() {
        let dir = std::env::temp_dir().join(format!("desko-shot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("报告.pdf"), b"x").unwrap();
        let now = crate::messages::now_ms();
        let make = |name: &str| crate::messages::Message {
            id: format!("f-{name}"),
            dir: crate::messages::DIR_WEB.to_string(),
            kind: crate::messages::KIND_FILE.to_string(),
            name: name.to_string(),
            size: 2488320,
            share: 0,
            created_ms: now,
            ..Default::default()
        };
        let html = render_stream(&[make("报告.pdf")], &[dir.clone()]);
        // 文件类型和大小与文件名同排，下载指向共享目录里的文件。
        assert!(html.contains(">PDF</span>") && html.contains("2.4 MB ·"), "{html}");
        assert!(html.contains("/download?share=0&amp;name="), "{html}");
        assert!(html.contains(r#"download="报告.pdf""#), "{html}");
        assert!(html.contains(r#"data-kind="file""#), "{html}");
        // 文件消息没有"复制"（复制的是一串名字，没意义）
        assert!(!html.contains(r#"data-copy="1""#), "{html}");

        // 文件被用户挪走/删掉：卡片要当场说清，而不是给一个点开就 404 的按钮
        let gone = render_stream(&[make("已经没了.pdf")], &[dir.clone()]);
        assert!(gone.contains("已不在共享目录"), "{gone}");
        assert!(!gone.contains("/download?"), "{gone}");
        let mut moved = make("报告.pdf");
        moved.dir_hint = dir.display().to_string();
        let other = dir.join("其他目录");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("报告.pdf"), b"other").unwrap();
        let reordered = render_stream(&[moved.clone()], &[other.clone(), dir.clone()]);
        assert!(reordered.contains("/download?share=1&amp;name="), "{reordered}");
        let removed = render_stream(&[moved], &[other]);
        assert!(!removed.contains("/download?"), "{removed}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stream_shows_only_the_newest_batch() {
        let now = crate::messages::now_ms();
        let items: Vec<crate::messages::Message> = (0..(WEB_STREAM_LIMIT + 8))
            .map(|i| crate::messages::Message {
                id: format!("id{i}"),
                dir: crate::messages::DIR_APP.to_string(),
                kind: crate::messages::KIND_TEXT.to_string(),
                text: format!("第 {i} 条"),
                created_ms: now,
                ..Default::default()
            })
            .collect();
        let html = render_stream(&items, &[]);
        assert_eq!(html.matches(r#"class="msg""#).count(), WEB_STREAM_LIMIT);
        assert!(html.contains("更早的 8 条"));
        // 摊出来的是最新那批（列表是新的在前，所以排在最前的是 id0）
        assert!(html.contains("第 0 条"));
        assert!(!html.contains("第 40 条"), "超出条数的旧记录不该还渲染");
        let newest = html.find("第 0 条").unwrap();
        let older = html.find("第 1 条").unwrap();
        assert!(newest < older, "最新的一条应该在最上面");
        assert!(html.find("第 39 条").unwrap() < html.find("更早的 8 条").unwrap());
    }

    #[test]
    fn template_values_are_inserted_literally() {
        let pairs = [("%%FIRST%%", "%%SECOND%%".to_string()), ("%%SECOND%%", "value".to_string())];
        assert_eq!(replace_all("%%FIRST%%, %%SECOND%%, %%FIRST%%", &pairs), "%%SECOND%%, value, %%SECOND%%");
    }

    #[test]
    fn home_page_replaces_all_placeholders() {
        let dirs = vec![r"D:\sh<>&a".to_string(), r"D:\photos".to_string()];
        let counts = [3usize, 128usize];
        let stamp = ThemeStamp::default();
        let html = home_page(&HomePage {
            stamp: &stamp,
            toast: Some("上传完成"),
            search_q: "",
            count_text: "3 个文件".to_string(),
            rows_html: "<div></div>".to_string(),
            stream: render_stream(&[], &[]),
            stream_count: 0,
            share_index: 0,
            share_dirs: &dirs,
            dir_counts: &counts,
            selected_dir: Some(1),
            lock_available: true,
            public: false,
            read_only: false,
        });
        assert!(!html.contains("%%"), "首页留了没填的槽");
        // 模板里的槽位真挂在 <html> 上，否则整套令牌都不会被激活
        assert!(html.contains(r#"<html lang="zh-CN" data-theme="light""#), "{html}");
        // 令牌随页面下发，网页不再自带色板
        assert!(html.contains("--stage-bg: #12141a"), "tokens.css 没注入");
        assert!(html.contains(&html_attrs(&stamp)));
        assert!(html.contains("上传完成"));
        assert!(html.contains("SHARE_INDEX = 0;"));
        assert!(html.contains("3 个文件"));
        // 设置弹窗随首页渲染，目录里的特殊字符一律转义
        assert!(html.contains(r"D:\sh&lt;&gt;&amp;a"));
        assert!(html.contains("· D:/sh&lt;&gt;&amp;a"), "上传弹窗头部的落点短路径");
        assert!(html.contains("2 个目录可读 · 只有第一个收文件"), "弹窗底栏的空闲提示");
        // 发送卡在记录流前，方向筛选位于记录标题旁。
        let composer = html.find(r#"id="text-form""#).unwrap();
        let upload = html.find(r#"id="btn-upload""#).unwrap();
        let history = html.find(r#"id="history-block""#).unwrap();
        let directions = html.find(r#"class="seg history-directions""#).unwrap();
        assert!(composer < upload && upload < directions && directions < history);
        assert!(html.contains(r#"data-directory="1" aria-pressed="true""#));
        assert!(html.contains(r#"action="/logout" >"#));
        assert!(!html.contains("textForm.hidden = readOnly || open;"));
        assert!(html.contains(r#"id="transfer-summary""#));
        assert_eq!(html.matches(r#"id="btn-upload""#).count(), 1);
        assert!(html.contains(r#"aria-pressed="false" aria-controls="files-block""#));
        assert!(html.contains(r#"<span class="badge ok">上传落点</span>"#));
        assert!(html.contains(r#"<span class="badge mono">128 个</span>"#));
        assert!(!html.contains(">3 个</span>"), "第一个目录挂落点徽标，不重复报条数");
    }

    #[test]
    fn home_page_survives_no_upload_dir() {
        let html = home_page(&HomePage {
            stamp: &ThemeStamp::default(),
            toast: None,
            search_q: "",
            count_text: "0 个文件".to_string(),
            rows_html: String::new(),
            stream: render_stream(&[], &[]),
            stream_count: 0,
            share_index: 0,
            share_dirs: &[],
            dir_counts: &[],
            selected_dir: None,
            lock_available: false,
            public: false,
            read_only: false,
        });
        assert!(!html.contains("%%"));
        assert!(html.contains("var UPLOAD_NAME = \"（未设置）\";"), "{html}");
        assert!(html.contains("还没有共享目录，在下方填路径后保存"));
        assert!(html.contains(r#"<span class="st" id="up-st">还没有共享目录，请先设置共享目录</span>"#), "{html}");
    }

    #[test]
    fn login_page_escapes_next_and_destination() {
        let ctx = LoginContext {
            stamp: &ThemeStamp::default(),
            upload_dir: Some(std::path::Path::new("Downloads/Desko<&>")),
            public: false,
        };
        let html = login_page(Some("口令不正确"), r#"/"onmouseover="x"#, &ctx);
        assert!(html.contains("Downloads/Desko&lt;&amp;&gt; · 局域网直连"));
        assert!(html.contains("口令不正确"));
        // 引号被转义，next 参数无法闭合属性
        assert!(!html.contains(r#"value="/""#));
        assert!(html.contains("&quot;"));
        assert!(!html.contains("%%"), "登录页留了没填的槽");
        assert!(html.contains("--stage-bg: #12141a"), "令牌没注入");
        // 显隐两颗眼都在，JS 只切 class
        assert!(html.contains(r#"class="on"><svg"#) && html.contains(r#"class="off"><svg"#));
    }

    #[test]
    fn login_page_keeps_the_error_slot_when_absent() {
        let ctx = LoginContext { stamp: &ThemeStamp::default(), upload_dir: None, public: false };
        let html = login_page(None, "/", &ctx);
        // 错误容器一直存在，空内容不增加表单高度。
        assert!(html.contains(r#"<div class="err-slot" role="alert"></div>"#), "{html}");
    }
}
