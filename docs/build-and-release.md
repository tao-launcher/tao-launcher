# Tao Launcher 开发、构建与发布手册

- 状态：当前通过 GitHub Actions 自动构建并发布临时签名（ad hoc）的通用 macOS DMG 与源码 ZIP；Developer ID 签名、公证与自动更新待接入。
- 版本相关：具体配置以仓库中的 `apps/desktop/src-tauri/tauri.conf.json`、`rust-toolchain.toml` 与 `.github/workflows/` 为准。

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

## 2. 本地开发

```bash
pnpm install
cargo fetch

# 前端 + Tauri 联调
pnpm dev                 # 根脚本 → pnpm --filter @tao/desktop tauri dev
```

调试：

- 前端：Tauri 开发模式打开 Web Inspector。
- 插件：修改内置示例后通过「重载插件」刷新；`TAO_DEV_SHOW=1` 可在启动时直接显示面板，`TAO_DEV_KEEP_OPEN=1` 可阻止失焦自动隐藏。

常用检查（与 `.github/workflows/ci.yml` 一致）：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --filter @tao/plugin-sdk build
pnpm --filter @tao/plugin-sdk check:example
pnpm --filter @tao/desktop test
pnpm --filter @tao/desktop build
```

---

## 3. 构建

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
target/universal-apple-darwin/release/bundle/
├── dmg/Tao Launcher_0.1.0_universal.dmg
└── macos/Tao Launcher.app
```

注意：

- Universal 构建更慢，签名/公证只对最终产物做一次。
- 首次构建前安装 `@tauri-apps/cli` 与 Rust 依赖。
- 构建机需要 macOS；Windows/Linux 交叉构建不在 v1 范围。

---

## 4. 签名、公证与 DMG

### 4.1 证书

需要 Apple Developer Program 的 **Developer ID Application** 证书（不是 Mac App Distribution，除非上架 App Store）。

```bash
security find-identity -v -p codesigning
# 输出应包含 "Developer ID Application: Your Name (TEAMID)"
```

CI 使用 base64 的 `.p12` 或导入临时 keychain；不要提交证书到仓库。

### 4.2 Tauri 自动签名/公证（推荐）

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
codesign --verify --deep --strict --verbose=2 "Tao Launcher.app"
spctl -a -vvv -t exec "Tao Launcher.app"
```

### 4.3 手动公证（Tauri 自动公证失败时）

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

### 4.4 验收

- 在**干净** macOS（无开发证书、未运行过 Tao Launcher）上安装。
- 首次启动不触发 Gatekeeper 阻止；系统设置隐私页出现 Tao Launcher。
- 辅助功能/完全磁盘访问授权后功能生效；更新后 TCC 状态检查。
- `codesign -dv --verbose=4` 显示 Developer ID 与 hardened runtime。
- 公证日志无 error；`spctl` accepted。

---

## 5. 自动更新

### 5.1 生成密钥

```bash
pnpm tauri signer generate -w ~/.tao/updater.key
```

- 公钥写入 `tauri.conf.json` 的 `plugins.updater.pubkey`。
- 私钥与密码只放 CI secrets / 本地钥匙串，永不入库。
- 密钥丢失将导致老版本无法验证新更新；备份离线保存。

### 5.2 更新产物与 latest.json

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

### 5.3 更新流程

菜单栏「检查更新…」或启动后静默检查（可关）。下载 → 验签 → 安装 → 重启。失败保留当前版本并提示；不阻塞使用。

---

## 6. GitHub Actions

### 6.1 检查

[CI 工作流](../.github/workflows/ci.yml) 在拉取请求中运行，也由[发布工作流](../.github/workflows/release.yml) 调用。它检查 Rust 格式、Clippy、工作区测试、插件 SDK 与示例的一致性、前端测试和生产构建。拉取请求只执行检查。

### 6.2 自动发布

推送到 `master` 或推送与 `apps/desktop/src-tauri/tauri.conf.json` 版本匹配的 `v*` 标签时，检查通过后会在 macOS 上构建并自动公开发布。工作流将本地构建的 DMG 复制为不含空格的发布文件，避免 GitHub 改写文件名。应用名仍为 `Tao Launcher.app`。

| 附件 | 内容和校验 |
|---|---|
| `TaoLauncher_<版本>_universal.dmg` | 通用 macOS 应用。用 `lipo` 核对 arm64 和 x86_64 架构，用 `hdiutil verify` 验证上传的镜像。 |
| `TaoLauncher_<版本>_source.zip` | 用 `git archive` 从本次构建的提交导出所有跟踪文件，用 `unzip -tq` 校验。 |

[GitHub 还会自动提供 ZIP 和 tar.gz 两个源码下载链接](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)。它们独立于上表的两个附件。

- 首次发布使用 `v<版本>`。同版本的新提交使用 `v<版本>-build.<12 位提交号>`，保留原标签和已发布附件。
- 手动推送的版本标签必须与应用版本一致。工作流会确认 Release 已公开、仅有两个指定名称的附件且文件均非空。校验已有 Release 时也接受旧文件名 `Tao.Launcher_<版本>_universal.dmg`，不会覆盖已有附件。
- 安装包使用 ad hoc 临时签名，尚未接入 Developer ID 和 Apple 公证。发布所需的 GitHub 令牌由 Actions 提供。

### 6.3 后续接入 Developer ID、公证和自动更新时可用的 Secrets

| Secret | 说明 |
|---|---|
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: ...` |
| `APPLE_CERTIFICATE` / `APPLE_CERTIFICATE_PASSWORD` | 无 keychain 的 CI 方案（可选） |
| `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID` | 公证 |
| 或 `APPLE_API_ISSUER` / `APPLE_API_KEY` / `APPLE_API_KEY_PATH` | API key 方案 |
| `TAURI_SIGNING_PRIVATE_KEY` | 更新签名私钥 |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 私钥密码 |

---

## 7. 后续正式签名与自动更新的发布清单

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

## 8. 常见问题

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

## 9. 安全与合规清单

- 不提交证书、私钥、公证密码、更新私钥。
- 不在日志中记录剪贴板内容/查询全文。
- 最小 entitlements；不使用 Apple Events 就不加自动化权限。
- 更新签名私钥离线备份；密钥轮换有迁移方案。
- 发布页附带隐私说明：本地优先、无默认遥测、权限用途。
- 第三方依赖审计：`cargo audit` / `pnpm audit`（CI 可选，M5 引入）。
- 插件市场开启前完成签名/审核/举报与下架流程。

---

## 10. 参考

- Tauri v2 文档：https://v2.tauri.app/
- Tauri Updater：https://v2.tauri.app/plugin/updater/
- Apple Notarization：`xcrun notarytool --help`
- 实现状态与插件规范：[implementation-status.md](implementation-status.md)、[plugin-system.md](plugin-system.md)
