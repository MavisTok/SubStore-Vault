use super::*;
use crate::{BackendInput, ProxyRequest};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

const SOURCE: &str = "http://source.test/sub?key=provider-secret#noFlow";
const NODE: &str = "ss://YWVzLTI1Ni1nY206cGFzcw@192.0.2.1:8388#vault-node";

// Only tests point source.test at a local provider. Production uses PublicDns.
fn provider(reply: String) -> (ClientBuilder, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = source_client().resolve("source.test", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let headers = BufReader::new(&socket)
            .lines()
            .map(|s| s.unwrap())
            .take_while(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        write!(socket, "HTTP/1.1 {reply}").unwrap();
        headers
    });
    (client, handle)
}

async fn sample() -> Zeroizing<String> {
    let (client, handle) = provider(format!("200 OK\r\nConnection: close\r\n\r\n\u{feff}{NODE}"));
    let content = download(client, SOURCE, "Demo/1").await.unwrap();
    let headers = handle.join().unwrap().to_lowercase();
    assert!(headers.starts_with("get /sub?key=provider-secret http/1.1"));
    assert!(headers.contains("user-agent: demo/1"));
    assert!(!headers.contains("referer:") && !headers.contains("cookie:"));
    assert_eq!(content.as_str(), NODE);
    content
}

#[tokio::test]
async fn refuses_unsafe_sources_and_bad_files() {
    for value in [
        "file:///tmp/file",
        "http://127.1",
        "http://[::ffff:192.168.1.1]",
        "http://169.254.169.254",
        "http://[fe80::1]",
        "https://vault.substore.internal/",
        "https://user:pass@source.test",
        "https://source.test\nhttps://other.test",
    ] {
        assert!(
            download(source_client(), value, "").await.is_err(),
            "{value}"
        );
    }
    assert!(download(source_client(), SOURCE, "UA\r\nCookie: test")
        .await
        .is_err());
    for response in [
        "403 Forbidden\r\n\r\nprovider-secret",
        "302 Found\r\nLocation: http://127.0.0.1/\r\n\r\n",
        "200 OK\r\nContent-Type: text/html\r\n\r\nLogin",
        "200 OK\r\n\r\n<html>error</html>",
        "200 OK\r\n\r\n   ",
        "200 OK\r\n\r\nhttps://vault.substore.internal/download/test",
    ] {
        let (client, handle) = provider(response.into());
        let err = download(client, SOURCE, "").await.unwrap_err();
        assert!(!err.contains("provider-secret"));
        assert!(handle
            .join()
            .unwrap()
            .to_lowercase()
            .contains("user-agent: clash.meta"));
    }
}

#[tokio::test]
async fn preview_sends_only_local_content_and_requires_nodes() {
    let content = sample().await;
    for original in [json!([]), json!([{"name":"vault-node"}])] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/backend-key", listener.local_addr().unwrap());
        let gateway =
            Gateway::new(BackendInput::from_raw_url("test".into(), &base, None).unwrap()).unwrap();
        let response = json!({"status":"success", "data":{"original":original}});
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = reader
                .by_ref()
                .lines()
                .map(|s| s.unwrap())
                .take_while(|s| !s.is_empty());
            assert_eq!(
                headers.next().unwrap(),
                "POST /backend-key/api/preview/sub HTTP/1.1"
            );
            let len = headers
                .find_map(|s| {
                    s.to_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse::<usize>()
                        .ok()
                })
                .unwrap();
            headers.for_each(drop);
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                payload,
                json!({"source":"local","name":"vault-preview","content":NODE,"process":[]})
            );
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{response}"
            )
            .unwrap();
        });
        let result = gateway.preview_subscription(&content).await;
        handle.join().unwrap();
        if original.as_array().unwrap().is_empty() {
            assert!(result.is_err());
        } else {
            let draft = result.unwrap();
            assert_eq!(draft.content, NODE);
            assert_eq!(draft.node_count, 1);
        }
    }
}

// Use the same disposable backend as tests/e2e_backend.rs when available.
#[tokio::test]
async fn local_source_round_trip_on_sub_store() {
    let Ok(base) = std::env::var("SUBSTORE_E2E_A") else {
        return;
    };
    let gateway =
        Gateway::new(BackendInput::from_raw_url("test".into(), &base, None).unwrap()).unwrap();
    let draft = gateway.preview_subscription(&sample().await).await.unwrap();
    assert_eq!(draft.node_count, 1);
    assert!(gateway.preview_subscription("no access").await.is_err());
    let name = format!("local-{}", uuid::Uuid::new_v4());
    let request = |method: &str, path: String, data: Option<serde_json::Value>| {
        gateway.request(ProxyRequest {
            method: method.to_owned(),
            relative_path_and_query: path,
            headers: [("Content-Type".into(), "application/json".into())].into(),
            body: data.map(|v| v.to_string()),
        })
    };
    let sub = format!("/api/sub/{name}");
    let collection = format!("/api/collection/{name}");
    let create = json!({"name":name,"url":SOURCE,"source":"remote","process":[]});
    let result = request("POST", "/api/subs".into(), Some(create))
        .await
        .unwrap();
    assert_eq!(result.status, 201);
    let group = json!({"name":name,"subscriptions":[name],"process":[]});
    let result = request("POST", "/api/collections".into(), Some(group))
        .await
        .unwrap();
    assert_eq!(result.status, 201);
    let update = json!({"name":name,"source":"local","url":SOURCE,"content":draft.content,"mergeSources":"","process":[]});
    let result = request("PATCH", sub.clone(), Some(update)).await.unwrap();
    assert_eq!(result.status, 200);
    let stored = request("GET", sub.clone(), None).await.unwrap();
    let stored: serde_json::Value = serde_json::from_str(&stored.body).unwrap();
    assert_eq!(stored["data"]["source"], "local");
    assert_eq!(stored["data"]["content"], NODE);
    for prefix in ["", "collection/"] {
        let response = request(
            "GET",
            format!("/download/{prefix}{name}?target=ClashMeta"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(response.status, 200);
        assert!(response.body.contains("vault-node"));
    }
    for path in [collection, sub] {
        assert_eq!(request("DELETE", path, None).await.unwrap().status, 200);
    }
}

#[tokio::test]
async fn download_accepts_large_files_and_checks_both_size_limits() {
    let large = format!("{NODE}\n{}", "# padding\n".repeat(500_000));
    let (client, handle) = provider(format!(
        "200 OK\r\nContent-Length: {}\r\n\r\n{large}",
        large.len()
    ));
    let content = download(client, SOURCE, "").await.unwrap();
    handle.join().unwrap();
    assert!(content.len() > 4 * 1024 * 1024 && *content == large);

    let (client, handle) = provider(format!(
        "200 OK\r\nContent-Length: {}\r\n\r\n",
        MAX_BYTES + 1
    ));
    assert_eq!(
        download(client, SOURCE, "").await.err(),
        Some(SOURCE_TOO_LARGE)
    );
    handle.join().unwrap();

    // No Content-Length. The limit must also be enforced during the read.
    let (client, handle) = provider(format!(
        "200 OK\r\nConnection: close\r\n\r\n{}",
        "X".repeat(MAX_BYTES + 1)
    ));
    assert_eq!(
        download(client, SOURCE, "").await.err(),
        Some(SOURCE_TOO_LARGE)
    );
    handle.join().unwrap();
}

const CLASH: &str = "proxies:\n  - {name: sample-one, type: ss, server: 192.0.2.1, port: 8388, cipher: aes-256-gcm, password: pass}\n  - name: sample-two\n    type: ss\n    server: 192.0.2.2\n    port: 8388\n    cipher: aes-256-gcm\n    password: pass\n";

#[test]
fn clash_retry_preserves_the_complete_list_or_declines() {
    let full = format!("mode: rule\n{CLASH}proxy-groups:\n  - name: Auto\n    proxies:\n      - sample-one\nrules:\n");
    assert_eq!(clash_nodes(&full), Some(CLASH));
    assert_eq!(
        clash_nodes("proxies:\r\n- {name: A}\r\nrules:\r\n"),
        Some("proxies:\r\n- {name: A}\r\n")
    );
    for text in [
        CLASH,
        NODE,
        "proxies:\n  - *server\nrules:\n",
        "proxies:\n  - a\nproxies:\n  - b\n",
        "proxies:\nrules:\n  - MATCH,DIRECT",
    ] {
        assert!(clash_nodes(text).is_none());
    }
}

// Optional real Sub-Store fixtures: default 1mb and SUB_STORE_BODY_JSON_LIMIT=64mb.
#[tokio::test]
async fn large_clash_round_trip() {
    for (variable, nodes_only) in [
        ("SUBSTORE_E2E_LIMITED", true),
        ("SUBSTORE_E2E_LARGE", false),
    ] {
        let Ok(base) = std::env::var(variable) else {
            continue;
        };
        let gateway =
            Gateway::new(BackendInput::from_raw_url("test".into(), &base, None).unwrap()).unwrap();
        let rule = "  - DOMAIN-SUFFIX,example.test,DIRECT\n";
        let full = format!(
            "mode: rule\n{CLASH}rules:\n{}{}",
            rule.repeat(135_000),
            "# extra data for the gateway size test\n".repeat(320_000)
        );
        assert!(full.len() > 16 * 1024 * 1024);
        let (client, handle) = provider(format!("200 OK\r\nConnection: close\r\n\r\n{full}"));
        let downloaded = download(client, SOURCE, "").await.unwrap();
        handle.join().unwrap();
        let draft = gateway.preview_subscription(&downloaded).await.unwrap();
        assert_eq!(draft.node_count, 2);
        assert_eq!(draft.nodes_only, nodes_only);
        let expected = if nodes_only { CLASH } else { &full };
        assert!(draft.content == expected);
        let name = format!("large-{}", uuid::Uuid::new_v4());
        let path = format!("/api/sub/{name}");
        let request = |method: &str, path: &str, body| {
            gateway.request(ProxyRequest {
                method: method.into(),
                relative_path_and_query: path.into(),
                headers: [("Content-Type".into(), "application/json".into())].into(),
                body,
            })
        };
        let payload = json!({"source":"local","name":name,"content":draft.content,"process":[]});
        let saved = request("POST", "/api/subs", Some(payload.to_string()))
            .await
            .unwrap();
        assert_eq!(saved.status, 201);
        let read = request("GET", &path, None).await.unwrap();
        let stored: serde_json::Value = serde_json::from_str(&read.body).unwrap();
        assert!(stored["data"]["content"] == expected);
        let output = request("GET", &format!("/download/{name}?target=ClashMeta"), None)
            .await
            .unwrap();
        assert_eq!(request("DELETE", &path, None).await.unwrap().status, 200);
        assert!(output.body.contains("sample-one") && output.body.contains("sample-two"));
    }
}
