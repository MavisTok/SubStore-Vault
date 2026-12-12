use substore_vault_core::{MasterKeyProvider, Result};
use tauri::AppHandle;
use zeroize::Zeroizing;

pub struct DeviceKeys<'a>(pub &'a AppHandle);

#[cfg(windows)]
impl MasterKeyProvider for DeviceKeys<'_> {
    fn load_key(&self, create: bool) -> Result<Zeroizing<[u8; 32]>> {
        use rand::{rngs::OsRng, RngCore};
        let entry = keyring::Entry::new(&self.0.config().identifier, "vault-key-v1")
            .map_err(|_| "凭据管理器不可用")?;
        match entry.get_secret() {
            Ok(data) => {
                let data = Zeroizing::new(data);
                let mut key = Zeroizing::new([0; 32]);
                if data.len() != 32 {
                    return Err("系统密钥格式无效");
                }
                key.copy_from_slice(&data);
                Ok(key)
            }
            Err(keyring::Error::NoEntry) if create => {
                let mut key = Zeroizing::new([0; 32]);
                OsRng
                    .try_fill_bytes(&mut *key)
                    .map_err(|_| "系统随机数不可用")?;
                entry.set_secret(&*key).map_err(|_| "无法保存系统密钥")?;
                Ok(key)
            }
            _ => Err("无法读取原有系统密钥"),
        }
    }
}
#[cfg(windows)]
pub fn prompt(app: &AppHandle) -> Result<Zeroizing<String>> {
    use tauri::Manager;
    use windows_sys::Win32::Security::Credentials::*;
    let window = app.get_webview_window("main").ok_or("主窗口不可用")?;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let title = wide("Sub-Store 后端连接");
    let message = wide("请在密码栏输入完整后端地址（包含密钥路径）。");
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: window.hwnd().map_err(|_| "主窗口不可用")?.0,
        pszMessageText: message.as_ptr(),
        pszCaptionText: title.as_ptr(),
        hbmBanner: std::ptr::null_mut(),
    };
    let mut username = [0u16; 514];
    username[..9].copy_from_slice(&wide("SubStore"));
    let mut password = Zeroizing::new([0u16; 256]);
    let mut save = 0;
    // Win32 writes into these buffers only for the duration of the modal call.
    let code = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            wide("SubStore Vault").as_ptr(),
            std::ptr::null(),
            0,
            username.as_mut_ptr(),
            username.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_DO_NOT_PERSIST
                | CREDUI_FLAGS_KEEP_USERNAME,
        )
    };
    if code != 0 {
        return Err("连接地址输入已取消或失败");
    }
    String::from_utf16(
        &password[..password
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(password.len())],
    )
    .map(Zeroizing::new)
    .map_err(|_| "地址格式无效")
}

#[cfg(target_os = "android")]
pub struct Mobile(pub tauri::plugin::PluginHandle<tauri::Wry>);
#[cfg(target_os = "android")]
impl MasterKeyProvider for DeviceKeys<'_> {
    fn load_key(&self, create: bool) -> Result<Zeroizing<[u8; 32]>> {
        use tauri::Manager;
        #[derive(serde::Serialize)]
        struct Args {
            create: bool,
        }
        #[derive(serde::Deserialize)]
        struct Reply {
            key: Vec<u8>,
        }
        let response: Reply = self
            .0
            .state::<Mobile>()
            .0
            .run_mobile_plugin("deviceKey", Args { create })
            .map_err(|_| "Android Keystore 无法解封密钥")?;
        let bytes = Zeroizing::new(response.key);
        let mut key = Zeroizing::new([0; 32]);
        if bytes.len() != 32 {
            return Err("设备密钥格式无效");
        }
        key.copy_from_slice(&bytes);
        Ok(key)
    }
}
#[cfg(target_os = "android")]
pub fn prompt(app: &AppHandle) -> Result<Zeroizing<String>> {
    use tauri::Manager;
    #[derive(serde::Deserialize)]
    struct Reply {
        value: String,
    }
    let response: Reply = app
        .state::<Mobile>()
        .0
        .run_mobile_plugin("promptEndpoint", ())
        .map_err(|_| "地址输入已取消")?;
    Ok(Zeroizing::new(response.value))
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple {
    use super::*;
    use futures::channel::oneshot;
    use std::ffi::{c_void, CString};
    use tauri::Manager;

    type Reply = oneshot::Sender<Result<Zeroizing<String>>>;

    extern "C" {
        fn vault_device_key(service: *const std::ffi::c_char, create: bool, out: *mut u8) -> i32;
        fn vault_configure_window(host: *mut c_void, webview: *mut c_void);
        fn vault_prompt(
            parent: *mut c_void,
            context: *mut c_void,
            finish: extern "C" fn(*mut c_void, *const u8, usize),
        );
    }

    pub fn configure_window(app: &AppHandle) -> Result<()> {
        let window = app.get_webview_window("main").ok_or("主窗口不可用")?;
        window
            .with_webview(move |view| {
                #[cfg(target_os = "macos")]
                let host = view.ns_window();
                #[cfg(target_os = "ios")]
                let host = view.view_controller();
                unsafe { vault_configure_window(host, view.inner()) };
            })
            .map_err(|_| "无法配置原生玻璃窗口")
    }

    impl MasterKeyProvider for DeviceKeys<'_> {
        fn load_key(&self, create: bool) -> Result<Zeroizing<[u8; 32]>> {
            let service =
                CString::new(self.0.config().identifier.as_str()).map_err(|_| "无效的应用标识")?;
            let mut key = Zeroizing::new([0; 32]);
            // The synchronous keychain call writes exactly 32 bytes on success.
            match unsafe { vault_device_key(service.as_ptr(), create, key.as_mut_ptr()) } {
                0 => Ok(key),
                -25300 => Err("钥匙串中找不到原有密钥"),
                _ => Err("无法访问系统钥匙串，请检查设备解锁状态和应用签名"),
            }
        }
    }

    extern "C" fn finish(context: *mut c_void, bytes: *const u8, len: usize) {
        // The native dialog completes once. Its UTF-8 buffer lives only for this call.
        let reply = unsafe { Box::from_raw(context.cast::<Reply>()) };
        let result = if bytes.is_null() {
            Err("已取消输入地址")
        } else {
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(bytes, len) })
                .map(|s| Zeroizing::new(s.to_owned()))
                .map_err(|_| "地址格式无效")
        };
        let _ = reply.send(result);
    }

    pub async fn prompt(app: &AppHandle) -> Result<Zeroizing<String>> {
        let window = app.get_webview_window("main").ok_or("主窗口不可用")?;
        let (tx, rx) = oneshot::channel();
        window
            .with_webview(move |view| {
                #[cfg(target_os = "macos")]
                let parent = view.ns_window();
                #[cfg(target_os = "ios")]
                let parent = view.view_controller();
                // with_webview executes on the UI thread. Only the callback owns tx.
                unsafe { vault_prompt(parent, Box::into_raw(Box::new(tx)).cast(), finish) };
            })
            .map_err(|_| "无法打开地址输入窗口")?;
        rx.await.map_err(|_| "地址输入窗口已关闭")?
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::{configure_window, prompt};
