# Sub-Store 全平台高安全客户端架构设计
**(首发支持 Windows / Android，无缝扩展 macOS / iOS / Linux / OpenWrt)**

## 1. 项目边界、核心安全红线与跨平台演进目标

### 1.1 项目边界（Pure Client-Only）
* **不包含任何 Sub-Store 后端部署或内置节点转换引擎**：后端完全采用用户在远程服务器、VPS、NAS 等环境独立部署的官方 `Sub-Store` 服务。
* **纯安全连接器 + 全功能操作终端**：本工程专注于安全管理多个官方后端连接，100% 承载官方前端的所有业务操作，并从架构底层保障后端路径永不丢失、永不泄露。

### 1.2 最高安全红线（全平台统一贯彻）
1. **后端路径零明文落盘**：所有平台统一使用 `AES-256-GCM` 密文保险箱（`vault.bin` + `.bak`），绝不产生任何明文 JSON 配置文件。
2. **前端视图层零知情（Zero-Knowledge UI）**：无论是桌面/手机 WebView 还是 OpenWrt 浏览器管理页，前端永远只感知虚拟占位地址，**真实服务器 IP/域名与 `SUB_STORE_FRONTEND_BACKEND_PATH` 密钥路径永不下发到前端 JS、URL、`localStorage` 或 F12 网络面板**。
3. **防端口探测与防抓包嗅探**：桌面与移动端采用**零端口进程内 IPC**；OpenWrt 端采用**强会话鉴权受控网关（未登录返回 404 隐身）**；底层发包统一采用纯 Rust `rustls + reqwest` 并强制 `.no_proxy()` 绕过系统代理环境变量。

### 1.3 全平台扩展路线图

| 阶段 | 目标平台 | 交付产物形态 | 宿主运行模式 | 核心代码复用率 |
| :--- | :--- | :--- | :--- | :--- |
| **Phase 1（当前首发）** | **Windows** / **Android** | `.exe` (NSIS/便携) / `.apk` | Tauri v2 原生 GUI | 基准 100% |
| **Phase 2（桌面移动全覆盖）** | **macOS** / **iOS** / **Linux 桌面** | `.dmg` (Universal) / `.ipa` / `.deb` `.AppImage` `.rpm` | Tauri v2 原生 GUI | **> 95%**（仅增补系统密钥链与防截屏平台桥接） |
| **Phase 3（嵌入式路由与无头端）** | **OpenWrt** / **Linux Headless** | `.ipk` + `luci-app-*` / 单文件静态二进制 (`musl`) | 轻量守护进程 (`axum` 内嵌静态前端) | **> 90%**（直接复用 `vault-core` 加密内核与前端桥接层） |

---

## 2. 面向全平台扩展的解耦架构设计（Core-Shell 分离）

为了同时兼容 **有界面的原生客户端（Win / Mac / Linux / Android / iOS）** 与 **无图形界面的路由器系统（OpenWrt）**，决不能把核心加密与转发逻辑写死在 Tauri 命令宏里，也不能让前端代码硬编码依赖 `@tauri-apps/api`。

本方案采用 **“Rust 独立安全内核库 (`vault-core`) + 双模宿主壳 (`tauri-app` / `openwrt-daemon`) + 前端抽象传输层 (`TransportAdapter`)”** 的插件化 Workspace 架构：

```mermaid
flowchart TB
    subgraph FE["前端工作区 (packages/) —— 100% 跨全平台共用"]
        SubStoreUI["upstream/Sub-Store-Front-End<br/>(官方前端 Git Submodule 零侵入)"]
        ShellUI["packages/shell-bridge<br/>多后端盲盒管理抽屉 + 虚拟哨兵注入 + XHR/Fetch 拦截"]
        Adapter{"TransportAdapter 抽象传输接口"}
        TauriTrans["TauriIpcTransport<br/>(Win / Mac / Linux / Android / iOS)"]
        RpcTrans["AuthenticatedRpcTransport<br/>(OpenWrt / LuCI / 无头 Linux)"]
        SubStoreUI --> ShellUI --> Adapter
        Adapter --> TauriTrans
        Adapter --> RpcTrans
    end

    subgraph Core["Rust 核心工作区 (crates/vault-core) —— 纯净跨平台安全内核 (零 GUI 依赖, 支持 musl 静态编译)"]
        VaultEngine["AES-256-GCM 密文双备份引擎 + Argon2id 派生 + Zeroize 内存擦除"]
        BlindModel["只写盲盒模型 (SafeBackendSummary 不可逆掩码)"]
        SecureGateway["防探测 HTTP 网关 (rustls + reqwest no_proxy + 证书指纹锁定 + 响应脱敏)"]
        KeyTrait["trait MasterKeyProvider (平台密钥托管抽象接口)"]
    end

    subgraph Hosts["平台宿主适配层 (apps/)"]
        TauriHost["apps/tauri-client<br/>Windows(.exe) · Android(.apk)<br/>macOS(.dmg) · iOS(.ipa) · Linux(.deb/.AppImage)"]
        OpenWrtHost["apps/openwrt-gateway<br/>OpenWrt(.ipk / LuCI 集成)<br/>单文件静态二进制 (~4MB, 强鉴权会话保护)"]
    end

    TauriTrans <-->|"进程内 IPC (零监听端口)"| TauriHost
    RpcTrans <-->|"HttpOnly 加密会话 RPC (未授权隐身防探测)"| OpenWrtHost
    TauriHost --> Core
    OpenWrtHost --> Core
```

---

## 3. 六大目标平台关键差异与适配矩阵

通过 Rust Trait 接口隔离平台特性，业务代码无需编写繁杂的条件编译分支：

| 平台能力维度 | Windows (`.exe`) | Android (`.apk`) | macOS (`.dmg`) | iOS (`.ipa`) | Linux 桌面 (`.deb`/`.AppImage`) | OpenWrt (`.ipk` / LuCI) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **宿主框架** | Tauri v2 (WebView2) | Tauri v2 (System WebView) | Tauri v2 (WKWebView) | Tauri v2 (WKWebView) | Tauri v2 (WebKitGTK) | Rust `axum` + `rust-embed` 单文件服务 |
| **编译 Target** | `x86_64/aarch64-pc-windows-msvc` | `aarch64/armv7-linux-android` | `universal-apple-darwin` | `aarch64-apple-ios` | `x86_64/aarch64-unknown-linux-gnu` | `x86_64 / aarch64 / mipsel-unknown-linux-musl` |
| **主密钥托管 (`MasterKeyProvider`)** | Windows Credential Locker (DPAPI) | Android Hardware Keystore (TEE) | macOS Keychain (`Security.framework`) | iOS Keychain (`ThisDeviceOnly` + FaceID) | `libsecret` (GNOME/KDE) + `Argon2id` 口令回退 | **路由器硬件特征盐 + 管理员主口令 (`Argon2id`)** |
| **密文存储路径** | `%APPDATA%/.../vault.bin` | `/data/data/.../files/vault.bin` | `~/Library/Application Support/.../vault.bin` | App Sandbox `Library/Application Support/` | `~/.local/share/.../vault.bin` (`0600`) | `/etc/substore-vault/vault.bin` (`chmod 0600`) |
| **通信防探测机制** | 零本地端口 IPC | 零本地端口 IPC | 零本地端口 IPC | 零本地端口 IPC | 零本地端口 IPC | 绑定指定内网接口 + LuCI `ubus`/口令登录态鉴权（未授权全返回 404） |
| **防截屏/防窥屏 (`ScreenShield`)** | `WDA_EXCLUDEFROMCAPTURE` | `FLAG_SECURE` | `NSWindow.sharingType = .none` | 安全图层遮罩 + 后台高斯模糊 + 录屏检测 | 失焦自动模糊遮罩 (`Window Blur Shield`) | 会话空闲自动锁屏（自动擦除路由内存密钥） |
| **TLS 实现** | `rustls`（全平台统一纯 Rust 实现，**彻底摆脱 OpenWrt / Linux / Android 交叉编译 OpenSSL 动态库版本地狱**） | 同左 | 同左 | 同左 | 同左 | 同左（静态编译零外部依赖） |

---

## 4. OpenWrt 平台专项设计说明（如何兼顾轻量与零路径泄露？）

OpenWrt 路由器与桌面/手机最大的区别在于：**路由器本身无屏幕，用户通过局域网电脑/手机浏览器访问路由器管理后台，且路由器闪存（Flash）与内存极其有限（常见仅 128MB~512MB）**。本架构针对 OpenWrt 做了专项预留设计：

### 4.1 极致轻量静态编译（适配软路由与硬路由）
* 由于核心层 `crates/vault-core` 严格禁止依赖 C 语言 `OpenSSL`（改用 `rustls` + `ring`/`aws-lc-rs`）且不依赖任何桌面 GUI 库，可直接交叉编译为 `musl` 纯静态单文件二进制：
  * 经 `strip + LTO + upx` 压缩后，包含完整前端静态网页在内的整个 OpenWrt 可执行文件体积仅 **3.5 ~ 5 MB**，运行时内存占用 **< 15 MB**，完美运行在 `x86_64` 软路由、ARM 开发板（R2S/R4S/R5S）及常见硬路由上。
* 可封装为标准 `.ipk`（或 OpenWrt 24.10+ 新版 `.apk` 包格式）及配套 `luci-app-substore-client` 菜单入口。

### 4.2 OpenWrt 场景下的“路径零泄露、防局域网探测”机制
即使在局域网浏览器打开 OpenWrt 上的客户端页面，依然严格满足安全红线：
1. **隐身鉴权门禁（Anti-Scanner Gate）**：服务启动后处于锁定态。局域网内任何未携带有效加密会话令牌（`HttpOnly; SameSite=Strict`）的探测请求，一律返回无特征的空响应或 `404`（不暴露这是 Sub-Store 客户端，更无法调用转发网关），并内置 IP 级失败速率限制防爆破。
2. **浏览器依然零知情**：即便管理员输入主密码解锁进入管理页，**局域网电脑的浏览器 F12 网络面板、URL 栏与 `localStorage` 中依然看不到任何远程 Sub-Store 后端的真实域名和 `SUB_STORE_FRONTEND_BACKEND_PATH`**！所有真实请求均由路由器上的 Rust 守护进程在内核态直接发往远程后端，脱敏后再回传给局域网浏览器。
3. **固件备份防泄密**：即使他人导出了 OpenWrt 的 `sysupgrade` 配置备份压缩包拿到 `/etc/substore-vault/vault.bin`，由于密钥由管理员启动口令经 `Argon2id` 实时派生（路由器闪存不保存主密钥），离线暴力破解无法还原后端路径。

---

## 5. 架构扩展成本评估（从现阶段到全平台）

得益于上述分层设计，**第一阶段开发 Windows `.exe` 与 Android `.apk` 时即按 Workspace 标准建仓**，后续扩展其他平台无需推翻重写任何业务代码：

* **扩展 macOS (`.dmg`) 与 Linux (`.deb` / `.AppImage`)**：业务代码修改量为 **0**，仅需在 `crates/platform-keyring` 中开启 `apple-native` / `sync-secret-service` 编译特性并在 GitHub Actions 中增加 `macos-latest` 与 `ubuntu-latest` 构建任务。
* **扩展 iOS (`.ipa`)**：执行 `pnpm tauri ios init`，配置 Apple 开发者签名证书与 `iOS Keychain` 权限声明即可直接编译。
* **扩展 OpenWrt (`.ipk`)**：新建轻量入口包 `apps/openwrt-gateway`（约 300 行 `axum` 路由与会话鉴权胶水代码），直接链接现成的 `crates/vault-core` 与前端 `dist/` 产物即可出包。
