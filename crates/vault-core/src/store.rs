use crate::{
    crypto::{self, Key},
    models::{Profiles, Record},
    BackendInput, Gateway, Result, SafeBackendSummary,
};
use fs2::FileExt;
pub mod nutstore;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub trait MasterKeyProvider {
    fn load_key(&self, allow_create: bool) -> Result<Key>;
}

pub struct Vault {
    dir: PathBuf,
    key: Key,
    sealed: Vec<u8>,
    summaries: Vec<SafeBackendSummary>,
    protected: bool,
    _lock: File,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        result => result.map_err(|_| "无法读取保险箱")?,
    };
    let mut bytes = Vec::new();
    file.take((crypto::LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取失败")?;
    Ok(Some(bytes))
}
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效目录")?)
        .map_err(|_| "临时文件创建失败")?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "密文写入失败")?;
    temp.persist(path).map_err(|_| "密文替换失败")?;
    #[cfg(unix)]
    File::open(path.parent().unwrap())
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "目录同步失败")?;
    Ok(())
}
fn decode(bytes: &[u8]) -> Result<Profiles> {
    let mut state: Profiles = serde_json::from_slice(bytes).map_err(|_| "保险箱内容无效")?;
    state.validate()?;
    Ok(state)
}
impl Vault {
    pub fn open(dir: &Path, keys: &dyn MasterKeyProvider) -> Result<Self> {
        Self::unlock(dir, keys, None)
    }
    pub fn unlock(
        dir: &Path,
        keys: &dyn MasterKeyProvider,
        password: Option<&str>,
    ) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|_| "无法创建保险箱目录")?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("vault.lock"))
            .map_err(|_| "锁文件不可用")?;
        lock.try_lock_exclusive()
            .map_err(|_| "保险箱已被其他实例占用")?;
        let primary = dir.join("vault.bin");
        let backup = dir.join("vault.bin.bak");
        let a = read(&primary)?;
        let b = read(&backup)?;
        let create = a.is_none() && b.is_none();
        let envelope = dir.join("vault.key");
        let wrapped = read(&envelope)?;
        let device = keys.load_key(create && wrapped.is_none())?;
        let protected = wrapped.as_ref().is_some_and(|x| x.starts_with(b"SSP1"));
        let key = match wrapped {
            Some(bytes) => crypto::unwrap_key(&device, password, &bytes)?,
            None if create => {
                use rand::RngCore;
                let mut key = Key::default();
                rand::rngs::OsRng
                    .try_fill_bytes(&mut *key)
                    .map_err(|_| "随机数不可用")?;
                replace(&envelope, &crypto::wrap_key(&device, None, &key)?)?;
                key
            }
            None => return Err("设备密钥封装缺失"),
        };
        let unpack = |blob: &[u8]| decode(&crypto::open(&key, blob)?);
        let data = if create {
            Profiles::default()
        } else if let Some(data) = a.as_deref().and_then(|blob| unpack(blob).ok()) {
            data
        } else {
            let blob = b.as_deref().ok_or("保险箱认证失败且无可用备份")?;
            let data = unpack(blob)?;
            replace(&primary, blob)?;
            data
        };
        let sealed = crypto::seal(
            &key,
            &Zeroizing::new(serde_json::to_vec(&data).map_err(|_| "编码失败")?),
        )?;
        Ok(Self {
            dir: dir.into(),
            summaries: Self::summaries(&data),
            sealed,
            protected,
            key,
            _lock: lock,
        })
    }
    pub fn is_protected(&self) -> bool {
        self.protected
    }
    pub fn change_password(
        &mut self,
        keys: &dyn MasterKeyProvider,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<()> {
        let path = self.dir.join("vault.key");
        let device = keys.load_key(false)?;
        let envelope = read(&path)?.ok_or("设备密钥封装缺失")?;
        let current = crypto::unwrap_key(&device, old, &envelope)?;
        if *current != *self.key {
            return Err("当前保险箱密钥不匹配");
        }
        replace(&path, &crypto::wrap_key(&device, new, &current)?)?;
        self.protected = new.is_some();
        Ok(())
    }
    fn data(&self) -> Result<Profiles> {
        decode(&crypto::open(&self.key, &self.sealed)?)
    }
    fn save(&mut self, next: Profiles) -> Result<()> {
        let primary = self.dir.join("vault.bin");
        let backup = self.dir.join("vault.bin.bak");
        let raw = Zeroizing::new(serde_json::to_vec(&next).map_err(|_| "编码失败")?);
        let sealed = crypto::seal(&self.key, &raw)?;
        if let Some(old) = read(&primary)? {
            crypto::open(&self.key, &old)?;
            replace(&backup, &old)?;
        } else {
            replace(&backup, &sealed)?;
        }
        replace(&primary, &sealed)?;
        self.summaries = Self::summaries(&next);
        self.sealed = sealed;
        Ok(())
    }
    pub fn list(&self) -> Vec<SafeBackendSummary> {
        self.summaries.clone()
    }
    fn summaries(data: &Profiles) -> Vec<SafeBackendSummary> {
        data.records
            .iter()
            .map(|r| SafeBackendSummary {
                id: r.id.clone(),
                name: r.endpoint.name.clone(),
                masked_endpoint: "••••••••",
                is_active: data.active.as_ref() == Some(&r.id),
                is_https: r.endpoint.origin.starts_with("https://"),
                has_secret_path: !r.endpoint.secret_path.is_empty(),
                has_cert_pin: r.endpoint.cert_sha256_pin.is_some(),
            })
            .collect()
    }
    pub fn put(&mut self, id: Option<&str>, input: BackendInput) -> Result<()> {
        self.put_with_options(id, input, false).map(|_| ())
    }
    pub fn put_with_options(
        &mut self,
        id: Option<&str>,
        mut input: BackendInput,
        activate: bool,
    ) -> Result<String> {
        let mut next = self.data()?;
        let target_id = match id {
            Some(id) => {
                let r = next
                    .records
                    .iter_mut()
                    .find(|r| r.id == id)
                    .ok_or("后端不存在")?;
                if input.origin.is_empty() {
                    input.origin.clone_from(&r.endpoint.origin);
                    input.secret_path.clone_from(&r.endpoint.secret_path);
                }
                input.validate()?;
                r.endpoint = input;
                id.to_owned()
            }
            None => {
                input.validate()?;
                let new_id = uuid::Uuid::new_v4().to_string();
                next.active.get_or_insert_with(|| new_id.clone());
                next.records.push(Record {
                    id: new_id.clone(),
                    endpoint: input,
                });
                new_id
            }
        };
        if activate {
            next.active = Some(target_id.clone());
        }
        self.save(next)?;
        Ok(target_id)
    }
    pub fn switch(&mut self, id: &str) -> Result<()> {
        let mut next = self.data()?;
        if !next.records.iter().any(|r| r.id == id) {
            return Err("后端不存在");
        }
        next.active = Some(id.into());
        self.save(next)
    }
    pub fn delete(&mut self, id: &str) -> Result<()> {
        let mut next = self.data()?;
        let index = next
            .records
            .iter()
            .position(|r| r.id == id)
            .ok_or("后端不存在")?;
        next.records.remove(index);
        if next.active.as_deref() == Some(id) {
            next.active = next.records.first().map(|r| r.id.clone());
        }
        self.save(next)
    }
    pub fn gateway(&self, id: &str, active_only: bool) -> Result<Gateway> {
        let data = self.data()?;
        if active_only && data.active.as_deref() != Some(id) {
            return Err("当前后端已更改");
        }
        let record = data
            .records
            .into_iter()
            .find(|r| r.id == id)
            .ok_or("后端不存在")?;
        Gateway::new(record.endpoint)
    }
    pub fn export(&self, password: &str) -> Result<Vec<u8>> {
        crypto::export(password, &crypto::open(&self.key, &self.sealed)?)
    }
    pub fn import(&mut self, password: &str, backup: &[u8]) -> Result<()> {
        self.save(decode(&crypto::import(password, backup)?)?)
    }
}
