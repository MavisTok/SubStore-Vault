# Sub-Store (`sub-store-org`) 前后端项目深度分析报告

## 1. 组织与仓库生态概览

[`sub-store-org`](https://github.com/sub-store-org) 是高级代理订阅管理工具 **Sub-Store** 的官方开源组织。其核心设计理念是**前后端完全解耦**，通过统一的后端引擎处理订阅解析、节点聚合、正则/脚本过滤及多客户端格式转换（Surge、Loon、Quantumult X、Stash、Clash Meta/Mihomo、Sing-box、Shadowrocket 等）。

| 仓库名称 | 核心定位 | 技术栈 | 产物形态 |
| :--- | :--- | :--- | :--- |
| **`Sub-Store`** | 后端核心服务与脚本引擎 | TypeScript / JavaScript, Node.js, Express, esbuild | Node 单文件 Bundle (`sub-store.bundle.js`)、Docker 镜像、代理软件重写脚本 |
| **`Sub-Store-Front-End`** | 前端可视化管理面板 (PWA) | Vue 3, TypeScript, Vite, Pinia, Vue Router, NutUI, Axios | 静态 Web 资源 (`dist/`)，支持独立部署或内嵌后端静态托管 |
| **`Sub-Store-Hub` / 周边仓库** | 模块、重写规则与社区脚本生态 | Surge `.sgmodule`, Loon `.plugin`, QX `.conf`, JS 脚本 | 各代理客户端的一键挂载配置与扩展算子 |

---

## 2. 后端项目 (`Sub-Store`) 架构解析

### 2.1 双模运行架构
Sub-Store 后端在代码层通过环境抽象适配器（Environment Adapter），实现了同一套核心业务逻辑在两种截然不同的宿主环境中运行：

```mermaid
flowchart TD
    subgraph Core["核心业务层 (Core Engine)"]
        Parser["多协议解析器 (VMess/VLESS/Trojan/SS/Hysteria2...)"]
        Operator["节点操作流水线 (过滤/重命名/排序/去重/JS脚本算子)"]
        Target["目标格式生成器 (Clash/Sing-box/Surge/Loon/QX)"]
    end

    subgraph Runtime["宿主适配层 (Runtime Adapters)"]
        ProxyEnv["代理客户端内置脚本模式<br/>(Surge / Loon / QX / Stash)"]
        NodeEnv["独立服务端模式<br/>(Node.js / Docker / VPS / 软路由)"]
    end

    Core --> ProxyEnv
    Core --> NodeEnv

    ProxyEnv --> StoreA["持久化: $persistentStore / $prefs<br/>路由拦截: MitM 虚拟域名 sub.store"]
    NodeEnv --> StoreB["持久化: 本地 sub-store.json + Gist 同步<br/>网络暴露: Express HTTP Server + 安全路径前缀"]
```

### 2.2 核心 API 与安全路径机制 (`SUB_STORE_FRONTEND_BACKEND_PATH`)
在独立部署（Docker / Node.js / NAS / VPS）场景下，后端默认监听 HTTP 端口（如 `3000`），并通过环境变量 `SUB_STORE_FRONTEND_BACKEND_PATH` 提供**路径混淆鉴权（Path-based Secret Token）**：

* **请求路径结构**：`http(s)://<IP或域名>:<端口>/<SUB_STORE_FRONTEND_BACKEND_PATH>/api/...`
* **为什么这个路径极其关键**：
  1. Sub-Store 后端没有传统的账号密码登录表，该随机路径前缀（通常如 `/2c3a8b9f1d4e7a...`）**等同于最高权限 API 密钥**。
  2. 后端强校验：出于安全考虑，**JavaScript 脚本操作/脚本过滤器等功能强制要求配置非根路径的 `SUB_STORE_FRONTEND_BACKEND_PATH`**，否则拒绝执行动态脚本。
* **核心 REST API 路由表**：
  * `GET /api/utils/env`：探活与环境信息接口（返回后端版本号 `version`、运行环境 `backend: "Node"`、功能特性支持等）——**前端判断后端是否连接成功的唯一握手接口**。
  * `GET|POST|PATCH|DELETE /api/subs`：单条订阅 CRUD。
  * `GET|POST|PATCH|DELETE /api/collections`：组合订阅 CRUD。
  * `GET|POST|PATCH|DELETE /api/artifacts`：同步配置/产物管理。
  * `GET|POST|PATCH|DELETE /api/files`：配置文件与脚本文件管理。
  * `GET|PATCH /api/settings`：全局设置与 GitHub Gist 备份同步配置。
  * `GET /download/:name`：供代理客户端拉取最终订阅内容的公开/半公开下载端点。

---

## 3. 前端项目 (`Sub-Store-Front-End`) 架构解析

### 3.1 技术栈与工程结构
前端采用现代响应式移动端优先（Mobile-First，兼顾桌面宽屏）的 **Vue 3 SPA + PWA** 架构：

* **构建工具**：Vite + `pnpm`（Corepack 管理版本），产物为纯静态 HTML/JS/CSS。
* **状态管理**：Pinia（集中管理 `AppNotifyStore`、`GlobalStore`、`SubsStore`、`SettingsStore` 等）。
* **网络请求层**：基于 `axios` 封装实例，请求 `baseURL` 动态读取当前选中的后端地址。
* **UI 组件体系**：NutUI + FontAwesome + 自定义深浅色主题 SCSS 变量，天然适配手机端触控（制作 APK 体验极佳）与桌面端窗口（制作 EXE 响应式布局完整）。

### 3.2 前端连接与切换后端的原生机制
当前官方前端在浏览器环境中通过以下三种方式确定后端地址：

1. **URL 参数注入**：访问 `https://前端域名/?api=http://192.0.2.2:3000/secretPath` 时，前端解析 `api` 参数并写入本地存储。
2. **首次启动配置引导 / 后端管理弹窗**：用户在前端 UI 输入后端地址并命名保存。
3. **存储位置（核心脆弱点）**：
   * 当前激活后端地址与历史后端列表完全存储在浏览器的 **`window.localStorage`**（以及 Service Worker Cache Storage）中。
   * 每次启动时，前端读取 `localStorage` 中的后端地址，立即调用 `<backendUrl>/api/utils/env` 验证连通性；若读取不到或请求超时，则弹出报错或退回默认空状态。

---

## 4. 封装为 EXE 与 APK 的痛点分析（为什么要做原生增强）

如果仅仅使用普通的“网页转 EXE/APK 打包器”直接套壳官方前端，在实际使用中会遇到 **4 个致命问题**：

### 痛点 1：缓存清空导致后端密钥路径永久丢失（核心诉求）
* **原因**：Windows WebView2 清理缓存、Android 系统管家“垃圾清理”、应用升级覆盖或 WebView 自身存储配额回收，都会清空 `localStorage`。
* **后果**：由于 `SUB_STORE_FRONTEND_BACKEND_PATH` 通常是长达 16~32 位的随机字符串（如 `/9f8e7d6c5b4a...`），一旦 `localStorage` 被清空，用户根本记不住这串随机路径，只能重新 SSH 登录服务器或去 Docker 容器查看环境变量，体验极差。

### 痛点 2：浏览器 CORS 跨域拦截
* **原因**：前端运行在本地协议（如 `tauri://localhost`、`capacitor://localhost` 或 `http://localhost`），请求远程服务器后端时，若后端未显式配置 `SUB_STORE_CORS_ALLOWED_ORIGINS=*`，WebView 的浏览器同源策略会直接拦截所有 API 请求。

### 痛点 3：HTTPS / HTTP 混合内容拦截 (Mixed Content)
* **原因**：很多用户的 Sub-Store 后端部署在家用软路由（OpenWrt）、群晖 NAS 或内网 Docker（如 `http://192.0.2.10:3000/secret`），使用的是明文 `HTTP` 或自签名证书 `HTTPS`。现代 Android WebView 和桌面 WebView 默认拦截安全上下文发往明文 HTTP 的请求。

### 痛点 4：多后端切换与故障恢复能力弱
* **原因**：当当前激活的后端宕机或网络不通（例如从家庭内网切到蜂窝移动网络，内网 IP `192.168.x.x` 无法访问，需要切到公网 DDNS/Tailscale 后端地址）时，纯前端会陷入长时间请求 loading 超时报错，缺乏直观的**并发延迟测速、状态指示灯与一键秒切**能力。

---

## 5. 分析结论与解决思路

1. **保持前端 100% 功能兼容**：直接复用 `Sub-Store-Front-End` 源码构建产物（通过 Git Submodule 引入，做到**零侵入或微侵入上游代码**，未来官方前端更新只需一行命令即可同步升级）。
2. **双层持久化防丢架构**：将后端列表（名称、URL、密钥路径、备注、分组）下沉到**操作系统原生文件系统目录**（Windows `%APPDATA%` / Android 内部私有目录 `filesDir`），配合写时备份（`.bak`）与本地导入导出，彻底免疫任何缓存清理。
3. **原生网络层接管**：通过客户端原生网络栈（Rust `reqwest` 或原生 HTTP 插件）代理前端 `fetch/XHR` 请求，**彻底绕过 CORS 跨域限制、Mixed Content 限制及可选的自签名证书限制**。
4. **外挂式原生多后端控制器**：在宿主层注入独立的“后端管理中心”悬浮球/快捷键面板，即使当前后端完全断联，也能随时测速、切换、新增或恢复后端配置。
