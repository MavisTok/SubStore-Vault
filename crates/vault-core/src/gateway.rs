mod icons;
mod public_http;
pub use icons::IconCollection;
mod subscription;
pub use subscription::SubscriptionDraft;

use crate::{BackendInput, Result};
use percent_encoding::percent_decode_str;
use reqwest::{redirect::Policy, Client, Method};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{ring, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
    DigitallySignedStruct, Error, SignatureScheme,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use url::Url;
use zeroize::Zeroizing;

pub const VIRTUAL: &str = "https://vault.substore.internal";
const VIRTUAL_ESCAPED: &str = r"https:\/\/vault.substore.internal";
const MAX_BODY: usize = 16 * 1024 * 1024;
// JSON escaping, metadata and existing subscriptions need room beyond one source file.
const MAX_SUB_BODY: usize = 64 * 1024 * 1024;
const SUB_UPLOAD_ERROR: &str =
    "后端拒收大文件（HTTP 413），请检查 Sub-Store 的 SUB_STORE_BODY_JSON_LIMIT 和反向代理上传限制";

fn is_subscription_path(path: &str) -> bool {
    matches!(path, "/api/subs" | "/api/preview/sub") || path.starts_with("/api/sub/")
}

fn response_limit(method: &str, path: &str) -> usize {
    // Preview GETs can be larger than the original subscription after conversion.
    if is_subscription_path(path)
        || (method == "GET" && (path.starts_with("/download/") || path.starts_with("/share/")))
    {
        MAX_SUB_BODY
    } else {
        MAX_BODY
    }
}

async fn read_body(mut response: reqwest::Response, limit: usize) -> Result<Zeroizing<Vec<u8>>> {
    let mut buf = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| "响应读取失败")? {
        if chunk.len() > limit - buf.len() {
            return Err("响应过大");
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProxyRequest {
    pub method: String,
    pub relative_path_and_query: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
}
#[derive(Serialize)]
pub struct ProxyResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

#[derive(Debug)]
struct LeafPin([u8; 32]);
impl ServerCertVerifier for LeafPin {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        if Sha256::digest(leaf.as_ref()).as_slice() != self.0 {
            return Err(Error::General("certificate pin mismatch".into()));
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            m,
            c,
            s,
            &ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            m,
            c,
            s,
            &ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn allowed_path(relative: &str) -> bool {
    if relative.len() > 16384 || relative.contains('#') || relative.chars().any(char::is_control) {
        return false;
    }
    let path = relative.split('?').next().unwrap_or("");
    if !["/api/", "/download/", "/share/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
    {
        return false;
    }
    path.split('/').skip(1).all(|segment| {
        let Ok(decoded) = percent_decode_str(segment).decode_utf8() else {
            return false;
        };
        !matches!(decoded.as_ref(), "." | "..")
            && !decoded.contains(['/', '\\', '%', '?', '#'])
            && !decoded.chars().any(char::is_control)
    })
}

pub struct Gateway {
    endpoint: BackendInput,
    client: Client,
}

impl Gateway {
    pub fn new(mut endpoint: BackendInput) -> Result<Self> {
        endpoint.validate()?;
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(8));
        if let Some(pin) = &endpoint.cert_sha256_pin {
            let mut digest = [0; 32];
            hex::decode_to_slice(pin, &mut digest).map_err(|_| "指纹格式错误")?;
            let config =
                rustls::ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
                    .with_safe_default_protocol_versions()
                    .map_err(|_| "TLS 配置失败")?
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(LeafPin(digest)))
                    .with_no_client_auth();
            builder = builder.use_preconfigured_tls(config);
        }
        Ok(Self {
            endpoint,
            client: builder.build().map_err(|_| "网络引擎不可用")?,
        })
    }

    fn base_url(&self) -> Zeroizing<String> {
        Zeroizing::new(format!(
            "{}{}",
            self.endpoint.origin, self.endpoint.secret_path
        ))
    }

    fn url(&self, relative: &str) -> Result<Url> {
        if !allowed_path(relative) {
            return Err("请求路径无效");
        }
        Url::parse(&Zeroizing::new(format!(
            "{}{}{}",
            self.endpoint.origin,
            if relative.starts_with("/share/") {
                ""
            } else {
                self.endpoint.secret_path.as_str()
            },
            relative
        )))
        .map_err(|_| "请求地址无效")
    }

    /// Only the native clipboard handler consumes this URL.
    pub fn download_link(&self, relative: &str) -> Result<Zeroizing<String>> {
        if !["/download/", "/share/", "/api/file/", "/api/wholeFile/"]
            .iter()
            .any(|p| relative.starts_with(p))
        {
            return Err("仅支持订阅下载、文件或分享链接");
        }
        Ok(Zeroizing::new(self.url(relative)?.to_string()))
    }

    /// Reverses virtualized self-links in outgoing request payloads (e.g. saving
    /// an edited subscription or restoring a Sub-Store JSON backup) back to the
    /// real backend endpoint so stored backend data is never polluted with VIRTUAL.
    fn unscrub(&self, text: &str) -> Zeroizing<String> {
        let base = self.base_url();
        let share_virtual = format!("{VIRTUAL}/share/");
        let share_real = Zeroizing::new(format!("{}/share/", self.endpoint.origin));

        let mut restored = text
            .replace(&share_virtual, &share_real)
            .replace(VIRTUAL, base.as_str());

        if restored.contains(VIRTUAL_ESCAPED) {
            let escaped_origin = Zeroizing::new(self.endpoint.origin.replace('/', r"\/"));
            let escaped_base = Zeroizing::new(base.replace('/', r"\/"));
            let escaped_share_v = format!(r"{VIRTUAL_ESCAPED}\/share\/");
            let escaped_share_r = Zeroizing::new(format!(r"{}\/share\/", escaped_origin.as_str()));
            restored = restored
                .replace(&escaped_share_v, &escaped_share_r)
                .replace(VIRTUAL_ESCAPED, &escaped_base);
        }
        Zeroizing::new(restored)
    }

    fn scrub(&self, text: &str) -> String {
        let base = self.base_url();
        let mut out = text
            .replace(base.as_str(), VIRTUAL)
            .replace(&self.endpoint.origin, VIRTUAL);

        if !self.endpoint.secret_path.is_empty() {
            let token = self.endpoint.secret_path.trim_start_matches('/');
            out = out.replace(&self.endpoint.secret_path, "/[REDACTED]");
            // Avoid corrupting short JSON keys/words (like "sub" or "api") inside subscription content;
            // exact-match token values or longer random tokens (>= 8 chars) are safely redacted.
            if out == token || token.len() >= 8 {
                out = out.replace(token, "[REDACTED]");
            }
        }
        out
    }

    fn sanitize_env_payload(val: &mut serde_json::Value) {
        if let Some(node) = val
            .pointer_mut("/data/meta/node")
            .and_then(|v| v.as_object_mut())
        {
            node.remove("argv");
            node.remove("filename");
            node.remove("dirname");
            node.remove("cwd");
            if let Some(env_map) = node.get_mut("env").and_then(|v| v.as_object_mut()) {
                env_map.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "SUB_STORE_BACKEND_CUSTOM_NAME" | "SUB_STORE_BACKEND_CUSTOM_ICON"
                    )
                });
            }
        }
    }

    fn scrub_json(&self, v: &mut serde_json::Value) {
        use serde_json::Value::*;
        match v {
            String(s) => *s = self.scrub(s),
            Array(a) => a.iter_mut().for_each(|val| self.scrub_json(val)),
            Object(map) => {
                for (key, mut val) in std::mem::take(map) {
                    self.scrub_json(&mut val);
                    map.insert(self.scrub(&key), val);
                }
            }
            _ => {}
        }
    }

    pub async fn request(&self, p: ProxyRequest) -> Result<ProxyResponse> {
        let method = match p.method.as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PATCH" => Method::PATCH,
            "PUT" => Method::PUT,
            "DELETE" => Method::DELETE,
            "HEAD" => Method::HEAD,
            _ => return Err("不支持该请求方法"),
        };
        let path = p
            .relative_path_and_query
            .split('?')
            .next()
            .unwrap_or_default();
        let is_env_route = path == "/api/utils/env";
        let subscription = is_subscription_path(path);
        let limit = if subscription { MAX_SUB_BODY } else { MAX_BODY };

        let mut req = self
            .client
            .request(method, self.url(&p.relative_path_and_query)?);
        for (name, value) in p.headers {
            if matches!(
                name.to_ascii_lowercase().as_str(),
                "accept" | "content-type" | "if-none-match" | "if-modified-since"
            ) {
                req = req.header(name, value);
            }
        }
        if let Some(body) = p.body {
            if body.len() > limit {
                return Err("请求体过大");
            }
            req = if body.contains(VIRTUAL) || body.contains(VIRTUAL_ESCAPED) {
                let restored = self.unscrub(&body);
                if restored.len() > limit {
                    return Err("请求体过大");
                }
                req.body(restored.as_bytes().to_vec())
            } else {
                req.body(body)
            };
        }
        let resp = req
            .send()
            .await
            .map_err(|_| "后端连接失败，请检查网络、地址或证书")?;
        let status = resp.status().as_u16();
        if subscription && status == 413 {
            // A proxy may return an HTML error with internal server details.
            return Ok(ProxyResponse {
                status,
                headers: [("content-type".into(), "application/json".into())].into(),
                body: serde_json::json!({"status":"failed","error":{"message":SUB_UPLOAD_ERROR}})
                    .to_string(),
            });
        }
        let mut headers = BTreeMap::new();
        for name in [
            "content-type",
            "subscription-userinfo",
            "content-disposition",
            "etag",
            "last-modified",
        ] {
            if let Some(value) = resp.headers().get(name).and_then(|v| v.to_str().ok()) {
                headers.insert(name.to_owned(), self.scrub(value));
            }
        }
        let buf = read_body(resp, response_limit(&p.method, path)).await?;
        let text = std::str::from_utf8(&buf).map_err(|_| "后端返回了非文本响应")?;
        let body = if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(text) {
            if is_env_route {
                Self::sanitize_env_payload(&mut val);
            }
            self.scrub_json(&mut val);
            val.to_string()
        } else {
            self.scrub(text)
        };
        Ok(ProxyResponse {
            status,
            headers,
            body,
        })
    }

    pub async fn probe(&self) -> Result<String> {
        let resp = self
            .request(ProxyRequest {
                method: "GET".into(),
                relative_path_and_query: "/api/utils/env".into(),
                headers: BTreeMap::new(),
                body: None,
            })
            .await?;
        if resp.status == 404 {
            return Err("后端返回 404，请检查密钥路径 (Secret Path) 是否正确");
        }
        let env: serde_json::Value = serde_json::from_str(&resp.body)
            .map_err(|_| "后端未返回有效 JSON（请确认地址指向 Sub-Store 后端）")?;
        if !(200..300).contains(&resp.status)
            || env["status"] != "success"
            || env["data"]["backend"].as_str().is_none()
        {
            return Err("后端握手校验未通过");
        }
        Ok(env["data"]["version"].as_str().unwrap_or("").to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[tokio::test]
    async fn forwards_to_bound_endpoint_and_scrubs_response() {
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin = format!("http://{}", server.local_addr().unwrap());
        let origin_copy = origin.clone();
        let peer = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&conn).lines().map(|s| s.unwrap());
            assert_eq!(
                lines.next().unwrap(),
                "GET /token-example/api/subs?raw=1 HTTP/1.1"
            );
            let headers = lines
                .take_while(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            assert!(!headers.contains("referer:") && !headers.contains("cookie:"));
            let body = serde_json::json!({
                "url": format!("{origin_copy}/token-example/download/demo"),
                "path": "token-example",
                "nodeHost": "127.0.0.1"
            })
            .to_string();
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: session=token-example\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let gw = Gateway::new(BackendInput {
            name: "test".into(),
            origin,
            secret_path: "/token-example".into(),
            cert_sha256_pin: None,
        })
        .unwrap();
        let response = gw
            .request(ProxyRequest {
                method: "GET".into(),
                relative_path_and_query: "/api/subs?raw=1".into(),
                headers: BTreeMap::from([
                    ("Referer".into(), "private".into()),
                    ("Cookie".into(), "private".into()),
                ]),
                body: None,
            })
            .await
            .unwrap();
        peer.join().unwrap();
        assert_eq!(response.status, 200);
        assert!(!response.headers.contains_key("set-cookie"));
        assert!(!response.body.contains("token-example"));
        assert!(response
            .body
            .contains("https://vault.substore.internal/download/demo"));
    }

    #[test]
    fn preview_allows_large_exports_without_raising_other_limits() {
        for path in [
            "/download/demo",
            "/download/collection/group",
            "/share/sub/demo",
        ] {
            assert_eq!(response_limit("GET", path), MAX_SUB_BODY);
            assert_eq!(response_limit("POST", path), MAX_BODY);
        }
        assert_eq!(response_limit("GET", "/api/utils/env"), MAX_BODY);
        assert_eq!(response_limit("GET", "/downloads/demo"), MAX_BODY);
        assert_eq!(response_limit("POST", "/api/preview/sub"), MAX_SUB_BODY);
    }

    #[test]
    fn confines_paths() {
        for path in [
            "//external.test/api/a",
            "/api/../private",
            "/api/%2e%2e/data",
            "/api/%252f",
            "/api/a%5cb",
            "/api/a#x",
            "/outside",
        ] {
            assert!(!allowed_path(path), "{path}");
        }
        assert!(allowed_path("/api/sub/%E7%A4%BA%E4%BE%8B?raw=true"));
    }

    #[test]
    fn public_share_and_file_links_resolve_correctly() {
        let gateway = Gateway::new(BackendInput {
            name: "test".into(),
            origin: "https://example.invalid".into(),
            secret_path: "/admin-token".into(),
            cert_sha256_pin: None,
        })
        .unwrap();
        assert_eq!(
            &**gateway
                .download_link("/share/sub/name?token=public")
                .unwrap(),
            "https://example.invalid/share/sub/name?token=public"
        );
        assert_eq!(
            &**gateway.download_link("/download/name").unwrap(),
            "https://example.invalid/admin-token/download/name"
        );
        assert_eq!(
            &**gateway.download_link("/api/file/demo").unwrap(),
            "https://example.invalid/admin-token/api/file/demo"
        );
    }

    #[test]
    fn root_path_backend_validates_and_unscrubs_cleanly() {
        let input = BackendInput::from_raw_url("Local".into(), "127.0.0.1:3000/", None).unwrap();
        assert_eq!(input.origin, "http://127.0.0.1:3000");
        assert_eq!(input.secret_path, "");
        let gw = Gateway::new(input).unwrap();
        let restored = gw.unscrub(r#"{"url":"https://vault.substore.internal/download/a"}"#);
        assert_eq!(&*restored, r#"{"url":"http://127.0.0.1:3000/download/a"}"#);
    }
}
