# Tao Launcher 实现状态

- 更新：2026-12-18
- 当前版本为 0.4.7。macOS 安装包使用临时签名，尚未进行 Apple 公证。
- 编译：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、前端 `pnpm --filter @tao/desktop build` 通过

---

## 1. 已完成

### 工程与基建

- [x] monorepo：`apps/desktop` + `crates/*` + `packages/*` + `plugins/*`
- [x] Tauri v2 + Vue 3 + TypeScript + Vite + pnpm
- [x] workspace Cargo / pnpm / rust-toolchain
- [x] CI 检查 Rust 格式、Clippy、工作区测试、SDK 与示例文件一致性、桌面端交互逻辑测试及生产构建
- [x] 推送到 `master` 后通过 CI，自动公开发布通用 DMG 和同一提交的源码 ZIP。
- [x] Tao Launcher 应用图标（824 网格）与菜单栏 template 图标
- [x] 开发者可在本地 `.cargo/config.toml` 中配置 Cargo 镜像，仓库不指定镜像。

### macOS 宿主

- [x] 无 Dock（`LSUIElement` + ActivationPolicy::Accessory）
- [x] `⌥Space` 全局热键；`⌥⇧V` 打开剪贴板历史
- [x] 预热隐藏窗口；`TAO_DEV_SHOW=1` 调试直达
- [x] NSPanel 非激活面板（`tauri-nspanel` 2.1.1）
  - nonactivatingPanel、canBecomeKey、Status level
  - canJoinAllSpaces + fullScreenAuxiliary
  - hidesOnDeactivate(false)
  - 原生 `NSVisualEffectView`（Popover 材质，Active 状态）+ 16px 圆角裁剪 + 系统阴影
  - 跟随系统外观自动切换深浅色 Apple 中性灰毛玻璃主题
  - 面板高度锁定顶部上沿动态伸缩（空闲时按设置展示 2 至 4 行图标，搜索和插件页按需展开）
- [x] 每块屏幕独立记忆面板位置：无记录时活动屏幕顶部居中（16% 屏高），拖动后本次运行内保持
- [x] 面板显示前记录前台应用。取消时恢复焦点，成功启动应用或打开目录后由目标应用保持焦点。
- [x] 点击外部与失焦自动收起（活跃面板期间启用 AppKit 全局鼠标按下监听，无需辅助功能权限，收起时不抢回焦点；设置支持开关，`TAO_DEV_KEEP_OPEN=1` 可临时钉住调试）
- [x] 菜单栏：打开 Tao Launcher / 剪贴板历史 / 插件商店 / 设置… / 重新索引应用 / 退出
- [x] 面板内嵌设置页（`⌘,` / 菜单栏「设置…」 / `> 设置`）：自定义全局唤起与剪贴板热键（含冲突检测与回滚）、外观深浅色（跟随系统/深色/浅色，同步插件）、智能推断插件开关、点击外部自动隐藏开关、macOS LaunchAgent 开机自启、默认展示行数（2/3/4 行）、剪贴板暂停/保留期/条数上限/清空、远端插件仓库源、辅助功能权限实时检测与系统设置深链、索引统计与热度重置
- [x] 单实例：第二次启动唤起已有面板

### 搜索与执行

- [x] 应用索引：常见目录 + 外置卷 `Applications` + Launch Services 数据库 + Spotlight 应用索引
- [x] 先初始化菜单栏、面板和快捷键，再在后台从 SQLite 恢复应用索引并扫描本机应用。之后每 20 分钟重新扫描一次。
- [x] 扫描 `/System/Library/CoreServices/Applications` 中的钥匙串访问等工具，单独保留 Finder，隐藏 Dock、SystemUIServer 等后台组件
- [x] 隐藏 `/System/Library`、`/Library`（除 Applications）、`/usr`、`/private` 和 `~/Library` 中的系统内部 App
- [x] 过滤 `.app` 内部 helper / framework / XPC 子 App
- [x] Info.plist 缺失时以 `.app` 文件名兜底（如 `/Applications/微信读书.app` 为 alias/无 Contents）
- [x] 中文文件名优先；读取 `zh-Hans.lproj/InfoPlist.strings` 本地化名称
- [x] 英文名 / 显示名 / bundle 名作为别名，支持中英文混合搜索
- [x] bundle id / 真实路径去重、拼音全拼/首字母
- [x] 只为应用网格中缺少图标的条目生成 96 × 96 像素 PNG。每批最多 4 个，AppKit 在主线程绘制，后台写入 SQLite。应用移动或升级后重新生成。
- [x] 顶部应用区采用 8 列大图标宫格（44px 原生 Squircle；默认无搜索态扩展至 4 行 32 项常用应用填满面板，混合搜索态置顶 2 行 16 项匹配应用）
- [x] 下方文件/插件/命令/剪贴板按行分组展示，支持跨区二维/一维键盘导航与命中高亮；非选中行隐藏动作键帽降噪
- [x] 文件结果用后缀徽标（`md` / `json` / `png` 等）替代通用文件图标
- [x] 统一搜索结果（应用 / 命令 / 文件 / 剪贴板 / 插件）
- [x] 模糊/前缀/拼音排序 + frecency + 最近使用
- [x] 本地搜索先显示，随后合并 `mdfind` 文件结果（250ms 超时）。每个文件名只计算一次匹配等级，优先展示精确匹配和前缀匹配，只为前 24 项生成目录信息。新输入和关闭面板会使旧结果失效，已手动选择的条目按 ID 保持选中。
- [x] 快速回车会立即发起等待中的搜索。已有可见结果时，回车执行当前选中项。
- [x] 后台更新索引或插件列表时，按 ID 保留手动选中项。等待结果期间按下的回车只执行一次。
- [x] 文件结果过滤系统内部路径（`~/Library`、隐藏目录、`node_modules`、`.app`/照片图库等包内部）
- [x] 保留 iCloud Drive 与 `~/Library/CloudStorage` 用户文件，分别显示为 `iCloud Drive/…`、`CloudStorage/…`
- [x] 文件路径用 `~/…` 缩写显示，不暴露完整用户目录
- [x] `>` / `＞` 命令前缀；`⌘/` 切换 Scope
- [x] 内置命令：设置、插件商店、重新索引应用、重载插件、打开插件目录、退出 Tao Launcher
- [x] 应用启动、在访达中定位文件或进入文件夹、面板收起
- [x] SQLite（WAL）持久化：
  - `app_usage` 记录使用次数和最近使用时间。数据库写入成功后才更新内存中的热度，统计失败会记录错误，已启动的应用仍按成功处理。
  - `clipboard_items` 剪贴板文本历史，新增 `copy_seq` 记录复制顺序。旧条目的初始值为 0，按 ID 降序保留原有顺序。
  - `plugin_storage` 插件 storage
- [x] 数据库文件权限 0600

### 剪贴板

- [x] NSPasteboard changeCount 轮询（350ms）
- [x] 过滤 concealed / transient / auto-generated 类型
- [x] 相同文本再次复制时保留条目 ID 并移到最前。同一秒内重复复制首条内容时跳过无效写入。默认保留 30 天、最多 500 条，可配置保留期与上限。数据库和内存使用同一过期规则，搜索和粘贴会过滤过期项，后台每分钟检查一次。
- [x] 暂停记录时只读取变更计数。恢复记录和清空历史时重置计数基准，忽略之前尚未保存的内容。离开搜索页时移除剪贴板结果。
- [x] 剪贴板历史搜索在后台读取快照，匹配文本时释放历史记录锁。
- [x] 按 `↵` 后先复制，再隐藏面板，最多等待 350 ms 让原应用回到前台。仅在目标进程位于前台、辅助功能已授权、安全输入关闭且剪贴板内容未变时发送 `⌘V`。等待期间若有新的复制操作，保留最新内容。
- [ ] 图片/文件剪贴板项
- [x] 暂停/清空/保留期与条数上限设置 UI
- [ ] 粘贴失败提示（独立 HUD 尚未实现）

### 插件（Tao v1 原生插件底座）

- [x] `plugin.json` v1 清单加载（`manifestVersion`/`apiVersion`/`icon`/`permissions`/`networkAllow`/`ui.height`/`devUrl`）与路径安全校验
- [x] 发布版默认加载包内插件和用户目录 `~/Library/Application Support/app.tao.desktop/plugins/`，同 ID 时用户版本优先。仅调试版自动扫描源码示例。插件重载按顺序执行，扫描期间仍可搜索。
- [x] `taoplugin://localhost/<id>/<path>` 自定义协议加载多文件插件（ES Modules / CSS / SVG / PNG / WOFF2），强制目录边界、20MB 资源上限与 HTML CSP
- [x] 官方零依赖 SDK `@tao/plugin-sdk`（TypeScript 类型、自动握手、超时与主题同步）及共享毛玻璃样式 `@tao/plugin-sdk/theme.css`
- [x] `plugin_bridge` 统一能力与声明式权限校验（方案 B）：
  - `storage.get` / `set` / `remove` / `keys`（单插件 5MB 总配额）
  - `clipboard.readText`（过滤隐私剪贴板类型）/ `writeText`
  - `system.openExternal`（仅限 `http/https`）
  - `http.fetch`（Rust 侧异步代理，绕过 CORS，校验 `network` 权限与 `networkAllow` 域名/通配符白名单、最多跟随 3 次重定向并逐次校验，整个请求含读取响应共用 10s 超时，响应上限 5MB）
  - `ui.setHeight` / `ui.toast` / `ui.close`
- [x] 插件结果支持拼音模糊匹配、自定义插件图标与独立「插件」分组展示
- [x] 智能插件意图推断：支持 `plugin.json` 声明 `matches`（`math` / `json` / `cidr` / `ip` / `timestamp` / `url` / `color` / `jwt` / `base64` / `english` / `chinese` / `text` / `regex`）与存量插件关键词兜底推断；App 始终最高优先级，无 App 时推荐插件自动置顶并向 `tao.ready()` 透传 `initialQuery` 与 `matchType`（设置可开关，默认开启）。关键词和显式强规则同时命中时合并为一条，保留输入。
- [x] 插件 UI 壳 5 秒握手超时熔断（支持一键重新加载或返回搜索）与页内毛玻璃 Toast
- [x] 多文件示例插件 `plugins/examples/json-format`（双栏编辑、粘贴剪贴板、复制结果、草稿持久化）。格式化和压缩保留原始数字精度、转义和键顺序。缩进需生成超过 8 MiB 空格时，停止预览并提示改用单行压缩。
- [x] 内置多市场实时行情插件 `plugins/examples/stock-monitor`（A股 / 港股 / 美股 / 加密货币中英文与代码检索、自选实时监控、分时/K 线走势）。所选时段缺少历史数据时显示“暂无走势”。
- [x] 返回按钮 / 插件 Esc → 返回搜索；面板隐藏时自动注销激活插件会话
- [x] 远端插件商店（`> 插件商店` / `store` / 托盘入口）：拉取 `registry.json`（10 分钟缓存 + 可切换仓库源）、权限透明预览、`.tao` SHA-256 校验、防 ZIP 炸弹/路径穿越安全解压、原子安装/更新/卸载与热重载
- [x] 仓库不可用、插件下架或新版不兼容时仍可管理已安装插件。切换仓库会清除旧列表，安装和卸载按清单 ID 核对插件目录。
- [x] 安装和更新时核对商店预览中的版本、SHA-256、兼容要求、权限和网络域名。包内清单与预览不一致时保留已安装版本。
- [ ] Ed25519 签名校验
- [ ] 运行时权限首次授权弹窗与撤销管理 UI
- [ ] 进程插件

### 文档

- [x] 实现状态、插件系统规范、构建与发布手册

---

## 2. 未完成（按优先级）

### 发布必需

1. 插件启用与禁用 UI
2. 插件运行时权限首次授权与撤销
3. 完整的人工 QA 矩阵（IME、全屏、多屏、焦点、权限、粘贴）
4. Developer ID 签名、Apple 公证与自动更新
5. 发布级日志、诊断与崩溃处理

### 产品完整度

6. 剪贴板图片与文件
7. 主动取消正在运行的文件搜索，按批次展示文件结果
8. 可访问性审计与 VoiceOver 验证
9. 中英双语完整文案
10. 插件市场「万物」

---

## 3. 已知限制

- **本地测试包**使用 ad hoc 签名，未使用 Developer ID 签名，尚未完成 Apple 公证。
- **插件安全签名与图形化权限撤销尚未补齐**：现已支持远端插件商店一键拉取、SHA-256 校验、`.tao` 原子安装/更新/卸载与热重载，以及 `plugin.json` 声明式权限/域名白名单校验；Ed25519 验签与运行时权限撤销设置页待后续补齐。
- **剪贴板仅文本**：图片/文件项未实现；粘贴依赖辅助功能权限，未授权时静默降级为复制。
- **文件搜索** 通过 `mdfind -name` 检索 `$HOME`。文件结果独立于本地结果一次返回。过期结果会被丢弃，已启动的进程仍会运行至结束或 250ms 超时。
- **首次启动**时若没有缓存，面板可先接收输入，应用搜索会等待首轮后台扫描。图标加载完成前显示占位图。
- **完整应用清单依赖系统数据源**：Launch Services 使用私有 `_LSCopyAllApplicationURLs`（动态解析，失败不影响启动），Spotlight 关闭或排除目录时可能漏 App；文件系统常见目录扫描作为兜底。因此“所有应用”是覆盖系统已知/可见应用的实用保证，不是绝对保证。
- **缓存时效**取决于后台扫描进度。启动后短时间内可能看到上次退出后已移动或卸载的应用，打开前会检查路径。
- **内容过滤默认开启**：系统内部 App、`~/Library` 文件、隐藏目录、依赖目录和包内部文件不会出现在结果中；暂无「显示系统内容」开关。
- **无自动更新**：Tauri Updater 未接入。

---

## 4. 手动验证步骤

```bash
cd /path/to/tao-launcher
pnpm install
TAO_DEV_SHOW=1 pnpm dev
```

1. 面板应出现在屏幕顶部居中；Dock 中无 Tao Launcher。
2. 从搜索栏空白处或底栏拖动面板到屏幕三；Esc 关闭后再次唤起，面板应停留在拖动后的位置。
3. 输入 `saf` → 应出现 Safari；`wx` 应能匹配微信（如已安装）。
4. 输入 `微信读书` / `wxds` → 应出现 `/Applications/微信读书.app`；若该路径是 alias 或没有 `Contents/Info.plist`，仍应按文件名建立索引。
5. 输入一个不在 `/Applications` 的应用名（外置卷、Setapp、非标准目录）→ 应通过 Launch Services / Spotlight 找回。
6. 输入 `json` → 出现「JSON 格式化」插件；回车进入；格式化/压缩；Esc 返回。
7. 复制一段文本 → `⌥⇧V` 或托盘「剪贴板历史」；回车应尝试粘贴，失败时内容已复制。
8. 按 `Esc` 关闭面板，焦点应回到原应用。
9. 输入文件名（如 `implementation-status`），确认副标题显示 `~/…`。点击结果或按回车，访达应打开所在目录并选中对应文件，面板收起后访达保持在前台。选中文件夹时应直接进入该文件夹。
10. 搜索 `indexeddb` 等 Chrome 内部文件名 → 不应出现 `~/Library/Application Support/...` 内部结果；用户 `~/Downloads`、`~/Documents`、项目目录中的文件仍应出现。
11. 搜索 `钥匙串`、`Keychain` 或 `yaoshichuan` 应命中「钥匙串访问」。Finder、终端、系统设置仍可搜索。应用列表不应出现 Dock、SystemUIServer、loginwindow 等后台组件。
12. 后台刷新：用 `TAO_INDEX_REFRESH_SECS=10` 启动，安装/删除一个测试 App，等待 10 秒后应用清单和底部应用数应自动更新；再次打开面板会重新执行当前搜索，新应用应可见；刷新时不应阻塞面板。

---

## 5. 后续顺序建议

1. 用真实 IME/全屏/多屏跑一遍 M0 未验证项，修 NSPanel/IME。
2. 补齐插件启用、权限管理与错误提示。
3. 验证设置保存失败回滚、自启和剪贴板保留期。
4. 签名/公证/Updater + 全量 QA。
5. 市场与进程插件。
