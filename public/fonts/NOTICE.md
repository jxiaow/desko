# HarmonyOS Sans SC（内置静态子集）

- 文件：`harmonyos-sans-sc-regular.woff2`（0.91 MB，静态字重 400）、`harmonyos-sans-sc-medium.woff2`（0.91 MB，静态字重 500），各 8,234 字形
- 来源：华为开发者联盟官方静态字体包 `HarmonyOS_Sans_SC_Regular.ttf`、`HarmonyOS_Sans_SC_Medium.ttf`（`@fontpkg/harmony-os-sans-sc@1.0.3`）
- 处理：使用 HarfBuzz `subset-font` 按 GB2312 全集 + 常用中文标点裁剪为静态 WOFF2，保留 TrueType hinting，避免 Windows DirectWrite 下可变字体发虚问题。表外生僻字自动回退系统字体。
- 许可：HarmonyOS Sans 字体许可证（华为自定义许可，允许免费商用，含嵌入文档/应用分发）。
  官方条款与下载：https://developer.huawei.com/consumer/cn/design/resource/
  字体文件内嵌版权声明：`Copyright 2021-2024 Huawei Device Co., Ltd. All Rights Reserved.`

# Inter（内置拉丁文静态子集）

- 文件：`inter-400.woff2`、`inter-500.woff2`、`inter-600.woff2`（各约 24 KB，Latin 静态字重）
- 来源：`@fontsource/inter@5.1.1`（Rasmus Andersson / The Inter Project Authors）
- 许可：SIL Open Font License 1.1（允许免费商用与嵌入分发）
