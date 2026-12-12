use std::fs;
use substore_vault_core::{BackendInput, MasterKeyProvider, Result, Vault};
use zeroize::Zeroizing;

struct Keys(u8);
impl MasterKeyProvider for Keys {
    fn load_key(&self, _: bool) -> Result<Zeroizing<[u8; 32]>> {
        Ok(Zeroizing::new([self.0; 32]))
    }
}
fn backend(name: &str) -> BackendInput {
    BackendInput {
        name: name.into(),
        origin: "https://private.example".into(),
        secret_path: "/secret-marker-001".into(),
        cert_sha256_pin: None,
    }
}
#[test]
fn rotation_recovery_and_write_only_summaries() {
    let d = tempfile::tempdir().unwrap();
    let keys = Keys(55);
    let mut v = Vault::open(d.path(), &keys).unwrap();
    assert!(Vault::open(d.path(), &keys).is_err());
    v.put(None, backend("A")).unwrap();
    v.put(None, backend("B")).unwrap();
    let rows = v.list();
    v.switch(&rows[1].id).unwrap();
    assert!(v.gateway(&rows[0].id, true).is_err());
    assert!(v.list()[1].is_active);
    let summary = serde_json::to_string(&rows).unwrap();
    assert!(!summary.contains("private.example") && !summary.contains("secret-marker"));
    drop(v);
    for file in ["vault.bin", "vault.bin.bak"] {
        let bytes = fs::read(d.path().join(file)).unwrap();
        assert!(!bytes.windows(13).any(|w| w == b"secret-marker"));
    }
    assert!(Vault::open(d.path(), &Keys(23)).is_err());
    fs::write(d.path().join("vault.bin"), b"damaged").unwrap();
    let recovered = Vault::open(d.path(), &keys).unwrap();
    assert_eq!(recovered.list().len(), 2);
    assert!(recovered.list()[0].is_active);
}
#[test]
fn portable_backup_authenticates_before_replacing_records() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path(), &Keys(1)).unwrap();
    v.put(None, backend("A")).unwrap();
    let mut encrypted = v.export("correct horse").unwrap();
    let other = tempfile::tempdir().unwrap();
    let mut target = Vault::open(other.path(), &Keys(2)).unwrap();
    target.import("correct horse", &encrypted).unwrap();
    assert_eq!(target.list()[0].name, "A");
    *encrypted.last_mut().unwrap() ^= 1;
    assert!(target.import("correct horse", &encrypted).is_err());
    assert_eq!(target.list()[0].name, "A");
}

#[test]
fn startup_password_protects_primary_and_previous_generation() {
    let d = tempfile::tempdir().unwrap();
    let keys = Keys(3);
    let mut v = Vault::open(d.path(), &keys).unwrap();
    v.put(None, backend("first")).unwrap();
    v.put(None, backend("second")).unwrap();
    v.change_password(&keys, None, Some("test passphrase"))
        .unwrap();
    drop(v);
    fs::write(d.path().join("vault.bin"), b"broken").unwrap();
    assert!(Vault::open(d.path(), &keys).is_err());
    assert!(Vault::unlock(d.path(), &keys, Some("incorrect")).is_err());
    let mut v = Vault::unlock(d.path(), &keys, Some("test passphrase")).unwrap();
    assert_eq!(v.list()[0].name, "first");
    assert!(v.change_password(&keys, Some("incorrect"), None).is_err());
    v.change_password(&keys, Some("test passphrase"), None)
        .unwrap();
    drop(v);
    assert!(!Vault::open(d.path(), &keys).unwrap().is_protected());
}
