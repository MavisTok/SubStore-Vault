mod platform;
use futures::{stream, StreamExt};
use platform::DeviceKeys;
use serde::Serialize;
use std::{
    io::{Read, Write},
    sync::Mutex,
    time::{Duration, Instant},
};
use substore_vault_core::{
    nutstore::{dropbox::Authorization, Credentials, Outcome, Plan, Resolution},
    BackendInput, Gateway, IconCollection, ProxyRequest, ProxyResponse, Result, SafeBackendSummary,
    SubscriptionDraft, Vault,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FsExt, OpenOptions};
use tauri_plugin_opener::OpenerExt;
use zeroize::Zeroizing;

// Open lazily after the mobile plugin is ready. The process lock serializes
// key creation and file rotation even if a second desktop instance starts.
fn vault<T>(app: &AppHandle, f: impl FnOnce(&mut Vault) -> Result<T>) -> Result<T> {
    let state = app.state::<Mutex<Option<Vault>>>();
    let mut guard = state.lock().map_err(|_| "保险箱不可用")?;
    if guard.is_none() {
        let dir = app
            .path()
            .app_data_dir()
            .map_err(|_| "应用数据目录不可用")?;
        *guard = Some(Vault::open(&dir, &DeviceKeys(app))?);
    }
    f(guard.as_mut().ok_or("保险箱不可用")?)
}

#[tauri::command]
async fn list_backends(app: AppHandle) -> Result<Vec<SafeBackendSummary>> {
    vault(&app, |v| Ok(v.list()))
}

#[tauri::command]
async fn unlock_vault(app: AppHandle, password: String) -> Result<()> {
    let password = Zeroizing::new(password);
    let state = app.state::<Mutex<Option<Vault>>>();
    let mut guard = state.lock().map_err(|_| "保险箱不可用")?;
    if guard.is_none() {
        let dir = app.path().app_data_dir().map_err(|_| "应用目录不可用")?;
        *guard = Some(Vault::unlock(&dir, &DeviceKeys(&app), Some(&password))?);
    }
    Ok(())
}

#[tauri::command]
async fn set_startup_password(app: AppHandle, old: String, new: String) -> Result<()> {
    let old = Zeroizing::new(old);
    let new = Zeroizing::new(new);
    vault(&app, |v| {
        v.change_password(
            &DeviceKeys(&app),
            (!old.is_empty()).then_some(old.as_str()),
            (!new.is_empty()).then_some(new.as_str()),
        )
    })
}

fn release_protected(app: &AppHandle) -> bool {
    let state = app.state::<Mutex<Option<Vault>>>();
    let Ok(mut guard) = state.lock() else {
        return false;
    };
    if guard.as_ref().is_some_and(Vault::is_protected) {
        *guard = None;
        true
    } else {
        false
    }
}

#[tauri::command]
async fn lock_vault(app: AppHandle) -> Result<()> {
    if release_protected(&app) {
        Ok(())
    } else {
        Err("请先设置启动口令")
    }
}

#[tauri::command]
async fn password_enabled(app: AppHandle) -> Result<bool> {
    vault(&app, |v| Ok(v.is_protected()))
}

#[tauri::command]
async fn add_backend(
    app: AppHandle,
    name: String,
    url: Option<String>,
    pin: Option<String>,
    id: Option<String>,
    verify: Option<bool>,
    activate: Option<bool>,
    replace_url: Option<bool>,
) -> Result<String> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    let url = {
        if url.is_some() {
            return Err("请通过系统窗口输入地址");
        }
        if id.is_none() || replace_url.unwrap_or(false) {
            Some(platform::prompt(&app).await?)
        } else {
            None
        }
    };
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let url = {
        let _ = replace_url;
        url.map(Zeroizing::new).filter(|u| !u.trim().is_empty())
    };
    let has_url = url.is_some();
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let url = match url {
        None if id.is_none() => Some(platform::prompt(&app)?),
        other => other,
    };

    let input = if let Some(raw) = url {
        BackendInput::from_raw_url(name, &raw, pin)?
    } else {
        // Metadata-only update (e.g. rename or cert pin update) while keeping the sealed URL
        let pin = pin.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
        BackendInput {
            name,
            origin: String::new(),
            secret_path: String::new(),
            cert_sha256_pin: pin,
        }
    };

    if has_url && verify.unwrap_or(true) {
        let gateway = Gateway::new(input.clone())?;
        tokio::time::timeout(Duration::from_secs(8), gateway.probe())
            .await
            .map_err(|_| "连接后端超时（8 秒），请检查地址与端口是否可达")??;
    }

    let should_activate = activate.unwrap_or(id.is_none());
    vault(&app, |v| {
        v.put_with_options(id.as_deref(), input, should_activate)
    })
}

#[tauri::command]
async fn switch_backend(app: AppHandle, id: String) -> Result<()> {
    vault(&app, |v| v.switch(&id))
}

#[tauri::command]
async fn delete_backend(app: AppHandle, id: String) -> Result<()> {
    vault(&app, |v| v.delete(&id))
}

#[tauri::command]
async fn proxy_request(
    app: AppHandle,
    id: String,
    payload: ProxyRequest,
) -> Result<ProxyResponse> {
    let gateway = vault(&app, |v| v.gateway(&id, true))?;
    gateway.request(payload).await
}

#[tauri::command]
async fn fetch_icon_collection(app: AppHandle, id: String, url: String) -> Result<IconCollection> {
    let gateway = vault(&app, |v| v.gateway(&id, true))?;
    let icons = gateway.fetch_icon_collection(&url).await?;
    vault(&app, |v| v.gateway(&id, true))?;
    Ok(icons)
}

#[tauri::command]
async fn fetch_subscription(
    app: AppHandle,
    id: String,
    url: String,
    ua: String,
) -> Result<SubscriptionDraft> {
    let url = Zeroizing::new(url);
    let gateway = vault(&app, |v| v.gateway(&id, true))?;
    let draft = gateway.fetch_subscription(&url, &ua).await?;
    // A lock or profile switch during the download invalidates this editor.
    vault(&app, |v| v.gateway(&id, true))?;
    Ok(draft)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Probe {
    id: String,
    ok: bool,
    latency_ms: u64,
    version: String,
    error: String,
}

#[tauri::command]
async fn probe_backends(app: AppHandle) -> Result<Vec<Probe>> {
    let gateways = vault(&app, |v| {
        v.list()
            .into_iter()
            .map(|r| Ok((r.id.clone(), v.gateway(&r.id, false)?)))
            .collect::<Result<Vec<_>>>()
    })?;
    Ok(stream::iter(gateways)
        .map(|(id, gateway)| async move {
            let start = Instant::now();
            let outcome = tokio::time::timeout(Duration::from_secs(8), gateway.probe()).await;
            let latency_ms = start.elapsed().as_millis() as u64;
            match outcome {
                Ok(Ok(version)) => Probe {
                    id,
                    ok: true,
                    latency_ms,
                    version,
                    error: String::new(),
                },
                Ok(Err(err)) => Probe {
                    id,
                    ok: false,
                    latency_ms,
                    version: String::new(),
                    error: err.to_owned(),
                },
                Err(_) => Probe {
                    id,
                    ok: false,
                    latency_ms,
                    version: String::new(),
                    error: "连接超时".into(),
                },
            }
        })
        .buffer_unordered(4)
        .collect()
        .await)
}

#[tauri::command]
async fn copy_link(app: AppHandle, id: String, relative: String) -> Result<()> {
    let link = vault(&app, |v| v.gateway(&id, true)?.download_link(&relative))?;
    app.clipboard()
        .write_secret(link.as_str())
        .map_err(|_| "剪贴板不可用")?;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        if let Ok(current) = app.clipboard().read_text().map(Zeroizing::new) {
            if *current == *link {
                let _ = app.clipboard().clear();
            }
        }
    });
    Ok(())
}

#[cfg(target_os = "android")]
fn android_export_mime(file_name: &str) -> &'static str {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") || lower.ends_with(".txt") || lower.ends_with(".conf") {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

#[tauri::command]
async fn save_blob(app: AppHandle, name: String, data: Vec<u8>) -> Result<bool> {
    if data.len() > 32 * 1024 * 1024 {
        return Err("导出文件过大");
    }
    let safe_name: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let file_name = if safe_name.trim().is_empty() {
        "sub-store_data.json"
    } else {
        safe_name.trim()
    };
    let dialog = app.dialog().file().set_file_name(file_name);
    #[cfg(target_os = "android")]
    let dialog = dialog.add_filter("Export", &[android_export_mime(file_name)]);
    let Some(path) = dialog.blocking_save_file() else {
        return Ok(false);
    };
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    let mut file = app
        .fs()
        .open(path, options)
        .map_err(|_| "无法打开保存路径")?;
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .map_err(|_| "文件写入失败")?;
    Ok(true)
}

#[tauri::command]
async fn export_backup(app: AppHandle, password: String) -> Result<bool> {
    let password = Zeroizing::new(password);
    if password.trim().is_empty() {
        return Err("请输入备份加密口令");
    }
    let data = vault(&app, |v| v.export(&password))?;
    let dialog = app.dialog().file().set_file_name("substore.ssvault");
    #[cfg(target_os = "android")]
    let dialog = dialog.add_filter("Sub-Store 加密保险箱", &["application/octet-stream"]);
    #[cfg(not(target_os = "android"))]
    let dialog = dialog.add_filter("Sub-Store 加密保险箱", &["ssvault"]);
    let Some(path) = dialog.blocking_save_file() else {
        return Ok(false);
    };
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    let mut file = app
        .fs()
        .open(path, options)
        .map_err(|_| "无法打开导出文件")?;
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .map_err(|_| "备份写入失败")?;
    Ok(true)
}

#[tauri::command]
async fn import_backup(app: AppHandle, password: String) -> Result<bool> {
    let password = Zeroizing::new(password);
    if password.trim().is_empty() {
        return Err("请输入备份解密口令");
    }
    let dialog = app.dialog().file();
    #[cfg(not(target_os = "android"))]
    let dialog = dialog.add_filter("Sub-Store 加密保险箱", &["ssvault"]);
    let Some(path) = dialog.blocking_pick_file() else {
        return Ok(false);
    };
    let mut options = OpenOptions::new();
    options.read(true);
    let file = app.fs().open(path, options).map_err(|_| "无法读取备份")?;
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "备份读取失败")?;
    vault(&app, |v| v.import(&password, &bytes))?;
    Ok(true)
}

#[tauri::command]
async fn nutstore_authorize(app: AppHandle) -> Result<()> {
    app.opener()
        .open_url("https://www.jianguoyun.com/d/home#/safety", None::<&str>)
        .map_err(|_| "无法打开浏览器，请在坚果云官网进入账户信息 → 安全选项")
}

#[tauri::command]
async fn cloud_provider(app: AppHandle) -> Result<Option<&'static str>> {
    vault(&app, |vault| vault.cloud_provider())
}

struct PendingDropbox {
    key: String,
    authorization: Authorization,
    started: Instant,
}

#[tauri::command]
async fn dropbox_authorize(app: AppHandle, app_key: String) -> Result<()> {
    if cloud_provider(app.clone()).await?.is_some() {
        return Err("请先解除现有云同步绑定");
    }
    let key = app_key.trim().to_owned();
    let authorization = Authorization::new(key.clone())?;
    let pending = app.state::<Mutex<Option<PendingDropbox>>>();
    let mut guard = pending.lock().map_err(|_| "Dropbox 授权不可用")?;
    app.opener()
        .open_url(authorization.url(), None::<&str>)
        .map_err(|_| "无法打开 Dropbox 授权页面")?;
    *guard = Some(PendingDropbox {
        key,
        authorization,
        started: Instant::now(),
    });
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
enum CloudCredentials {
    Nutstore(Credentials),
    Dropbox {
        app_key: String,
        code: String,
        passphrase: String,
    },
}

#[tauri::command]
async fn nutstore_connected(app: AppHandle) -> Result<bool> {
    vault(&app, |v| v.nutstore_connected())
}

#[tauri::command]
async fn nutstore_check(app: AppHandle) -> Result<()> {
    let mut session = vault(&app, |v| v.nutstore_session(None))?;
    session.check_connection().await
}

struct SyncLock(tokio::sync::Mutex<()>);

#[tauri::command]
async fn nutstore_disconnect(app: AppHandle) -> Result<()> {
    let lock = app.state::<SyncLock>();
    let _guard = lock.0.try_lock().map_err(|_| "云同步中，请稍后再试")?;
    vault(&app, Vault::forget_nutstore)
}

#[tauri::command]
async fn nutstore_sync(
    app: AppHandle,
    credentials: Option<CloudCredentials>,
    choice: Option<Resolution>,
) -> Result<Outcome> {
    let lock = app.state::<SyncLock>();
    let _guard = lock.0.try_lock().map_err(|_| "云同步中，请稍后再试")?;
    let mut session = match credentials {
        Some(CloudCredentials::Dropbox {
            app_key,
            code,
            passphrase,
        }) => {
            let pending = app
                .state::<Mutex<Option<PendingDropbox>>>()
                .lock()
                .map_err(|_| "Dropbox 授权不可用")?
                .take()
                .filter(|item| {
                    item.key == app_key.trim() && item.started.elapsed() < Duration::from_secs(600)
                })
                .ok_or("请重新打开 Dropbox 授权页面并获取授权码")?;
            if !app.dialog().message(format!("将保险箱同步到刚才授权的 Dropbox 应用（App key：{}）。请确认使用的是你自己的应用和账号。授权凭据与同步口令将在本机加密保存。", pending.key))
                .title("绑定 Dropbox").buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel).blocking_show() {
                return Err("已取消绑定");
            }
            let refresh = pending.authorization.exchange(code).await?;
            vault(&app, |vault| {
                vault.dropbox_session(pending.key, refresh, passphrase)
            })?
        }
        Some(CloudCredentials::Nutstore(credentials)) => {
            vault(&app, |vault| vault.nutstore_session(Some(credentials)))?
        }
        None => vault(&app, |vault| vault.nutstore_session(None))?,
    };
    // A new destination must be approved outside the WebView before any upload.
    if let Some(account) = session.new_account() {
        let approved = app
            .dialog()
            .message(format!("将本机保险箱与以下坚果云账号同步：\n{account}\n请确认这是你的账号，应用密码和同步口令将在本机加密保存。"))
            .title("绑定坚果云")
            .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel)
            .blocking_show();
        if !approved {
            return Err("已取消绑定");
        }
    }
    let remote = session.fetch().await?;
    match vault(&app, |v| session.plan(v, remote, choice))? {
        Plan::Done(outcome) => Ok(outcome),
        Plan::Upload(upload) => {
            let uploaded = session.upload(upload).await?;
            vault(&app, |v| session.finish(v, uploaded))
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let device = tauri::plugin::Builder::<tauri::Wry>::new("vault-device");
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    let device = device.js_init_script(format!(
        "Object.defineProperty(window, '__VAULT_APPLE__', {{value: '{}'}});",
        std::env::consts::OS
    ));
    let device = device
        .on_navigation(|_, url| {
            matches!(
                (url.scheme(), url.host_str()),
                ("http" | "https", Some("tauri.localhost")) | ("tauri", Some("localhost"))
            )
        })
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            _app.manage(platform::Mobile(
                _api.register_android_plugin("io.substore.vault", "VaultPlugin")?,
            ));
            Ok(())
        })
        .build();
    tauri::Builder::default()
        .plugin(device)
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .manage(SyncLock(tokio::sync::Mutex::new(())))
        .manage(Mutex::new(None::<PendingDropbox>))
        .manage(Mutex::new(None::<Vault>))
        .manage(std::sync::atomic::AtomicU64::new(0))
        .setup(|_app| {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            let _ = platform::configure_window(_app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(focused) = event {
                use std::sync::atomic::{AtomicU64, Ordering};
                let app = window.app_handle().clone();
                let epoch = app.state::<AtomicU64>().fetch_add(1, Ordering::SeqCst) + 1;
                if !focused {
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(300)).await;
                        if app.state::<AtomicU64>().load(Ordering::SeqCst) == epoch
                            && release_protected(&app)
                        {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.eval("location.reload()");
                            }
                        }
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_backends,
            add_backend,
            switch_backend,
            delete_backend,
            proxy_request,
            fetch_subscription,
            fetch_icon_collection,
            probe_backends,
            copy_link,
            save_blob,
            import_backup,
            export_backup,
            nutstore_authorize,
            dropbox_authorize,
            cloud_provider,
            nutstore_connected,
            nutstore_check,
            nutstore_disconnect,
            nutstore_sync,
            unlock_vault,
            lock_vault,
            password_enabled,
            set_startup_password
        ])
        .run(tauri::generate_context!())
        .expect("客户端启动失败");
}
