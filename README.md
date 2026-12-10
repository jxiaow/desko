<div align="center">

# Desko · 案头

**把常用的东西，放回手边。**

小记、网址、文件、验证码，还有你的 Codex 工作记录。
一个 Windows 桌面工作台，收好每天用得到的零碎。

[认识 Desko](#一个窗口接住日常工作) · [开始使用](#开始使用) · [开发与构建](docs/development.md) · [反馈问题](https://github.com/jxiaow/desko/issues)

</div>

![Desko 小记工作台：记录灵感、计划与开发备忘](docs/images/notes-paper.png)

## 一个窗口，接住日常工作

刚想到的点子，散落在便签里；常用网址，埋在浏览器里；项目目录，每天都要重新找一遍。用 Codex 做完一轮工作，还想回头看看聊过什么、用了多少 Token。

Desko 把这些高频的小事放到一张「案头」上。打开它，记下一段话，取一个验证码，找到上次的会话，然后继续手头的工作。

- **只留下你需要的工具。** 各模块按需开启。可以从小记和收藏开始，再慢慢搭出自己的工作台。
- **本地优先。** 工作区数据保存在本机；WebDAV 备份和浏览器访问由你自行开启。
- **照顾长时间使用。** Fluent 2 风格的 Mica 窗框、内嵌工作区和实体卡片，搭配「纸」「墨」两套外观、多种强调色和可关闭的背景氛围。桌面端内置 HarmonyOS Sans SC 可变字体。
- **让电脑上的资料随手可用。** 开启 Web 访问后，手机和其他电脑也能通过浏览器使用支持的模块。

## 随手记，也能认真整理

小记适合记录一个念头，也装得下一份项目备忘。富文本、图片、代码块与待办放在一起；用标签整理、用置顶留住近期重点，做完的内容可以归档。

从网页粘贴内容时，可以选择只粘贴文本。需要保护的内容可以使用小记口令加密。桌面端支持把单条或多条小记导出为 Markdown、HTML、Word（.doc）或 PDF。

<details>
<summary>看看「墨」色外观</summary>

![Desko 暗色小记：柔和文字与墨色背景](docs/images/notes-ink.png)

</details>

## 给 Codex 工作留一份清楚的记录

多账号切换、历史会话、用量统计，集中在一个模块里。

- **账号**　授权登录或导入已有凭据，管理 OAuth 和 API Key 账号，查看配额并切换账号。桌面端可以把 OAuth 账号应用到 WSL，也可以通过额度挂件查看剩余额度。支持导出账号 JSON，单个账号的默认文件名带账号标识，多个账号默认导出为 `codex-accounts.json`。桌面端可选择保存位置，浏览器直接下载。导出文件可能含登录令牌和 API Key，请妥善保管。
- **会话**　按项目目录筛选，按标题或正文搜索，在列表中查看 Token 明细和会话文件。开启「设置 → Codex → 自动统计 WSL 会话」后，来自运行中 WSL 发行版的会话会标注 `WSL`。Windows 默认 Codex 目录中的会话可以按条或按目录移入回收站，也可以恢复。
- **用量**　查看今天、近 7 天、近 30 天或全部记录的 Token 用量、趋势与模型排行。可先选环境，再选该环境下的项目目录。展开模型可查看会话明细，也可以生成用量分享图。

![Codex 用量：总量、时段趋势与模型排行](docs/images/codex-usage.png)

<details>
<summary>看看会话列表</summary>

![Codex 会话：目录筛选、标题和正文搜索，以及 WSL 来源标记](docs/images/codex-sessions.png)

</details>

用量来自本机会话记录；界面中的金额为估算值，不是服务商账单。Codex 模块用于管理账号、会话和用量，不提供内置 AI 对话界面。

## 在 Desko 管理 Antigravity CLI

在「设置 → 模块」开启 Antigravity。可以通过 Google OAuth 添加账号，从 Windows 或 WSL 导入当前登录，或导入 Cockpit Tools 的账号 JSON。

使用 Desko 内的 Google 登录或刷新 OAuth 令牌时，请在启动 Desko 前设置用户环境变量 `DESKO_AGY_OAUTH_CLIENT_ID` 和 `DESKO_AGY_OAUTH_CLIENT_SECRET`。使用你管理的 Google 桌面 OAuth 客户端，刷新已有令牌时须使用签发该令牌的客户端。设置后重启 Desko。

- **账号**　行尾的「切换」用于 Windows，「更多操作 → 在 WSL 中使用」可选择发行版。切换前请退出目标环境里的 AGY 会话。支持重新登录、名称、备注、标签、搜索、批量刷新、JSON 导出和账号回收站。额度卡可展开查看各模型组配额。
- **会话**　浏览 Windows 和 WSL 的本地 AGY 会话，可按项目目录和来源筛选、搜索标题或正文、查看消息和 Token、导出 JSONL、复制会话 ID 或恢复命令。
- **用量**　统计今天、近 7 天、近 30 天和全部记录的净输入、缓存读取、输出和请求次数。可先选环境，再选该环境下的项目目录，查看趋势和模型排行，从模型定位到会话，以及生成用量分享图。用量统计来自本地 AGY 记录，账号配额由服务端返回。

额度优先通过 AGY 1.5.22 或更新版本的 `usage --json` 刷新。CLI 不可用时，Desko 会从宿主机查询 Google 的备用额度接口，并标明数据来源。WSL 适配使用发行版默认用户下的 Bash 和 Python 3。账号库随当前 Desko 档案加密保存，导出的 JSON 包含登录凭据。

认证和额度流程改编自 [Cockpit Tools v1.5.10](https://github.com/jlcodes99/cockpit-tools/tree/v1.5.10)，来源采用 CC BY-NC-SA 4.0。

### 桌面额度挂件

在「设置 → 桌面额度挂件」选择 Codex、Antigravity（AGY）或同时显示。双源模式在紧凑态显示两项额度，展开后分别显示配额窗口与今日 Token，点击对应卡片可打开账号页。挂件通过同一处设置管理皮肤、固定展开和桌面小动作。

## 常用工具，各就各位

| 模块 | 什么时候用得上 |
| --- | --- |
| **小记** | 随手记灵感，整理项目备忘、摘录和待办。 |
| **网址收藏** | 收藏常用站点，连同账号信息一起管理，用标签快速找回。 |
| **文件快捷** | 把常用文件和项目目录放到手边，一键打开文件、目录或终端。 |
| **验证码** | 查看与复制 TOTP 动态码和剩余时间，支持密钥、otpauth 链接和二维码图片导入。 |
| **局域网传输** | 扫码打开共享页面，在同一网络里互传文字和文件，按方向筛选或搜索传输记录。 |
| **内网穿透** | 通过 Cloudflare 隧道，为本机服务配置公网访问入口。 |
| **网络选路** | 按不同域名探测连接，选择合适的网卡出口，并应用所需的 hosts 与路由配置。 |
| **Codex** | 管理账号与配额，检索会话，查看用量和模型排行。 |
| **Antigravity** | 管理 Windows 和 WSL 的 AGY 账号、查询额度和切换登录。 |

![验证码：彩色服务头像、动态码和倒计时](docs/images/mfa.png)

网络选路涉及系统配置，应用时需要 Windows 管理员授权。内网穿透需要相应的 Cloudflare 配置。

## 从桌面，延伸到浏览器

在「设置 → Web 访问」启动服务后，用当前档案的桌面主密码登录浏览器工作区。需要用手机或另一台电脑访问时，开启「允许局域网设备访问」，在同一网络打开界面显示的地址。

浏览器支持小记、网址收藏、文件快捷、验证码、Codex、局域网传输和内网穿透。文件快捷可以浏览和下载电脑上已收藏的内容；添加本机路径、打开终端等操作仍在桌面完成。

Web 服务由桌面端运行，退出 Desko 后停止。局域网访问使用 HTTP，适合可信网络。具体能力和登录方式见 [Web 访问说明](docs/web-access.md)。

## 开始使用

Desko 面向 **Windows 10 / 11**，需要 WebView2 运行时。

可在 [Releases](https://github.com/jxiaow/desko/releases) 下载已发布的安装包，也可以从源码运行或自行构建安装包。

准备 Node.js（`^20.19.0 || ^22.12.0 || >=24.0.0`）、Rust 稳定版、MSVC 构建工具与 Windows SDK，然后在 Windows 终端执行：

```powershell
git clone https://github.com/jxiaow/desko.git
cd desko
npm ci
npm run tauri -- dev
```

`tauri dev` 会构建配套服务并启动桌面调试窗口。默认前端地址为 `http://127.0.0.1:1420`。如果端口已被其他项目占用，请释放端口后再启动。需要保留另一个项目时，可用 Tauri 配置覆盖同时修改 `build.devUrl`、启动 Vite 的端口和 `app.security.devCsp` 中的热更新地址。

首次打开时，按引导设置主密码，选择需要的模块，点击「进入工作台」。之后可以在设置里调整模块和外观。

自行生成 Windows 安装包：

```powershell
npm run build:installer
```

该命令会先递增补丁版本，再生成 Windows NSIS 安装包并复制到 `installer/`。维护者可用 `npm run release` 发起发布流程。详见 [开发与构建](docs/development.md) 和 [发布说明](docs/release.md)。

## 数据由你保管

Desko 使用本地档案保存工作区数据，支持主密码锁定和多档案。数据默认位于 `%APPDATA%\com.desko.app\profiles\<档案 id>\`。

在「设置 → 数据与备份」可以生成备份，也可以自行配置 WebDAV 备份。恢复备份需要备份密码；更换设备前，建议先导出并确认备份可用。

本地优先并不代表所有功能都离线：Codex 授权和配额查询、Cloudflare 隧道、网络探测、WebDAV 等功能需要相应的网络服务。

## 一起把案头整理得更好

遇到问题或有想法，欢迎提交 [Issue](https://github.com/jxiaow/desko/issues)。描述使用场景、复现步骤和预期效果，会更方便定位；分享截图或日志前，请隐去个人信息。

想参与开发，可以从 [开发文档](docs/development.md) 和 [设计记录](docs/design/) 开始。项目采用 Tauri 2、Rust、Vue 3 与 TypeScript。

本文截图来自实际前端界面，使用隔离的演示数据，不包含真实账号、密钥或个人会话。截图复现方式见 [截图说明](docs/images/README.md)。字体与图标的许可和致谢分别见 [字体说明](public/fonts/NOTICE.md)、[图标说明](public/icons/NOTICE.md)。
