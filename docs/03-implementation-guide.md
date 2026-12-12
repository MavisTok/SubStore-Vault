# Sub-Store 全平台高安全客户端实现文档
**(首发构建 EXE / APK，预置 macOS / iOS / Linux / OpenWrt 扩展骨架)**

本文档提供基于 **Cargo Workspace + pnpm Monorepo** 的全平台可扩展工程结构、跨平台抽象接口代码、核心安全模块实现以及多平台交叉编译流水线。

---

## 1. 全平台可扩展工程目录结构 (Monorepo)

从第一天起即将 **Rust 安全内核 (`crates/vault-core`)**、**前端桥接层 (`packages/shell-bridge`)** 与 **各平台宿主壳 (`apps/*`)** 解耦，确保后续接入 macOS、iOS、Linux 与 OpenWrt 时零重构：

```text
sub-store-client/
├── Cargo.toml                         # Rust Workspace 根配置 (统一管理跨平台依赖)
├── pnpm-workspace.yaml                # 前端 Monorepo 工作区配置
├── upstream/
│   └── Sub-Store-Front-End/           # Git Submodule: 官方原版前端源码 (零修改)
│
├── packages/
│   └── shell-bridge/                  # 跨全平台前端安全桥接层 (不硬编码绑定 Tauri)
│       ├── bootstrap.ts               # 虚拟哨兵注入 + 防调试 + 自动识别宿主环境
│       ├── transport/
│       │   ├── types.ts               # TransportAdapter 抽象接口定义
│       │   ├── tauriTransport.ts      # 桌面/移动端实现 (Win/Mac/Linux/Android/iOS 走 IPC)
│       │   └── openwrtRpcTransport.ts # OpenWrt / 无头端实现 (走鉴权加密会话 RPC)
│       ├── interceptors/
│       │   └── xhrBridge.ts           # 将 Axios XHR/Fetch 统一导向当前 TransportAdapter
│       └── components/
│           └── BackendVaultDrawer.vue # 只写盲盒式多后端管理抽屉 (全平台共用 UI)
│
├── crates/
│   └── vault-core/                    # 纯 Rust 核心安全库 (零 GUI 依赖，支持 musl 静态编译)
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── traits.rs              # MasterKeyProvider 与 ScreenShield 跨平台抽象特征
│           ├── crypto.rs              # AES-256-GCM 密文双备份 + Argon2id + Zeroize 内存擦除
│           ├── gateway.rs             # rustls + reqwest(no_proxy) 防探测转发与响应脱敏
│           └── models.rs              # SecretBackendRecord(私有) 与 SafeBackendSummary(脱敏)
│
├── apps/
│   ├── tauri-client/                  # GUI 客户端宿主 (Windows / Android / macOS / iOS / Linux)
│   │   ├── Cargo.toml
│   │   ├── tauri.conf.json
│   │   ├── capabilities/default.json
│   │   └── src/
│   │       ├── lib.rs                 # 对接 vault-core 并暴露 Tauri IPC 命令
│   │       ├── platform_key.rs        # Win DPAPI / Mac&iOS Keychain / Android Keystore / Linux libsecret
│   │       └── platform_shield.rs     # Win / Mac / iOS / Android 系统级防截屏实现
│   │
│   └── openwrt-gateway/               # [后续扩展预留] OpenWrt / 无头 Linux 守护进程宿主
│       ├── Cargo.toml                 # 依赖 vault-core + axum + rust-embed (静态打包前端)
│       ├── files/luci-app/            # OpenWrt LuCI 菜单与 init.d / procd 自启脚本
│       └── src/main.rs                # 强会话鉴权门禁 + 零知情 RPC 路由
│
└── .github/workflows/
    └── build-matrix.yml               # 多平台自动化编译矩阵 (Win/Android 现用 + Mac/Linux/iOS/OpenWrt 预置)
```

---

## 2. 跨平台抽象层实现（支撑无缝扩展的核心）

### 2.1 Rust 跨平台密钥与防护抽象特征 (`crates/vault-core/src/traits.rs`)

`vault-core` 不关心底层是 Windows、iOS 还是 OpenWrt 路由器，只调用标准 Trait：

```rust
use zeroize::Zeroizing;

/// 跨平台主密钥提供者抽象：
/// - Windows: DPAPI / Credential Locker
/// - macOS / iOS: Apple Keychain (Security.framework)
/// - Android: Android Hardware Keystore
/// - Linux Desktop: libsecret (DBus Secret Service)，无桌面环境时自动回退 Argon2id 口令派生
/// - OpenWrt: 路由器网卡硬件特征盐 + 管理员解锁口令经 Argon2id 实时派生（闪存零密钥残留）
pub trait MasterKeyProvider: Send + Sync {
    fn load_or_create_dek(&self, passphrase: Option<&str>) -> Result<Zeroizing<[u8; 32]>, String>;
}

/// 跨平台窗口防截屏/防窥探抽象：
/// - Windows: SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)
/// - macOS: NSWindow.setSharingType(NSWindowSharingNone)
/// - Android: WindowManager.LayoutParams.FLAG_SECURE
/// - iOS: Secure TextEntry Layer + 后台切换高斯遮罩
/// - Linux / OpenWrt: 无操作或前端失焦模糊降级
pub trait ScreenShieldProvider: Send + Sync {
    fn set_capture_protection(&self, enabled: bool) -> Result<(), String>;
}
```

### 2.2 前端跨宿主传输适配器 (`packages/shell-bridge/transport/types.ts`)

前端安全垫片与管理抽屉统一调用 `TransportAdapter`，后续编译到 OpenWrt 时**前端一行代码都不用改**：

```typescript
export interface SafeBackendSummary {
  id: string;
  name: string;
  maskedEndpoint: string;
  isActive: boolean;
  hasCertPin: boolean;
  lastLatencyMs?: number;
  backendVersion?: string;
}

export interface ProxyRequestPayload {
  method: string;
  relativePathAndQuery: string; // 仅含 "/api/subs" 等相对路径，永远不含真实域名与密钥
  headers: Record<string, string>;
  body: string | null;
}

export interface ProxyResponsePayload {
  status: number;
  headers: Record<string, string>;
  body: string;
}

export interface CreateBackendInput {
  name: string;
  origin: string;
  secretPath: string;
  certSha256Pin?: string;
  allowInsecureCert?: boolean;
}

/**
 * 跨平台传输契约：
 * - 在 Windows / Android / macOS / iOS / Linux 下由 TauriIpcTransport 实现（零本地端口 IPC）
 * - 在 OpenWrt / Docker 无头模式下由 OpenWrtRpcTransport 实现（走 HttpOnly 鉴权加密会话）
 */
export interface TransportAdapter {
  listSafeBackends(): Promise<SafeBackendSummary[]>;
  addBackendWriteOnly(input: CreateBackendInput): Promise<SafeBackendSummary>;
  switchActiveBackend(id: string): Promise<void>;
  deleteBackend(id: string): Promise<void>;
  probeAllBackends(): Promise<Record<string, { ok: boolean; latencyMs: number; version?: string }>>;
  proxyRequest(payload: ProxyRequestPayload): Promise<ProxyResponsePayload>;
  copySensitiveWithAutoWipe(virtualUrl: string): Promise<void>;
  exportEncryptedBackup(password: string): Promise<Uint8Array>;
  importEncryptedBackup(password: string, data: Uint8Array): Promise<void>;
}
```

自动宿主环境探测工厂（`packages/shell-bridge/transport/index.ts`）：

```typescript
import type { TransportAdapter } from './types';
import { TauriIpcTransport } from './tauriTransport';
import { OpenWrtRpcTransport } from './openwrtRpcTransport';

export function createPlatformTransport(): TransportAdapter {
  // 检测是否运行在 Tauri 原生容器 (Win / Mac / Linux / Android / iOS)
  if ('__TAURI_INTERNALS__' in window) {
    return new TauriIpcTransport();
  }
  // 否则运行在 OpenWrt / LuCI 受控 Web 守护进程环境
  return new OpenWrtRpcTransport('/__vault_rpc__');
}
```

---

## 3. 核心安全库实现 (`crates/vault-core`)

### 3.1 `Cargo.toml`（确保全平台及 `musl` 交叉编译 100% 通过的关键配置）

> **跨平台避坑关键点**：在交叉编译 Linux ARM、Android 与 OpenWrt (`musl`) 时，C 语言的 `openssl-sys` 是最大的编译失败根源。因此 `vault-core` 强制使用纯 Rust 实现的 `rustls` 与密码学原语，做到**在任何架构 CPU 上零外部 C 动态库依赖一键编译**！

```toml
[package]
name = "substore-vault-core"
version = "1.0.0"
edition = "2021"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"

# 纯 Rust 密码学与内存安全擦除 (兼容 x86_64 / aarch64 / armv7 / mipsel)
aes-gcm = "0.10"
argon2 = "0.5"
hkdf = "0.12"
sha2 = "0.10"
rand = "0.8"
zeroize = { version = "1.8", features = ["derive"] }

# 纯 Rust TLS 与 HTTP 引擎 (禁用 default-features 彻底移除系统 OpenSSL 依赖)
reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "json", "gzip"] }
tokio = { version = "1", features = ["time", "sync"] }
```

### 3.2 密文双备份保险箱与只写盲盒 (`crates/vault-core/src/crypto.rs`)

* **双文件原子写入**：`vault.bin.tmp` -> 备份旧文件至 `vault.bin.bak` -> 原子替换 `vault.bin`，清理任何 WebView 缓存或断电重启均不丢配置。
* **只写盲盒模型**：写入 `SecretBackendRecord` 后，对上层只暴露 `SafeBackendSummary`（不可逆掩码如 `https://su***.com:8443/••••••••`），任何宿主界面均无法回显已存明文路径。
* **内存即时清零**：所有包含真实 `origin` 与 `secret_path` 的结构体均派生 `Zeroize, ZeroizeOnDrop`，切换后端或上锁时自动擦除 RAM 残留。

### 3.3 防探测零知情转发网关 (`crates/vault-core/src/gateway.rs`)

* **强制 `.no_proxy()`**：绕过 Windows / macOS / Linux / Android 系统代理设置与 `HTTP_PROXY` 环境变量，防止请求经过本机 Clash / Surge / Fiddler 时在代理面板日志中打印出 `SUB_STORE_FRONTEND_BACKEND_PATH`。
* **响应与错误全量清洗 (`scrub_secrets`)**：拦截 `reqwest::Error` 与响应正文中的所有真实域名和密钥路径，统一脱敏替换为 `https://vault.substore.internal` 与 `[REDACTED]`，确保前端零知情。

---

## 4. 各平台系统级安全能力落地要点

### 4.1 Windows (`.exe`) & macOS (`.dmg`) & Linux (`.AppImage`/`.deb`)
* **密钥链**：在 `apps/tauri-client/Cargo.toml` 中引入 `keyring = { version = "3", features = ["windows-native", "apple-native", "sync-secret-service"] }`，一套 API 自动对接 Windows DPAPI 凭据管理器、macOS Keychain 与 Linux Secret Service（若精简版 Linux 无桌面密钥环，自动提示启用 `Argon2id` 启动口令锁）。
* **防截屏保护**：
  * Windows：调用 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`；
  * macOS：通过 `objc2` 设置 `ns_window.setSharingType(NSWindowSharingType::None)`，截图与录屏自动隐身。

### 4.2 Android (`.apk`) & iOS (`.ipa`)
* **Android**：
  * `AndroidManifest.xml` 设置 `android:allowBackup="false"`、`android:usesCleartextTraffic="true"`；
  * `MainActivity.kt` 开启 `FLAG_SECURE` 防截屏与后台多任务缩略图遮蔽，并强制 `WebView.setWebContentsDebuggingEnabled(false)`。
* **iOS**：
  * `Info.plist` 配置 `NSAppTransportSecurity -> NSAllowsArbitraryLoads = true`（允许连接家庭内网软路由明文 HTTP 后端）；
  * Keychain 条目属性设为 `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`（禁止随 iCloud 备份同步导出密钥）；
  * 监听 `UIApplication.willResignActiveNotification` 添加毛玻璃遮罩防后台任务卡片窥屏。

### 4.3 OpenWrt (`.ipk` / LuCI 后续扩展)
* 在 `apps/openwrt-gateway` 中使用 `rust-embed` 将前端构建产物 `dist/` 直接编译进二进制文件内部：
  1. 首次访问要求设置管理员口令，使用 `路由器 /etc/machine-id + 网卡 MAC + 管理员口令` 经 `Argon2id` 派生主密钥解封 `/etc/substore-vault/vault.bin`（权限强制校验 `0600`）；
  2. 未通过鉴权前，除登录握手接口外所有路径一律返回 `404 Not Found`，防止局域网扫描器识别服务指纹；
  3. 闲置 15 分钟自动释放内存中的解密状态并重新上锁。

---

## 5. 全平台构建命令速查表

### Phase 1：当前立即使用的构建命令（Windows EXE + Android APK）
```powershell
# 1. 构建 Windows 安装包 (.exe)
pnpm --filter tauri-client tauri build --bundles nsis

# 2. 构建 Android 安装包 (.apk, 64位主流手机)
pnpm --filter tauri-client tauri android build --apk --target aarch64
```

### Phase 2 & 3：后续扩展平台的构建命令
```bash
# 3. 构建 macOS 双架构通用包 (Apple Silicon M系列 + Intel -> .dmg)
pnpm --filter tauri-client tauri build --target universal-apple-darwin

# 4. 构建 iOS 安装包 (.ipa)
pnpm --filter tauri-client tauri ios build --export-method app-store-connect

# 5. 构建 Linux 桌面包 (.deb / .rpm / .AppImage)
pnpm --filter tauri-client tauri build --bundles deb,appimage

# 6. 交叉编译 OpenWrt 软路由/硬路由单文件静态二进制 (零依赖 musl)
cargo zigbuild -p openwrt-gateway --release --target x86_64-unknown-linux-musl
cargo zigbuild -p openwrt-gateway --release --target aarch64-unknown-linux-musl
```
*(注：使用 `cargo-zigbuild` 可在 Windows / Linux / macOS 上一行命令免配交叉工具链直接编译出 OpenWrt `x86_64` 与 `aarch64` 静态包！)*

---

## 6. 多平台 CI/CD 自动化矩阵模板 (`.github/workflows/build-matrix.yml`)

通过开关控制，现阶段默认跑 Windows `.exe` 与 Android `.apk`，后续随时开启 macOS、Linux、iOS 与 OpenWrt 构建：

```yaml
name: Multi-Platform Secure Build

on:
  push:
    tags: ['v*']
  workflow_dispatch:
    inputs:
      enable_extended_platforms:
        description: '是否同时编译 macOS / Linux / OpenWrt 扩展平台包'
        type: boolean
        default: false

jobs:
  # ==================== Phase 1: 首发核心平台 ====================
  build-windows-exe:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
        with: { submodules: recursive }
      - uses: pnpm/action-setup@v4
        with: { version: 9 }
      - uses: actions/setup-node@v4
        with: { node-version: 20, cache: 'pnpm' }
      - uses: dtolnay/rust-toolchain@stable
      - run: pnpm install
      - run: pnpm --filter tauri-client tauri build --bundles nsis
      - uses: actions/upload-artifact@v4
        with:
          name: Windows-x64-EXE
          path: apps/tauri-client/target/release/bundle/nsis/*.exe

  build-android-apk:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with: { submodules: recursive }
      - uses: pnpm/action-setup@v4
        with: { version: 9 }
      - uses: actions/setup-node@v4
        with: { node-version: 20, cache: 'pnpm' }
      - uses: actions/setup-java@v4
        with: { distribution: 'temurin', java-version: '17' }
      - uses: android-actions/setup-android@v3
      - run: sdkmanager "ndk;26.3.11579264" "platforms;android-34" "build-tools;34.0.0"
      - uses: dtolnay/rust-toolchain@stable
        with: { targets: aarch64-linux-android }
      - run: pnpm install
      - run: pnpm --filter tauri-client tauri android build --apk --target aarch64
        env:
          NDK_HOME: ${{ env.ANDROID_HOME }}/ndk/26.3.11579264
      - uses: actions/upload-artifact@v4
        with:
          name: Android-arm64-APK
          path: apps/tauri-client/gen/android/app/build/outputs/apk/**/*.apk

  # ==================== Phase 2 & 3: 随时按需开启的扩展平台 ====================
  build-desktop-extended:
    if: ${{ inputs.enable_extended_platforms == true }}
    strategy:
      fail-fast: false
      matrix:
        include:
          - os: macos-latest
            target: universal-apple-darwin
            bundles: dmg
          - os: ubuntu-22.04
            target: x86_64-unknown-linux-gnu
            bundles: deb,appimage
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
        with: { submodules: recursive }
      - if: matrix.os == 'ubuntu-22.04'
        run: |
          sudo apt-get update
          sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libsecret-1-dev
      - uses: pnpm/action-setup@v4
        with: { version: 9 }
      - uses: actions/setup-node@v4
        with: { node-version: 20, cache: 'pnpm' }
      - uses: dtolnay/rust-toolchain@stable
        with: { targets: 'aarch64-apple-darwin,x86_64-apple-darwin,x86_64-unknown-linux-gnu' }
      - run: pnpm install
      - run: pnpm --filter tauri-client tauri build --target ${{ matrix.target }} --bundles ${{ matrix.bundles }}

  build-openwrt-musl:
    if: ${{ inputs.enable_extended_platforms == true }}
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with: { submodules: recursive }
      - uses: dtolnay/rust-toolchain@stable
        with: { targets: 'x86_64-unknown-linux-musl,aarch64-unknown-linux-musl' }
      - uses: goto-bus-stop/setup-zig@v2
      - run: cargo install cargo-zigbuild
      - run: |
          cargo zigbuild -p openwrt-gateway --release --target x86_64-unknown-linux-musl
          cargo zigbuild -p openwrt-gateway --release --target aarch64-unknown-linux-musl
```
