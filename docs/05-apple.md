# Mac 和 iPhone

项目使用 Tauri 2、WKWebView 和 Rust。上游 Vue 子模块保持在仓库锁定的版本。Apple 构建以 macOS 13 和 iOS 15 为最低部署版本，原生液态玻璃在 macOS 26 和 iOS 26 起启用。请用包含 26 或更高版本 SDK 的 Xcode 编译。

## 首次使用

1. 在保险箱填写连接名称。需要绑定 HTTPS 证书指纹时先展开「高级安全与校验选项」。
2. 点击「输入地址并保存」，在系统安全窗口输入后端完整 URL 或含 `?api=` 的配置链接。默认先验证连接再保存。编辑已有记录时，勾选「更换连接地址」才会再次打开系统窗口。
3. 更换设备前，在「加密备份与恢复」导出 `.ssvault`。系统密钥与本机绑定。重新签名的 Mac 应用可能再次请求钥匙串授权。

## 编译

在 Apple Silicon Mac 上准备 Rust stable、Node.js、Corepack、完整 Xcode、XcodeGen、CocoaPods 和 libimobiledevice。首次构建从仓库根目录运行以下命令。

```sh
git submodule update --init --recursive
corepack pnpm install --frozen-lockfile
corepack pnpm --dir upstream/Sub-Store-Front-End install --frozen-lockfile
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo test --locked -p substore-vault-core
node --test packages/shell-bridge/transport.test.mjs
```

### macOS

```sh
corepack pnpm --filter tauri-client tauri build --bundles app
open "target/release/bundle/macos/SubStore Vault.app"
```

要生成磁盘映像，可使用 `--bundles app,dmg`。本地临时签名仅用于测试。对外发布前还需 Developer ID 签名和公证。

### iPhone 模拟器

先在 Xcode 启动一台 iPhone 模拟器。以下步骤适用于仅启动一台模拟器的环境。脚本会在缺少工程时初始化 `apps/tauri-client/gen/apple/tauri-client.xcodeproj`。生成的工程包含本机工具路径，持久配置应写在生成目录以外。

```sh
corepack pnpm --filter tauri-client tauri ios build --ci --target aarch64-sim --archive-only
archive=apps/tauri-client/gen/apple/build/tauri-client_iOS.xcarchive
xcrun simctl install booted "$archive/Products/Applications/SubStore Vault.app"
xcrun simctl launch booted io.substore.vault
```

保留 Xcode 给模拟器生成的本地签名。使用 `--no-sign` 可能导致钥匙串不可用。模拟器和真机归档共用输出目录，需要同时保留时先复制归档。

### iPhone 真机

仅检查编译和链接时使用以下命令。此归档没有设备签名，不能直接安装。

```sh
corepack pnpm --filter tauri-client tauri ios build --ci --target aarch64 --no-sign --archive-only
```

在 Xcode 配置 Apple 开发团队、签名证书和匹配 `io.substore.vault` 的描述文件后，在终端设置 `APPLE_DEVELOPMENT_TEAM` 为团队 ID，再执行以下命令。若团队使用其他 App ID，需同步修改 Tauri 的 identifier 并重新生成工程。更改标识会改变应用数据目录和钥匙串服务名。

```sh
corepack pnpm --filter tauri-client tauri ios build --target aarch64 --export-method debugging
```

## 实现与验证边界

- `apps/tauri-client/apple/Vault.m` 使用 Security.framework 读取或新建设备密钥，钥匙串报错时不会覆盖已有密钥；同时为 Mac 配置沉浸式全尺寸透明标题栏窗口与全屏自适应顶距，为 iOS 优化 WebView 滚动与键盘交互。安全地址输入面板在 Mac 使用 `NSGlassEffectView`、在 iPhone 使用紧凑型半屏面板与 `UIGlassEffect`（均支持一键粘贴与明密文切换，旧系统自动回退到系统模糊材质）。
- `src/platform.rs` 通过 Tauri 主线程接口配置原生窗口并打开安全地址面板，输入直接传给 Rust。Apple 端拒绝从网页的 `add_backend` 参数接收明文地址。名称、证书指纹、启动口令和备份口令仍由 Vue 表单处理。
- `packages/shell-bridge/apple.css` 构建分层液态玻璃视觉与双端响应式布局（浮动玻璃控制栏、液滴高亮态、通透卡片层、主题明暗自动联动、状态栏渐进柔化及移动端单行横向滤镜胶囊），沿用上游全部配色主题，并适配安全区、减少透明度和减少动态效果。仅 Apple 宿主启用。未配置或锁定时先显示保险箱，避免无连接时触发网络错误提示。
- 本地验证应覆盖首次打开、取消输入、深浅色、退出重开以及已开启启动口令的解锁流程。真实服务器连通性、文件导入导出和真机签名需另行验证。请仅用专门的测试后端运行会写入数据的端到端测试。
