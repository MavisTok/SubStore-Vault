use super::public_http::{allowed, source_client};
use super::{read_body, Gateway, MAX_SUB_BODY, SUB_UPLOAD_ERROR, VIRTUAL, VIRTUAL_ESCAPED};
use crate::Result;
use reqwest::{
    header::{HeaderValue, CONTENT_TYPE},
    ClientBuilder, StatusCode,
};
use serde::{de::IgnoredAny, Deserialize, Serialize};
use url::Url;
use zeroize::Zeroizing;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const SOURCE_TOO_LARGE: &str = "本机下载的订阅文件超过 32 MiB，请使用精简订阅链接";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionDraft {
    pub content: String,
    pub node_count: usize,
    pub nodes_only: bool,
}

async fn download(client: ClientBuilder, raw: &str, ua: &str) -> Result<Zeroizing<String>> {
    let raw = raw.trim();
    if raw.len() > 16384 || raw.chars().any(char::is_whitespace) || raw.contains('\\') {
        return Err("请一次填写一个完整的订阅链接");
    }
    let url = Url::parse(raw).map_err(|_| "请输入完整的 HTTP 或 HTTPS 订阅链接")?;
    if !allowed(&url) {
        return Err("仅支持不含账号密码的公网 HTTP 或 HTTPS 订阅链接");
    }
    let ua = ua.trim();
    if ua.len() > 512 || !ua.is_ascii() {
        return Err("User-Agent 格式无效");
    }
    let ua = HeaderValue::from_str(if ua.is_empty() { "Clash.Meta" } else { ua })
        .map_err(|_| "User-Agent 格式无效")?;
    let mut response = client
        .user_agent(ua)
        .build()
        .map_err(|_| "网络引擎不可用")?
        .get(url)
        .header("Accept-Encoding", "identity")
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "本机拉取超时，请检查网络"
            } else {
                "本机连接订阅源失败，请检查网络、地址或证书"
            }
        })?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err("订阅源拒绝访问，请检查链接、网络出口或 User-Agent")
        }
        status if status.is_redirection() => return Err("订阅源重定向异常"),
        _ => return Err("订阅源未返回完整文件，请检查链接后重试"),
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(SOURCE_TOO_LARGE);
    }
    if response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|mime| mime.to_ascii_lowercase().contains("text/html"))
    {
        return Err("订阅源返回了网页，请检查链接或 User-Agent");
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| "订阅文件读取失败")? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return Err(SOURCE_TOO_LARGE);
        }
        bytes.extend_from_slice(&chunk);
    }
    let content = std::str::from_utf8(&bytes)
        .map_err(|_| "订阅文件不是 UTF-8 文本")?
        .trim_start_matches('\u{feff}');
    if content.trim().is_empty() || content.trim_start().starts_with('<') || content.contains('\0')
    {
        return Err("订阅内容为空或格式异常，请检查链接或 User-Agent");
    }
    // A source must never be able to trigger expansion of a virtual backend URL.
    if content.contains(VIRTUAL) || content.contains(VIRTUAL_ESCAPED) {
        return Err("订阅内容包含保留地址");
    }
    Ok(Zeroizing::new(content.to_owned()))
}

// On HTTP 413 only, retry a conventional Clash block list without the surrounding
// rules and groups. Keep the complete block verbatim, including nested options.
// Unsupported layouts, aliases and ambiguous boundaries must not produce a partial list.
fn clash_nodes(content: &str) -> Option<&str> {
    let mut start = None;
    let mut end = None;
    let mut offset = 0;
    let mut has_item = false;
    for line in content.split_inclusive('\n') {
        let text = line.trim_end();
        if text == "proxies:" {
            if start.is_some() {
                return None;
            }
            start = Some(offset);
        } else if start.is_some() && end.is_none() {
            if text.trim_start().starts_with("- ") {
                has_item = true;
            } else if !text.is_empty() && !text.starts_with([' ', '#']) {
                let (key, _) = text.split_once(':')?;
                if key.is_empty()
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                {
                    return None;
                }
                end = Some(offset);
            }
        }
        offset += line.len();
    }
    let block = &content[start?..end.unwrap_or(content.len())];
    (has_item && block.len() < content.len() && !block.contains('*')).then_some(block)
}

#[derive(Serialize)]
struct PreviewRequest<'a> {
    name: &'static str,
    source: &'static str,
    content: &'a str,
    process: [(); 0],
}

#[derive(Deserialize)]
struct PreviewResponse {
    status: String,
    data: Option<PreviewData>,
}

#[derive(Deserialize)]
struct PreviewData {
    // IgnoredAny is zero-sized. Skip both sets of node details instead of
    // constructing and reserializing two large JSON trees just to get a count.
    original: Vec<IgnoredAny>,
}

impl Gateway {
    pub async fn fetch_subscription(&self, raw: &str, ua: &str) -> Result<SubscriptionDraft> {
        let content = download(source_client(), raw, ua).await?;
        self.preview_subscription(&content).await
    }

    async fn preview_subscription(&self, content: &str) -> Result<SubscriptionDraft> {
        let (content, node_count, nodes_only) = match self.preview_count(content).await? {
            Some(count) => (content, count, false),
            None => {
                let nodes = clash_nodes(content).ok_or(SUB_UPLOAD_ERROR)?;
                let count = self.preview_count(nodes).await?.ok_or(SUB_UPLOAD_ERROR)?;
                (nodes, count, true)
            }
        };
        Ok(SubscriptionDraft {
            content: content.to_owned(),
            node_count,
            nodes_only,
        })
    }

    // None means the server explicitly rejected this upload as too large.
    async fn preview_count(&self, content: &str) -> Result<Option<usize>> {
        let body = serde_json::to_vec(&PreviewRequest {
            name: "vault-preview",
            source: "local",
            content,
            process: [],
        })
        .map_err(|_| "无法编码订阅内容")?;
        if body.len() > MAX_SUB_BODY {
            return Err("订阅编码后的请求超过 64 MiB");
        }
        let response = self
            .client
            .post(self.url("/api/preview/sub")?)
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| "后端预览连接失败，请检查网络和上传限制")?;
        if response.status() == StatusCode::PAYLOAD_TOO_LARGE {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err("后端预览失败，请检查文件格式或后端版本");
        }
        let bytes = read_body(response, 2 * MAX_SUB_BODY).await?;
        let result: PreviewResponse =
            serde_json::from_slice(&bytes).map_err(|_| "后端无法预览订阅，请检查连接和文件大小")?;
        if result.status != "success" {
            return Err("后端预览失败，请检查文件格式或后端版本");
        }
        let count = result.data.map_or(0, |data| data.original.len());
        if count == 0 {
            return Err("未解析到节点，请检查订阅链接或 User-Agent");
        }
        Ok(Some(count))
    }
}

#[cfg(test)]
mod tests;
