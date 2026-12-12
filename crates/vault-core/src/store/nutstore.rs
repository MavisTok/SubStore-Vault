//! Device-local WebDAV authorization, separate from portable vault backups.
use super::{crypto, decode, read, replace, Result, Vault};
use reqwest::{header, redirect::Policy, Client, Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, time::Duration};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const SETTINGS: &str = "nutstore.bin";
const ROOT: &str = "https://dav.jianguoyun.com/dav/";
const FOLDER: &str = "SubStore-Vault/";
const FILE: &str = "SubStore-Vault/substore.ssvault";
const CHANGED: &str = "配置已变化，请重新同步";
const DIRECTORY: &str =
    "坚果云同步目录不可用，请在云盘根目录检查或新建 SubStore-Vault 文件夹，并确认读写权限";
const NETWORK: &str = "连接坚果云失败，请检查网络后重试";

#[derive(Deserialize, Serialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Credentials {
    account: String,
    app_password: String,
    passphrase: String,
}

#[derive(Deserialize, Serialize)]
struct Settings {
    credentials: Credentials,
    // Hash of normalized profiles, not randomized backup ciphertext.
    baseline: Option<[u8; 32]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Resolution {
    Local(String),
    Cloud(String),
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", tag = "action")]
pub enum Outcome {
    Uploaded,
    Downloaded,
    Unchanged,
    Conflict { token: String, count: usize },
}

pub struct Session {
    settings: Settings,
    client: Client,
    root: String,
    first: bool,
}

pub struct Remote {
    bytes: Vec<u8>,
    etag: Option<header::HeaderValue>,
}

pub enum Plan {
    Done(Outcome),
    Upload(Upload),
}

pub struct Upload {
    bytes: Vec<u8>,
    previous: Option<header::HeaderValue>,
    local: [u8; 32],
}

impl Vault {
    fn nutstore_settings(&self) -> Result<Option<Settings>> {
        let Some(bytes) = read(&self.dir.join(SETTINGS))? else {
            return Ok(None);
        };
        let raw = crypto::open_nutstore(&self.key, &bytes)?;
        serde_json::from_slice(&raw)
            .map(Some)
            .map_err(|_| "坚果云设置无效，请解除绑定后重试")
    }

    pub fn nutstore_connected(&self) -> Result<bool> {
        Ok(self.nutstore_settings()?.is_some())
    }

    pub fn forget_nutstore(&mut self) -> Result<()> {
        match fs::remove_file(self.dir.join(SETTINGS)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err("无法清除坚果云授权"),
            _ => Ok(()),
        }
    }

    pub fn nutstore_session(&self, credentials: Option<Credentials>) -> Result<Session> {
        let first = credentials.is_some();
        let settings = match credentials {
            Some(c) => {
                if self.nutstore_connected().unwrap_or(false) {
                    return Err("请先解除现有坚果云绑定");
                }
                if c.account.trim().is_empty()
                    || c.account.contains(':')
                    || c.account.chars().any(char::is_control)
                    || c.app_password.trim().is_empty()
                    || c.account.len() > 320
                    || c.app_password.len() > 512
                {
                    return Err("请输入坚果云账号和第三方应用密码");
                }
                if c.passphrase.trim().chars().count() < 8
                    || c.passphrase.len() > 1024
                    || c.passphrase == c.app_password
                {
                    return Err("请设置至少 8 位且不同于应用密码的独立同步口令");
                }
                Settings {
                    credentials: c,
                    baseline: None,
                }
            }
            None => self.nutstore_settings()?.ok_or("请先绑定坚果云")?,
        };
        let client = Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(25))
            .build()
            .map_err(|_| NETWORK)?;
        Ok(Session {
            settings,
            client,
            root: ROOT.into(),
            first,
        })
    }

    fn profile_hash(&self) -> Result<[u8; 32]> {
        Ok(Sha256::digest(&*crypto::open(&self.key, &self.sealed)?).into())
    }
}

fn failure(status: u16) -> &'static str {
    match status {
        401 => "坚果云验证失败，请检查账号和第三方应用密码",
        403 => "坚果云拒绝访问，请检查应用授权、文件权限和流量配额",
        404 | 409 => DIRECTORY,
        412 => CHANGED,
        423 => "坚果云文件已锁定，请稍后再试",
        429 => "坚果云请求过于频繁，请稍后再试",
        507 => "坚果云空间不足",
        _ => "坚果云响应异常，未完成同步",
    }
}

impl Session {
    pub fn new_account(&self) -> Option<&str> {
        self.first.then(|| self.settings.credentials.account.trim())
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let c = &self.settings.credentials;
        self.client
            .request(method, format!("{}{path}", self.root))
            .basic_auth(c.account.trim(), Some(&c.app_password))
    }

    async fn send(request: RequestBuilder, allowed: &[u16]) -> Result<Response> {
        let response = request.send().await.map_err(|_| NETWORK)?;
        let status = response.status().as_u16();
        if !allowed.contains(&status) {
            return Err(failure(status));
        }
        Ok(response)
    }

    fn propfind(&self, path: &str) -> RequestBuilder {
        self.request(Method::from_bytes(b"PROPFIND").unwrap(), path)
            .header("Depth", "0")
    }

    pub async fn check_connection(&self) -> Result<()> {
        Self::send(self.propfind(""), &[207]).await?;
        Ok(())
    }

    async fn ensure_folder(&self) -> Result<()> {
        let mkdir = self.request(Method::from_bytes(b"MKCOL").unwrap(), FOLDER);
        let response = Self::send(mkdir, &[201, 403, 405, 409, 412]).await?;
        if response.status() != 201 {
            // Only accept an ambiguous MKCOL result if the collection is accessible.
            Self::send(self.propfind(FOLDER), &[207]).await?;
        }
        Ok(())
    }

    pub async fn fetch(&self) -> Result<Option<Remote>> {
        if self.first {
            // A 404 on the backup alone does not establish that login succeeded.
            self.check_connection().await?;
        }
        let mut response = Self::send(self.request(Method::GET, FILE), &[200, 404, 409]).await?;
        if response.status() == 409 {
            // Nutstore returns AncestorsNotFound when the parent is missing.
            // Re-read once: a concurrent creator may already have uploaded a backup.
            self.ensure_folder().await?;
            response = Self::send(self.request(Method::GET, FILE), &[200, 404]).await?;
        } else if response.status() == 404 {
            self.ensure_folder().await?;
        }
        if response.status() == 404 {
            return Ok(None);
        }
        let etag = response.headers().get(header::ETAG).cloned();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
            if bytes.len() + chunk.len() > crypto::LIMIT {
                return Err("坚果云备份超过 1 MiB");
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Some(Remote { bytes, etag }))
    }

    fn remember(&mut self, vault: &Vault, baseline: Option<[u8; 32]>) -> Result<()> {
        self.settings.baseline = baseline;
        let raw =
            Zeroizing::new(serde_json::to_vec(&self.settings).map_err(|_| "坚果云设置编码失败")?);
        replace(
            &vault.dir.join(SETTINGS),
            &crypto::seal_nutstore(&vault.key, &raw)?,
        )
    }

    // Run under the vault lock only after the network read. No plaintext profiles
    // or vault key need to be held across a WebDAV request.
    pub fn plan(
        &mut self,
        vault: &mut Vault,
        remote: Option<Remote>,
        choice: Option<Resolution>,
    ) -> Result<Plan> {
        let local = vault.profile_hash()?;
        let empty = vault.summaries.is_empty();
        let base = self.settings.baseline;
        let password = &self.settings.credentials.passphrase;
        let previous = if let Some(remote) = remote {
            let raw = crypto::import(password, &remote.bytes)
                .map_err(|_| "同步口令错误或坚果云备份已损坏，未覆盖任何配置")?;
            let profiles = decode(&raw)?;
            let normalized =
                Zeroizing::new(serde_json::to_vec(&profiles).map_err(|_| "备份编码失败")?);
            let cloud: [u8; 32] = Sha256::digest(&*normalized).into();
            if local == cloud {
                self.remember(vault, Some(local))?;
                return Ok(Plan::Done(Outcome::Unchanged));
            }
            // Bind an explicit overwrite to both versions shown at confirmation.
            let token = hex::encode(
                Sha256::new()
                    .chain_update(&vault.sealed)
                    .chain_update(&remote.bytes)
                    .finalize(),
            );
            let download = match choice {
                Some(Resolution::Local(t)) if t == token => false,
                Some(Resolution::Cloud(t)) if t == token => true,
                Some(_) => return Err(CHANGED),
                None if empty && base.is_none() => true,
                None if !empty && !profiles.records.is_empty() && base == Some(local) => true,
                None if !empty && base == Some(cloud) => false,
                None => {
                    if self.first {
                        self.remember(vault, None)?;
                    }
                    return Ok(Plan::Done(Outcome::Conflict {
                        token,
                        count: profiles.records.len(),
                    }));
                }
            };
            if download {
                vault.save(profiles)?;
                self.remember(vault, Some(cloud))?;
                return Ok(Plan::Done(Outcome::Downloaded));
            }
            Some(
                remote
                    .etag
                    .filter(|tag| {
                        !tag.is_empty() && tag != "*" && !tag.as_bytes().starts_with(b"W/")
                    })
                    .ok_or("坚果云未提供有效的文件版本，已停止覆盖")?,
            )
        } else {
            if choice.is_some() {
                return Err(CHANGED);
            }
            if empty {
                self.remember(vault, None)?;
                return Ok(Plan::Done(Outcome::Unchanged));
            }
            None
        };
        Ok(Plan::Upload(Upload {
            bytes: vault.export(password)?,
            previous,
            local,
        }))
    }

    pub async fn upload(&self, upload: Upload) -> Result<[u8; 32]> {
        let mut put = self
            .request(Method::PUT, FILE)
            .header(header::CONTENT_TYPE, "application/octet-stream");
        if let Some(etag) = upload.previous {
            put = put.header(header::IF_MATCH, etag);
        } else {
            put = put.header(header::IF_NONE_MATCH, "*");
        }
        Self::send(put.body(upload.bytes), &[200, 201, 204]).await?;
        Ok(upload.local)
    }

    pub fn finish(&mut self, vault: &Vault, uploaded: [u8; 32]) -> Result<Outcome> {
        self.remember(vault, Some(uploaded))?;
        if vault.profile_hash()? != uploaded {
            return Err(CHANGED);
        }
        Ok(Outcome::Uploaded)
    }
}

#[cfg(test)]
mod tests;
