use super::{
    public_http::{allowed, source_client},
    read_body, Gateway,
};
use crate::Result;
use serde::{Deserialize, Serialize};
use url::Url;

const MAX_MANIFEST: usize = 8 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
pub struct IconCollection {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    icons: Vec<Icon>,
}

#[derive(Deserialize, Serialize)]
struct Icon {
    #[serde(default)]
    name: String,
    url: String,
}

// Return only the fields consumed by the picker, never a generic HTTP response.
fn parse_manifest(base: &Url, bytes: &[u8]) -> Result<IconCollection> {
    let mut collection: IconCollection =
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| "图标仓库未返回有效的图标列表")?;
    collection.icons.retain_mut(|icon| {
        let raw = icon.url.trim();
        if raw.is_empty() || raw.len() > 16384 {
            return false;
        }
        let Ok(url) = base.join(raw) else {
            return false;
        };
        // Match the image CSP. Reject local, credential-bearing and virtual URLs.
        if url.scheme() != "https" || !allowed(&url) {
            return false;
        }
        icon.url = url.into();
        true
    });
    Ok(collection)
}

impl Gateway {
    pub async fn fetch_icon_collection(&self, raw: &str) -> Result<IconCollection> {
        let url = Url::parse(raw.trim()).map_err(|_| "图标仓库地址无效")?;
        if raw.len() > 16384 || !allowed(&url) {
            return Err("请使用公网图标仓库地址");
        }
        let response = source_client()
            .user_agent("SubStore-Vault")
            .build()
            .map_err(|_| "网络引擎不可用")?
            .get(url)
            .header("Accept-Encoding", "identity")
            .send()
            .await
            .map_err(|_| "连接图标仓库失败，请检查网络或 GitHub 代理设置")?;
        if response.status() != reqwest::StatusCode::OK {
            return Err("图标仓库请求失败，请检查仓库地址");
        }
        let base = response.url().clone();
        let bytes = read_body(response, MAX_MANIFEST).await?;
        parse_manifest(&base, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_resolves_relative_images_and_rejects_unsafe_links() {
        let base = Url::parse("https://icons.example/set/index.json?token=demo").unwrap();
        let input = br#"{"name":"Demo","other":"hidden","icons":[
            {"name":"test","url":"../test.png","extra":"hidden"},
            {"url":"https://cdn.example/icon.svg"},
            {"url":"javascript:alert(1)"},{"url":"https://localhost/image"},
            {"url":"https://vault.substore.internal/logo"},
            {"url":"https://a:b@cdn.example/x"},{"url":"https://127.0.0.1/x"}
        ]}"#;
        let result = parse_manifest(&base, input).unwrap();
        assert_eq!(result.icons.len(), 2);
        assert_eq!(result.icons[0].url, "https://icons.example/test.png");
        assert_eq!(result.icons[1].url, "https://cdn.example/icon.svg");
        assert!(!serde_json::to_string(&result).unwrap().contains("hidden"));
        assert!(parse_manifest(&base, b"<html>403</html>").is_err());
        assert!(parse_manifest(&base, br#"{"other":"data"}"#).is_err());
    }

    #[tokio::test]
    async fn live_icon_manifest_when_configured() {
        let Ok(url) = std::env::var("SUBSTORE_E2E_ICON_URL") else {
            return;
        };
        let backend = crate::BackendInput::from_raw_url(
            "test".into(),
            "https://example.invalid/test-only",
            None,
        )
        .unwrap();
        let icons = Gateway::new(backend)
            .unwrap()
            .fetch_icon_collection(&url)
            .await
            .unwrap();
        assert!(!icons.icons.is_empty());
        eprintln!("Loaded {} HTTPS icons", icons.icons.len());
    }
}
