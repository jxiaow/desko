# Desko UI 样式与设计规范（终稿 · 与原型 100% 同步）

配套文件：
- 高保真原型：[desko-redesign-prototype.html](desko-redesign-prototype.html)
- 功能覆盖与交接表：[coverage-matrix.md](coverage-matrix.md)
- 现有功能基线：[ui-control-inventory.md](../ui-control-inventory.md)

---

## 1. 视觉体系与 Design Tokens

整站采用 **曜石深色（Dark Obsidian）** 与 **瓷白浅色（Light Porcelain）** 双主题，通过 `html[data-theme="dark" | "light"]` 切换；彻底移除 `.aura-layer` / `AmbientBackground` 与「背景氛围」开关。

### 1.1 颜色与表面 Token

| Token | 曜石深色（Dark） | 瓷白浅色（Light） | 用途 |
| --- | --- | --- | --- |
| `--shell-bg` | `linear-gradient(135deg, rgba(24,30,44,.92) 0%, rgba(12,13,18,.96) 100%)` | `linear-gradient(135deg, rgba(238,242,248,.94) 0%, rgba(244,245,248,.98) 100%)` | Mica L 形外壳（标题栏 + 侧栏） |
| `--stage-bg` | `#12141a` | `#ffffff` | 主工作台实色画布、弹窗主体背景 |
| `--surface` | `#171a22` | `#ffffff` | 卡片、列表容器 `.panel`、幽灵按钮底色 |
| `--surface-2` | `#1d212b` | `#f8f9fb` | 抬升态容器、分段激活项、浮层/菜单/批量栏 |
| `--input-bg` | `#0f1117` | `#ffffff` | 输入框、搜索框底色 |
| `--head-bg` | `rgba(0, 0, 0, 0.22)` | `#f8f9fb` | 表头 `.t-head`、列表分组头 `.note-list-grp` |
| `--seg-bg` | `rgba(0, 0, 0, 0.34)` | `#eef0f4` | 分段控制器 `.seg` 轨道底色 |
| `--chip-bg` | `rgba(255, 255, 255, 0.06)` | `#f0f2f6` | 胶囊 `.chip`、头像 `.avatar`、骨架屏 `.skel` |
| `--track-bg` | `rgba(255, 255, 255, 0.085)` | `rgba(15, 23, 42, 0.085)` | 进度条底轨 `.bar`、开关关闭态 `.switch` |
| `--hero-bg` | `linear-gradient(135deg, rgba(45,212,191,.09) 0%, #171a22 46%, #171a22 100%)` | `linear-gradient(180deg, #ffffff 0%, #f8fafc 100%)` | Codex Hero 实时仪表卡片底色 |
| `--border` | `rgba(255, 255, 255, 0.075)` | `rgba(15, 23, 42, 0.08)` | 1px 常规分割线与边框 |
| `--border-hi` | `rgba(255, 255, 255, 0.14)` | `rgba(15, 23, 42, 0.15)` | 悬浮边框、弹窗/浮层外框、滚动条滑块 |
| `--rim` | `inset 0 1px 0 rgba(255, 255, 255, 0.075)` | `0 1px 2px rgba(15, 23, 42, 0.04)` | 深色顶部 1px 柔高光 / 浅色极轻投影 |
| `--text-1` | `#f4f6fb` | `#101318` | 主文字、标题、强调数值 |
| `--text-2` | `#949db2` | `#586174` | 次级文字、标签、图标默认色 |
| `--text-3` | `#5d667a` | `#8c95a6` | 弱提示、表头、时间戳、占位符 |
| `--accent` | `#2dd4bf`（支持 12 色单选） | `#059669`（支持 12 色单选） | 主强调色：状态点、进度条、激活指示 |
| `--accent-soft` | `rgba(45, 212, 191, 0.13)` | `rgba(5, 150, 105, 0.10)` | 强调浅底（激活胶囊、选中选项） |
| `--accent-border` | `rgba(45, 212, 191, 0.26)` | `rgba(5, 150, 105, 0.25)` | Hero 边框、拖拽区虚线框 |
| `--btn-primary-bg` / `text` | `#2dd4bf` / `#051412` | `#14161b` / `#ffffff` | 浅色主按钮用深墨黑防发脏 |
| `--ok` / `--warn` / `--danger` | `#2dd4bf` / `#fbbf24` / `#fb7185` | `#059669` / `#d97706` / `#e11d48` | 正常 / 预警 / 危险语义色 |
| `--danger-bg` | `rgba(251, 113, 133, 0.14)` | `rgba(225, 29, 72, 0.10)` | 柔和危险按钮底色 `.btn-danger-soft` |
| `--hover-bg` | `rgba(255, 255, 255, 0.04)` | `#f6f8fa` | 列表行、菜单项、导航项悬浮底色 |
| `--selected-bg` | `rgba(45, 212, 191, 0.09)` | `#eef7f4` | 列表行选中底色 `.t-row.selected` |
| `--nav-active` | `rgba(255, 255, 255, 0.085)` | `#ffffff` | 侧栏当前项底色 |
| `--nav-active-shadow` | `inset 0 1px 0 rgba(255, 255, 255, 0.09)` | `0 1px 3px rgba(15,23,42,.08), 0 0 0 1px rgba(15,23,42,.04)` | 侧栏当前项微光/描边 |

### 1.2 窗口材质与降级体系（参照墨序规范）

窗口材质在「设置 → 外观」中切换，即时生效并持久保存，提供三档：

1. **跟随系统（默认）**：
   - Windows 11 优先使用系统原生 **Mica**（深/浅色随主题同步，窗口失焦时保留材质底色）。
   - Mica 不可用时降级为**淡化的低分辨率壁纸**；壁纸也不可用时自动回退到**纸感微噪点**。
2. **纸感微噪点**：
   - 使用柔和渐变叠加 `4%` 浓度的细纸纹（SVG `fractalNoise`）；桌面视口的 Web 浏览器远程端默认使用此材质。
3. **纯色分层**：
   - 浅色外壳 `#ebebea`、深色外壳 `#141515`，无模糊与纹理开销。

- **通用约束**：主工作台 `.stage` 在三种材质下均保持不透明实底 `--stage-bg`（深 `#12141a` / 浅 `#ffffff`）；系统强制色彩模式（`forced-colors: active`）使用系统 `Canvas` 并关闭原生材质与纸纹。

---

## 2. 字体、排版、图标与滚动条

- **字体族**：
  - `--font-ui`：`"Segoe UI Variable", "Segoe UI", "HarmonyOS Sans SC", -apple-system, BlinkMacSystemFont, sans-serif`（内置 `public/fonts/harmonyos-sans-sc.woff2`，`font-weight: 100 900`）。
  - `--font-mono`：`"Cascadia Code", "JetBrains Mono", "SF Mono", Consolas, monospace`，所有等宽数值/时间/路径/百分比统一加 `font-variant-numeric: tabular-nums`。
- **字阶规范**：
  - 全局基准：**`13px`**（整数像素，避免 Windows ClearType 半像素发糊），`line-height: 1.5`。
  - 工作台标题 `.stage-title`：`13.5px` / `600`（移动端 `17px` / `700`）。
  - 弹窗标题 `.modal-head`：`14px` / `600`。
  - 卡片/详情主标题：`16px` / `600`，`letter-spacing: -0.02em`。
  - 控件与正文次级：`12px ~ 12.5px`；表头/胶囊/时间戳/徽章：`10.5px ~ 11.5px`。
  - 数据大字读数：Codex 5H 主读数 `26px` / `700`；验证码分组码 `26px` 等宽；锁屏大时钟 `64px` 等宽。
- **线性图标**：默认 `16×16px`（`stroke-width: 1.75`），小号 `.ico-sm` 为 `14×14px`（`stroke-width: 1.85`），统一 `stroke: currentColor; stroke-linecap: round; stroke-linejoin: round; shape-rendering: geometricPrecision`（避免 `24×24` 缩放到奇数尺寸导致亚像素发虚）。
- **滚动条**：全局 `7px` 细圆角自适应滑块（`background: var(--border-hi)`，`border: 2px solid transparent; background-clip: content-box`），滚动容器统一加 `scrollbar-gutter: stable` 防抖动。

---

## 3. 窗口骨架与响应式断点

### 3.1 Windows 11 Mica L 形壳体
- **外壳容器（`.app-win`）**：`background: var(--shell-bg)` + `backdrop-filter: blur(24px) saturate(140%)`，圆角 `10px`。
- **顶部标题栏（`.titlebar`）**：高 `38px`，纯粹拖拽区，**子页签不放入标题栏**；左品牌按钮（`18×18px` 渐变方标 + `Desko`），右窗口控制按钮（每格 `46px` 宽，关闭悬停 `#c42b1c`）。锁屏/初始化态改为 `position: absolute` 透明悬浮，无底线割裂。
- **左侧导航栏（`.sidebar`）**：宽 `204px`，内边距 `4px 10px 10px`；分组标题 `10.5px / 600`；导航项 `.sb-item` 高 `30px`、圆角 `7px`、图标与文字间距 `9px`，激活态使用 `--nav-active` + `--nav-active-shadow`、图标着色 `--accent`，并在左侧叠加 Windows 11 原生风格 `3px × 14px` 主题色圆角短指示条。
- **键盘焦点环**：全局交互控件统一提供 `:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }`（输入框沿用 `border-color: var(--accent)`）。
- **主工作台（`.stage`）**：`background: var(--stage-bg)`，**仅左上角 `10px` 圆角**（`border-radius: 10px 0 0 0`），右/底齐边，顶边与左边各 `1px solid var(--border)`。
- **工作台工具栏（`.stage-bar`）**：`min-height: 44px`，`padding: 6px 18px`，底边框 `1px solid var(--border)`。
- **主滚动区（`.scroll-body`）**：`padding: 16px 18px 28px`，纵向 `gap: 14px`，直接子项 `flex-shrink: 0`。

### 3.2 关键断点
- **默认窗 `1040×670` / 宽屏 `1360×820`**：侧栏 `204px`，双栏 Master-Detail（`280px 1fr` 或 `310px 1fr`）完整展开。
- **最小窗 `800×600`**：侧栏折叠为 `56px` 图标轨（隐藏文字、计数与分组名）；双栏 `.split` 左栏自动收窄至 `220px`；Codex Hero 折为单列；会话容器 `<720px` 时详情折至列表上方。
- **Web 触屏 `≤760px`（如 `390×844`）**：
  - 隐藏侧栏与列表态桌面 `.titlebar`，页面顶部展示 `17px` 大标题；底部固定 **`54px` 原生 TabBar**（`笔记` / `收藏` / `Codex` / `更多`，点「更多」呼出模块抽屉，隐藏仅桌面可用的「网络选路」，底部为「退出浏览器访问」）。
  - **列表 ↔ 全屏二级详情钻取**：进入二级详情页隐藏底部 TabBar 与 `.stage-bar`，顶部显示 `48px` 原生二级导航栏（左主题色无框 `‹ 返回` + 中间标题 + 右侧唯一主动作），隐藏下方重复桌面按钮组。
  - 所有 `.btn` / `.seg button` / `.chip` 强制 `white-space: nowrap; flex-shrink: 0;`；`.btn` 升至 `32px` 高、圆角 `8px`；`.search-wrap` 升至 `32px` 高；KPI 网格折为 `2×2`；表单两列转单列；弹窗全屏化（无圆角无外边距），设置弹窗改为顶部 5 页签横向滑动。

---

## 4. 基础组件样式规范

| 组件 | 选择器 | 关键尺寸与样式 |
| --- | --- | --- |
| 按钮 | `.btn` | 工具栏高 `26px`、左右 `10px`、圆角 `6px`、`11.5px / 500`；弹窗底栏高 `30px`、左右 `14px`、圆角 `7px`、`12px`；变体：`btn-primary` / `btn-ghost`（`--surface` + `1px --border`）/ `btn-danger` / `btn-danger-soft`；禁用 `opacity: 0.45` |
| 分段控制器 | `.seg` | 底色 `--seg-bg`，`1px solid var(--border)`，圆角 `7px`，内边距 `2px`；子项高 `22px`、左右 `10px`、圆角 `5px`，激活态 `--surface-2` + `--rim` |
| 搜索框 | `.search-wrap` | 高 `26px`、圆角 `6px`、`--input-bg` + `1px --border`，聚焦边框 `--accent`；输入框宽 `138px`（移动端自适应） |
| 文本输入框 | `.input` | 高 `30px`、左右 `10px`、圆角 `7px`、`12.5px`、`--input-bg` + `1px --border`，聚焦边框 `--accent` |
| 胶囊标签 | `.chip` | 高 `22px`、左右 `8px`、圆角 `5px`、`11px`、`--chip-bg`；激活态 `--accent-soft` + `--accent` |
| 状态圆点 | `.dot` | `7×7px` 圆形，搭配 `--ok` / `--warn` / `--danger` |
| 滑动开关 | `.switch` | `34×19px` 全圆角，底色 `--track-bg`；圆点 `13×13px`（偏移 `2px`）；开启态底色 `--accent`、圆点 `translateX(15px)` 且着色 `--btn-primary-text` |
| 列表面板 | `.panel` | `--surface` + `1px --border`，圆角 `10px`，`--rim`；表头 `.t-head` 高 `32px`、`--head-bg`、`11px --text-3`；数据行 `.t-row` `min-height: 46px`、上下 `7px` 左右 `16px`，悬浮 `--hover-bg`，选中 `--selected-bg` |
| 头像 / 徽章 | `.avatar` / `.brand-tile` | 头像 `30×30px` 圆角 `8px` 等宽 `11px`；品牌色块 `34×34px` 圆角 `9px` 白色 `12px / 700` + 内高光 |
| 进度条 | `.bar` / `.bar-fill` | 高 `5px`、全圆角、`--track-bg` 底轨、`--accent` 填充（`transition: width 0.25s ease`） |
| 批量浮底栏 | `.batch-dock` | 底部居中 `bottom: 14px`，`--surface-2` + `1px --border-hi`，圆角 `10px`，`padding: 7px 14px`，深投影 `0 14px 36px rgba(0,0,0,.42)` |
| 模态弹窗 | `.modal` | 三档宽度：确认框 `.sm` `380px` / 表单 `440px` / 设置 `.wide` `760×540`；`--stage-bg` + `1px --border-hi`，圆角 `12px`；头部 `48px`、主体 `padding: 18px 20px; gap: 14px`（直接子项 `flex-shrink: 0`）、底栏 `padding: 12px 20px 16px`；遮罩 `rgba(0,0,0,.56) + blur(6px)` |
| 下划线页签 | `.modal-tabs` | 横向 `gap: 18px`，单项高 `36px`、`12.5px`，底部 `2px` 指示线（激活态 `--accent` + `600`） |
| 浮层与菜单 | `.tag-popover` / `.ctx-menu` | 下拉浮层宽 `248px` 圆角 `10px` 内边距 `8px`；右键/`···` 菜单 `min-width: 176px` 圆角 `9px` 内边距 `5px`，按窗口边界限位并留 `8px` 安全边距 |
| 轻提示 / 微反馈 | `.toast` / 原地反馈 | 右下 `16px`，反色底 `--text-1` + `--stage-bg` 字，圆角 `8px`；高频复制操作按钮原地变 `--ok` `✓ 已复制`（`1.4s` 复原） |
| 状态态 | `.state-box` / `.skel` | 居中最大宽 `340px`；骨架条高 `14px` 圆角 `5px` `--chip-bg` 呼吸动画 `1.1s` |

---

## 5. 各模块专属视觉工艺与交互规范

1. **Codex**：
   - **账号**：
     - **顶部 Hero 实时仪表（`.hero-deck`）**：`--hero-bg` + `1px --accent-border`，圆角 `11px`，`padding: 16px 20px 13px`，分为上下两层：
       - **上层 `.hero-top`**（三列 `1.25fr 1fr 148px`，`gap: 20px`）：左列展示状态点（当前激活 / 预览 · WSL 使用中 / 需重新登录）、邮箱、套餐 Chip、备注与 `#标签`；中列双进度条（`5 小时额度` / `7 天额度`）标签同行展示各自重置时间与倒计时（含 `可重置 N 次` 若有）；右列展示 `26px` 5H 大字读数 + SVG 面积趋势线。
       - **底栏 `.hero-meta`**（`border-top: 1px solid var(--border)`）：横向排列结构化元信息——`Credits`（余额 / 总额度 / 不限额）、`工作区`（个人账户 / 组织 ID / API 供应商）、`登录`（Google / GitHub / Password / API Key）、`订阅`（`MM-DD 到期 · 剩 N 天`，临期 `--warn` / 已过期 `--danger`）、`上次使用` 与右对齐的 `额度更新`。
     - **桌面端紧凑 5 列列表**（克制降噪，完整档案点选后在顶部 Hero 查看）：列宽 `1.75fr 1fr 0.85fr 0.85fr 112px`，分别为 `账号`（头像 + 邮箱 + `当前`/`WSL`/`需重登` 徽章 + 副行仅显示备注）| `订阅 / 到期`（套餐 Chip + `MM-DD · 剩 N 天` / `已过期 N 天`）| `5H 额度`（百分比 + `HH:mm 重置` / `满额`）| `7D 额度`（百分比 + `MM-DD 重置`）| `操作`（重用/切换 + `···`），悬停 `title` 补全完整日期时间、倒计时与可重置次数。
     - **移动端专属紧凑卡片**：顶行账号（备注 + 状态）+ 5H 百分比，中行 `5H/7D` 重置摘要，底栏套餐 Chip + 到期剩余天数 + 操作按钮。
     - 附带真实 `···` 10 项操作菜单 + 批量浮底栏；添加账号弹窗采用顶部 `36px` 下划线 Tab 栏（浏览器登录 / 设备码 / API Key / 导入凭据）。
   - **会话**：主工具栏搜索框内嵌 `标题 / 正文` 范围胶囊；左栏 `310px` 顶部「目录：全部 ▾」下拉 Popover（选定目录后右侧出「清空此目录」）；右侧详情头部上下分层（标题独立占满，操作钮排在下方不挤压换行）+ 三色 Token 构成卡 + 元信息属性表。
   - **用量**：顶栏隐藏搜索框，仅留「重新统计」与「分享图片」；4 档时间窗口 + 4 指标卡 + 三色构成条 + 柱图 + 统一 5 列「按模型 / 每日明细」表（高度随内容自适应）；**点模型行采用页内钻取二级视图**（`← 返回用量概览 / 模型名` + 整屏关联会话，`Esc` 返回）；分享海报弹窗含微光海报卡、深/浅切换与估算金额开关。
   - **回收站**：`全部 / 账号 / 会话` 分段切换 + 独立清空按钮 + 账号/会话混合回收行。
   - **桌面额度挂件（HUD）**：灵动胶囊双形态（`132px` 紧凑药丸 ↔ `264px` 展开读数卡）+ 分部位骨骼微动效几何矢量宠物（兔子/企鹅/蜗牛：自动眨眼 + 独立耳朵/翅膀/触角微动 + 情绪随充沛/低额/锁定变化 + 点击随机动作）。
2. **笔记**：
   - 左栏顶部定高单行「标签：全部 ▾」可搜索下拉 Popover + 置顶/普通分组列表（`.note-list-grp`）+ 鼠标右键菜单。
   - 右侧画布区分 **未选中 / 选中预览 / 选中编辑 / 加密原地解锁** 4 种状态（加密笔记不弹模态框，直接在右侧空白画布安静呈现口令解锁行）；编辑态底部采用 `36px` 极简无框底栏（`.note-editor-bar`：撤销/重做/`/ 命令`向上弹出/插入媒体/`#标签`），图片和文件融入正文，底部不单独重复列附件条。
3. **网址收藏**：
   - 左栏顶部「分类：全部 ▾」下拉 Popover + 品牌色图标徽章（`.brand-tile`）列表；查看态右上角仅留「编辑 / `···`」，「打开 ↗」紧贴网址行。
   - **零弹窗原地新建/编辑**：点「+ 新增条目」或「编辑」时左侧顶部插入高亮「未命名新收藏（草稿）」行，右侧原地切换编辑表单，子路径内联增删，底部固定「取消 / 保存条目」栏。
4. **文件快捷**：目录 `DIR` 与文件扩展名徽章区分 + 右键/`···` 菜单 + 添加/编辑弹窗（剪贴板粘贴 / 选文件 / 选文件夹）。
5. **验证码**：实体安全令牌卡（`.mfa-token`：圆角 `11px`、`padding: 16px 18px 18px`、悬浮上移 `2px` + 品牌色点 + `26px` 等宽分组码 + 底部 `3px` 倒计时光条 `.mfa-progress` + 临近过期红框与红条 + 右上独立删除 + 点击整卡原地 `✓ 已复制`）+ 双页签添加弹窗。
6. **局域网传输 & 独立传输网页**：
   - 桌面端采用全尺寸自适应「文件传输助手」三段布局：顶部紧凑状态与筛选条（地址复制、点击展开扫码卡、停止、`全部/收到/发出`）+ 中间整屏传输记录流（整页支持拖拽上传 `.drop-zone`）+ 底部宽裕的多行输入卡片（`min-height: 68px`，`Ctrl+Enter` 发送，底栏整合「发送文件 / 投递目录 / 64 KB 计数 / 发送」）。
   - 独立传输网页含口令登录页、首页「传输记录 / 共享文件」双切及「上传到电脑」队列进度弹窗。
7. **内网穿透**：可视化网络链路（`.tunnel-flow` + `.node-pill` + `2px` 发光连线 `.link-wire`，已登记绿线 / 待应用琥珀线 `.warn`）+ 标准桌面弹窗（添加/公网设置、连接诊断、接入配置，不用 Web 遮罩抽屉）。
8. **网络选路**：顶部 `34px` 主探测框；**探测结论与已配置直连详情均改为原地内联展开**，仅保留涉及系统路由写入的「确认直连配置」高风险弹窗。
9. **锁屏 / 首次初始化 / 无模块首页 / 设置**：
   - 锁屏：无厚重方框，保留 `64px` 实时等宽大时钟、日期星期与轮播题词。
   - 首次初始化：两个密码框各自独立显隐按钮 + 不可找回提示条。
   - 无模块首页：8 张可真实勾选/取消勾选的模块卡（右上圆形 `✓`），0 项禁用「进入工作台」。
   - 设置弹窗：`760×540` **左右贯通无顶通栏结构**（左栏顶天立地，右栏顶部显示当前页签名 + `✕`，`.modal-body > * { flex-shrink: 0 }` 确保长页签顺畅滚动）；Codex 设置页内置挂件 3 皮肤与「充沛/低额/锁定」实时动态预览。

---

## 6. 弹窗焦点、Esc 与嵌套规则

- **危险确认框**（`380px`）：默认焦点在「取消」，Esc 关闭不执行，遮罩点击不提交，关闭后焦点回到触发按钮。
- **表单弹窗**（`440px`）：默认焦点在首个可编辑输入框；忙碌中禁用 Esc；支持栈式嵌套（如设置 → 修改主密码），Esc 仅关闭栈顶。
- **多步执行弹窗**（Codex 切号 / 备份恢复）：执行中锁定关闭与 Esc；部分失败停留在结果态提供重试；恢复成功后强制清内存并进入锁屏。
