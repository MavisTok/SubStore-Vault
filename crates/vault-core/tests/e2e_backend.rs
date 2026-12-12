//! End-to-end checks against real, independently deployed Sub-Store backends.
//!
//! Skipped unless both variables are set, e.g.
//!   SUBSTORE_E2E_A=http://127.0.0.1:3101/secret-a
//!   SUBSTORE_E2E_B=http://127.0.0.1:3102/secret-b
use std::collections::BTreeMap;
use substore_vault_core::{BackendInput, MasterKeyProvider, ProxyRequest, Result, Vault};
use zeroize::Zeroizing;

const VIRTUAL: &str = "https://vault.substore.internal";

struct Keys;
impl MasterKeyProvider for Keys {
    fn load_key(&self, _: bool) -> Result<Zeroizing<[u8; 32]>> {
        Ok(Zeroizing::new([9; 32]))
    }
}

fn env_backend(name: &str, var: &str) -> Option<(BackendInput, String)> {
    let raw = std::env::var(var).ok()?;
    let url = url::Url::parse(&raw).unwrap();
    Some((
        BackendInput {
            name: name.into(),
            origin: url.origin().ascii_serialization(),
            secret_path: url.path().into(),
            cert_sha256_pin: None,
        },
        raw.trim_end_matches('/').to_owned(),
    ))
}

fn req(method: &str, path: &str, body: Option<serde_json::Value>) -> ProxyRequest {
    ProxyRequest {
        method: method.into(),
        relative_path_and_query: path.into(),
        headers: BTreeMap::from([("Content-Type".into(), "application/json".into())]),
        body: body.map(|b| b.to_string()),
    }
}

fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|_| panic!("response is not JSON"))
}

fn assert_no_secret(text: &str, base: &str) {
    let url = url::Url::parse(base).unwrap();
    let token = url.path().trim_matches('/');
    assert!(!text.contains(token), "secret path leaked");
    assert!(!text.contains(base), "backend base leaked");
}

async fn direct(base: &str, path: &str) -> serde_json::Value {
    let text = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("{base}{path}"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    json(&text)
}

#[tokio::test]
async fn full_flow_against_real_backends() {
    let (Some((a, base_a)), Some((b, base_b))) = (
        env_backend("后端 A", "SUBSTORE_E2E_A"),
        env_backend("后端 B", "SUBSTORE_E2E_B"),
    ) else {
        eprintln!("SUBSTORE_E2E_A / SUBSTORE_E2E_B not set, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path(), &Keys).unwrap();

    // ---- add & switch ----
    vault.put(None, a.clone()).unwrap();
    vault.put(None, b.clone()).unwrap();
    let rows = vault.list();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].is_active && !rows[1].is_active, "first backend becomes active");
    let summary = serde_json::to_string(&rows).unwrap();
    assert_no_secret(&summary, &base_a);
    assert_no_secret(&summary, &base_b);
    let (id_a, id_b) = (rows[0].id.clone(), rows[1].id.clone());

    // probe both, even the inactive one
    for id in [&id_a, &id_b] {
        let version = vault.gateway(id, false).unwrap().probe().await.unwrap();
        assert!(!version.is_empty(), "version reported");
    }
    // verify /api/utils/env scrubs server node env secrets & filesystem paths
    let env_resp = vault
        .gateway(&id_a, true)
        .unwrap()
        .request(req("GET", "/api/utils/env", None))
        .await
        .unwrap();
    assert_no_secret(&env_resp.body, &base_a);
    assert!(
        !env_resp.body.contains("SUB_STORE_FRONTEND_BACKEND_PATH")
            && !env_resp.body.contains("SUB_STORE_DATA_BASE_PATH")
            && !env_resp.body.contains("sub-store.bundle.js"),
        "server internal env/paths must be stripped: {}",
        env_resp.body
    );

    // requests bound to an inactive backend must be refused
    assert!(vault.gateway(&id_b, true).is_err());

    // ---- subscription CRUD on A ----
    let gw = vault.gateway(&id_a, true).unwrap();
    let self_link = format!("{base_a}/download/e2e-local");
    let sub = serde_json::json!({
        "name": "e2e-remote",
        "displayName": "E2E 远程",
        "source": "remote",
        "url": self_link,
        "process": [],
    });
    let created = gw.request(req("POST", "/api/subs", Some(sub))).await.unwrap();
    assert!((200..300).contains(&created.status), "create: {}", created.body);
    assert_no_secret(&created.body, &base_a);

    let local = serde_json::json!({
        "name": "e2e-local",
        "displayName": "E2E 本地",
        "source": "local",
        "content": "ss://YWVzLTI1Ni1nY206cGFzcw@192.0.2.1:8388#node-a",
        "process": [],
    });
    let created = gw.request(req("POST", "/api/subs", Some(local))).await.unwrap();
    assert!((200..300).contains(&created.status), "create local: {}", created.body);

    let list = gw.request(req("GET", "/api/subs", None)).await.unwrap();
    let list_json = json(&list.body);
    let names: Vec<_> = list_json["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"e2e-remote".into()) && names.contains(&"e2e-local".into()));
    assert_no_secret(&list.body, &base_a);

    // the self-referencing link is virtualised for the UI ...
    let one = gw.request(req("GET", "/api/sub/e2e-remote", None)).await.unwrap();
    let mut one_json = json(&one.body)["data"].clone();
    assert_eq!(one_json["url"], format!("{VIRTUAL}/download/e2e-local"));
    // ... and must round-trip back to the real link when the UI saves it.
    one_json["displayName"] = "E2E 远程（已修改）".into();
    let patched = gw
        .request(req("PATCH", "/api/sub/e2e-remote", Some(one_json)))
        .await
        .unwrap();
    assert!((200..300).contains(&patched.status), "patch: {}", patched.body);
    let stored = direct(&base_a, "/api/sub/e2e-remote").await;
    assert_eq!(stored["data"]["displayName"], "E2E 远程（已修改）");
    assert_eq!(
        stored["data"]["url"], self_link,
        "saving from the UI must not corrupt backend data"
    );

    // download through the gateway (text payload)
    let dl = gw
        .request(req("GET", "/download/e2e-local?target=V2Ray", None))
        .await
        .unwrap();
    assert_eq!(dl.status, 200, "download: {}", dl.body);
    assert!(!dl.body.is_empty());
    // copied link resolves natively (sub download, share, and file links), never through the UI
    let link = gw.download_link("/download/e2e-local").unwrap();
    assert_eq!(&**link, &format!("{base_a}/download/e2e-local"));
    let file_link = gw.download_link("/api/file/demo-file").unwrap();
    assert_eq!(&**file_link, &format!("{base_a}/api/file/demo-file"));
    let share_origin = url::Url::parse(&base_a).unwrap().origin().ascii_serialization();
    let share_link = gw.download_link("/share/sub/e2e-local?token=tok1").unwrap();
    assert_eq!(&**share_link, &format!("{share_origin}/share/sub/e2e-local?token=tok1"));

    // ---- Sub-Store data backup / restore through the gateway ----
    let backup = gw.request(req("GET", "/api/storage", None)).await.unwrap();
    assert_eq!(backup.status, 200);
    assert_no_secret(&backup.body, &base_a);
    let deleted = gw.request(req("DELETE", "/api/sub/e2e-local", None)).await.unwrap();
    assert!((200..300).contains(&deleted.status), "delete: {}", deleted.body);
    let restored = gw
        .request(req(
            "POST",
            "/api/storage",
            Some(serde_json::json!({ "content": backup.body })),
        ))
        .await
        .unwrap();
    assert!((200..300).contains(&restored.status), "restore: {}", restored.body);
    let after = direct(&base_a, "/api/subs").await;
    let names: Vec<_> = after["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"e2e-local".into()), "restore brought data back");
    let stored = direct(&base_a, "/api/sub/e2e-remote").await;
    assert_eq!(stored["data"]["url"], self_link, "restore must keep real links");

    // ---- switch to B: isolation ----
    vault.switch(&id_b).unwrap();
    assert!(vault.gateway(&id_a, true).is_err(), "old backend no longer usable");
    let gw_b = vault.gateway(&id_b, true).unwrap();
    let list_b = gw_b.request(req("GET", "/api/subs", None)).await.unwrap();
    assert!(!list_b.body.contains("e2e-remote"), "backends are isolated");

    // ---- vault backup / restore on a fresh device ----
    let blob = vault.export("备份口令-123").unwrap();
    for needle in [base_a.as_bytes(), base_b.as_bytes()] {
        assert!(!blob.windows(needle.len()).any(|w| w == needle));
    }
    drop(vault);
    let other = tempfile::tempdir().unwrap();
    let mut fresh = Vault::open(other.path(), &Keys).unwrap();
    assert!(fresh.import("错误口令", &blob).is_err());
    fresh.import("备份口令-123", &blob).unwrap();
    let rows = fresh.list();
    assert_eq!(rows.len(), 2);
    let active = rows.iter().find(|r| r.is_active).unwrap();
    assert_eq!(active.id, id_b, "active selection survives restore");
    fresh.gateway(&active.id, true).unwrap().probe().await.unwrap();

    // ---- cleanup on A ----
    let gw = fresh.gateway(&id_a, false).unwrap();
    for name in ["e2e-remote", "e2e-local"] {
        gw.request(req("DELETE", &format!("/api/sub/{name}"), None))
            .await
            .unwrap();
    }
    fresh.delete(&id_a).unwrap();
    assert_eq!(fresh.list().len(), 1);
}
