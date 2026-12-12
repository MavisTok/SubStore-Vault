# Sub-Store 客户端数据安全与防路径探测专项方案

> **最高安全红线**：后端地址（IP/域名/端口）尤其是核心鉴权凭证 `SUB_STORE_FRONTEND_BACKEND_PATH`（密钥路径），在**静态存储、运行内存、前端 WebView、本机进程环境、网络传输及交互输出**全生命周期内，绝不允许以明文落盘，且绝不允许被本机其他程序、抓包工具、前端脚本或物理窥探手段探测还原。

---

## 1. 全景威胁建模（路径可能从哪里泄露或被探测？）

在常规客户端（如普通 Electron/Tauri 套壳或浏览器 PWA）中，存在 **7 条隐蔽的泄密与被探测通道**，本方案逐一将其彻底封死：

| 编号 | 攻击/探测向量 | 常规套壳方案为何会泄密？ | 本方案的根治手段 |
| :--- | :--- | :--- | :--- |
| **T1** | **WebView 缓存与 LevelDB 磁盘扫描** | 将真实 URL 写入 `localStorage` 或 `?api=`，Chromium 会在磁盘 `Local Storage/leveldb` 目录生成**明文文件**，用文本搜索即可直接提取路径。 | **前端零知情虚拟网关**：WebView 全程只注入固定虚拟地址 `https://vault.substore.internal`，真实路径**永不进入 WebView 进程与缓存**。 |
| **T2** | **配置文件明文落盘 / 手机备份提取** | 原生配置存为明文 `backends.json`，或 Android 允许 `adb backup` 导出私有目录。 | **硬件密钥链 + AES-256-GCM 密文保险箱** (`vault.bin`) + 可选启动主密码 (`Argon2id`) + Android `allowBackup="false"`。 |
| **T3** | **本机端口扫描探测 (Localhost Probing)** | 在本地启动 `127.0.0.1:xxxx` 代理转发请求，本机其他软件或网页扫端口即可免鉴权蹭用或探测后端。 | **零端口架构 (Zero-Port IPC)**：不监听任何 TCP/UDP 端口，`netstat` 零暴露，仅走进程内受控 IPC 通道。 |
| **T4** | **系统代理日志与抓包软件 (MitM)** | HTTP 客户端默认跟随系统代理（如 Clash/Fiddler/Charles），代理日志会直接打印完整请求路径；伪造证书可抓包解密。 | **强制绕过系统代理 (`no_proxy`) + TLS 证书指纹锁定 (Cert Pinning)**：检测到非授信证书在 TLS 握手阶段直接熔断，**首行 HTTP 路径尚未发出即终止**。 |
| **T5** | **前端 UI 回读、F12 调试与外部 Referer** | 编辑界面回显明文路径；外部图标 `<img>` 请求通过 `Referer` 头把 `?api=密钥` 发给第三方服务器；生产包未关 F12。 | **只写不读密钥模型 (Write-Only Secret)** + 全局 `no-referrer` + Release 彻底移除 DevTools 调试能力。 |
| **T6** | **异常报错信息与内存残留转储** | Rust `reqwest` 网络报错默认在 Error 字符串中附带完整请求 URL，弹窗即泄密；切换/退出后内存未擦除。 | **异常消息脱敏清洗器**（剔除一切 URL 敏感片段）+ Rust `ZeroizeOnDrop` 内存覆写清零。 |
| **T7** | **截屏录屏、剪贴板监听与明文备份** | 远程桌面/恶意软件截屏、输入法读取剪贴板历史、导出的备份文件是明文 JSON。 | 系统级防截屏 (`WDA_EXCLUDEFROMCAPTURE` / `FLAG_SECURE`) + 敏感剪贴板 30 秒自动焚毁 + 强制 `Argon2id` 加密导出 `.ssvault`。 |

---

## 2. 核心安全架构：前端零知情虚拟网关 (Zero-Knowledge Phantom Gateway)

这是保障路径**“既不因清理缓存丢失，又绝不可能从前端泄露”**的核心设计：

```mermaid
flowchart LR
    subgraph WebView["不可信边界：WebView 前端层 (零敏感信息)"]
        UI["Sub-Store 官方前端 UI"]
        Bridge["XHR / Fetch 拦截桥"]
        LS[("WebView LocalStorage<br/>仅存: https://vault.substore.internal")]
        UI <--> LS
        UI -->|"请求 https://vault.substore.internal/api/subs"| Bridge
    end

    subgraph SecureCore["可信边界：Rust 原生安全内核 (编译态二进制)"]
        IPC["受控 IPC 网关<br/>(仅接收相对路径 /api/...)"]
        Mem["受保护内存态 (ZeroizeOnDrop)<br/>仅解锁后驻留当前后端真实凭证"]
        Keystore["系统安全模块<br/>Windows DPAPI / Credential Locker<br/>Android Hardware Keystore"]
        Vault[("磁盘密文保险箱 vault.bin<br/>AES-256-GCM 全量加密")]
        Net["安全 HTTP 引擎 (Reqwest)<br/>no_proxy 直连 + TLS 证书指纹校验 + 错误脱敏"]
    end

    Remote["用户独立部署的官方 Sub-Store 后端<br/>https://real-host:port/SecretPath/api/subs"]

    Bridge <-->|"进程内 IPC (零本地端口监听)"| IPC
    IPC --> Mem
    Keystore -->|"释放主密钥 DEK"| Vault
    Vault -->|"解密加载"| Mem
    Mem -->|"内核态拼接真实路径"| Net
    Net <-->|"加密直连 (阻断抓包)"| Remote
```

### 关键安全特性拆解

1. **WebView 彻底与真实路径绝缘**：
   * 无论你保存了 1 个还是 20 个后端，注入给 `Sub-Store-Front-End` 的连接地址**永远固定为 `https://vault.substore.internal`**。
   * 当你在多后端面板点击“切换到后端 B”时，Rust 内核仅在内部切换激活指针 `active_profile_id = B`，然后通知前端刷新页面重新拉取 `https://vault.substore.internal/api/subs`。
   * **效果**：即使黑客完全攻陷 WebView、植入恶意 JS 算子、翻遍整个 Chromium 缓存文件夹，除了 `https://vault.substore.internal` 这个虚构字符串外，**拿不到任何半个字节的真实 IP、域名或 `SUB_STORE_FRONTEND_BACKEND_PATH`**！

2. **多后端管理面板采用“只写盲盒”交互 (Write-Only UI)**：
   * 用户在“新增后端”表单中输入 `地址` 和 `密钥路径` 后，数据通过 IPC 直接送入 Rust 加密入库，前端表单立即清空销毁。
   * Rust 返回给管理列表展示的数据结构 `SafeBackendSummary` **物理裁掉了 `origin` 和 `secretPath` 字段**，仅返回：
     * `id`: `"uuid-..."`
     * `name`: `"主力 VPS"`（用户自定义代号）
     * `maskedEndpoint`: `"https://***.example.com:8443/••••••••"`（由 Rust 完成不可逆掩码后再发给前端展示）
   * **禁止回显**：编辑已有后端时，密钥路径输入框显示占位符 `（已加密保护，留空则保持原密钥不变）`，没有任何前端接口可以读出已保存的明文路径。

---

## 3. 存储加密与防破解设计

### 3.1 双层密钥体系 (Envelope Encryption)

```mermaid
flowchart TD
    HW["硬件/系统根信任<br/>Windows Credential Manager (DPAPI)<br/>Android Keystore System"] --> KEK1["系统设备密钥 (Device KEK)"]
    PIN["可选：用户启动口令 / PIN 码"] -->|"Argon2id (64MB 内存硬化, 3 轮迭代)"| KEK2["口令派生密钥 (User KEK)"]
    KEK1 & KEK2 -->|"HKDF-SHA256 混合封装"| DEK["数据加密主密钥 (256-bit DEK)"]
    DEK -->|"AES-256-GCM (随机 96-bit Nonce + Auth Tag)"| Cipher["vault.bin / vault.bin.bak 密文文件"]
```

* **防拷走解密**：`vault.bin` 本身不含密钥。恶意程序即便拷走 `%APPDATA%` 下的 `vault.bin`，脱离当前 Windows 登录账户的 DPAPI 上下文或 Android 硬件 TEE 芯片，密文等同于随机乱码。
* **防同机静默窃取（可选启动口令锁）**：开启“应用安全锁”后，密钥必须结合用户实时输入的口令经 `Argon2id` 派生才能解封 `vault.bin`。软件最小化超时后自动擦除 Rust 内存中的明文凭证并重新上锁。
* **防篡改校验**：`AES-256-GCM` 自带 128-bit 完整性认证标签（Authentication Tag），任何针对密文文件的字节篡改都会在解密阶段直接拒绝。

---

## 4. 网络防探测与防抓包机制

### 4.1 默认绕过系统代理 (`no_proxy`)
在代理工具重度使用者的设备上，系统往往常驻开启了本地 HTTP/SOCKS 代理（如 Clash 系统代理 `127.0.0.1:7890` 或抓包工具 Fiddler `127.0.0.1:8888`）。
* 若不加限制，客户端请求 Sub-Store 后端时会经过本地代理，导致**完整后端 URL 和密钥路径直接以明文记录在代理软件的“连接（Connections）”面板与日志文件中**！
* **强制策略**：Rust `reqwest::Client` 默认启用 `.no_proxy()` 绕过所有系统环境变量代理与 PAC 脚本，直接走网卡发起连接（若某个后端确实需要走特定隧道访问，仅允许在该后端配置中显式指定独立代理地址）。

### 4.2 TLS 证书指纹锁定 (Certificate SPKI Pinning)
针对 `https://` 部署的后端（包含自签名证书后端）：
* 首次连接或手动配置时，可记录服务端证书的 **SHA-256 指纹**。
* 后续每次发包在自定义 TLS 验证器中比对证书指纹：若有人在本机使用 Reqable / Charles / Proxyman / Fiddler 安装根证书进行 HTTPS 中间人解密抓包，**TLS 握手在客户端发送 `GET /SecretPath/...` 报文之前就会立即中断报错**，抓包工具连一行 HTTP Path 都抓不到！
* **强烈建议**：对于公网后端，建议配合 HTTPS 部署；对于家庭内网 HTTP 后端，建议通过 WireGuard / Tailscale 虚拟局域网 IP 访问，防止局域网 ARP 嗅探。

---

## 5. 输出侧与运行时系统级加固清单

1. **错误与响应全量脱敏 (`scrub_sensitive_text`)**：
   * 在 Rust 返回任何 HTTP 错误、状态文本或响应内容给前端前，自动扫描并抹除当前激活后端的 `origin`、`host` 与 `secret_path` 字符串，替换为 `[PROTECTED_ENDPOINT]`。
2. **订阅链接安全分发与剪贴板自毁**：
   * 推荐在 Sub-Store 中使用 **Share（分享令牌）功能** 生成不含管理路径 `secretPath` 的客户端拉取链接。
   * 当用户在前端点击“复制链接”或“一键导入 Clash”时，前端传递的仅是 `https://vault.substore.internal/download/xxx`；由 Rust 原生层在内核态替换为真实地址后**直接写入系统剪贴板或唤起外部客户端**，不回传给 WebView。
   * 写入剪贴板后启动 **30 秒倒计时线程自动清空剪贴板**（仅当剪贴板内容仍为该链接时清空），并在 Android 13+ 附加 `EXTRA_IS_SENSITIVE` 标志屏蔽系统剪贴板弹窗预览。
3. **全平台系统级防窥屏 / 防截屏适配**：
   * **Windows (`.exe`)**：调用 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`，截图软件、OBS 录屏、远程桌面均呈纯黑画面。
   * **Android (`.apk`)**：在 `MainActivity` 启用 `FLAG_SECURE`，禁止截屏录屏及后台多任务视图缩略图。
   * **macOS (`.dmg`)**：设置 `NSWindow.sharingType = .none`，屏蔽系统截图与屏幕共享捕获。
   * **iOS (`.ipa`)**：利用安全输入图层遮蔽截屏，监听录屏状态与切换后台事件自动叠加毛玻璃遮罩。
   * **Linux 桌面 / Web 端**：窗口失焦自动触发界面高斯模糊锁屏遮罩。
4. **生产环境反调试封闭**：
   * `Cargo.toml` 生产构建严禁开启 `tauri/devtools`；
   * WebView 注入按键与右键拦截，彻底关闭 `F12`、`Ctrl+Shift+I`、`chrome://inspect` 及 Safari Web Inspector 远程调试接口。

---

## 6. 多平台扩展（macOS / iOS / Linux / OpenWrt）安全一致性保障

当项目从 Windows / Android 扩展至全平台（尤其是无图形界面的 **OpenWrt 路由器**）时，安全等级绝不降级：

| 扩展平台 | 密钥硬件/系统锚点 | 防窃取与防探测特殊加固策略 |
| :--- | :--- | :--- |
| **macOS** | Apple Keychain (`Security.framework`) | 开启 Hardened Runtime 与 App Sandbox，禁止其他非签名进程注入 (`task_for_pid` 保护内存)。 |
| **iOS** | iOS Keychain (`Secure Enclave` / `ThisDeviceOnly`) | 标记 `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`，**禁止密钥随 iTunes/iCloud 备份导出到其他设备**；可绑定 FaceID/TouchID 解锁。 |
| **Linux 桌面** | `libsecret` (GNOME Keyring / KWallet) | `vault.bin` 强制校验文件权限为 `0600`；若处于无密钥环的轻量桌面环境，强制启用 `Argon2id` 启动口令派生，绝不退化为明文存储。 |
| **OpenWrt 路由器** | 设备特征盐 + 管理员主密码 (`Argon2id`) | 1. **防固件备份泄密**：路由器闪存不存密钥，`sysupgrade` 备份拷走 `/etc/substore-vault/vault.bin` 无法离线解密；<br/>2. **防内网端口扫描**：未通过口令/LuCI 会话鉴权的请求一律返回无特征 `404`（隐身门禁 + IP 速率限制防爆破）；<br/>3. **局域网浏览器零知情**：即便管理员在浏览器解锁操作，远程后端的真实域名与 `SUB_STORE_FRONTEND_BACKEND_PATH` 仍只驻留在路由器 Rust 进程内存中（闲置 15 分钟自动 `zeroize` 擦除上锁），永不下发至浏览器！ |
