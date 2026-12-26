use super::{Remote, Result, Upload, CHANGED};
use crate::crypto::LIMIT;
use rand::{rngs::OsRng, RngCore};
use reqwest::{header, redirect::Policy, Client, RequestBuilder, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;
use url::Url;
use zeroize::Zeroizing;

const PATH: &str = "/substore.ssvault";
const TOKEN: &str = "https://api.dropboxapi.com/oauth2/token";
const METADATA: &str = "https://api.dropboxapi.com/2/files/get_metadata";
const DOWNLOAD: &str = "https://content.dropboxapi.com/2/files/download";
const UPLOAD: &str = "https://content.dropboxapi.com/2/files/upload";
const NETWORK: &str = "连接 Dropbox 失败，请检查网络后重试";
const AUTH: &str = "Dropbox 授权失败，请检查 App key 和授权码或重新授权";
const INVALID: &str = "Dropbox 响应异常，未完成同步";
const TOO_LARGE: &str = "Dropbox 备份超过 1 MiB";

pub struct Authorization {
    app_key: String,
    verifier: Zeroizing<String>,
}

pub struct Dropbox {
    client: Client,
    access: Zeroizing<String>,
}

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| NETWORK)
}

fn validate_key(key: &str) -> Result<&str> {
    let key = key.trim();
    if key.is_empty() || key.len() > 256 || !key.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err("请输入有效的 Dropbox App key");
    }
    Ok(key)
}

fn challenge(verifier: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut output = String::with_capacity(43);
    let mut buffer = 0u16;
    let mut bits = 0;
    for byte in Sha256::digest(verifier.as_bytes()) {
        buffer = (buffer << 8) | u16::from(byte);
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            output.push(ALPHABET[((buffer >> bits) & 63) as usize] as char);
        }
    }
    output.push(ALPHABET[((buffer << (6 - bits)) & 63) as usize] as char);
    output
}

impl Authorization {
    pub fn new(app_key: String) -> Result<Self> {
        let app_key = validate_key(&app_key)?.to_owned();
        let mut random = Zeroizing::new([0u8; 32]);
        OsRng
            .try_fill_bytes(&mut *random)
            .map_err(|_| "无法生成 Dropbox 授权凭据")?;
        Ok(Self {
            app_key,
            verifier: Zeroizing::new(hex::encode(random.as_slice())),
        })
    }

    pub fn url(&self) -> String {
        let mut url = Url::parse("https://www.dropbox.com/oauth2/authorize").unwrap();
        url.query_pairs_mut()
            .append_pair("client_id", &self.app_key)
            .append_pair("response_type", "code")
            .append_pair("token_access_type", "offline")
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge(&self.verifier));
        url.into()
    }

    pub async fn exchange(self, code: String) -> Result<String> {
        let code = Zeroizing::new(code);
        token(&client()?, &self.app_key, code.trim(), Some(&self.verifier)).await
    }
}

#[derive(Deserialize, zeroize::ZeroizeOnDrop)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
}

async fn token(client: &Client, key: &str, secret: &str, verifier: Option<&str>) -> Result<String> {
    if !valid_secret(secret) {
        return Err(AUTH);
    }
    let mut fields = vec![("client_id", key)];
    if let Some(verifier) = verifier {
        fields.extend([
            ("grant_type", "authorization_code"),
            ("code", secret),
            ("code_verifier", verifier),
        ]);
    } else {
        fields.extend([("grant_type", "refresh_token"), ("refresh_token", secret)]);
    }
    let response = client
        .post(TOKEN)
        .form(&fields)
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if response.status() == 400 {
        return Err(AUTH);
    }
    let raw = Zeroizing::new(body(success(response)?, 65536, INVALID).await?);
    let mut tokens: Tokens = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
    if !valid_secret(&tokens.access_token) {
        return Err(INVALID);
    }
    if verifier.is_some() {
        tokens
            .refresh_token
            .take()
            .filter(|value| valid_secret(value))
            .ok_or(AUTH)
    } else {
        Ok(std::mem::take(&mut tokens.access_token))
    }
}

fn valid_secret(value: &str) -> bool {
    !value.is_empty() && value.len() <= 16384 && value.bytes().all(|byte| byte.is_ascii_graphic())
}

pub async fn connect(app_key: &str, refresh: &str) -> Result<Dropbox> {
    let client = client()?;
    let access = token(&client, validate_key(app_key)?, refresh, None).await?;
    Ok(Dropbox {
        client,
        access: Zeroizing::new(access),
    })
}

fn success(response: Response) -> Result<Response> {
    match response.status().as_u16() {
        200 => Ok(response),
        401 => Err(AUTH),
        403 => Err("Dropbox 拒绝访问，请检查应用权限"),
        429 => Err("Dropbox 请求过于频繁，请稍后再试"),
        507 => Err("Dropbox 空间不足"),
        _ => Err(INVALID),
    }
}

async fn body(mut response: Response, limit: usize, overflow: &'static str) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|size| size > limit as u64)
    {
        return Err(overflow);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if chunk.len() > limit - bytes.len() {
            return Err(overflow);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[derive(Deserialize)]
struct Metadata {
    rev: String,
    size: u64,
}

fn metadata(raw: &[u8]) -> Result<Metadata> {
    let file: Metadata = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    if !valid_rev(&file.rev) {
        return Err(INVALID);
    }
    if file.size > LIMIT as u64 {
        return Err(TOO_LARGE);
    }
    Ok(file)
}

fn valid_rev(rev: &str) -> bool {
    (9..=256).contains(&rev.len())
        && rev
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn path_error(raw: &[u8]) -> Result<()> {
    let data: Value = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    let error = &data["error"];
    if error[".tag"] != "path" {
        return Err(INVALID);
    }
    let path = &error["path"];
    if path[".tag"] == "not_found" {
        return Ok(());
    }
    let reason = error
        .get("reason")
        .or_else(|| path.get("reason"))
        .unwrap_or(path);
    match reason[".tag"].as_str() {
        Some("conflict") => Err(CHANGED),
        Some("insufficient_space") => Err("Dropbox 空间不足"),
        _ => Err("Dropbox 无法访问备份文件，请检查路径和应用权限"),
    }
}

async fn read_file(request: RequestBuilder) -> Result<Option<Response>> {
    let response = request.send().await.map_err(|_| NETWORK)?;
    if response.status() == 409 {
        path_error(&body(response, 65536, INVALID).await?)?;
        return Ok(None);
    }
    success(response).map(Some)
}

impl Dropbox {
    fn post(&self, endpoint: &str) -> RequestBuilder {
        self.client.post(endpoint).bearer_auth(self.access.as_str())
    }

    async fn lookup(&self) -> Result<Option<Metadata>> {
        let request = self
            .post(METADATA)
            .header(header::CONTENT_TYPE, "application/json")
            .body(json!({"path": PATH}).to_string());
        let Some(response) = read_file(request).await? else {
            return Ok(None);
        };
        metadata(&body(response, 65536, INVALID).await?).map(Some)
    }

    pub async fn check(&self) -> Result<()> {
        self.lookup().await.map(|_| ())
    }

    pub async fn fetch(&self, cached: Option<&str>) -> Result<Option<Remote>> {
        if let Some(cached) = cached {
            let Some(file) = self.lookup().await? else {
                return Ok(None);
            };
            if file.rev == cached {
                return Ok(Some(Remote {
                    bytes: None,
                    etag: Some(file.rev),
                }));
            }
        }
        let request = self
            .post(DOWNLOAD)
            .header("Dropbox-API-Arg", json!({"path": PATH}).to_string());
        let Some(response) = read_file(request).await? else {
            return Ok(None);
        };
        let file = metadata(
            response
                .headers()
                .get("Dropbox-API-Result")
                .ok_or(INVALID)?
                .as_bytes(),
        )?;
        let bytes = body(response, LIMIT, TOO_LARGE).await?;
        if bytes.len() as u64 != file.size {
            return Err(INVALID);
        }
        Ok(Some(Remote {
            bytes: Some(bytes),
            etag: Some(file.rev),
        }))
    }

    fn upload_request(&self, upload: Upload) -> Result<RequestBuilder> {
        if upload.bytes.len() > LIMIT {
            return Err(TOO_LARGE);
        }
        let mode = match upload.previous {
            None => json!("add"),
            Some(rev) if valid_rev(&rev) => json!({".tag":"update", "update":rev}),
            Some(_) => return Err(CHANGED),
        };
        let args =
            json!({"path": PATH, "mode": mode, "autorename": false, "strict_conflict": true});
        Ok(self
            .post(UPLOAD)
            .header("Dropbox-API-Arg", args.to_string())
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(upload.bytes))
    }

    pub async fn upload(&self, upload: Upload) -> Result<Option<String>> {
        let size = upload.bytes.len();
        let response = self
            .upload_request(upload)?
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if response.status() == 409 {
            path_error(&body(response, 65536, INVALID).await?)?;
            return Err(CHANGED);
        }
        let file = metadata(&body(success(response)?, 65536, INVALID).await?)?;
        if file.size != size as u64 {
            return Err(INVALID);
        }
        Ok(Some(file.rev))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_offline_authorization_uses_fresh_s256() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert!(Authorization::new("key&redirect_uri=bad".into()).is_err());
        let auth = Authorization::new(" example123 ".into()).unwrap();
        assert_ne!(
            auth.url(),
            Authorization::new("example123".into()).unwrap().url()
        );
        let url = Url::parse(&auth.url()).unwrap();
        let params = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(params["client_id"], "example123");
        assert_eq!(params["response_type"], "code");
        assert_eq!(params["token_access_type"], "offline");
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(params["code_challenge"], challenge(&auth.verifier));
        assert!(!params.contains_key("redirect_uri"));
        assert!(!url.as_str().contains(auth.verifier.as_str()));
    }

    #[test]
    fn only_explicit_missing_path_is_absent() {
        assert_eq!(
            path_error(br#"{"error":{".tag":"path","path":{".tag":"not_found"}}}"#),
            Ok(())
        );
        assert!(path_error(br#"{"error_summary":"path/not_found/..."}"#).is_err());
        assert!(path_error(br#"{"error":{".tag":"path","path":{".tag":"not_file"}}}"#).is_err());
        assert_eq!(
            path_error(br#"{"error":{".tag":"path","reason":{".tag":"conflict"}}}"#),
            Err(CHANGED)
        );
        assert_eq!(
            path_error(br#"{"error":{".tag":"path","path":{"reason":{".tag":"conflict"}}}}"#),
            Err(CHANGED)
        );
    }

    #[test]
    fn writes_require_strict_add_or_exact_revision() {
        let service = Dropbox {
            client: client().unwrap(),
            access: Zeroizing::new("test".into()),
        };
        let upload = |previous, size| {
            service.upload_request(Upload {
                bytes: vec![0; size],
                previous,
                local: [0; 32],
            })
        };
        for (previous, expected) in [
            (None, json!("add")),
            (
                Some("123abcdef".into()),
                json!({".tag":"update","update":"123abcdef"}),
            ),
        ] {
            let request = upload(previous, LIMIT).unwrap().build().unwrap();
            let args: Value =
                serde_json::from_slice(request.headers()["Dropbox-API-Arg"].as_bytes()).unwrap();
            assert_eq!(
                args,
                json!({"path":"/substore.ssvault", "mode":expected,"autorename":false,"strict_conflict":true})
            );
        }
        assert!(matches!(upload(Some(String::new()), 1), Err(CHANGED)));
        assert!(matches!(upload(None, LIMIT + 1), Err(TOO_LARGE)));
    }

    #[test]
    fn rejects_missing_revision_and_oversize_metadata() {
        assert!(metadata(br#"{"size":5}"#).is_err());
        assert!(metadata(br#"{"size":1048576,"rev":"123abcdef"}"#).is_ok());
        assert!(matches!(
            metadata(br#"{"size":1048577,"rev":"123abcdef"}"#),
            Err(TOO_LARGE)
        ));
    }
}
