# Tao 开发、构建与发布手册

- 状态：v1 计划；工程尚未初始化
- 目标：从现有 `docs/` 规划状态，走到可签名、可公证、可自动更新的 macOS 应用
- 版本相关：Tauri v2 的配置字段与 CLI 参数以其当前稳定版 schema/`--help` 为准；M0 时锁定版本并更新本文

---

## 1. 环境准备

| 工具 | 建议版本 | 安装 / 检查 |
|---|---|---|
| macOS | 14 Sonoma+ | `sw_vers` |
| Xcode Command Line Tools | 最新 | `xcode-select --install` |
| Rust | stable（M0 锁定） | `rustup default stable`；`rustc --version` |
| Node.js | 22 LTS | `node -v`（可用 fnm/nvm） |
| pnpm | 9/10 | `corepack enable && corepack prepare pnpm@latest --activate` |
| Tauri CLI | v2 | 由模板加入 devDependency；`pnpm tauri --version` |
| Apple 开发者账号 | 发布前 | Developer ID Application 证书；公证凭据 |

Rust targets：

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

---

## 2. 初始化仓库

当前目录已有 `docs/`。推荐 monorepo：

```bash
cd /path/to/tao-launcher
git init
mkdir -p apps crates packages plugins/examples

cd apps
pnpm create tauri-app@latest desktop --template vue-ts --manager pnpm
# 若 CLI 参数有变化，按交互提示选择：TypeScript / Vue / pnpm
cd ..
```

目标结构（详见 [architecture.md](architecture.md)）：

```
tao-launcher/
├── apps/desktop/
│   ├── package.json        # @tao/desktop
│   ├── src/                # Vue
│   └── src-tauri/          # crate: tao-desktop, bin: tao
├── crates/
│   ├── tao-core/
│   ├── tao-search/
│   ├── tao-platform/
│   └── tao-plugin-host/
├── packages/plugin-sdk/
├── plugins/examples/
├── pnpm-workspace.yaml
├── Cargo.toml
├── rust-toolchain.toml
└── .github/workflows/
```

### 2.1 根目录 workspace

`pnpm-workspace.yaml`：

```yaml
packages:
  - "apps/*"
  - "packages/*"
```

根 `package.json`（私有）：

```json
{
  "name": "tao",
  "private": true,
  "packageManager": "pnpm@9.12.0",
  "scripts": {
    "dev": "pnpm --filter @tao/desktop tauri dev",
    "build": "pnpm --filter @tao/desktop tauri build",
    "lint": "pnpm -r --if-present lint",
    "test": "pnpm -r --if-present test"
  }
}
```

`apps/desktop/package.json` 的 `name` 改为 `@tao/desktop`。

根 `Cargo.toml`：

```toml
[workspace]
members = [
  "apps/desktop/src-tauri",
  "crates/*",
]
resolver = "2"
```

`rust-toolchain.toml`：

```toml
[toolchain]
channel = "stable"
components = ["rustfmt", "clippy"]
targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"]
```

`.gitignore` 至少包含：

```
node_modules/
dist/
target/
.DS_Store
*.local
.env
.env.*
!.env.example
```

### 2.2 命名

- `src-tauri/Cargo.toml`：`[package] name = "tao-desktop"`；`[[bin]] name = "tao"`。
- 不要把 crate 命名为 `tao`（与 Tauri 的窗口库重名）。
- Bundle identifier：使用你控制的反向域名，例如 `app.<your-domain>.tao`；发布前确定，之后不要随意更改（影响 TCC、更新、钥匙串）。

---

## 3. Tauri 配置基线

`apps/desktop/src-tauri/tauri.conf.json` 的关键片段（字段以当前 v2 schema 为准）：

```jsonc
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "Tao",
  "version": "0.1.0",
  "identifier": "app.example.tao",
  "build": {
    "beforeDevCommand": "pnpm dev",
    "devUrl": "http://localhost:1420",
    "beforeBuildCommand": "pnpm build",
    "frontendDist": "../dist"
  },
  "app": {
    "windows": [
      {
        "label": "main",
        "title": "Tao",
        "width": 760,
        "height": 520,
        "resizable": false,
        "decorations": false,
        "transparent": false,
        "visible": false,
        "alwaysOnTop": true,
        "skipTaskbar": true,
        "focus": false
      }
    ],
    "security": {
      "csp": "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ipc: http://ipc.localhost; font-src 'self'; object-src 'none'"
    }
  },
  "bundle": {
    "active": true,
    "targets": ["dmg"],
    "category": "Productivity",
    "icon": [
      "icons/32x32.png",
      "icons/128x128.png",
      "icons/128x128@2x.png",
      "icons/icon.icns"
    ],
    "createUpdaterArtifacts": true,
    "macOS": {
      "minimumSystemVersion": "14.0",
      "hardenedRuntime": true,
      "infoPlist": "Info.plist",
      "entitlements": "Entitlements.plist"
    }
  },
  "plugins": {
    "updater": {
      "endpoints": [
        "https://updates.example.com/tao/latest.json"
      ],
      "pubkey": "REPLACE_WITH_TAURI_UPDATER_PUBLIC_KEY"
    }
  }
}
```

说明：

- `visible: false` + 运行时预热；窗口由 Rust 在启动时创建/显示，具体以 M0 spike 为准。
- `transparent: false` 为默认；毛玻璃作为可选设置，不在首版主路径。
- CSP 需要允许 Tauri IPC；实际值以 Tauri 模板为准，不要过度放宽。
- `infoPlist` 中设置 `LSUIElement`（无 Dock 图标）。
- Bundle identifier 不要使用 `app.example.tao` 发布；仅占位。

`apps/desktop/src-tauri/Info.plist` 最小内容：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>LSUIElement</key>
  <true/>
</dict>
</plist>
```

如使用 Apple Events 才需要 `NSAppleEventsUsageDescription`；v1 默认不用自动化，保持最小权限。

`Entitlements.plist`：先用最小集合；暂不需要额外能力时可以不配置 `entitlements` 字段，使用 Tauri 默认。若显式提供，最小内容：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict/>
</plist>
```

不要提前加 JIT / 无签名内存等宽泛权限；具体以 Tauri 默认模板与公证结果为准。若未来启用 App Sandbox，需要重新设计文件/剪贴板/网络权限。

### 3.1 Capabilities（Tauri v2）

`src-tauri/capabilities/default.json` 只开放实际需要的权限：

```jsonc
{
  "identifier": "default",
  "windows": ["main"],
  "permissions": [
    "core:default",
    "global-shortcut:default",
    "autostart:default",
    "notification:default",
    "dialog:default",
    "updater:default"
  ]
}
```

自定义命令的权限由 Rust 侧校验；Tauri capability 只是第一层。插件 iframe 不直接持有 Tauri 权限。

### 3.2 官方插件（按需）

```bash
pnpm --filter @tao/desktop add @tauri-apps/plugin-global-shortcut @tauri-apps/plugin-autostart \
  @tauri-apps/plugin-single-instance @tauri-apps/plugin-updater @tauri-apps/plugin-notification \
  @tauri-apps/plugin-dialog
# Rust 侧对应 cargo add tauri-plugin-...（在 src-tauri/Cargo.toml）
```

版本必须与 Tauri v2 对齐；M0 锁定。

---

## 4. 本地开发

```bash
pnpm install
cargo fetch

# 前端 + Tauri 联调
pnpm dev                 # 根脚本 → pnpm --filter @tao/desktop tauri dev
# 或
cd apps/desktop && pnpm tauri dev
```

调试：

- Rust 日志：`RUST_LOG=tao=debug,tao_search=debug pnpm tauri dev`。
- 前端：Tauri 开发模式打开 Web Inspector；Vue Devtools 可用。
- 性能：前端 `performance.mark`；Rust `tracing` span；Instruments（Time Profiler / Allocations）。
- 插件：设置 → 开发者 → 载入本地插件；开发模式启用 Web Inspector 与「重载插件」。

常用检查：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm -r lint
pnpm -r test
pnpm --filter @tao/desktop build
```

---

## 5. 构建

开发构建：

```bash
cd apps/desktop
pnpm tauri build --debug
```

发布构建（Apple Silicon）：

```bash
pnpm tauri build --target aarch64-apple-darwin
```

Universal：

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
pnpm tauri build --target universal-apple-darwin
```

产物位置（以 CLI 输出为准）：

```
apps/desktop/src-tauri/target/universal-apple-darwin/release/bundle/
├── dmg/Tao_0.1.0_universal.dmg
└── macos/Tao.app
```

注意：

- Universal 构建更慢，签名/公证只对最终产物做一次。
- 首次构建前安装 `@tauri-apps/cli` 与 Rust 依赖。
- 构建机需要 macOS；Windows/Linux 交叉构建不在 v1 范围。

---

## 6. 签名、公证与 DMG

### 6.1 证书

需要 Apple Developer Program 的 **Developer ID Application** 证书（不是 Mac App Distribution，除非上架 App Store）。

```bash
security find-identity -v -p codesigning
# 输出应包含 "Developer ID Application: Your Name (TEAMID)"
```

CI 使用 base64 的 `.p12` 或导入临时 keychain；不要提交证书到仓库。

### 6.2 Tauri 自动签名/公证（推荐）

构建时提供环境变量，Tauri bundler 会签名并尝试公证：

```bash
export APPLE_SIGNING_IDENTITY="Developer ID Application: Your Name (TEAMID)"
export APPLE_ID="you@example.com"
export APPLE_PASSWORD="app-specific-password"
export APPLE_TEAM_ID="TEAMID"

# CI 无证书时：
# export APPLE_CERTIFICATE="<base64 .p12>"
# export APPLE_CERTIFICATE_PASSWORD="<p12 password>"

pnpm tauri build --target universal-apple-darwin
```

也支持 App Store Connect API key（变量名以 Tauri 文档为准）：

```bash
export APPLE_API_ISSUER="..."
export APPLE_API_KEY="..."
export APPLE_API_KEY_PATH="/path/AuthKey_XXX.p8"
```

先验证产物：

```bash
codesign --verify --deep --strict --verbose=2 Tao.app
spctl -a -vvv -t exec Tao.app
```

### 6.3 手动公证（Tauri 自动公证失败时）

```bash
xcrun notarytool store-credentials "tao-notary" \
  --apple-id "you@example.com" \
  --team-id "TEAMID" \
  --password "app-specific-password"

xcrun notarytool submit Tao_0.1.0_universal.dmg \
  --keychain-profile "tao-notary" --wait

xcrun stapler staple Tao_0.1.0_universal.dmg
xcrun stapler validate Tao_0.1.0_universal.dmg
spctl -a -vvv -t install Tao_0.1.0_universal.dmg
```

如果提交的是 `.app`，公证后对 `.app` 做 `stapler staple`，再打包 DMG；DMG 本身也需要签名/公证（按你的流水线选择一种一致性做法）。

### 6.4 验收

- 在**干净** macOS（无开发证书、未运行过 Tao）上安装。
- 首次启动不触发 Gatekeeper 阻止；系统设置隐私页出现 Tao。
- 辅助功能/完全磁盘访问授权后功能生效；更新后 TCC 状态检查。
- `codesign -dv --verbose=4` 显示 Developer ID 与 hardened runtime。
- 公证日志无 error；`spctl` accepted。

---

## 7. 自动更新

### 7.1 生成密钥

```bash
pnpm tauri signer generate -w ~/.tao/updater.key
```

- 公钥写入 `tauri.conf.json` 的 `plugins.updater.pubkey`。
- 私钥与密码只放 CI secrets / 本地钥匙串，永不入库。
- 密钥丢失将导致老版本无法验证新更新；备份离线保存。

### 7.2 更新产物与 latest.json

Tauri 会生成更新包与 `.sig`（文件名以实际输出为准）。`latest.json` 示例：

```json
{
  "version": "0.2.0",
  "notes": "修复焦点恢复；改进剪贴板过滤。",
  "pub_date": "2026-12-01T08:00:00Z",
  "platforms": {
    "darwin-aarch64": {
      "signature": "<contents of .sig>",
      "url": "https://updates.example.com/tao/Tao_0.2.0_aarch64.app.tar.gz"
    },
    "darwin-x86_64": {
      "signature": "<contents of .sig>",
      "url": "https://updates.example.com/tao/Tao_0.2.0_x64.app.tar.gz"
    },
    "darwin-universal": {
      "signature": "<contents of .sig>",
      "url": "https://updates.example.com/tao/Tao_0.2.0_universal.app.tar.gz"
    }
  }
}
```

- 托管在 HTTPS 静态存储（Cloudflare R2 / S3 / GitHub Releases / 自有 CDN）。
- `latest.json` 与产物同域或有正确 CORS；不要缓存 `latest.json`（或短缓存）。
- 版本号必须单调递增；客户端拒绝降级。
- 发布前用旧版本实际升级一次，确认签名、权限、数据迁移、TCC 状态。

### 7.3 更新流程

菜单栏「检查更新…」或启动后静默检查（可关）。下载 → 验签 → 安装 → 重启。失败保留当前版本并提示；不阻塞使用。

---

## 8. CI/CD（GitHub Actions 草案）

### 8.1 CI（每次 PR）

```yaml
name: ci
on:
  pull_request:
  push:
    branches: [master]

jobs:
  test:
    runs-on: macos-15
    steps:
      - uses: actions/checkout@v4
      - uses: pnpm/action-setup@v4
        with: { version: 9 }
      - uses: actions/setup-node@v4
        with: { node-version: 22, cache: pnpm }
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
      - run: pnpm install --frozen-lockfile
      - run: cargo fmt --all -- --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --workspace
      - run: pnpm -r lint
      - run: pnpm -r test
      - run: pnpm --filter @tao/desktop build
```

### 8.2 Release（tag `v*`）

建议用 `tauri-apps/tauri-action`：

```yaml
name: release
on:
  push:
    tags: ["v*"]

jobs:
  release:
    runs-on: macos-15
    permissions:
      contents: write
    steps:
      - uses: actions/checkout@v4
      - uses: pnpm/action-setup@v4
        with: { version: 9 }
      - uses: actions/setup-node@v4
        with: { node-version: 22, cache: pnpm }
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: aarch64-apple-darwin,x86_64-apple-darwin
      - uses: Swatinem/rust-cache@v2
      - run: pnpm install --frozen-lockfile
      - uses: tauri-apps/tauri-action@v0
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          APPLE_SIGNING_IDENTITY: ${{ secrets.APPLE_SIGNING_IDENTITY }}
          APPLE_ID: ${{ secrets.APPLE_ID }}
          APPLE_PASSWORD: ${{ secrets.APPLE_PASSWORD }}
          APPLE_TEAM_ID: ${{ secrets.APPLE_TEAM_ID }}
          TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
        with:
          projectPath: apps/desktop
          tagName: ${{ github.ref_name }}
          releaseName: "Tao ${{ github.ref_name }}"
          releaseBody: "见 CHANGELOG.md"
          releaseDraft: true
          prerelease: false
          args: --target universal-apple-darwin
          includeUpdaterJson: true
```

> 实际实现见 [`.github/workflows/release.yml`](../.github/workflows/release.yml)（universal DMG、draft release、当前未启用签名/公证）。

说明：

- Universal 构建在单个 macOS runner 上交叉编译到两个 target；如遇依赖问题，改为两个 runner 分别构建并在发布页合并。
- `tauri-action` 的输入/环境变量以当前版本为准；M5 时更新。
- 证书/公证/更新私钥全部通过 secrets；不要在日志打印。
- `releaseDraft: true` 先人工验收，再发布。
- 更新源：可以把 `latest.json` 与产物上传到 R2/S3；GitHub Release 也可作为简单起点。

Secrets 清单：

| Secret | 说明 |
|---|---|
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: ...` |
| `APPLE_CERTIFICATE` / `APPLE_CERTIFICATE_PASSWORD` | 无 keychain 的 CI 方案（可选） |
| `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID` | 公证 |
| 或 `APPLE_API_ISSUER` / `APPLE_API_KEY` / `APPLE_API_KEY_PATH` | API key 方案 |
| `TAURI_SIGNING_PRIVATE_KEY` | 更新签名私钥 |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 私钥密码 |

---

## 9. 发布流程（逐项）

1. **版本**：更新 `tauri.conf.json`、`apps/desktop/package.json`、工作区 crate 版本；写 `CHANGELOG.md`。
2. **冻结**：合并 release 分支；CI 绿。
3. **验收**：性能预算、设计验收清单、权限矩阵、插件安全用例、IME/焦点/多屏。
4. **构建**：`pnpm tauri build --target universal-apple-darwin`；确认产物版本/架构。
5. **签名/公证**：Tauri 自动或手动；`spctl` / `stapler validate` 通过。
6. **干净机器**：安装 DMG；首启、授权、热键、搜索、剪贴板、插件、超级面板、退出。
7. **升级测试**：从上一个 beta/正式版升级；数据迁移、TCC、热键、插件数据。
8. **更新源**：上传产物 + `latest.json`；确认 HTTPS/签名/CORS；客户端检查更新。
9. **发布**：GitHub Release（非 draft）+ 官网/公告；附安装说明与隐私说明。
10. **监控第一周**：收集（用户主动提供的）诊断日志；准备回滚。

### 回滚

- 更新源是唯一开关：移除/回退 `latest.json`，或发布一个更高版本号的修复版（推荐，避免降级）。
- 保留上一个正式版 DMG 与签名；官网提供直接下载。
- 插件/数据库迁移必须向前兼容；如果迁移不可逆，发布前备份并在更新说明中提示。

---

## 10. 常见问题

| 现象 | 排查 |
|---|---|
| `tauri dev` 白屏 | CSP 是否阻止 IPC；前端 `beforeDevCommand`/`devUrl` 是否匹配；Web Inspector 看 console |
| 构建缺 capability | 检查 `src-tauri/capabilities/*.json` 与插件默认权限 |
| 热键注册失败 | 冲突：换键；权限：检查辅助功能/输入监控；确认注册在 AppReady 后 |
| 剪贴板读不到 | NSPasteboard 线程/autorelease pool；敏感类型过滤；Secure Input |
| 公证失败 | 未签名嵌套二进制、hardened runtime、证书链；`notarytool log` 查看具体文件 |
| Gatekeeper 拦截 | `spctl -a -vvv`；是否 staple；下载是否被隔离 |
| 更新失败 | `latest.json` 平台键、签名、版本单调、HTTPS、CORS |
| TCC 授权后无效 | bundle id/签名变化导致 TCC 失效；重启应用；重新授权 |
| 无 Dock 导致 Cmd+Q 无效 | 菜单栏「退出」；全局退出快捷键（如需要） |
| 插件加载空白 | 自定义协议 MIME/CSP；iframe sandbox；Web Inspector 检查插件上下文 |

---

## 11. 安全与合规清单

- 不提交证书、私钥、公证密码、更新私钥。
- 不在日志中记录剪贴板内容/查询全文。
- 最小 entitlements；不使用 Apple Events 就不加自动化权限。
- 更新签名私钥离线备份；密钥轮换有迁移方案。
- 发布页附带隐私说明：本地优先、无默认遥测、权限用途。
- 第三方依赖审计：`cargo audit` / `pnpm audit`（CI 可选，M5 引入）。
- 插件市场开启前完成签名/审核/举报与下架流程。

---

## 12. 参考

- Tauri v2 文档：https://v2.tauri.app/
- Tauri Updater：https://v2.tauri.app/plugin/updater/
- Apple Notarization：`xcrun notarytool --help`
- 架构与插件规范：`docs/architecture.md`、`docs/plugin-system.md`
