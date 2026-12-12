use crate::Result;
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::{rngs::OsRng, RngCore};
use zeroize::Zeroizing;

pub type Key = Zeroizing<[u8; 32]>;
const VAULT: &[u8] = b"SSV1";
const BACKUP: &[u8] = b"SSB1";
const NUTSTORE: &[u8] = b"SSN1";
pub const LIMIT: usize = 1024 * 1024;

fn encrypt(key: &Key, header: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    if plaintext.len() > LIMIT - 64 {
        return Err("保险箱容量已满");
    }
    let mut nonce = [0u8; 12];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|_| "随机数不可用")?;
    let cipher = Aes256Gcm::new((&**key).into());
    let data = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: header,
            },
        )
        .map_err(|_| "加密失败")?;
    Ok([header, &nonce, &data].concat())
}
fn decrypt(key: &Key, header: &[u8], data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if data.len() > LIMIT || !data.starts_with(header) || data.len() < header.len() + 28 {
        return Err("保险箱格式无效");
    }
    let (nonce, body) = data[header.len()..].split_at(12);
    Aes256Gcm::new((&**key).into())
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: body,
                aad: header,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| "保险箱认证失败")
}
pub fn seal(key: &Key, data: &[u8]) -> Result<Vec<u8>> {
    encrypt(key, VAULT, data)
}
pub fn open(key: &Key, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    decrypt(key, VAULT, data)
}

pub fn seal_nutstore(key: &Key, data: &[u8]) -> Result<Vec<u8>> {
    encrypt(key, NUTSTORE, data)
}
pub fn open_nutstore(key: &Key, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    decrypt(key, NUTSTORE, data)
}

fn derive(password: &str, salt: &[u8]) -> Result<Key> {
    if password.is_empty() {
        return Err("请输入备份口令");
    }
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| "口令参数无效")?;
    let mut key = Key::default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|_| "口令派生失败")?;
    Ok(key)
}

// The vault data key is random. Changing the startup password only replaces
// its authenticated envelope, so both ciphertext generations stay recoverable.
pub fn wrap_key(device: &Key, password: Option<&str>, key: &Key) -> Result<Vec<u8>> {
    let mut salt = [0; 16];
    OsRng
        .try_fill_bytes(&mut salt)
        .map_err(|_| "随机数不可用")?;
    let header = [
        if password.is_some() { b"SSP1" } else { b"SSK1" }.as_slice(),
        &salt,
    ]
    .concat();
    let wrapping = wrapping_key(device, password, &salt)?;
    encrypt(&wrapping, &header, key.as_slice())
}
fn wrapping_key(device: &Key, password: Option<&str>, salt: &[u8]) -> Result<Key> {
    let Some(password) = password else {
        return Ok(device.clone());
    };
    let derived = derive(password, salt)?;
    let mut mixed = Key::default();
    hkdf::Hkdf::<sha2::Sha256>::new(Some(derived.as_slice()), device.as_slice())
        .expand(b"substore-vault-wrap-v1", mixed.as_mut_slice())
        .map_err(|_| "设备密钥派生失败")?;
    Ok(mixed)
}
pub fn unwrap_key(device: &Key, password: Option<&str>, data: &[u8]) -> Result<Key> {
    if data.len() != 80 {
        return Err("密钥封装损坏");
    }
    let pass = match &data[..4] {
        b"SSP1" => Some(password.ok_or("保险箱已上锁")?),
        b"SSK1" => None,
        _ => return Err("密钥封装格式无效"),
    };
    let wrapping = wrapping_key(device, pass, &data[4..20])?;
    let opened = decrypt(&wrapping, &data[..20], data)?;
    let mut key = Key::default();
    key.copy_from_slice(&opened);
    Ok(key)
}
pub fn export(password: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
    let mut salt = [0u8; 16];
    OsRng
        .try_fill_bytes(&mut salt)
        .map_err(|_| "随机数不可用")?;
    encrypt(
        &derive(password, &salt)?,
        &[BACKUP, &salt].concat(),
        plaintext,
    )
}
pub fn import(password: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if !data.starts_with(BACKUP) || !(48..=LIMIT).contains(&data.len()) {
        return Err("备份格式无效");
    }
    decrypt(&derive(password, &data[4..20])?, &data[..20], data)
}
