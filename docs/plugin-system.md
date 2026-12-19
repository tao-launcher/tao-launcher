# Tao 插件系统规范 v1

> **实现说明**：本文档保留 v1 设计稿内容。当前实现中插件自定义协议为 `taoplugin://localhost/<plugin-id>/<path>`（不是 `tao-plugin://<plugin-id>/<path>`），HTML CSP 的 `script-src` 不允许 `'unsafe-inline'`，其余以源码与 `docs/implementation-status.md` 为准。

- 状态：v1 设计定稿（实现从 M3 开始）
- 关联：[实现状态](implementation-status.md)
- v1 只实现 **Web 插件**；进程插件（stdio JSON-RPC）为 P2，规范先行。

---

## 1. 目标与非目标

### 目标

- 插件在**同一个入口**内运行：面板内打开、`Esc` 返回、不产生独立工作台。
- 插件能力由 Rust 侧权限代理强制，不依赖前端自觉。
- 插件 UI 使用标准 Web 技术；开发者无需学习 Rust。
- 为后续「万物」插件市场预留包格式、签名与版本机制。

### 非目标（v1）

- 完整兼容 uTools API（只兼容 `plugin.json` 常用字段）。
- 独立插件窗口、插件主页、插件工作台。
- 插件的任意文件系统访问、后台常驻进程、系统级自动化。
- 在线插件市场与自动更新（v1 本地安装 / 开发者模式）。
- 插件间通信。

---

## 2. 术语

| 术语 | 含义 |
|---|---|
| Host | Tao 主程序（Rust + 主 WebView） |
| Plugin | 一个 `.tao` 包，含 manifest 与静态资源 |
| Panel | 启动器面板，插件 UI 的唯一容器 |
| Bridge | 宿主前端与插件 iframe 之间的 MessageChannel 协议 |
| Broker | Rust 侧权限裁决与能力执行模块 |
| Capability | 插件声明的能力，如 `clipboard.read` |

---

## 3. 包格式

- 扩展名：`.tao`
- 本质：ZIP（deflate），根目录必须有 `plugin.json`。
- 目录示例：

```
json-format.tao
├── plugin.json
├── icon.png
├── index.html
├── assets/
│   ├── app.js
│   └── app.css
└── signature.ed25519        # 可选；市场包必需
```

限制：

- 压缩包 ≤ 50 MB；解压后 ≤ 200 MB；文件数 ≤ 10,000。
- 拒绝绝对路径、`..`、符号链接、设备文件、ZIP 炸弹。
- 图标：1:1 PNG，建议 ≥ 128px，透明背景或纯色底，安全区 12%。
- 入口文件必须位于包内；不允许 `http://` / `file://` 外链入口。

安装位置：

```
~/Library/Application Support/<bundle-id>/plugins/<plugin-id>/<version>/
```

安装流程：解压到临时目录 → 校验 manifest/路径/大小 → 读取 `signature.ed25519`（市场包必须）→ 原子 rename → 更新数据库 → 可选启动一次自检。失败不改动当前版本。

---

## 4. Manifest

文件名：`plugin.json`。字段：

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `manifestVersion` | number | 是 | 当前为 `1` |
| `apiVersion` | number | 是 | 宿主 API 版本；v1 为 `1` |
| `id` | string | 是 | 反向 DNS，如 `com.example.json-format`；`[a-z0-9.-]`，≤ 128 字符 |
| `name` | string | 是 | 显示名，≤ 60 字符 |
| `version` | string | 是 | SemVer |
| `description` | string | 否 | ≤ 200 字符 |
| `author` | string | 否 | 开发者/组织名 |
| `homepage` | string | 否 | https URL |
| `entry` | string | 是 | 相对入口 HTML，如 `index.html` |
| `icon` | string | 否 | 相对图标路径 |
| `keywords` | string[] | 是 | 搜索关键词/触发词；≤ 20 个，每个 ≤ 32 字符 |
| `platforms` | string[] | 否 | v1 只支持 `["darwin"]` |
| `minHostVersion` | string | 否 | 最低宿主版本 |
| `runtime` | object | 否 | `{ "type": "web" }`；P2 支持 `process` |
| `permissions` | string[] | 否 | 见第 6 节 |
| `permissionReasons` | object | 否 | capability → 一句话理由，权限弹窗展示 |
| `networkAllow` | string[] | 否 | `network` 权限下允许的域名（精确/子域） |
| `ui.height` | number | 否 | 希望高度 520–680；宿主夹取 |
| `ui.width` | number | 否 | 固定 760，不建议插件自定义 |
| `ui.resizable` | boolean | 否 | v1 忽略，始终 false |

示例：

```json
{
  "manifestVersion": 1,
  "apiVersion": 1,
  "id": "com.example.json-format",
  "name": "JSON 格式化",
  "version": "1.0.0",
  "description": "格式化、校验、压缩 JSON。",
  "author": "Tao Labs",
  "homepage": "https://example.com/json-format",
  "entry": "index.html",
  "icon": "icon.png",
  "keywords": ["json", "format", "格式化", "美化"],
  "platforms": ["darwin"],
  "minHostVersion": "0.1.0",
  "runtime": { "type": "web" },
  "permissions": ["storage", "clipboard.read", "clipboard.write"],
  "permissionReasons": {
    "clipboard.read": "读取当前剪贴板以格式化其中的 JSON。",
    "clipboard.write": "把格式化结果写回剪贴板。"
  },
  "ui": { "height": 520 }
}
```

### 4.1 uTools manifest 兼容

仅读取字段用于迁移提示，**不承诺 API 兼容**：

| uTools | Tao | 说明 |
|---|---|---|
| `pluginName` | `name` | |
| `description` | `description` | |
| `version` | `version` | |
| `main` | `entry` | |
| `logo` | `icon` | |
| `features[].cmds` | `keywords` | 合并去重 |
| `features[].explain` | `description` 补充 | 只取第一条 |
| `preload` | 忽略 | 记录警告：Tao 不提供 Node preload |

缺少 `manifestVersion` 的包只能以“兼容预览”加载；`window.utools` 不存在，插件应在迁移文档中改写。

---

## 5. Web 插件运行时

### 5.1 容器

- 主 WebView（Vue）内渲染一个 `<iframe>`：

```html
<iframe
  id="tao-plugin-frame"
  sandbox="allow-scripts"
  referrerpolicy="no-referrer"
  src="tao-plugin://<plugin-id>/<entry>"
></iframe>
```

- 不使用 `allow-same-origin`、`allow-top-navigation`、`allow-popups`、`allow-modals`。
- 插件获得 opaque origin；不能访问宿主 DOM、Cookie、localStorage、IndexedDB、Tauri API。
- 插件 UI 区域：面板内，宽度 760；高度 520–680，由宿主夹取；插件通过 `ui.setHeight` 请求。
- v1 同一时间只允许一个插件 UI；`Esc` 卸载 iframe（保留插件 storage），再次进入重新加载。

### 5.2 自定义协议

- Scheme：`tao-plugin://<plugin-id>/<path>`。
- Host 只服务已安装且启用的插件；路径经 `canonicalize` 后必须位于插件目录内；拒绝符号链接逃逸。
- 仅允许扩展名：`.html`、`.js`、`.css`、`.png`、`.jpg`、`.jpeg`、`.webp`、`.svg`、`.woff2`、`.json`。
- 响应头：
  ```
  Content-Type: <allowlisted mime>
  X-Content-Type-Options: nosniff
  Content-Security-Policy: default-src 'none';
    script-src 'self'; style-src 'self' 'unsafe-inline';
    img-src 'self' data: blob:; font-src 'self';
    connect-src 'none'; media-src 'self';
    object-src 'none'; base-uri 'none'; form-action 'none'
  ```
- 禁止目录列表、range 请求、外部重定向。

### 5.3 桥接：MessageChannel

不使用 `window.parent` 直接传业务消息，避免 origin 为 `null` 带来的校验困难。

1. iframe `load` 后，宿主创建 `MessageChannel`。
2. 宿主向 iframe 发送一次握手：
   ```ts
   iframe.contentWindow?.postMessage(
     { type: "tao:init", pluginId, apiVersion: 1 },
     "*",
     [channel.port2]
   );
   ```
3. 插件 SDK 从 `event.ports[0]` 取得 port；之后全部请求/响应走该 port。
4. 宿主校验 `event.source === iframe.contentWindow`，且 `pluginId` 与当前活动插件一致。
5. 没有握手成功的插件在 5s 内标记为 `PLUGIN_TIMEOUT`。

消息格式（JSON-RPC 2.0 子集）：

```json
{ "jsonrpc": "2.0", "id": "8f7c…", "method": "storage.get", "params": { "key": "lastInput" } }
{ "jsonrpc": "2.0", "id": "8f7c…", "result": { "value": "{\"a\":1}" } }
{ "jsonrpc": "2.0", "id": "8f7c…", "error": { "code": "PLUGIN_PERMISSION_DENIED", "message": "需要剪贴板读取权限" } }
```

通知（无 `id`）：`log`、`ui.toast`、`ready`。

### 5.4 生命周期

```
安装/启用
  → plugin_open(id, params)
  → iframe 加载 → 握手 → 插件发送 ready
  → 宿主发送 host:enter（params、theme、locale）
  → 用户操作（bridge 调用）
  → Esc / ui.close()
  → host:exit → 卸载 iframe → 返回搜索（保留查询）
```

- 插件必须在 5s 内 `ready`，否则错误卡片：重试 / 禁用 / 查看日志。
- 插件调用失败返回错误码；UI 自行展示，宿主不弹系统框。
- 插件崩溃/无响应：宿主 watchdog（心跳 2s，连续 3 次无响应）卸载 iframe；错误卡片可重启。
- 重复失败 3 次 / 10 分钟：自动禁用并提示。
- 卸载时停止所有定时器；插件不能阻止关闭。

### 5.5 UI 约束

- 插件不得打开新窗口（`window.open` 被 sandbox 阻止）。
- 不得隐藏/移动宿主面板；高度通过 `ui.setHeight`。
- 不得使用系统级快捷键；键盘事件仅在 iframe 聚焦时有效。
- 主题通过 `host:theme` 事件提供 `light` / `dark` 与设计 token；插件应跟随。
- 禁用浏览器默认滚动条样式之外的重度动画；尊重 `prefers-reduced-motion`。

---

## 6. 权限模型

### 6.1 Capabilities

| Capability | 说明 | 默认 | 弹窗 |
|---|---|---|---|
| `storage` | 插件私有 KV | 允许 | 否（本地、无敏感） |
| `clipboard.read` | 读取**当前**剪贴板 | 拒绝 | 是 |
| `clipboard.write` | 写入剪贴板 | 拒绝 | 是 |
| `network` | 宿主代理的 HTTPS 请求 | 拒绝 | 是（显示域名） |
| `openExternal` | 打开 http/https 链接 | 拒绝 | 是 |
| `notifications` | 系统通知（P2） | 拒绝 | 是 |
| `files` | 用户选择的文件（P2） | 拒绝 | 是 |

### 6.2 决策与存储

- 首次调用时，宿主 UI 显示：插件名、图标、能力、`permissionReasons`、允许范围。
- 决策：
  - **允许一次**：只在当前插件 UI 会话有效（内存）；
  - **始终允许**：写入 `plugin_permissions`；
  - **拒绝**：本次会话拒绝；可在设置中重新授予。
- `always` 记录 capability；`network` 记录 `networkAllow` 域名集合。
- 设置页可随时撤销；撤销后下一次调用重新询问。
- 权限弹窗期间面板保持；Esc 关闭弹窗视为拒绝一次。

### 6.3 强制点

- 所有敏感能力只在 Rust `plugin_bridge` 中执行；iframe 不能直接调用 Tauri。
- 校验：
  1. `plugin_id` 是当前活动插件；
  2. manifest 声明了该 capability；
  3. 数据库/内存中有授权；
  4. 参数通过 schema 校验与大小限制。
- 任何一步失败返回 `PLUGIN_PERMISSION_DENIED`，不降级、不猜测。
- 前端宿主只负责展示弹窗；不能伪造授权。

### 6.4 隐私边界

- `clipboard.read` 只读**当前**剪贴板，不暴露历史。
- 不提供后台剪贴板监听；调用即读、用完即弃。
- 网络请求不携带 Cookie、Referer；`User-Agent: Tao/<version>`。
- 插件不得读取系统剪贴板中标记为 concealed/transient 的内容。
- 插件日志不得包含剪贴板内容；宿主日志脱敏。

---

## 7. API（v1）

### 7.1 宿主 → 插件事件

| 事件 | 参数 | 说明 |
|---|---|---|
| `host:enter` | `{ params, theme, locale }` | 进入插件，携带触发参数 |
| `host:exit` | `{}` | 即将卸载 |
| `host:theme` | `{ theme }` | 系统主题变化 |
| `host:permission` | `{ capability, decision }` | 权限变化通知 |

### 7.2 插件 → 宿主方法

| Method | 参数 | 结果 | 权限 |
|---|---|---|---|
| `ready` | `{}` | — | — |
| `log` | `{ level, message }` | — | — |
| `storage.get` | `{ key }` | `{ value: string \| null }` | `storage` |
| `storage.set` | `{ key, value }` | `{}` | `storage` |
| `storage.remove` | `{ key }` | `{}` | `storage` |
| `storage.keys` | `{}` | `{ keys: string[] }` | `storage` |
| `clipboard.readText` | `{}` | `{ text: string \| null }` | `clipboard.read` |
| `clipboard.writeText` | `{ text }` | `{}` | `clipboard.write` |
| `clipboard.readImage` | `{}` | `{ dataUrl, width, height } \| null` | `clipboard.read` |
| `clipboard.writeImage` | `{ dataUrl }` | `{}` | `clipboard.write` |
| `system.openExternal`（兼容 `openExternal`） | `{ url }` | `{}` | `openExternal` |
| `http.fetch` | `{ url, method, headers?, body? }` | `{ status, headers, body, truncated }` | `network` |
| `ui.toast` | `{ message, kind? }` | `{}` | — |
| `ui.setHeight` | `{ height }` | `{ height }` | — |
| `ui.close` | `{}` | — | — |

限制：

- storage：key ≤ 256B，value ≤ 64KB，总配额 5MB；超限报错。
- clipboard text ≤ 1MB；image ≤ 10MB。
- http.fetch：仅 HTTPS；域名必须在 `networkAllow`；GET/POST；超时 10s；响应 ≤ 5MB；重定向最多 3 次；不允许自定义 Cookie/Host。
- openExternal：仅 http/https；`file://`、`javascript:`、自定义 scheme 拒绝。
- 所有字符串做长度与 UTF-8 校验。

### 7.3 SDK 示例

```ts
import { definePlugin } from "@tao/plugin-sdk";

const tao = definePlugin({
  onEnter: async (params) => {
    const { value } = await tao.storage.get("draft");
    render(value ?? "");
  },
});

document.querySelector("#format")!.addEventListener("click", async () => {
  const { text } = await tao.clipboard.readText();
  if (!text) return;
  const pretty = JSON.stringify(JSON.parse(text), null, 2);
  await tao.clipboard.writeText(pretty);
  tao.ui.toast("已格式化并写回剪贴板");
});
```

SDK 负责握手、消息 ID、超时、错误规范化与 TypeScript 类型；不暴露 Tauri。

---

## 8. 进程插件（P2）

进程插件用于：无 UI 的工具、需要任意语言/性能的后端、需要独立进程隔离的能力。v1 不实现，但 manifest 与协议先冻结，避免 v2 破坏兼容。

Manifest：

```json
{
  "manifestVersion": 1,
  "apiVersion": 1,
  "id": "com.example.go-search",
  "name": "Go 符号搜索",
  "version": "1.0.0",
  "keywords": ["go", "symbol"],
  "runtime": {
    "type": "process",
    "command": "./bin/go-search",
    "protocol": "jsonrpc-stdio",
    "timeoutMs": 2000
  },
  "permissions": []
}
```

协议：newline-delimited JSON-RPC 2.0；stdin/stdout；stderr 进日志；工作目录为插件目录；不经过 shell。

方法：

| Method | 参数 | 结果 |
|---|---|---|
| `initialize` | `{ hostVersion, apiVersion, locale }` | `{ name, capabilities }` |
| `search` | `{ query, limit }` | `{ items: ProcessResultItem[] }` |
| `actions` | `{ itemId }` | `{ actions: ProcessAction[] }` |
| `execute` | `{ itemId, actionId, context }` | `{ ok, message? }` |
| `shutdown` | `{}` | `{}` |

约束：单条消息 ≤ 1MB；初始化 5s；调用 2s（manifest 可调）；崩溃/超时 kill；重启限 3 次/10 分钟；不继承敏感环境变量；v2 再评估沙箱（sandbox-exec / App Sandbox 子进程）。

---

## 9. 安全模型

| 威胁 | 控制 |
|---|---|
| 插件读取剪贴板/网络外传 | iframe 沙箱 + 权限代理 + 显式授权 + 网络域名白名单 |
| 插件访问宿主 DOM/Tauri | 独立 opaque origin、无 Node、无 `window.__TAURI__`、CSP |
| 路径穿越 / 符号链接逃逸 | canonicalize + 前缀校验 + 拒绝链接；协议只服务插件目录 |
| ZIP 炸弹 / 超大包 | 解压大小/文件数限制；流式校验；临时目录配额 |
| 插件死循环拖垮 UI | 初始化超时、watchdog、卸载、崩溃熔断；v2 独立 WebView |
| 插件伪造权限结果 | 权限只存 Rust；宿主 UI 不能写授权；`plugin_bridge` 二次校验 |
| 更新/插件包篡改 | 市场 Ed25519 签名；本地未签名包警告；HTTPS |
| 日志泄露 | 不记录剪贴板文本/查询全文；插件日志同样脱敏 |
| 资源耗尽 | storage 配额、网络大小/超时、单插件 UI、卸载回收 |

iframe 的局限必须明确：沙箱解决“能不能访问”，不解决“会不会卡死”。v1 接受该风险；市场插件需要审核；v2 评估独立 WebView/进程隔离。

---

## 10. 开发者流程

### 10.1 本地开发

1. 使用 `packages/plugin-sdk` 的模板创建插件目录（`plugin.json` + `index.html` + 资源）。
2. 设置 → 开发者 → 载入本地插件目录；宿主校验 manifest，加载 iframe。
3. 开发模式启用 Web Inspector；插件 iframe 可在检查器中查看；修改文件后点击「重载插件」或开启自动重载（`notify` 监听，开发模式专属）。
4. 开发版允许插件的 `devUrl` 使用 `localhost` 或 `127.0.0.1` 上的 HTTP 端口。宿主 Vite 使用 1420，插件可使用 5173 等其他端口。开发 CSP 同时允许回环地址的 WebSocket 热更新。发布版忽略 `devUrl`，使用 `taoplugin` 协议加载插件。
5. 商店开发源可使用 `localhost`、`127.0.0.1` 或 `[::1]` 上的 HTTP 服务，发布版要求 HTTPS。远端仓库的下载地址、清单中的图标地址及宿主跟随的重定向都不能指向本机回环地址。商店拒绝未指定地址（如 `0.0.0.0` 和 `[::]`）。

### 10.2 打包与安装

- 使用脚本将插件目录压缩为 `.tao`（根目录必须有 `plugin.json`）。
- 本地安装：设置 → 插件 → 安装 `.tao`；未签名包显示警告。
- 市场安装（v1.1+）：下载 → 验签 → 安装 → 权限询问。
- 卸载：删除插件目录与数据库记录；询问是否删除插件数据。

### 10.3 示例

`plugins/examples/json-format/`：演示 storage、clipboard、toast、错误处理与高度请求。

---

## 11. 版本与兼容

- `manifestVersion`：包格式版本；当前 1。
- `apiVersion`：宿主 API 版本；当前 1；插件声明高于宿主支持时拒绝加载。
- `minHostVersion`：宿主最低版本；不满足时提示升级。
- 宿主对 API 做向后兼容；移除 API 需跨大版本。
- 插件版本 SemVer；安装新版本后保留旧版本目录以便回滚（保留最近 2 个）。
- uTools 兼容仅限 manifest 字段；不实现 `window.utools`、preload Node、`ubrowser` 等。

---

## 12. v1 验收标准

- [ ] 示例插件可安装、打开、`Esc` 返回，查询保留。
- [ ] 插件无法访问 `window.__TAURI__`、宿主 DOM、localStorage、外部网络（未授权时）。
- [ ] 剪贴板读取/写入首次触发权限弹窗；拒绝后调用返回 `PLUGIN_PERMISSION_DENIED`。
- [ ] 网络请求域名不在 `networkAllow` 时被拒绝；响应大小/超时生效。
- [ ] `.tao` 中的 `../`、绝对路径、符号链接、ZIP 炸弹被拒绝。
- [ ] 插件初始化超时/死循环触发 watchdog 与错误卡片；重复失败自动禁用。
- [ ] 打开/关闭 20 次后内存回落；同一时间只有一个 iframe。
- [ ] 插件日志不包含剪贴板内容；设置页可撤销权限。
- [ ] 卸载后目录与权限清理；插件数据按用户选择保留/删除。

---

## 13. 待定问题

1. 自定义协议在 Tauri v2 / WKWebView 上的注册与 CORS/CSP 行为（M3 spike）。
2. 开发模式 `devUrl` 的安全边界与 CSP 放宽范围。
3. 插件 iframe 是否获得独立 WebContent 进程；若否，v2 隔离方案。
4. 市场签名密钥管理与轮换；插件审核规范。
5. 是否在 v1.1 开放 `clipboard.readImage` 与文件选择；配额与隐私文案。
6. 进程插件 SDK 语言优先级（Go / Python / Rust）。
