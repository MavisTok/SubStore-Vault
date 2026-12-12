use crate::Result;
use serde::{Deserialize, Serialize};
use url::Url;
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendInput {
    pub name: String,
    pub origin: String,
    pub secret_path: String,
    pub cert_sha256_pin: Option<String>,
}

impl BackendInput {
    /// Parses user-entered connection strings, supporting:
    /// - Full URLs (`https://host:port/secret` or root `http://127.0.0.1:3000`)
    /// - Host + port + path without scheme (`192.0.2.10:3001/example`, `localhost:3000`)
    /// - One-click frontend links (`https://ui.example.org/?api=https://backend.example.org/example`)
    pub fn from_raw_url(
        name: String,
        raw: &str,
        cert_sha256_pin: Option<String>,
    ) -> Result<Self> {
        let mut trimmed = ZeroizingString(raw.trim().to_owned());
        if trimmed.0.is_empty() {
            return Err("请输入后端连接地址");
        }

        // If user pasted a Sub-Store frontend quick-config URL (?api=...), extract `api`
        if trimmed.0.contains("://") {
            if let Ok(outer) = Url::parse(&trimmed.0) {
                if let Some((_, api_val)) = outer.query_pairs().find(|(k, _)| k == "api") {
                    let extracted = api_val.trim().to_owned();
                    if !extracted.is_empty() {
                        trimmed.0 = extracted;
                    }
                }
            }
        }

        let normalized = ZeroizingString(if trimmed.0.contains("://") {
            trimmed.0.clone()
        } else {
            format!("http://{}", trimmed.0)
        });

        let url = Url::parse(&normalized.0).map_err(|_| "连接地址格式无效")?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("连接地址只能包含协议、主机、端口和路径（不含查询参数或账密）");
        }

        let pin = cert_sha256_pin
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());

        let mut input = Self {
            name,
            origin: url.origin().ascii_serialization(),
            secret_path: url.path().to_owned(),
            cert_sha256_pin: pin,
        };
        input.validate()?;
        Ok(input)
    }

    pub(crate) fn validate(&mut self) -> Result<()> {
        let url = Url::parse(&self.origin).map_err(|_| "地址格式无效")?;
        if !matches!(url.scheme(), "https" | "http")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("地址只能包含协议、主机和端口");
        }
        self.origin = url.origin().ascii_serialization();
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() || self.name.chars().count() > 80 {
            return Err("代号应为 1 至 80 个字符");
        }
        let path = self.secret_path.trim_matches('/');
        if path.is_empty() {
            // Standalone Node.js / reverse-proxied root backends serve directly at `/`
            self.secret_path.clear();
        } else {
            if path.len() > 2048
                || !path.split('/').all(|s| {
                    !s.is_empty()
                        && s != "."
                        && s != ".."
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
                })
            {
                return Err("密钥路径需要有效的 URL 路径段");
            }
            self.secret_path = format!("/{path}");
        }
        if let Some(pin) = &self.cert_sha256_pin {
            if url.scheme() != "https"
                || pin.len() != 64
                || !pin.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err("证书指纹应为 HTTPS 叶证书的 64 位 SHA-256 十六进制值");
            }
        }
        Ok(())
    }
}

#[derive(Zeroize, ZeroizeOnDrop)]
struct ZeroizingString(String);

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    pub id: String,
    pub endpoint: BackendInput,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Profiles {
    pub active: Option<String>,
    pub records: Vec<Record>,
}
impl Profiles {
    pub(crate) fn validate(&mut self) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        for r in &mut self.records {
            if uuid::Uuid::parse_str(&r.id).is_err() || !ids.insert(r.id.clone()) {
                return Err("备份包含无效记录");
            }
            r.endpoint.validate()?;
        }
        match &self.active {
            None if self.records.is_empty() => Ok(()),
            Some(id) if ids.contains(id) => Ok(()),
            _ => Err("当前后端无效"),
        }
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeBackendSummary {
    pub id: String,
    pub name: String,
    pub masked_endpoint: &'static str,
    pub is_active: bool,
    pub is_https: bool,
    pub has_secret_path: bool,
    pub has_cert_pin: bool,
}
