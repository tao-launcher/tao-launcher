<p align="center">
  <img src="apps/desktop/src-tauri/icons/icon.png" alt="Tao Launcher 应用图标" width="128" height="128">
</p>

# Tao Launcher · 万物由此入

Tao Launcher 是面向 macOS 14+ 的原生键盘启动器。一个全局热键唤出唯一浮层入口，统一检索应用、插件、文件、命令与剪贴板历史；插件在同一个面板内运行，`Esc` 即返。

> 道生一，一生二，二生三，三生万物。
> 「道」是品牌的来处；产品只承诺一件事：**出现、完成、消失。**

---

## 核心特性

- **原生 macOS 浮层体验**
  - 无 Dock 图标（`LSUIElement` + `ActivationPolicy::Accessory`），仅常驻菜单栏。
  - 基于非激活 `NSPanel` 与原生 `NSVisualEffectView`（Popover 材质），自适应系统深浅色毛玻璃外观，支持跨所有桌面空间与全屏应用上方唤出。
  - **点击外部与失焦自动隐藏**：面板可见期间自动监听外部鼠标点击（无需辅助功能权限），点击桌面、菜单栏、Dock 或其他应用窗口时立即收起且不抢焦点；按 `Esc` 或再次按快捷键收起时自动恢复原应用焦点。
  - 多显示器独立记忆拖动位置，面板高度锁定上沿动态伸缩。
- **统一检索与智能排序**
  - **应用**：支持使用热度排序、8 列宫格展示（空搜索态支持配置 2 / 3 / 4 行，最多 32 个常用应用）、中文全拼/首字母模糊匹配及中英文双语别名映射。
  - **文件**：通过 macOS Spotlight（`mdfind`）检索。面板先显示本地结果，再补入文件，保留已手动选中的条目。点击或按回车会在访达中打开所在目录并选中文件，选中的是文件夹时直接进入该文件夹。
  - **命令**：输入 `>` 直达系统命令（设置、插件商店、重载插件、重新索引、打开插件目录、退出）。
  - **剪贴板历史**：自动过滤密码管理器等隐私/临时剪贴板条目；支持配置保留期限（7/30/90 天/永久）与条数上限（200/500/1000 条），辅助功能授权后回车直接粘贴至原应用，否则自动降级为复制。
- **智能插件推断**
  - App 始终保持最高优先级；在输入算式（如 `100*200`）、JSON（如 `{"a":1}`）、IP/CIDR 网段（如 `192.168.1.0/24`）、URL、颜色值、时间戳、JWT/Base64 或未命中 App 的英文单词时，自动从本地已安装插件中推断最相关的插件置顶，回车直接带入输入内容进入插件。
  - 支持插件在 `plugin.json` 中声明 `matches`（内置语义类型与自定义 `regex`），并对未声明 `matches` 的存量插件提供关键词兜底推断。
- **Tao v1 原生插件底座与远端商店**
  - `taoplugin://` 自定义协议 + HTML CSP 沙箱加载多文件插件，提供零依赖 SDK [`@tao/plugin-sdk`](packages/plugin-sdk) 与共享毛玻璃样式 `theme.css`。
  - 声明式权限代理：`storage`、`clipboard.read/write`、`openExternal`、`ui.setHeight/toast/close` 及 Rust 侧代理的 `http.fetch`（强制 HTTPS 与 `networkAllow` 域名/通配符白名单）。
  - 内置远端插件商店（默认源 [`tao-launcher/tao-plugins`](https://github.com/tao-launcher/tao-plugins)，支持自定义仓库源或 GitHub 仓库地址），支持 SHA-256 校验、防路径穿越安全解压与一键安装/更新/卸载及热重载。仓库不可用时仍可打开本地插件、卸载用户安装的插件。
- **面板内嵌设置**
  - 支持全局热键录制（含冲突检测与自动回滚）、深浅色主题覆盖（同步作用于所有插件）、应用图标三档切换（默认纯黑极夜，支持纯黑极夜 / 羊脂暖白 / 跟随外观主题运行时无损切换）、默认应用行数、智能推断插件开关、点击外部自动隐藏开关、macOS LaunchAgent 开机自启、剪贴板管理、仓库源设置、辅助功能权限检测与使用热度重置。

---

## 常用快捷键

| 快捷键 | 作用 |
|---|---|
| `⌥ Space` | 唤起 / 隐藏 Tao Launcher 主面板（可在设置中自定义） |
| `⌥ ⇧ V` | 直接打开剪贴板历史范围（可在设置中自定义） |
| `⌘ ,` | 打开设置 |
| `⌘ /` | 切换搜索范围（全部 / 应用 / 命令 / 文件 / 剪贴板 / 插件） |
| `>` | 输入命令前缀进入命令模式 |
| `↑ ↓ ← →` | 在应用宫格与下方列表之间移动选中项 |
| `↩` | 打开应用 / 在访达中定位文件 / 进入插件（智能推荐时自动带入输入）/ 粘贴剪贴板 / 执行命令 |
| `⎋` | 从插件/商店/设置返回搜索；清空搜索词；再次按下隐藏面板并恢复原焦点 |

---

## 快速开始

### 环境要求
- macOS 14 Sonoma 及以上
- Xcode Command Line Tools（`xcode-select --install`）
- Rust（由 [rust-toolchain.toml](rust-toolchain.toml) 指定）
- Node.js 22+ 与 pnpm 9+

### 本地开发与测试

在项目根目录运行 `pnpm dev` 即可启动桌面端，等同于 `pnpm --filter @tao/desktop tauri dev`。如需配置 Cargo 镜像，请使用本地的 `.cargo/config.toml`，该文件已从版本控制中排除。

```bash
# 安装工作区依赖（包含 @tao/desktop 与 @tao/plugin-sdk）
pnpm install

# 启动开发模式（默认隐藏，按 ⌥Space 或点击菜单栏图标唤起）
pnpm dev

# 启动时直接展开面板（仍保留点击外部自动隐藏）
TAO_DEV_SHOW=1 pnpm dev

# 调试 DevTools 时临时禁用失焦/外部点击自动隐藏
TAO_DEV_SHOW=1 TAO_DEV_KEEP_OPEN=1 pnpm dev
```

常用质量检查命令：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --filter @tao/plugin-sdk build
pnpm --filter @tao/plugin-sdk check:example
pnpm --filter @tao/desktop test
pnpm --filter @tao/desktop build
```

JSON 格式化示例自带 SDK 与主题文件，便于独立加载。修改 SDK 或主题后，运行 `pnpm --filter @tao/plugin-sdk sync:example` 同步这两个文件。CI 会检查它们与构建产物是否一致。

> 可选环境变量：`TAO_PLUGIN_DIR=/path/to/plugins` 可覆盖默认插件扫描目录；`TAO_INDEX_REFRESH_SECS` 可调整应用后台重扫周期。

---

## 打包为 macOS DMG 安装

### 1. 本地打包（Apple Silicon / 本机架构）

```bash
pnpm install
pnpm build
```

打包完成后产物位于：
- 安装镜像：`target/release/bundle/dmg/Tao Launcher_<version>_aarch64.dmg`
- 应用本体：`target/release/bundle/macos/Tao Launcher.app`

### 2. 本地打包 Universal 通用包（Apple Silicon + Intel）

```bash
rustup target add x86_64-apple-darwin
pnpm --filter @tao/plugin-sdk build
pnpm --filter @tao/desktop tauri build --target universal-apple-darwin
```

产物位于 `target/universal-apple-darwin/release/bundle/dmg/Tao Launcher_<version>_universal.dmg`。

### 3. 安装与签名说明
- 打开 `.dmg`，将 `Tao Launcher.app` 拖入「应用程序（`/Applications`）」。
- **未签名版本分发到其他 Mac**：若首次打开被 macOS Gatekeeper 拦截，在目标机器执行一次：
  ```bash
  xattr -cr "/Applications/Tao Launcher.app"
  ```

### 4. GitHub 自动发布

推送到 `master` 后，[发布工作流](.github/workflows/release.yml) 会先运行测试。检查通过后，从同一提交生成两个附件并公开发布到 [Releases](https://github.com/tao-launcher/tao-launcher/releases)。

- `Tao Launcher_<版本>_universal.dmg` 支持 Apple Silicon 和 Intel，使用临时签名，未经 Apple 公证。
- `TaoLauncher_<版本>_source.zip` 包含该提交跟踪的源码、文档和构建配置。

同一版本再次推送新提交时，发布标签会附加短提交号，已有版本保留。版本标签推送和重复运行的行为见[构建与发布手册](docs/build-and-release.md#6-github-actions)。

---

## 插件开发简述

每个原生插件是一个包含 `plugin.json` 与 HTML 入口的独立目录（参考内置示例 [plugins/examples/json-format](plugins/examples/json-format)、[plugins/examples/stock-monitor](plugins/examples/stock-monitor) 与远端插件仓库 [`tao-launcher/tao-plugins`](https://github.com/tao-launcher/tao-plugins)）：

```json
{
  "manifestVersion": 1,
  "apiVersion": 1,
  "id": "com.example.my-plugin",
  "name": "示例插件",
  "version": "1.0.0",
  "entry": "index.html",
  "icon": "icon.svg",
  "keywords": ["demo", "示例"],
  "matches": [
    { "type": "math", "label": "计算表达式" },
    { "type": "regex", "pattern": "^TASK-\\d+$", "label": "打开工单" }
  ],
  "permissions": ["storage", "clipboard.read", "clipboard.write"],
  "networkAllow": [],
  "ui": { "height": 520 }
}
```

在插件脚本中通过 `@tao/plugin-sdk` 接入宿主能力与智能推断透传的输入：

```js
import { tao } from "./sdk.js";

const ctx = await tao.ready();
if (ctx.initialQuery) {
  // ctx.matchType 如 "math" / "json" / "cidr" / "english" / "regex"
  handleInput(ctx.initialQuery, ctx.matchType);
}
```

完整协议与权限规范见 [docs/plugin-system.md](docs/plugin-system.md)。

---

## 技术栈与仓库结构

- **宿主壳**：Tauri v2（系统 WKWebView，不打包 Chromium）+ `tauri-nspanel`
- **后端核心**：Rust（Edition 2024）、Tokio、SQLite（`rusqlite`）、`objc2-app-kit`
- **前端界面**：Vue 3 + TypeScript + Vite
- **包管理**：pnpm workspace + Cargo workspace

```text
tao-launcher/
├── apps/
│   └── desktop/                  # Tauri v2 桌面端（Vue 3 前端 + src-tauri 宿主）
│       ├── src/                  # 主搜索面板、插件容器、插件商店、设置界面
│       └── src-tauri/            # crate: tao-desktop（二进制名 tao）
├── crates/
│   ├── tao-core/                 # 领域模型、搜索范围与公共工具
│   ├── tao-search/               # 应用扫描、热度排序、拼音/双语模糊匹配、Spotlight 文件检索
│   ├── tao-platform/             # macOS 集成：外部点击监听、焦点恢复、应用图标切换、剪贴板、辅助功能、开机自启
│   └── tao-plugin-host/          # 插件清单校验、协议资源解析、意图推断引擎、权限与域名白名单
├── packages/
│   └── plugin-sdk/               # @tao/plugin-sdk 官方零依赖 SDK 与毛玻璃主题样式
├── plugins/
│   └── examples/
│       ├── json-format/          # 内置多文件示例插件（JSON 格式化）
│       └── stock-monitor/        # 内置示例插件（股票与加密行情监控）
├── docs/                         # 实现状态、插件系统规范与构建发布文档
├── .github/workflows/            # CI 检查与 DMG、源码 ZIP 自动发布
├── Cargo.toml
├── pnpm-workspace.yaml
└── rust-toolchain.toml
```

> 命名约定：应用 crate 命名为 `tao-desktop`、可执行文件为 `tao`，避免与 crates.io 上的 Tauri 窗口库 `tao` 重名。

---

## 项目文档

| 文档 | 内容 |
|---|---|
| [docs/implementation-status.md](docs/implementation-status.md) | 当前已实现能力、状态追踪与手动验收清单 |
| [docs/plugin-system.md](docs/plugin-system.md) | 插件清单、协议沙箱、权限模型与 SDK 通信协议 |
| [docs/build-and-release.md](docs/build-and-release.md) | 环境配置、签名、公证、DMG 打包与发布流程 |

---

## 许可证

本项目采用 [Apache License 2.0](LICENSE)。Copyright 2026 DongXiaojian。
