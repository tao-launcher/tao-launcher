# Tao 技术架构设计

- 状态：v1 设计定稿
- 平台：macOS 14+，Apple Silicon 优先，Intel 尽力
- 关联：[插件系统规范](plugin-system.md) · [实现状态](implementation-status.md) · [开发与发布手册](build-and-release.md) · [测试与 QA](testing-and-qa.md)

---

## 1. 摘要

Tao 是一个单进程的 macOS 启动器：Rust 负责系统能力、检索、索引、存储与插件权限；Tauri v2 承载一个预热的系统 WebView；Vue 3 负责界面；Web 插件运行在面板内的沙箱 iframe 中。

v1 的核心不变量：

1. **一个入口**：只有一个搜索面板、一个输入框、一条执行回路。
2. **本地优先**：无账号、无默认遥测；应用、剪贴板、使用记录只存本地。
3. **权限显式**：辅助功能、完全磁盘访问、自动化按需请求；拒绝时降级，不静默模拟按键。
4. **插件在门内**：插件是面板内的房间，不是独立工作台；v1 不开放独立插件窗口。
5. **速度优先**：热键到首帧 p95 < 80ms；按键到结果更新 p95 < 33ms。

v1 非目标：Windows / Linux、账号与云同步、在线插件市场、文件预览、独立插件窗口、完整 uTools API 兼容、AI 功能。

---

## 2. 技术栈与版本策略

| 层 | 选型 | 说明 |
|---|---|---|
| 桌面壳 | Tauri v2（最新稳定版） | 系统 WebView；不打包 Chromium |
| 核心语言 | Rust stable，edition 2024 | M0 锁定 `rust-toolchain.toml` |
| 异步/并发 | Tokio + `tokio-util::CancellationToken` | 检索与 I/O；不阻塞主线程 |
| 前端 | Vue 3 + TypeScript + Vite + Pinia | Composition API；无 UI 框架 |
| 样式 | CSS variables + scoped CSS | 直接实现设计 token |
| 包管理 | pnpm | workspace + `pnpm-lock.yaml` |
| 存储 | SQLite（`rusqlite` bundled + `tokio-rusqlite`） | WAL；迁移用 `rusqlite_migration` |
| 搜索排序 | `nucleo-matcher` + `pinyin` | 模糊匹配、拼音首字母、frecency |
| 文件搜索 | macOS `mdfind` | 复用 Spotlight 索引；超时与取消 |
| 剪贴板 | `objc2-app-kit`（NSPasteboard）+ `arboard` 兜底 | 轮询 `changeCount`；过滤敏感类型 |
| 辅助功能 | `accessibility` crate 或 `objc2` + AX FFI | 选中文本、焦点目标、粘贴 |
| 全局热键 | `tauri-plugin-global-shortcut` | 冲突检测；备用组合 |
| 托盘 | Tauri TrayIcon（template image） | 无 Dock 图标 |
| 插件运行时 | iframe sandbox + 自定义协议 + MessageChannel | 权限在 Rust 侧强制 |
| 更新 | `tauri-plugin-updater` + 签名更新源 | macOS 签名/公证 |
| 日志 | `tracing` + `tracing-appender` | 滚动日志；敏感信息脱敏 |
| 前端测试 | Vitest + Vue Test Utils | 交互与状态单测 |
| Rust 测试 | `cargo test` + `insta` + `tempfile` | 排序快照、迁移、协议 |
| E2E | 手动 QA 矩阵 + Playwright（mock bridge） | macOS WebDriver 支持有限 |

版本策略：

- `Cargo.lock`、`pnpm-lock.yaml` 提交入库；M0 固定 Tauri、Rust、Node、pnpm 版本。
- Tauri 小版本升级必须走完整 QA；插件 API 与 IPC 契约独立版本化。
- 前端类型建议用 `tauri-specta` / `specta` 生成；如果与 Tauri 版本不兼容，退回手写 `src/lib/ipc.ts` + JSON Schema 合约测试。

---

## 3. 仓库结构

```
tao-launcher/
├── apps/
│   └── desktop/
│       ├── package.json            # @tao/desktop
│       ├── index.html
│       ├── vite.config.ts
│       ├── src/                    # Vue 3 + TS
│       │   ├── main.ts
│       │   ├── App.vue
│       │   ├── stores/             # Pinia
│       │   ├── components/         # 面板、结果行、设置、插件壳
│       │   ├── composables/        # IME、键盘、搜索流
│       │   ├── lib/ipc.ts          # Tauri 命令/事件封装
│       │   ├── i18n/
│       │   └── styles/tokens.css
│       └── src-tauri/
│           ├── Cargo.toml          # package: tao-desktop, bin: tao
│           ├── tauri.conf.json
│           ├── capabilities/
│           ├── icons/
│           ├── Info.plist          # LSUIElement 等（如需要）
│           └── src/
│               ├── main.rs
│               ├── commands/       # Tauri commands
│               ├── state.rs        # AppState / 状态机
│               └── events.rs
├── crates/
│   ├── tao-core/                   # 领域模型、错误、设置、时间/ID
│   ├── tao-search/                 # app index、ranker、frecency、拼音
│   ├── tao-platform/               # macOS 面板、剪贴板、AX、事件
│   └── tao-plugin-host/            # manifest、安装、权限、宿主
├── packages/
│   └── plugin-sdk/                 # @tao/plugin-sdk（TS，后续发布）
├── plugins/
│   └── examples/json-format/
├── docs/
├── pnpm-workspace.yaml
├── Cargo.toml                      # [workspace] members = apps/desktop/src-tauri, crates/*
├── rust-toolchain.toml
└── .github/workflows/
```

命名约束：

- 应用 crate：`tao-desktop`；二进制：`tao`。
- **不要把任何 crate 命名为 `tao`**：crates.io 上的 `tao` 是 Tauri 的窗口库，会造成依赖混淆。
- 内部 crate 统一 `tao-` 前缀；不发布到 crates.io 时不受名称占用影响。

---

## 4. 运行时架构

```
┌────────────────────────────── Tao.app ─────────────────────────────────┐
│  Rust 主进程（Tauri）                                                   │
│                                                                        │
│  ┌────────────┐  ┌────────────┐  ┌────────────┐  ┌──────────────────┐  │
│  │ AppService │  │ SearchSvc  │  │ ClipSvc    │  │ PluginHost       │  │
│  │ 状态机     │  │ 索引/排序  │  │ 监听/历史  │  │ manifest/权限    │  │
│  └─────┬──────┘  └─────┬──────┘  └─────┬──────┘  └────────┬─────────┘  │
│        │               │               │                  │            │
│  ┌─────▼───────────────▼───────────────▼──────────────────▼─────────┐  │
│  │ Tauri IPC：commands / Channel<SearchEvent> / events              │  │
│  └───────────────────────────────┬──────────────────────────────────┘  │
│                                  │                                     │
│  ┌───────────────────────────────▼──────────────────────────────────┐  │
│  │ WKWebView：Vue 应用（启动器、设置、插件壳）                       │  │
│  │   └─ sandboxed iframe：tao-plugin://<plugin-id>                  │  │
│  └──────────────────────────────────────────────────────────────────┘  │
│                                                                        │
│  P2：子进程插件 ⇄ newline-delimited JSON-RPC（stdio）                   │
└────────────────────────────────────────────────────────────────────────┘
```

### 4.1 进程与线程

- **AppKit 主线程**：窗口、菜单栏、NSApplication 事件、面板 show/hide、焦点恢复。
- **Tokio runtime**：命令处理、搜索协调、插件通信、更新检查。
- **Blocking pool / 专用线程**：应用扫描、图标生成、`mdfind` 子进程、AX 读取、剪贴板 NSPasteboard 轮询、SQLite 迁移。
- **数据库**：`tokio-rusqlite` 用一个专用线程持有写连接；WAL 允许读。未来需要更多读并发时增加只读连接。
- **插件进程**（P2）：每个进程插件一个子进程；stdin/stdout JSON-RPC；stderr 进日志。

原则：任何超过 5ms 的同步工作都不允许落在 AppKit 主线程。

### 4.2 启动顺序

1. 单实例检查（`single-instance` 插件）；重复启动则唤起已有实例。
2. 解析应用数据目录；打开 SQLite；执行迁移（失败则显示恢复对话框）。
3. 加载设置、最近查询、frecency 缓存。
4. 扫描应用清单（标准目录 + Launch Services + Spotlight），合并去重并应用 usage；当前首次在 setup 阶段同步完成，之后每 20 分钟后台重扫。
5. 创建隐藏的预热面板（不显示）；注册事件与命令。
6. 创建托盘（template image）与菜单。
7. 注册全局热键；失败则标记 `HOTKEY_CONFLICT`，首启/设置页引导重选。
8. 启动剪贴板监听（若启用）；启动插件恢复（不自动打开 UI）。
9. 标记 `Ready`；热键可唤起。文件索引继续后台进行，不阻塞。

### 4.3 退出顺序

注销热键 → 停止剪贴板轮询 → 关闭插件 iframe / 终止进程插件 → 取消进行中的搜索 → 关闭数据库（WAL checkpoint）→ 移除托盘 → 退出。异常退出后下次启动执行 SQLite 完整性检查。

---

## 5. 状态机与 IPC

### 5.1 状态定义

Rust 是窗口、插件、权限状态的唯一事实来源；前端 Pinia 维护 UI 镜像。状态与设计文档一致：

| 状态 | 输入焦点 | Esc | ⌥Space | 说明 |
|---|---|---|---|---|
| `Hidden` | 无 | — | 显示并聚焦 | 窗口存在但不可见（预热） |
| `Visible.Idle` | 输入框 | 关闭 | 关闭 | 空态、最近项 |
| `Searching` | 输入框 | 关闭（不清查询） | 关闭 | 查询进行中 |
| `Actions` | 面板 | 返回结果 | 关闭 | ⌘K 操作菜单 |
| `Running` | 面板/后台 | 回到面板，任务继续 | 回到面板 | 长任务/插件执行 |
| `Plugin.Active` | 插件 iframe | 返回搜索并保留查询 | 关闭（先返回再关闭） | 面板内插件 |
| `Plugin.Permission` | 系统/宿主弹窗 | 由弹窗处理 | 不响应 | 首次权限询问 |

其他约束：

- `⌘⌫` 清空查询；Esc 不清空。
- 输入法组合期间：Esc 只取消候选，Enter 只提交候选；不触发搜索、重排、预览或快捷键。
- 面板失焦默认收起；系统权限弹窗、插件权限弹窗期间保持。
- `Running` 期间再次按热键先回到面板；任务可以继续后台运行，或由用户取消。

### 5.2 Tauri commands（草案）

命名统一 `snake_case`；所有输入输出用 serde 强类型；所有 command 校验参数长度、ID 白名单与权限。

| Command | 作用 | 备注 |
|---|---|---|
| `bootstrap()` | 返回版本、平台、设置、权限状态、热键 | 启动时调用一次 |
| `search(query, scope, channel)` | 启动一次可取消检索，流式推送结果 | 用 `Channel<SearchEvent>` |
| `cancel_search(query_id)` | 取消指定查询 | 热键关闭时也调用 |
| `execute(item_id, action_id)` | 执行主/次操作 | 返回 `ExecuteOutcome` |
| `set_scope(scope)` | 切换全部/应用/命令/文件/剪贴板/插件 | UI 状态同步 |
| `clipboard_list(limit, offset)` | 列出剪贴板历史 | 不含敏感条目 |
| `clipboard_pause(bool)` | 暂停/恢复记录 | 状态栏可见 |
| `clipboard_clear()` | 清空历史 | 二次确认 |
| `clipboard_delete(id)` | 删除单条 | |
| `clipboard_copy(id)` | 复制条目回剪贴板 | 始终可用 |
| `clipboard_paste(id, target_app)` | 粘贴到前台应用 | 需辅助功能；失败降级复制 |
| `settings_get()` / `settings_set(patch)` | 设置读写 | JSON + 校验 |
| `hotkey_test(accelerator)` | 测试热键可用性 | 注册后立即注销 |
| `hotkey_set(accelerator)` | 保存并重新注册 | 失败回滚 |
| `permissions_status()` | AX / FDA / 输入监控 / 通知 | 不触发系统弹窗 |
| `permissions_open(capability)` | 深链到系统设置 | `Accessibility` / `FullDiskAccess` / `InputMonitoring` |
| `plugin_list()` | 已安装插件 | |
| `plugin_install(path)` | 安装 `.tao` | 校验、签名、解压 |
| `plugin_uninstall(id)` | 卸载 | 清理数据需确认 |
| `plugin_set_enabled(id, bool)` | 启用/禁用 | |
| `plugin_open(id, params)` | 在面板内打开插件 | v1 无独立窗口 |
| `plugin_close()` | 返回搜索 | |
| `plugin_bridge(plugin_id, request)` | iframe 桥接的 Rust 权限入口 | 由可信宿主页调用，iframe 不能直接调用 |
| `plugin_permissions_get(id)` / `plugin_permissions_set(id, capability, decision)` | 权限查询/设置 | |
| `index_status()` / `index_rebuild()` | 索引状态/重建 | 索引状态可点击 |
| `app_hide()` / `app_quit()` | 收起 / 退出 | 托盘菜单也调用 |
| `diagnostics_snapshot()` | 导出诊断信息 | 默认脱敏，无剪贴板内容 |

### 5.3 事件与流

- 搜索：`Channel<SearchEvent>`（Tauri v2 channel），事件：
  ```ts
  type SearchEvent =
    | { kind: "started"; queryId: string }
    | { kind: "batch"; queryId: string; items: ResultItem[]; done: boolean }
    | { kind: "error"; queryId: string; code: string; message: string };
  ```
- 全局事件：
  - `state:changed`：Rust 状态机变化。
  - `clipboard:changed`：新条目/暂停状态变化。
  - `plugin:permission-request`：插件请求权限，宿主 UI 弹出询问。
  - `plugin:state`：加载/崩溃/超时/禁用。
  - `toast`：轻量 HUD（复制成功、权限失败等）。
  - `update:available`：更新检查结果。
- 查询 ID：UUID；旧查询的 batch 直接丢弃。取消通过 `CancellationToken` + 杀死 `mdfind` 子进程。

### 5.4 错误契约

```ts
type AppError = {
  code:
    | "PERMISSION_DENIED"
    | "HOTKEY_CONFLICT"
    | "INDEX_UNAVAILABLE"
    | "FILE_SEARCH_FAILED"
    | "PLUGIN_NOT_FOUND"
    | "PLUGIN_CRASHED"
    | "PLUGIN_TIMEOUT"
    | "PLUGIN_PERMISSION_DENIED"
    | "PLUGIN_INVALID_PACKAGE"
    | "CLIPBOARD_SECURE_INPUT"
    | "CLIPBOARD_WRITE_FAILED"
    | "DB_MIGRATION_FAILED"
    | "UPDATE_FAILED"
    | "INTERNAL";
  message: string;      // 用户可读，已本地化
  detail?: unknown;     // 仅日志/诊断，不含敏感内容
};
```

前端只展示 `message` + 可执行动作（去授权 / 重试 / 查看日志），不渲染原始 detail。

---

## 6. 搜索与索引

### 6.1 结果来源

| 来源 | 实现 | 首帧预算 | 备注 |
|---|---|---|---|
| 应用 | 内存索引（启动时合并系统数据源） | < 16ms 查询 | 启动扫描一次，内存保留 |
| 命令 | 内存注册表 | < 5ms | 内置命令；插件关键词 |
| 文件 | `mdfind` 子进程，异步追加 | < 250ms 首批 | 超时/取消；仅文件名 |
| 剪贴板 | SQLite 查询 | < 20ms | 默认上限 20 条 |
| 插件 | manifest 关键词匹配 | < 5ms | v1 不做插件内部搜索 |

### 6.2 应用索引

目标不是“只列 `/Applications`”，而是覆盖系统已知且用户可启动的应用。当前实现合并三个来源：

1. **文件系统标准目录**（递归，深度 3）：
   - `/Applications`、`/Library/Applications`
   - `~/Applications`
   - `/System/Applications`
   - `/System/Library/CoreServices/Applications`（钥匙串访问、目录实用工具等）
   - `/System/Library/CoreServices/Finder.app`（单独收录）
   - `/Volumes/*/Applications`、`/Volumes/*/System/Applications`
2. **Launch Services**：动态解析私有 `_LSCopyAllApplicationURLs`，获取 LS 数据库中的应用 URL。符号不存在时静默跳过；不作为唯一依赖。
3. **Spotlight**：`mdfind -0 "kMDItemContentType == 'com.apple.application-bundle'"`，600ms 超时，取部分输出；覆盖非标准位置与外置卷。

合并规则：

- 路径 canonicalize 后去重；bundle id 相同的条目保留先扫描到的（用户目录优先，标准目录先于系统发现源）。
- Launch Services 和 Spotlight 沿用相同的 CoreServices 范围，只收录 Finder 和 `Applications` 目录内的应用。继续过滤 `/System/Library` 的其他内部应用以及 `/Library`（除 Applications）、`/usr`、`/private`、`~/Library` 下的应用。
- 过滤嵌套在 `.app/Contents/...`、framework、XPC、Extensions、`/usr/libexec` 下的 helper 子 App。
- 读取 `Contents/Info.plist`；缺失或损坏时以 `.app` 文件名兜底（支持 alias / 非标准 bundle）。
- 名称优先级：中文 `InfoPlist.strings` → `CFBundleDisplayName` → `CFBundleName` → 文件名；若文件名是中文而上述名称是英文，优先文件名。
- 别名：本地化名、显示名、bundle 名、文件名；别名同样计算拼音。
- 图标：主线程 `NSWorkspace` 生成 36px PNG data URL；后台重索引时可为空，前端回退到类型图标。
- 刷新：启动同步扫描；之后每个 20 分钟在后台线程重扫一次（`TAO_INDEX_REFRESH_SECS` 可覆盖间隔用于调试），托盘/命令「重新索引应用」仍可手动触发；FSEvents 监听留到 v1.1。
- 后台重扫不调用 AppKit：先保留旧条目的图标，再将新应用清单写回；随后切回主线程为新增应用补图标，并发出 `app-index:updated` 事件更新应用计数。重扫期间不阻塞面板。
- 持久化：当前应用清单只在内存；`app_usage` 落 SQLite。架构目标中的索引缓存/磁盘图标缓存尚未实现。

**取舍**：`_LSCopyAllApplicationURLs` 是私有 SPI，适合直接分发，不适合 Mac App Store；Spotlight 可能关闭或排除目录，因此保留文件系统兜底。三者合并是实用层面的“所有应用”，不能承诺绝对完整。

### 6.3 文件搜索

- 使用 Spotlight 索引，不自行遍历磁盘：
  ```bash
  mdfind -0 -onlyin "$HOME" -name "<query>"
  ```
- Rust 通过 `std::process::Command` 直接传参，不经过 shell；对查询长度、特殊字符做限制。
- 250ms 超时；查询取消时 `kill` 子进程；结果上限 50，路径去重。
- 结果过滤系统内部内容：`~/Library`、隐藏目录、`node_modules`、`.app` / `.photoslibrary` 等包内部、照片/音乐/视频图库内部。
- 例外：iCloud Drive（`~/Library/Mobile Documents/com~apple~CloudDocs`）与 `~/Library/CloudStorage` 是用户内容，保留并分别显示为 `iCloud Drive/…`、`CloudStorage/…`。
- 展示路径用 `~/…` 缩写；完整用户目录不进入副标题。
- 元数据（大小、修改时间）在后台补齐；v1 不做内容预览。
- `mdfind` 不可用时：`FILE_SEARCH_FAILED`，UI 显示「文件索引不可用」，应用/命令/剪贴板不受影响。
- 完全磁盘访问：不在启动时请求。`mdfind` 的多数查询依赖 Spotlight 索引，通常不需要 FDA；访问受保护目录或部分元数据时才需要。文件结果为空或用户主动检查时引导；拒绝时只搜索可访问范围。

### 6.4 排序

```
match_score:
  exact            100
  prefix            80
  word-prefix       65
  pinyin-initial    55
  fuzzy             0..50 (nucleo)

final =
  match_score
  + type_boost        (app/command +10, file +5, clipboard/plugin +0)
  + frecency_score    (0..30, 衰减)
  + pinned_bonus      (30)
```

- `frecency_score`：按 1h / 1d / 1w / 1m 桶加权，`log1p` 归一化；执行时更新。
- 选中稳定性：按 `item_id` 保持；结果刷新不把选择重置到第一项，除非原选中项消失。
- 插件默认最多 3 条；进入插件 Scope 后放开。
- 剪贴板条目默认只在查询命中时出现，或通过 ⌥⇧V / Scope 进入。

### 6.5 查询生命周期

```
输入（IME composition 结束）
  → 前端 30ms debounce
  → invoke search(queryId, query, scope, channel)
  → 后端取消旧 CancellationToken
  → 立即返回本地结果（应用/命令/插件关键词）
  → 并行启动 mdfind / 剪贴板查询
  → 每批次重新排序，推送 top 50
  → done
```

- 旧 `queryId` 的批次直接丢弃；前端不做合并排序。
- 输入法组合期间不发起查询；`compositionend` 后再计时。
- 查询长度 0：展示 frecency 最近 6 项，不请求文件。

---

## 7. 数据存储

### 7.1 路径与参数

- 数据库：`~/Library/Application Support/<bundle-id>/tao.sqlite3`
- 插件：`.../plugins/<plugin-id>/<version>/`
- 插件数据：`.../plugin-data/<plugin-id>/`
- 日志：`~/Library/Logs/Tao/`
- 图标缓存：`.../icons/`

SQLite：

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA foreign_keys = ON;
```

### 7.2 Schema（v1）

```sql
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL           -- JSON
);

CREATE TABLE apps (
  bundle_id        TEXT PRIMARY KEY,
  name             TEXT NOT NULL,
  path             TEXT NOT NULL,
  pinyin           TEXT NOT NULL DEFAULT '',
  pinyin_initials  TEXT NOT NULL DEFAULT '',
  icon_path        TEXT,
  icon_hash        TEXT,
  version          TEXT,
  is_system        INTEGER NOT NULL DEFAULT 0,
  last_seen_at     INTEGER
);

CREATE TABLE app_usage (
  bundle_id    TEXT PRIMARY KEY REFERENCES apps(bundle_id) ON DELETE CASCADE,
  use_count    INTEGER NOT NULL DEFAULT 0,
  last_used_at INTEGER,
  pinned       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE commands (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  keywords   TEXT NOT NULL,
  plugin_id  TEXT,
  enabled    INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE clipboard_items (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  kind        TEXT NOT NULL CHECK (kind IN ('text','image','file')),
  text        TEXT,
  blob_hash   TEXT,
  preview     TEXT,
  source_app  TEXT,
  created_at  INTEGER NOT NULL,
  pinned      INTEGER NOT NULL DEFAULT 0,
  sensitive   INTEGER NOT NULL DEFAULT 0,
  byte_size   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE clipboard_blobs (
  hash  TEXT PRIMARY KEY,
  mime  TEXT NOT NULL,
  data  BLOB NOT NULL
);

CREATE TABLE plugins (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  version       TEXT NOT NULL,
  manifest_json TEXT NOT NULL,
  install_dir   TEXT NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1,
  installed_at  INTEGER NOT NULL,
  last_error    TEXT
);

CREATE TABLE plugin_permissions (
  plugin_id  TEXT NOT NULL,
  capability TEXT NOT NULL,
  granted    INTEGER NOT NULL,  -- 1 = always; allow-once 不落盘
  PRIMARY KEY (plugin_id, capability)
);

CREATE TABLE plugin_storage (
  plugin_id TEXT NOT NULL,
  key       TEXT NOT NULL,
  value     TEXT NOT NULL,
  PRIMARY KEY (plugin_id, key)
);

CREATE INDEX idx_clipboard_created ON clipboard_items(created_at DESC);
CREATE INDEX idx_clipboard_text ON clipboard_items(text);
CREATE INDEX idx_apps_name ON apps(name);
```

迁移：`rusqlite_migration`，迁移文件随二进制嵌入；升级前复制 `tao.sqlite3` 为 `.bak`；迁移失败进入只读恢复模式并提示。

### 7.3 数据生命周期

- 剪贴板默认保留 30 天；用户可改为 7 天 / 90 天 / 无限。
- 文本单条上限 1 MB；图片单条上限 10 MB；总数上限 5,000 条；超出按时间淘汰（置顶除外）。
- 空闲时 `PRAGMA optimize` / 增量 vacuum；启动时检查完整性。
- 数据库文件权限 0600；不加密 v1，文档明确「本地磁盘安全由 FileVault 提供」；v2 评估 SQLCipher。
- 卸载应用不自动删用户数据；设置中提供「清除全部本地数据」。

---

## 8. macOS 平台集成

### 8.1 窗口与面板

面板是 v1 最大技术风险，M0 必须做 spike。

要求：

- 非激活面板：显示时不把 Tao 变成前台应用，不切换 Space。
- 可以成为 key window 以接收键盘输入和输入法候选。
- 显示在鼠标所在屏幕；无位置记录时顶部居中，不覆盖菜单栏；拖拽后按屏幕独立记忆位置。
- 失焦收起；关闭后焦点回到原应用。

实现候选：

1. **`tauri-nspanel` 社区插件**（优先验证）：把 Tauri 窗口包装为 NSPanel，设置 `nonactivatingPanel`、`canBecomeKey`、`fullScreenAuxiliary`。
2. **自写 objc2 适配层**：通过 `objc2-app-kit` 访问 NSWindow / NSApplication，设置 style mask、collectionBehavior、level；如果无法把 Tauri 的 NSWindow 变为 NSPanel，评估自建 NSPanel + WKWebView。
3. **降级方案**：标准无边框置顶窗口（可能抢焦点）。只有在 spike 证明 1/2 不可行时启用，并在设计文档标记体验差异。

Spike 验收（M0）：

- 在 Safari、Xcode、VS Code、全屏视频上按热键，面板出现在当前 Space，不切 Space。
- 中文输入法可正常输入，候选窗跟随输入框。
- 关闭面板后，原应用仍是前台，键盘焦点恢复。
- 多显示器：在鼠标所在/活动窗口所在屏幕出现。
- 连续 show/hide 100 次无内存泄漏、无焦点错乱。

配置要点（具体 API 以 M0 验证为准）：

- `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`
- `level = .floating`（或 `.statusBar`，按全屏测试结果）
- `hidesOnDeactivate = false`（由应用自己决定何时收起）
- `isMovableByWindowBackground = false`
- 面板 frame：宽 760、高 520；距屏幕顶 16vh，最小 72px；不使用系统阴影之外的装饰。

### 8.2 全局热键

- 使用 `tauri-plugin-global-shortcut` 注册 `Option+Space`。
- 注册失败 → `HOTKEY_CONFLICT`；首启与设置页允许重选；备选 `Command+Shift+Space`。
- 不使用 `Control+Space`（输入法切换）。
- 超级面板默认关闭；启用时用户选择触发键（推荐 `Control+Option+Space`），中键仅作为可选加分项（CGEventTap，需权限）。
- 热键可见时切换关闭；`Running` 时先回到面板，不丢任务。
- 热键冲突无法完美探测（其他应用可能用不同机制）；提供「测试」按钮和已知冲突提示（IntelliJ、其他启动器）。

### 8.3 菜单栏与生命周期

- `LSUIElement = true` 和/或启动时 `ActivationPolicy::Accessory`：无 Dock 图标。
- 菜单栏是唯一常驻入口：打开 Tao、设置…、权限状态、检查更新…、退出 Tao。
- 菜单栏图标使用 **template image**：纯黑 alpha，无朱砂、无彩色；16/18/@2x。
- 登录自启：`tauri-plugin-autostart`；设置中可关闭。
- 单实例：`tauri-plugin-single-instance`；二次启动唤起面板。
- 退出：注销热键、停止监听、关闭插件、flush DB。
- 无 Dock 图标时 `Cmd+Q` 可能不可用；菜单栏「退出」必须存在。

### 8.4 剪贴板

监听：

- 轮询 `NSPasteboard.general.changeCount`，间隔 250ms；仅在变化时读取内容。
- NSPasteboard 访问放在带 autorelease pool 的专用线程；是否允许非主线程访问需 M2 验证。
- 读取类型：`NSPasteboardTypeString`、`NSPasteboardTypeFileURL`、`NSPasteboardTypePNG` / `TIFF`。
- 忽略类型：
  - `org.nspasteboard.ConcealedType`
  - `org.nspasteboard.TransientType`
  - `org.nspasteboard.AutoGeneratedType`
  - 密码管理器标记、临时剪贴板
- 去重：连续相同内容不重复入库；图片/文件用 SHA-256 去重。
- 来源应用：记录当前前台应用 bundle id（尽力；不阻塞）。
- 暂停：设置/菜单栏可暂停记录；暂停时不读内容，只保留 changeCount。
- 清空/保留期：设置页 + 剪贴板视图。

粘贴：

1. 执行 `clipboard_paste(id)` 前检查辅助功能权限与 Secure Input（`IsSecureEventInputEnabled()`）。
2. 面板隐藏前快照目标应用（`NSWorkspace.frontmostApplication`）。
3. 将条目写回剪贴板；隐藏面板；激活目标应用；等待其成为前台（轮询最多 300ms）。
4. 发送 `Cmd+V`（CGEvent）。
5. Secure Input、权限缺失、目标退出 → 降级为复制，并提示「已复制，请手动粘贴」。
6. 图片/大内容默认只复制，不自动粘贴。

隐私：

- 不记录敏感类型；支持排除应用；不把剪贴板内容写入日志。
- 插件默认不能读取剪贴板历史；`clipboard.read` 只读取当前剪贴板（v1 规划，见插件文档）。

### 8.5 辅助功能与超级面板

- 权限检查：`AXIsProcessTrustedWithOptions`（带 prompt 的只在用户主动点击时调用）。
- 读取选中文本：
  - `AXUIElementCreateSystemWide`
  - `kAXFocusedUIElementAttribute`
  - `kAXSelectedTextAttribute`
  - 超时 100–150ms；失败不降级为模拟 ⌘C。
- 不支持 AX 的应用：给出「复制后重试」的手动路径。
- 超级面板动作：来自内置命令与已安装插件；最多 5 条；frecency 排序；无二级菜单。
- 触发：默认关闭；启用时用户选择热键；中键通过 CGEventTap 可选。
- 权限缺失：超级面板不可用，主面板不受影响；设置页常显权限状态与深链。
- 粘贴目标：快照 + 激活 + `Cmd+V`；Secure Input 禁止自动粘贴。

### 8.6 输入法（IME）

前端必须：

- 监听 `compositionstart` / `compositionupdate` / `compositionend`。
- 组合期间：
  - 不发起搜索；
  - 不执行 Enter / Esc / ⌘K；
  - 不重排结果、不切换 Scope。
- `compositionend` 后再启动 30ms debounce。
- Enter 在组合中只提交候选；Esc 只取消组合。
- 候选窗由系统管理；面板不得移动或改变层级导致候选窗消失。
- 支持全角 `＞` 识别为命令前缀 `>`。
- 验收输入法：macOS 拼音、ABC、搜狗、微信输入法、日文假名。

### 8.7 权限与降级矩阵

| 能力 | 权限 | 拒绝 / 不可用时 |
|---|---|---|
| 应用 / 命令启动 | 无 | 始终可用 |
| 文件搜索 / 元数据 | 完全磁盘访问（受保护目录 / 部分元数据需要） | 搜索可访问范围；引导开启；不阻塞其他来源 |
| 超级面板 | 辅助功能 | 该功能禁用；主面板正常；绝不静默模拟 ⌘C |
| 粘贴到前台应用 | 辅助功能 + 目标 App 快照 | 降级为复制；Secure Input 下禁用粘贴 |
| 中键触发 | 输入监控 / 辅助功能 | 中键不可用；热键仍可用 |
| 插件自动化 | 自动化 / 插件权限 | 动作失败并返回错误码；可撤销 |
| 全局热键 | 视实现（可能无需额外权限） | 冲突时提示重选；提供备选组合 |

深链（以系统实际支持为准）：

- 辅助功能：`x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility`
- 输入监控：`...?Privacy_ListenEvent`
- 完全磁盘访问：`...?Privacy_AllFiles`
- 通知：`...?Privacy_Notifications`

权限按需请求，不在首启强求；设置页常显状态，授权后自动重检（窗口重新获得焦点 / 手动刷新）。

### 8.8 签名与更新

签名、公证、DMG、更新源与 CI 见 [build-and-release.md](build-and-release.md)。架构约束：

- 更新包必须由同一 Developer ID 签名；`tauri-plugin-updater` 验证更新签名。
- 更新源必须 HTTPS；`latest.json` 带版本、平台、URL、签名。
- 不支持的降级：拒绝版本号更低的更新（除非显式允许）。
- 更新失败不影响当前版本启动；菜单栏可手动检查。

---

## 9. 插件宿主（摘要）

完整规范见 [plugin-system.md](plugin-system.md)。

v1：

- **仅 Web 插件**；运行在主 WebView 的 sandboxed iframe 中。
- 自定义协议 `tao-plugin://<plugin-id>/...` 提供静态资源；CSP 严格。
- iframe 不加载 Node、不接触 Tauri、不能访问宿主 DOM。
- 宿主前端通过 `MessageChannel` 与插件通信，再经 `plugin_bridge` command 转给 Rust；Rust 做权限裁决。
- 插件 UI 只在面板内，`Esc` 返回搜索；v1 不开放独立窗口。
- 插件包 `.tao`（zip）；本地安装；市场签名机制预留。
- 进程插件（stdio JSON-RPC）为 P2，接口先设计、暂不实现。

已知风险：iframe 与宿主共享 WebContent 进程时，插件死循环可能拖慢 UI。缓解：初始化超时、watchdog、卸载、崩溃循环禁用；v2 评估独立 WebView/进程隔离。

---

## 10. 安全与隐私

威胁模型：

- 恶意插件：读取剪贴板、外传数据、劫持 UI、路径穿越、资源耗尽。
- 恶意更新包：中间人、降级攻击。
- 本地数据泄露：剪贴板历史、使用记录。
- 命令注入：搜索查询进入 shell / mdfind。
- 权限滥用：静默请求辅助功能、后台读取剪贴板。

控制措施：

1. **插件沙箱**：iframe `sandbox="allow-scripts"`，独立 origin（opaque），无 Node/Tauri；CSP 禁止外连与内联脚本；自定义协议路径白名单与规范化，防 `..`/符号链接穿越。
2. **权限代理**：所有敏感能力经 Rust command；iframe 不能直接调用；插件 ID 白名单；每次调用校验 capability；`allow once` 只在内存；设置页可撤销。
3. **包校验**：`.tao` 解压限制大小/文件数；manifest 校验；市场包 Ed25519 签名；本地开发包显示「未签名」警告。
4. **更新安全**：HTTPS、签名、版本单调、失败回滚。
5. **命令执行**：不使用 shell 拼接；`mdfind`、`open` 通过参数数组；外部 URL 仅 http/https，拒绝 `file://`。
6. **隐私**：无默认遥测；剪贴板过滤 concealed/transient；Secure Input 禁止自动粘贴；日志脱敏（不记录文本内容、路径可脱敏）。
7. **本地数据**：DB 权限 0600；插件数据隔离目录；卸载可选清理。
8. **资源限制**：插件存储配额、网络响应大小/超时、剪贴板条目大小、索引结果上限、插件崩溃循环熔断。

---

## 11. 性能预算与实现

| 指标 | 目标 | 测量点 |
|---|---|---|
| 热键 → 首帧可见 | p95 < 80ms | `show()` 前打点 → 前端 `requestAnimationFrame` |
| 按键 → 结果更新 | p95 < 33ms | 输入事件 → 首屏 results 渲染 |
| 应用索引扫描（目录 + Launch Services + Spotlight） | < 2.5s | 启动到 app index ready |
| 文件搜索首屏 | < 250ms | `mdfind` 启动 → 首批结果 |
| SQLite 查询 | < 10ms | 剪贴板/应用查询 |
| 插件 iframe 加载 | < 150ms | `plugin_open` → iframe ready |
| 常驻内存 | < 80MB | 空闲、无插件 |
| 插件退出后内存回落 | ≥ 90% | 打开/关闭 20 次 |

实现手段：

- 预热窗口，只 show/hide，不重建 WebView。
- 本地结果同步、远端（文件/剪贴板）异步；查询可取消；旧结果丢弃。
- 图标缓存 + data URL 去重；限制结果数。
- SQLite WAL + prepared statements + 索引；剪贴板查询 `LIMIT`。
- 结果列表无逐条动画；面板动效 120ms，不阻塞输入。
- 默认不透明表面；毛玻璃可选，不影响主路径。
- 插件退出即卸载 iframe；同一时间仅一个插件 UI。
- 启动时只扫描应用清单，不建立文件内容索引；文件搜索用 `mdfind` 按需。

埋点：

- Rust `tracing` span：`app.startup`、`window.show`、`search.query`、`search.source.mdfind`、`plugin.open`、`clipboard.read`。
- 前端 Performance API：`performance.mark` / `measure`，开发模式输出。
- `os_signpost`（可选）用于 Instruments 联调。
- 发布版只记录耗时与错误码，不记录查询文本。

---

## 12. 错误处理与日志

错误分层：

- **用户错误**：可恢复，给出动作（去授权、重试、重选热键）。
- **平台错误**：TCC、AX、剪贴板、mdfind 失败；降级并记录。
- **插件错误**：隔离、提示、重启/禁用；不连坐主程序。
- **内部错误**：panic hook + 日志；下次启动提示诊断。

日志：

- `~/Library/Logs/Tao/tao.log`，滚动 5MB × 3。
- 插件日志 `.../Tao/plugins/<id>.log`。
- 默认 `info`；设置中开启 `debug`（仅本次会话）。
- 脱敏：不记录剪贴板内容、查询全文（可记录长度/hash）、文件内容；路径按需缩写。
- 诊断导出：版本、系统、权限状态、最近错误、插件列表、索引状态；不包含剪贴板。

崩溃：

- 主进程 panic hook 写日志并尝试恢复窗口；v1 不集成第三方 crash reporter。
- 插件初始化超时 5s → 错误卡片；重复失败 3 次/10 分钟 → 自动禁用并提示。
- iframe 无响应：宿主 watchdog（心跳 2s）失败 → 卸载 iframe 并显示错误；无法强杀共享进程，记录风险。

---

## 13. 可访问性与本地化

- 全键盘操作；焦点环 2px；结果行 ARIA role/option；VoiceOver 标签`Safari，应用，回车打开`。
- 支持「减弱动态效果」「增强对比度」「200% 字号」；关键操作不截断。
- 类型不依赖颜色区分；选中态有左侧竖条 + 背景变化。
- 文案 zh-CN 默认、en 备选；Rust 只返回错误码，前端映射文案。
- 日期/时间用系统 locale；路径使用等宽字体。
- 输入法、候选窗、键盘布局为验收项。

---

## 14. 决策记录（ADR）

### D1 — Tauri v2 + Rust，而非 Electron / Go

- 决策：Tauri v2 + Rust 核心。
- 理由：系统 WebView 降低内存与体积；Rust 系统集成与 WASM/进程插件前景；Tauri 官方插件覆盖热键、剪贴板、自启、单实例、更新。
- 代价：macOS 原生面板仍需 objc2/社区插件；学习曲线；WebView 调试链路更长。

### D2 — 单 WebView + iframe 插件宿主（v1）

- 决策：插件运行在主 WebView 的 sandboxed iframe。
- 理由：内存可控、实现简单、权限代理清晰。
- 代价：插件与宿主可能共享 WebContent 进程，隔离性不等同独立进程；v2 评估独立 WebView。

### D3 — SQLite + Spotlight，不自建文件索引

- 决策：应用索引与剪贴板用 SQLite；文件搜索用 `mdfind`。
- 理由：Spotlight 已维护索引；自建全盘索引成本高、权限更重。
- 代价：依赖系统索引状态；查询能力受 `mdfind` 限制；FDA 引导。

### D4 — v1 禁止独立插件窗口

- 决策：插件 UI 仅在面板内；Esc 即返。
- 理由：保持「唯一入口」不变量；降低窗口/焦点/权限复杂度。
- 代价：复杂插件体验受限；v2 再评估受控的窗口模式。

### D5 — v1 不做预览

- 决策：单列结果 + 行内元数据；预览延后 v2。
- 理由：440/320 分栏会截断信息；预览成本高、收益不确定。
- 代价：部分文件/剪贴板信息需打开后查看；v2 用全宽第二层重新设计。

### D6 — 本地优先、无默认遥测

- 决策：无账号、无云同步、无遥测；插件权限显式。
- 理由：启动器接触剪贴板与使用习惯，隐私是核心卖点。
- 代价：问题诊断依赖用户主动导出的日志；运营数据缺失。

### D7 — 兼容 manifest，不承诺 uTools API

- 决策：读取 `plugin.json` 常用字段；API 使用 Tao 自己的 SDK。
- 理由：完整兼容成本高且受制于闭源实现；manifest 兼容可降低迁移成本。
- 代价：uTools 插件需要适配；生态初期靠自己。

---

## 15. 风险与待验证

| 风险 | 影响 | 概率 | 缓解 | 里程碑 |
|---|---|---|---|---|
| NSPanel 非激活 + IME/焦点 | 高 | 高 | M0 spike；tauri-nspanel / objc2；降级标准窗口 | M0 |
| 插件 iframe 卡死 WebView | 高 | 中 | watchdog、超时、卸载；v2 独立 WebView；市场审核 | M3 |
| AX 选中文本跨应用不稳定 | 高 | 中 | 手动复制路径；应用兼容列表；不做静默 ⌘C | M4 |
| TCC / FDA 引导摩擦 | 中高 | 高 | 按需请求、降级矩阵、深链、状态常显 | M2 |
| 全局热键冲突 | 中 | 中 | 注册检测、备选键、首启测试 | M1 |
| mdfind 延迟/不可用 | 中 | 中 | 250ms 超时、取消、明确空态 | M2 |
| 签名/公证/更新链路 | 中 | 中 | CI 自动化、干净机器验证、回滚 | M5 |
| Intel 兼容 | 低中 | 中 | universal build + 测试；标注支持级别 | M5 |
| 范围膨胀 | 高 | 高 | P0/P1 门禁；v2 清单；不做市场/AI | 全程 |
| Rust/Tauri 学习曲线 | 中 | 中 | M0 spike、文档、先垂直切片 | M0–M1 |

待验证问题：

1. `tauri-nspanel` 与目标 Tauri 版本兼容性；能否稳定支持中文 IME 与全屏 Space。
2. 跨源 sandboxed iframe 在 WKWebView 中是否进入独立 WebContent 进程；若否，插件可用性隔离方案。
3. AX 读取选中文本与发送 ⌘V 在各主流应用（Safari、Chrome、VS Code、Notes、Slack、Terminal）中的成功率。
4. 完全磁盘访问在 macOS 14/15/26 上的实际影响范围与引导文案。
5. 更新源托管方案（对象存储 / GitHub Releases / 静态站点）与签名密钥管理。
6. 插件市场签名与审核流程（v1.1+）。

---

## 16. 关联文档

- [插件系统规范](plugin-system.md)
- [实现状态与验收清单](implementation-status.md)
- [开发、构建与发布手册](build-and-release.md)
- [测试与质量保障](testing-and-qa.md)
