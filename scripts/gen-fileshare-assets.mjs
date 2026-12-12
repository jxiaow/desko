// 局域网传输网页端的令牌与图标单一来源生成器。
// 产出三份入库文件：templates/tokens.css（独立网页原型主题令牌）、theme_values.rs（主题戳词表）、
// icons.rs（Solar 描边路径）。sidecar 编译不需要 node；原型配色更新后重跑即可。
// 用法：node scripts/gen-fileshare-assets.mjs [--check]
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import path from 'node:path'

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), '..')
const read = (rel) => readFileSync(path.join(ROOT, rel), 'utf8')

const TOKENS_OUT = 'src-tauri/fileshare-core/src/templates/tokens.css'
const VALUES_OUT = 'src-tauri/fileshare-core/src/theme_values.rs'
const ICONS_OUT = 'src-tauri/fileshare-core/src/icons.rs'
const WORKSPACE_CSS = 'src/styles/workspace-themes.css'
const CHECK = process.argv.includes('--check')

const norm = (s) => s.replace(/\s+/g, ' ').trim()
const stripComments = (s) => s.replace(/\/\*[\s\S]*?\*\//g, '')

/** 顶层规则扫描：返回 [{ selector, raw }]，raw 原样保留注释与缩进 */
function topLevelRules(css) {
  const rules = []
  let start = 0
  let i = 0
  while (i < css.length) {
    if (css[i] === '/' && css[i + 1] === '*') { i = css.indexOf('*/', i + 2) + 2 || css.length; continue }
    // 不带大括号的顶层语句（@import / @charset）本身不是规则，但它会被当作下一条规则的
    // 选择器文本吞进去——global.css 开头的 @import 就是靠这条把尺度层整块吃掉的。
    if (css[i] === ';') { start = i + 1; i++; continue }
    if (css[i] !== '{') { i++; continue }
    let depth = 0
    let j = i
    for (; j < css.length; j++) {
      const c = css[j]
      if (c === '"' || c === "'") { j = css.indexOf(c, j + 1); continue }
      if (c === '/' && css[j + 1] === '*') { j = css.indexOf('*/', j + 2) + 1; continue }
      if (c === '{') depth++
      else if (c === '}') { depth--; if (!depth) break }
    }
    rules.push({ selector: norm(stripComments(css.slice(start, i))), raw: css.slice(start, j + 1).trim() })
    start = j + 1
    i = j + 1
  }
  return rules
}

/** 纯令牌块 = 至少一条声明，且每条都是 --自定义属性 */
function isTokenBlock(rule) {
  const body = rule.raw.slice(rule.raw.indexOf('{') + 1, rule.raw.lastIndexOf('}'))
  const decls = stripComments(body).split(';').map(norm).filter(Boolean)
  return decls.length > 0 && decls.every((d) => /^--[\w-]+\s*:\s*\S/.test(d))
}

function pickAll(rel) {
  const rules = topLevelRules(read(rel))
  const kept = rules.filter((r) => !r.selector.startsWith('@') && isTokenBlock(r))
  if (!kept.length) throw new Error(`${rel} 没摘到任何令牌块`)
  return { rel, blocks: kept.map((r) => r.raw) }
}

const PROTOTYPE = 'docs/redesign/desko-redesign-prototype.html'
const prototypeStyle = read(PROTOTYPE).match(/<style>([\s\S]*?)<\/style>/)[1]
const prototypeRules = topLevelRules(prototypeStyle)
const tokenBlocks = [':root', '[data-theme="light"]'].map((selector) => {
  const rule = prototypeRules.find((r) => r.selector === selector && isTokenBlock(r))
  if (!rule) throw new Error(`${PROTOTYPE} 缺少主题令牌块: ${selector}`)
  return rule.raw
})
const TOKENS = `/* 生成物，勿手改：node scripts/gen-fileshare-assets.mjs
 * 主题令牌取自 ${PROTOTYPE}。
 */

${tokenBlocks.join('\n\n')}
`

/* ---------- 主题戳词表 ---------- */

/** 从选择器文本里收集 [name="value"] 的值：去重 + 排序，保证重复生成逐字一致 */
function attrValues(text, name) {
  const found = new Set()
  for (const m of text.matchAll(new RegExp(`\\[${name}="([^"]*)"\\]`, 'g'))) found.add(m[1])
  return [...found].sort()
}

// 保持桌面与 sidecar 的 ThemeStamp 配置协议兼容。
const workspaceText = pickAll(WORKSPACE_CSS).blocks.join('\n')
const VOCAB = {
  WORKSPACE_THEMES: attrValues(workspaceText, 'data-theme'),
  WORKSPACE_BASES: attrValues(workspaceText, 'data-base'),
  WORKSPACE_ACCENTS: attrValues(workspaceText, 'data-accent'),
}
for (const [name, list] of Object.entries(VOCAB)) {
  if (!list.length) throw new Error(`${WORKSPACE_CSS} 里找不到 ${name} 词表，生成器拒绝产出空词表`)
}

const VALUES_RS = `// 生成物，勿手改：node scripts/gen-fileshare-assets.mjs
// 词表取自 ${WORKSPACE_CSS} 的选择器。
// 主题戳只认这里列出的值——App 的主题词表变化后重跑本脚本。

${Object.entries(VOCAB)
  .map(([name, list]) => `pub const ${name}: &[&str] = &[${list.map((v) => JSON.stringify(v)).join(', ')}];`)
  .join('\n')}
`

/* ---------- 图标 ---------- */

const STROKE_PX = 1.15
const WHITELIST = [
  'navLan', 'search', 'searchEmpty', 'upload', 'download', 'gear', 'folder', 'doc', 'image',
  'archive', 'code', 'bulletlist', 'file', 'info', 'clip', 'check', 'alert', 'clock', 'x',
  'lock', 'eye', 'eyeOff', 'arrowRight', 'video', 'audio', 'dots', 'copy', 'chevDown', 'trash',
]

function iconPaths() {
  const ts = read('src/utils/icons.ts')
  const map = new Map()
  for (const m of ts.matchAll(/^\s{2}([A-Za-z][A-Za-z0-9]*):\s*'(.*?)',\s*$/gm)) map.set(m[1], m[2])
  const missing = WHITELIST.filter((n) => !map.has(n))
  if (missing.length) throw new Error(`src/utils/icons.ts 缺少图标: ${missing.join(', ')}`)
  return map
}

/** Rust 原始字符串：按内容挑定界符，避免路径里的引号撞车 */
function rustStr(s) {
  let hashes = 1
  while (s.includes(`${'#'.repeat(hashes)}`) || s.includes(`"${'#'.repeat(hashes)}`)) hashes++
  const h = '#'.repeat(hashes)
  return `r${h}"${s}"${h}`
}

const icons = iconPaths()
const ICONS_RS = `// 生成物，勿手改：node scripts/gen-fileshare-assets.mjs
// 路径数据逐字取自 src/utils/icons.ts（Solar Round Linear，CC-BY-4.0，见 public/icons/NOTICE.md）。
// 外壳与 AppIcon.vue 同款：实笔恒定 ${STROKE_PX}px，按尺寸在 24 网格上反算 stroke-width。

use std::collections::HashMap;
use std::sync::OnceLock;

const PATHS: &[(&str, &str)] = &[
${WHITELIST.map((n) => `    (${rustStr(n)}, ${rustStr(icons.get(n))}),`).join('\n')}
];

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| PATHS.iter().copied().collect())
}

/// 描边图标；名字不认识就回退 file，绝不 panic——网页端不能因为少一枚图标开白屏。
pub fn icon(name: &str, size: u16) -> String {
    let path = table().get(name).copied().unwrap_or_else(|| table()["file"]);
    let size = match size {
        0 => 14,
        n if n > 96 => 96,
        n => n,
    };
    let stroke = format!("{:.2}", ${STROKE_PX}_f32 * 24.0 / size as f32);
    format!(
        r#"<svg width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{path}</svg>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_falls_back_to_file() {
        assert_eq!(icon("no-such-icon", 14), icon("file", 14));
    }

    #[test]
    fn icon_stroke_is_size_compensated() {
        assert!(icon("search", 14).contains(r#"stroke-width="1.97""#));
        assert!(icon("search", 18).contains(r#"stroke-width="1.53""#));
    }

    #[test]
    fn every_whitelisted_icon_renders() {
        for (name, _) in PATHS {
            let svg = icon(name, 16);
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"), "{name}");
        }
    }
}
`

function writeIfChanged(rel, text) {
  const abs = path.join(ROOT, rel)
  let current = null
  try { current = readFileSync(abs, 'utf8') } catch { /* 首次生成 */ }
  if (current === text) { console.log(`= ${rel} 无变化`); return }
  if (CHECK) { console.error(`✗ ${rel} 与源文件不同步，请重跑 node scripts/gen-fileshare-assets.mjs`); process.exitCode = 1; return }
  writeFileSync(abs, text, 'utf8')
  console.log(`✓ ${rel}`)
}

writeIfChanged(TOKENS_OUT, TOKENS)
writeIfChanged(VALUES_OUT, VALUES_RS)
writeIfChanged(ICONS_OUT, ICONS_RS)
if (process.exitCode) console.error('--check：生成物过期')
else console.log(`令牌 ${TOKENS.split('\n').filter((l) => l.trim().startsWith('--')).length} 槽 / 图标 ${WHITELIST.length} 枚 / 词表 ${Object.values(VOCAB).map((v) => v.length).join('×')}`)
