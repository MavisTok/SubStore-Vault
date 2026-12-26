use super::*;
use crate::{BackendInput, MasterKeyProvider};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

struct Keys;
impl MasterKeyProvider for Keys {
    fn load_key(&self, _: bool) -> Result<crypto::Key> {
        Ok(Zeroizing::new([7; 32]))
    }
}

fn credentials() -> Credentials {
    Credentials {
        account: "test@example.com".into(),
        app_password: "application-password".into(),
        passphrase: "sync passphrase".into(),
    }
}

fn add(v: &mut Vault, name: &str) {
    v.put(
        None,
        BackendInput::from_raw_url(name.into(), "https://example.com/private-path", None).unwrap(),
    )
    .unwrap();
}

fn remote(bytes: &[u8]) -> Option<Remote> {
    Some(Remote {
        bytes: Some(bytes.to_vec()),
        etag: Some("\"v1\"".into()),
    })
}

#[test]
fn legacy_binding_and_dropbox_versions_stay_device_local() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path(), &Keys).unwrap();
    let old = serde_json::json!({"credentials": credentials(), "baseline": null});
    let path = dir.path().join(SETTINGS);
    fs::write(
        &path,
        crypto::seal_nutstore(&vault.key, old.to_string().as_bytes()).unwrap(),
    )
    .unwrap();
    assert_eq!(vault.cloud_provider().unwrap(), Some("nutstore"));
    let bind = |vault: &Vault| {
        vault.dropbox_session(
            "myapp".into(),
            "private-refresh-token".into(),
            "sync passphrase".into(),
        )
    };
    assert!(bind(&vault).is_err());
    vault.forget_nutstore().unwrap();
    add(&mut vault, "A");
    let mut session = bind(&vault).unwrap();
    let version = Some("123456789ab".to_owned());
    let local = vault.profile_hash().unwrap();
    session.finish(&vault, (local, version.clone())).unwrap();
    assert_eq!(vault.cloud_provider().unwrap(), Some("dropbox"));
    assert!(!String::from_utf8_lossy(&fs::read(path).unwrap()).contains("private-refresh-token"));
    let mut session = vault.nutstore_session(None).unwrap();
    let cached = || {
        Some(Remote {
            bytes: None,
            etag: version.clone(),
        })
    };
    assert!(matches!(
        session.plan(&mut vault, cached(), None),
        Ok(Plan::Done(Outcome::Unchanged))
    ));
    let original = vault.export("sync passphrase").unwrap();
    vault.delete(&vault.list()[0].id).unwrap();
    assert!(matches!(
        session.plan(&mut vault, cached(), None),
        Err(CHANGED)
    ));
    let mut fresh = vault.nutstore_session(None).unwrap();
    assert!(!fresh.use_cache);
    assert!(matches!(
        fresh.plan(&mut vault, remote(&original), None),
        Ok(Plan::Done(Outcome::Conflict { .. }))
    ));
}

#[test]
fn encrypted_binding_is_local_and_conflicts_require_current_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path(), &Keys).unwrap();
    add(&mut vault, "A");
    let mut session = vault.nutstore_session(Some(credentials())).unwrap();
    let Plan::Upload(first) = session.plan(&mut vault, None, None).unwrap() else {
        panic!()
    };
    assert!(!vault.nutstore_connected().unwrap());
    session.finish(&vault, (first.local, None)).unwrap();
    let settings = fs::read(dir.path().join(SETTINGS)).unwrap();
    let plain = crypto::import("sync passphrase", &first.bytes).unwrap();
    for marker in [
        "test@example.com",
        "application-password",
        "sync passphrase",
    ] {
        assert!(!String::from_utf8_lossy(&settings).contains(marker));
        assert!(!String::from_utf8_lossy(&plain).contains(marker));
    }
    drop(vault);
    let mut vault = Vault::open(dir.path(), &Keys).unwrap();
    let mut session = vault.nutstore_session(None).unwrap();
    assert!(session.new_account().is_none());
    assert!(matches!(
        session.plan(&mut vault, remote(&first.bytes), None),
        Ok(Plan::Done(Outcome::Unchanged))
    ));
    add(&mut vault, "B");
    let Plan::Upload(second) = session
        .plan(&mut vault, remote(&first.bytes), None)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(second.previous.unwrap(), "\"v1\"");
    let other = tempfile::tempdir().unwrap();
    let mut device = Vault::open(other.path(), &Keys).unwrap();
    let mut reader = device.nutstore_session(Some(credentials())).unwrap();
    assert!(matches!(
        reader.plan(&mut device, remote(&first.bytes), None),
        Ok(Plan::Done(Outcome::Downloaded))
    ));
    let mut reader = device.nutstore_session(None).unwrap();
    assert!(matches!(
        reader.plan(&mut device, remote(&second.bytes), None),
        Ok(Plan::Done(Outcome::Downloaded))
    ));
    assert_eq!(device.list().len(), 2);
    add(&mut device, "C");
    add(&mut vault, "D");
    let changed = vault.export("sync passphrase").unwrap();
    let Plan::Done(Outcome::Conflict { token, count: 3 }) =
        reader.plan(&mut device, remote(&changed), None).unwrap()
    else {
        panic!()
    };
    assert!(matches!(
        reader.plan(
            &mut device,
            remote(&first.bytes),
            Some(Resolution::Cloud(token.clone()))
        ),
        Err(CHANGED)
    ));
    assert_eq!(device.list()[2].name, "C");
    assert!(matches!(
        reader.plan(
            &mut device,
            remote(&changed),
            Some(Resolution::Cloud(token))
        ),
        Ok(Plan::Done(Outcome::Downloaded))
    ));
    assert_eq!(device.list()[2].name, "D");
    let mut damaged = changed;
    *damaged.last_mut().unwrap() ^= 1;
    assert!(reader.plan(&mut device, remote(&damaged), None).is_err());
    assert_eq!(device.list()[2].name, "D");
    device.forget_nutstore().unwrap();
    assert!(!device.nutstore_connected().unwrap());
}

#[tokio::test]
async fn webdav_auth_create_and_conditional_write_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path(), &Keys).unwrap();
    add(&mut vault, "test");
    let mut session = vault.nutstore_session(Some(credentials())).unwrap();
    // Only the test client can access this loopback fixture over HTTP.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    session.root = format!("http://{}/dav/", listener.local_addr().unwrap());
    session.client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let server = thread::spawn(move || {
        let mut saved = Vec::new();
        for (request, status, expected) in [
            ("PROPFIND /dav/ ", 207, "depth: 0"),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 404, ""),
            ("MKCOL /dav/SubStore-Vault/ ", 201, ""),
            (
                "PUT /dav/SubStore-Vault/substore.ssvault ",
                412,
                "if-none-match: *",
            ),
            (
                "PUT /dav/SubStore-Vault/substore.ssvault ",
                412,
                "if-match: \"v1\"",
            ),
            ("PROPFIND /dav/ ", 401, "depth: 0"),
            ("PROPFIND /dav/ ", 207, "depth: 0"),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 409, ""),
            ("MKCOL /dav/SubStore-Vault/ ", 409, ""),
            ("PROPFIND /dav/SubStore-Vault/ ", 404, "depth: 0"),
            ("PROPFIND /dav/ ", 207, "depth: 0"),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 409, ""),
            ("MKCOL /dav/SubStore-Vault/ ", 201, ""),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 404, ""),
            (
                "PUT /dav/SubStore-Vault/substore.ssvault ",
                201,
                "if-none-match: *",
            ),
            ("PROPFIND /dav/ ", 207, "depth: 0"),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 409, ""),
            ("MKCOL /dav/SubStore-Vault/ ", 405, ""),
            ("PROPFIND /dav/SubStore-Vault/ ", 207, "depth: 0"),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 200, ""),
            (
                "GET /dav/SubStore-Vault/substore.ssvault ",
                304,
                "if-none-match: \"v2\"",
            ),
            (
                "GET /dav/SubStore-Vault/substore.ssvault ",
                304,
                "if-none-match: \"v2\"",
            ),
            (
                "PUT /dav/SubStore-Vault/substore.ssvault ",
                412,
                "if-match: \"v2\"",
            ),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 409, ""),
            ("MKCOL /dav/SubStore-Vault/ ", 412, ""),
            ("PROPFIND /dav/SubStore-Vault/ ", 207, "depth: 0"),
            ("GET /dav/SubStore-Vault/substore.ssvault ", 409, ""),
        ] {
            let (mut socket, _) = listener.accept().unwrap();
            let mut input = BufReader::new(&socket);
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            assert!(line.starts_with(request));
            let headers = input
                .by_ref()
                .lines()
                .map(|l| l.unwrap())
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_ascii_lowercase();
            assert!(headers.contains("authorization: basic "));
            assert!(headers.contains(expected));
            if request.starts_with("PUT") {
                let len = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let mut body = vec![0; len];
                input.read_exact(&mut body).unwrap();
                assert!(body.starts_with(b"SSB1"));
                assert!(!String::from_utf8_lossy(&body).contains("private-path"));
                if status == 201 {
                    saved = body;
                }
            }
            let body = if status == 200 { saved.as_slice() } else { &[] };
            write!(
                socket,
                "HTTP/1.1 {status} Mock\r\nConnection: close\r\nETag: \"v2\"\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            socket.write_all(body).unwrap();
        }
    });
    let absent = session.fetch().await.unwrap();
    let Plan::Upload(create) = session.plan(&mut vault, absent, None).unwrap() else {
        panic!()
    };
    let update = Upload {
        previous: Some("\"v1\"".into()),
        bytes: create.bytes.clone(),
        local: create.local,
    };
    assert!(create.previous.is_none());
    assert_eq!(session.upload(create).await.unwrap_err(), CHANGED);
    assert_eq!(session.upload(update).await.unwrap_err(), CHANGED);
    assert!(matches!(session.fetch().await, Err(e) if e == failure(401)));
    assert!(matches!(session.fetch().await, Err(DIRECTORY)));
    assert!(!vault.nutstore_connected().unwrap());
    let absent = session.fetch().await.unwrap();
    let Plan::Upload(retry) = session.plan(&mut vault, absent, None).unwrap() else {
        panic!()
    };
    let uploaded = session.upload(retry).await.unwrap();
    session.finish(&vault, uploaded).unwrap();
    drop(vault);
    let mut vault = Vault::open(dir.path(), &Keys).unwrap();
    let mut next = vault.nutstore_session(None).unwrap();
    next.client = session.client;
    next.root = session.root;
    next.check_connection().await.unwrap();
    let file = next.fetch().await.unwrap().unwrap();
    assert_eq!(file.etag.as_ref().unwrap(), "\"v2\"");
    assert!(matches!(
        next.plan(&mut vault, Some(file), None),
        Ok(Plan::Done(Outcome::Unchanged))
    ));
    let cached = next.fetch().await.unwrap();
    assert!(cached.as_ref().unwrap().bytes.is_none());
    assert!(matches!(
        next.plan(&mut vault, cached, None),
        Ok(Plan::Done(Outcome::Unchanged))
    ));
    add(&mut vault, "changed");
    let cached = next.fetch().await.unwrap();
    let Plan::Upload(update) = next.plan(&mut vault, cached, None).unwrap() else {
        panic!()
    };
    assert_eq!(next.upload(update).await.unwrap_err(), CHANGED);
    assert!(matches!(next.fetch().await, Err(DIRECTORY)));
    server.join().unwrap();
}
