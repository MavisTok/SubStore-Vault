# SubStore Vault

SubStore Vault 是一个连接自建 [Sub-Store](https://github.com/sub-store-org/Sub-Store) 后端的客户端。可以管理单条订阅和组合订阅、编辑文件、切换后端，并通过加密备份迁移连接配置。使用前需要准备可访问的 Sub-Store 后端和完整连接地址。

[最新统一版](https://github.com/MavisTok/SubStore-Vault/releases/latest) · [历史版本](https://github.com/MavisTok/SubStore-Vault/releases) · [源码构建](#源码构建) · [Apple 平台指南](./docs/05-apple.md)

## 下载

| 平台 | 安装包 | 使用说明 |
| --- | --- | --- |
| Mac · Apple Silicon | [DMG](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SubStore-Vault-macOS-arm64.dmg) | macOS 13 及以上。本地临时签名，未经 Apple 公证，系统可能阻止打开。 |
| iPhone · ARM64 | [未签名 IPA](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SubStore-Vault-iPhone-unsigned.ipa) | iOS 15 及以上。安装前需要开发者签名和匹配的描述文件。 |
| iOS 模拟器 · ARM64 | [模拟器 ZIP](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SubStore-Vault-iOS-Simulator-arm64.zip) | 供 Apple Silicon Mac 上的 Xcode 模拟器使用。解压后将应用拖入已启动的模拟器。 |
| Windows · x64 | [EXE](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SubStore-Vault-windows-x64-setup.exe) | 需要 WebView2。 |
| Android | [ARM64 APK](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SubStore-Vault-android-arm64.apk) · [通用 APK](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SubStore-Vault-android-universal.apk) | 优先选择与设备匹配的架构。设备需要支持硬件保护的 AES 密钥。 |

下载 [SHA256SUMS.txt](https://github.com/MavisTok/SubStore-Vault/releases/latest/download/SHA256SUMS.txt) 校验同一版本的安装包。

## Mac 和 iPhone 界面

Mac 窗口可从顶部空白处、工具栏标题或按钮之间的空隙拖动，双击可缩放窗口。进入全屏后会隐藏拖动区并调整顶部间距。iPhone 顶栏避开状态栏，筛选项可横向滑动。两端都支持浅色和深色主题。系统地址输入面板在 macOS 26 和 iOS 26 及以上使用原生液态玻璃，旧版系统使用模糊背景。

<p align="center">
  <img src="./docs/images/apple-mac.png" width="71%" alt="Mac 浅色布局，侧栏与订阅工具栏顶部对齐">
  <img src="./docs/images/apple-iphone.png" width="21%" alt="iPhone 布局，顶部筛选条和底部浮动导航">
</p>

以上为使用示例数据渲染的 WebKit 布局预览。[查看 Mac 深色双栏布局](./docs/images/apple-mac-dark.png)

## 首次连接和迁移

1. 打开「后端保险箱」，为连接取一个便于识别的名称。若要固定 HTTPS 证书，请在高级选项中填写从可信渠道取得的叶证书 DER 的 SHA-256 指纹，共 64 位十六进制字符。
2. 输入带密钥路径的完整后端地址，也可以使用含 `?api=` 的配置链接。在 Mac 和 iPhone 上点击「输入地址并保存」，在系统窗口里输入地址。默认会在保存前验证连接。
3. 在订阅管理页面确认列表加载成功。需要使用其他后端时，在保险箱的已保存列表中切换。
4. 换机、卸载或更换签名前，先在「备份与恢复」导出 `.ssvault`，并妥善保管备份口令。新设备导入时需要同一口令。

## 预览节点和选择图标

- 点击单条或组合订阅卡片，在「预览/拷贝订阅」中点击目标格式旁的眼睛。应用会直接显示该格式的订阅内容，支持刷新、翻页和关闭。旁边的复制按钮仍用于复制订阅地址。预览和复制使用相同的格式和选项，部分格式会显示 Base64 编码的原文。
- 编辑订阅时，点击图标或「图标链接」左侧按钮打开图标仓库。仓库列表通过本机网络读取，支持搜索、切换和添加自定义仓库。建议使用 HTTPS 仓库，图标图片需使用 HTTPS。若加载失败，请检查网络和应用里的 GitHub 代理设置。

## 本机拉取订阅

如果后端所在地区无法下载订阅，而手机或电脑可以访问订阅源，可用本机网络获取文件，再保存到当前 Sub-Store 后端。

1. 新建或编辑**单条订阅**。有分栏时点「内容」。远程订阅可直接使用原链接，本地订阅也可以粘贴一个链接。订阅源有 User-Agent 要求时，在远程订阅表单填写，默认使用 `Clash.Meta`。
2. 点「本机拉取」。设备直连订阅源，将下载的文本交给当前后端预览。预览请求不附带原链接。检查解析出的节点数，选择是否在后端保留完整链接（可能含密钥）。新建时默认不保留，编辑已有链接时默认保留。
3. 点「应用到编辑器」，确认内容后点「保存」。应用会切换到「本地订阅」并关闭来源合并。拉取失败或取消预览不会替换编辑器原内容。保留原订阅名称，已有下载地址和组合订阅即可继续使用。
4. 其他设备刷新同一后端的订阅，或在代理软件中更新对应的 Sub-Store 下载地址。保存的是本次拉取的内容，订阅源变化后需再次手动拉取并保存。保留链接后可直接在本地订阅中再次拉取。

每次支持一个公网 HTTP 或 HTTPS 链接，建议使用 HTTPS。本机最多下载 32 MiB 的 UTF-8 文本。大文件默认折叠，可直接保存或展开编辑。支持的节点格式取决于后端解析器。请求不使用系统 HTTP 代理或后端代理设置，设备的 VPN、网络路由和订阅源访问策略仍会影响结果。

若预览时后端返回 HTTP 413，客户端会尝试从常见的 Clash YAML 配置中提取完整的 `proxies` 节点列表，去掉分流规则和策略组后重新预览。界面会提示提取结果，确认并保存后才会更新订阅。节点列表本身仍超限或格式不支持提取时，请使用精简订阅，或检查后端和反向代理的上传限制。自建 Node 版 Sub-Store 可按需设置 `SUB_STORE_BODY_JSON_LIMIT=64mb`，给 JSON 编码和订阅设置留出空间。

## 云同步

在「后端保险箱 → 云同步」选择坚果云或 Dropbox，手动同步加密的后端连接和当前选择。不包含服务器上的订阅、文件、启动口令或云端授权凭据。每台设备只能绑定一个服务；切换前请先同步并导出备份，再解除本机绑定。旧版坚果云绑定无需重设。

### Dropbox

1. 在 [Dropbox App Console](https://www.dropbox.com/developers/apps) 创建自己的 Scoped access 应用，访问范围选 **App folder**。在 Permissions 勾选 `files.metadata.read`、`files.content.read`、`files.content.write` 并提交。
2. 从 Settings 复制 **App key**，不要填写 App secret。返回保险箱，输入 App key 并点击「在浏览器授权 Dropbox」。确认账号和应用后，复制网页显示的一次性授权码，尽快粘贴回原设备。授权码失效或已使用时需重新授权。
3. 输入独立的强同步口令并点击「绑定并同步」。各设备分别授权，使用同一 Dropbox 账号、App key 和同步口令。备份保存在应用专属文件夹的 `substore.ssvault`。口令无法找回，请另行保管。
4. 客户端通过 OAuth PKCE 获取离线授权，刷新令牌与同步口令在本机加密保存。解绑不会删除云端备份；停用时可在 Dropbox 账号设置中撤销应用授权。

### 坚果云

1. 点击「打开坚果云登录与授权设置」，在系统浏览器登录后，进入「账户信息 → 安全选项 → 第三方应用管理」，为本设备[生成应用密码](https://help.jianguoyun.com/?p=2064)。请勿填写网页登录密码。[坚果云官方说明](https://github.com/nutstore/obsidian-nutstore-sync/issues/169)：自动签发应用密码的单点登录仅向审核通过的合作应用开放。
2. 返回应用，填写账号、应用密码和独立的强同步口令，点击「绑定并同步」并确认账号。同步口令用于加密 `SubStore-Vault/substore.ssvault`，其他设备必须输入相同口令。请另行妥善保管，无法找回。
3. 此后点击「一键同步」。首次仅一端有数据时复制到另一端；以后仅一端修改时按修改方向同步。两端内容冲突或要用空列表覆盖已有数据时，请先导出备份，再选择保留本机或云端。不做逐条合并，建议切换设备前后都同步一次，避免同时写入。
4. 账号、应用密码和同步口令由本机保险箱密钥加密保存。解除绑定不会删除云端文件。应用密码可访问云盘中的其他文件，若不再使用，请同时在坚果云撤销该应用密码。

首次同步会按需创建 `SubStore-Vault` 文件夹。如果提示目录不可用，请在坚果云根目录检查同名文件、文件夹和读写权限。绑定失败后可在当前表单直接重试，切换工具标签或离开表单会清空输入。

### 连接状态与流量

点击订阅管理页标题旁的云朵可进入同步设置。绿色对勾表示最近一次连接验证或同步成功，橙色感叹号表示连接失败、同步失败或有冲突待处理。应用启动并解锁后仅验证连接，不自动传输备份。

成功同步后，本机会加密保存版本信息。坚果云通过 `If-None-Match` 校验强 ETag，返回 `304` 时不下载备份正文；Dropbox 对比文件 `rev`。版本未变且本机内容一致时不上传，仅本机修改时按已知版本条件写入。首次同步、版本变化、本机清空或缺少可用版本时可能需要读取完整备份。两端都修改时请先备份再选择保留哪一端，不会逐条合并。

## 数据与连接

- 客户端通过 Rust 网关向后端发起请求。内置的 [Sub-Store 前端](https://github.com/sub-store-org/Sub-Store-Front-End) 使用虚拟地址 `https://vault.substore.internal`，本机无需启动 HTTP 服务。
- 保险箱使用 AES-256-GCM 加密连接配置。密钥由 Windows DPAPI、Android Keystore 或 Apple 钥匙串保护。可另设启动口令。本地的 `vault.bin.bak` 依赖本机密钥，跨设备迁移请使用导出的备份。
- HTTP 会明文传输数据，建议使用 HTTPS。网关默认不使用系统代理。启用证书固定后，更换后端证书时要同步更新指纹。
- 地址、配置链接及导出的订阅链接可能包含密钥。分享截图、日志或剪贴板内容前，请先移除这些信息。

## 源码构建

准备 Rust stable、Node.js 24 和 Corepack。克隆仓库后，在项目根目录安装依赖并运行测试。

```sh
git submodule update --init --recursive
corepack pnpm install --frozen-lockfile
corepack pnpm --dir upstream/Sub-Store-Front-End install --frozen-lockfile
cargo test --locked -p substore-vault-core
node --test packages/shell-bridge/transport.test.mjs
```

### macOS 和 iOS

安装完整的 Xcode，使用 26 或更高版本 SDK。iOS 还需安装目标工具链和工程生成工具，详见 [Apple 构建与签名步骤](./docs/05-apple.md)。

```sh
corepack pnpm --filter tauri-client tauri build --bundles app
```

### Windows 和 Android

Windows 需要 MSVC C++ 工具链和 WebView2。安装包输出至 `target/release/bundle/nsis/`。

```powershell
corepack pnpm --filter tauri-client tauri build --bundles nsis
```

Android 需要 JDK 17、Android SDK、NDK，并设置 `ANDROID_HOME`、`NDK_HOME` 和 `JAVA_HOME`。

```powershell
rustup target add aarch64-linux-android
corepack pnpm --filter tauri-client tauri android build --apk --target aarch64
```

## GitHub 云编译

### 单分支交付

GitHub 只保留 `main`。本地可以使用开发分支，不向远端推送同名分支。交付前先 `git fetch origin`，将最新 `origin/main` 合入本地工作分支并运行相关测试。通过后执行 `git push origin HEAD:refs/heads/main`，直接快进远端 `main`。若远端已更新，重新整合并检查，不强推。

云端测试和五端构建在 `main` 更新后运行，不是推送前的合并门槛。若构建失败，在本地修复并重新推送。

### 构建与自动发布

推送到 `main` 或推送 `v*` 标签后，[Build secure clients](https://github.com/MavisTok/SubStore-Vault/actions/workflows/build-matrix.yml) 会从同一提交并行构建各端。也可以在该页面选择「Run workflow」指定分支手动编译。详见[工作流配置](./.github/workflows/build-matrix.yml)。

全部任务通过后，汇总任务会生成 `SubStore-Vault-all-<提交 SHA>`（包含 Windows x64 安装程序、Android ARM64 和通用 APK、Apple Silicon DMG、iPhone 未签名 IPA、ARM64 模拟器 ZIP 和 `SHA256SUMS.txt`）并自动清理单端中转产物。若某端构建失败，已完成平台的单端产物会在 **Artifacts** 中保留 1 天便于排查。解压合集后，在该目录运行 `shasum -a 256 -c SHA256SUMS.txt` 校验文件。

只有推送到 `main` 才会自动发布。工作流按稳定版标签递增补丁号，以源码版本为下限，统一写入各端的构建副本。首个公开版本为 `v0.1.2`。需要升级主版本或次版本时，请同步调整 `Cargo.toml`、`Cargo.lock` 和 `apps/tauri-client/tauri.conf.json` 中的版本。

五项构建和汇总校验通过后，工作流为当前 `main` 提交生成更新日志，上传六个安装包和校验清单到 Release 草稿，核对附件摘要后发布并标记为最新版本，并在发布完成后自动清理本次运行的临时 **Artifacts**（发布失败时保留 1 天便于重试）。构建失败、提交已被更新的 `main` 取代或已有版本标签时不会重复发布。手动运行和推送标签只生成 `SubStore-Vault-all-<提交 SHA>` 并保留 3 天。

云编译包用于测试。macOS 使用临时签名，未经公证。iPhone 真机包需自行签名，模拟器包保留 Xcode 签名。Windows 安装包未做代码签名。Android 两个 APK 共用本次运行的调试签名，不同运行的签名可能不同，无法覆盖安装时请先导出加密备份。

## 技术文档

[项目分析](./docs/01-project-analysis.md) · [跨平台架构](./docs/02-technical-architecture.md) · [实现指南](./docs/03-implementation-guide.md) · [安全设计](./docs/04-security-architecture.md) · [Apple 平台指南](./docs/05-apple.md)
