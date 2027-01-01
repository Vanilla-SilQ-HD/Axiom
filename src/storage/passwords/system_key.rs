//! Новый профиль паролей отделён от старого: даже без прежнего мастер-пароля
//! можно сразу сохранять новые записи. В профиле нет открытого секрета ОС.
use std::{fs, io::Read, path::Path};

use anyhow::{Context, Result, bail};
use zeroize::Zeroizing;

use super::{
    MAX_ENTRIES, PasswordStore, ROOT_FILE, Sealed, SecretKey, VERSION, decode_hex, hex, open,
    open_root, random, read_container, read_vault, seal, transfer::Login, valid_id, write_json,
};

/// Ключ помощника не использует хранилище паролей. Для него создаётся свой
/// системный ключ. Смена адреса API не позволяет открыть прежний токен.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct AssistantKey {
    reference: String,
    token: Sealed,
}

impl AssistantKey {
    const APP: &str = "silqo-assistant";

    fn wrapping_key(&self) -> Result<SecretKey> {
        let secret = platform::lookup(&self.reference, Self::APP)?;
        let bytes = Zeroizing::new(decode_hex(&secret)?);
        Ok(SecretKey(bytes.as_slice().try_into()?))
    }

    pub(crate) fn protect(url: &str, value: &str, previous: Option<&Self>) -> Result<Self> {
        let (key, reference) = if let Some(old) = previous
            && let Ok(key) = old.wrapping_key()
        {
            (key, old.reference.clone())
        } else {
            let key = SecretKey::random();
            let reference = platform::store(&Zeroizing::new(hex(&key.0)), Self::APP)?;
            (key, reference)
        };
        let token = seal(&key, url.as_bytes(), value.as_bytes())?;
        Ok(Self { reference, token })
    }

    pub(crate) fn reveal(&self, url: &str) -> Result<Zeroizing<String>> {
        let value = Zeroizing::new(open(&self.wrapping_key()?, url.as_bytes(), &self.token)?);
        Ok(Zeroizing::new(std::str::from_utf8(&value)?.to_owned()))
    }
}

/// Независимый от паролей и помощника ключ подключения. Защищаем одной
/// записью и ключ, и токен, и адрес, чтобы нельзя было подменить получателя.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct SyncKey {
    reference: String,
    data: Sealed,
}

impl SyncKey {
    const APP: &str = "silqo-sync";

    fn unlock(&self) -> Result<SecretKey> {
        let value = platform::lookup(&self.reference, Self::APP)?;
        let bytes = Zeroizing::new(decode_hex(&value)?);
        Ok(SecretKey(bytes.as_slice().try_into()?))
    }

    pub(crate) fn wrap(context: &[u8], data: &[u8], previous: Option<Self>) -> Result<Self> {
        let (key, reference) = if let Some(old) = previous {
            (old.unlock()?, old.reference)
        } else {
            let key = SecretKey::random();
            let reference = platform::store(&Zeroizing::new(hex(&key.0)), Self::APP)?;
            (key, reference)
        };
        Ok(Self {
            reference,
            data: seal(&key, context, data)?,
        })
    }

    pub(crate) fn read(&self, context: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Ok(Zeroizing::new(open(&self.unlock()?, context, &self.data)?))
    }
}

impl PasswordStore {
    pub fn automatic(profile: &Path) -> Self {
        Self {
            root: profile.join("passwords-os"),
            ..Self::new(profile)
        }
    }

    /// Отдельный файл, чтобы прерванное создание пустого хранилища можно
    /// было продолжить с тем же ключом. Утерянный ключ никогда не заменяем.
    fn system_secret(&self, create: bool) -> Result<Zeroizing<String>> {
        let path = self.profile_root().join("passwords-key.json");
        if !path.try_exists()? {
            if !create || !self.blank_root()? {
                bail!("Не найден системный ключ паролей. Старые записи не изменены");
            }
            let secret = Zeroizing::new(hex(&Zeroizing::new(random::<32>())[..]));
            let reference = platform::store(&secret, "silqo-browser")?;
            write_json(&path, &reference).context("Не удалось сохранить системный ключ")?;
            return Ok(secret);
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(8193).read_to_end(&mut bytes)?;
        if bytes.len() > 8192 {
            bail!("Повреждён файл системного ключа");
        }
        let reference: String =
            serde_json::from_slice(&bytes).context("Повреждён файл системного ключа")?;
        let secret = platform::lookup(&reference, "silqo-browser")?;
        if secret.len() != 64 || !secret.bytes().all(|c| c.is_ascii_hexdigit()) {
            bail!("Некорректный системный ключ. Записи не изменены");
        }
        Ok(secret)
    }

    pub fn open_automatic(&mut self) -> Result<()> {
        if self.is_unlocked() {
            return Ok(());
        }
        let new = self.blank_root()?;
        let secret = self.system_secret(new)?;
        if new {
            self.create(&secret)
        } else {
            self.unlock(&secret).map_err(|_| anyhow::anyhow!(
                "Не удалось открыть пароли. Проверьте системное хранилище ключей и доступ к профилю Silqo"
            ))
        }
    }

    pub fn export_automatic(&mut self, container: Option<&str>, path: &Path) -> Result<usize> {
        let secret = self.system_secret(false)?;
        self.export_csv(container, path, &secret)
    }

    /// Только чтение старого формата. Обычная разблокировка может обновить
    /// заголовок и переместить повреждённые записи, а здесь это недопустимо.
    pub fn import_legacy(&mut self, master: &str) -> Result<String> {
        self.require_unlocked()?;
        if !self.status().legacy {
            bail!("Старое хранилище не найдено или уже перенесено");
        }
        let mut source = Self::new(&self.profile_root());
        let vault = read_vault(&source.root.join(ROOT_FILE))?;
        if vault.version != VERSION {
            bail!("Версия прежнего хранилища не поддерживается");
        }
        let root = open_root(master, &vault)?;
        let mut added = 0;
        let mut skipped = 0;
        for folder in fs::read_dir(source.root.join("containers"))? {
            let folder = folder?;
            let id = folder.file_name().to_string_lossy().into_owned();
            if !valid_id(&id) || !folder.file_type()?.is_dir() {
                continue;
            }
            let Ok(container) = read_container(&folder.path(), &id, &root) else {
                skipped += 1;
                continue;
            };
            // При повторной попытке дополняем уже созданный контейнер. Совпадающие
            // имена разных контейнеров не повод объединять разные учётные записи.
            if self.container_index(&id).is_err() {
                let mut name = container.name.clone();
                if self.containers.iter().any(|c| c.name == name) {
                    const SUFFIX: &str = " (перенос)";
                    while name.len() + SUFFIX.len() > 80 {
                        name.pop();
                    }
                    name.push_str(SUFFIX);
                }
                self.add_container(&name, id.clone())?;
            }
            source.containers.clear();
            source.containers.push(container);
            let mut rows = Vec::new();
            for item in fs::read_dir(source.entries_dir(&id))? {
                let item = item?;
                let name = item.file_name();
                let Some(entry_id) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
                    continue;
                };
                if !valid_id(entry_id) || !item.file_type()?.is_file() {
                    continue;
                }
                if rows.len() >= MAX_ENTRIES {
                    bail!("Слишком много записей в прежнем хранилище");
                }
                let Ok(entry) = source.load_entry(0, entry_id) else {
                    skipped += 1;
                    continue;
                };
                rows.push(Login {
                    address: entry.origin.clone(),
                    username: entry.username.clone(),
                    password: entry.password.clone(),
                    note: Some(entry.note.clone()),
                });
            }
            let report = self.import_logins(&id, rows, 0)?;
            added += report.added;
            skipped += report.skipped + report.conflicts + report.repeated;
        }
        if skipped == 0 {
            write_json(&self.root.join("imported.json"), &true)?;
        }
        Ok(format!(
            "Добавлено записей: {added}. Пропущено записей или контейнеров: {skipped}. Старые файлы сохранены отдельно."
        ))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use crate::storage::passwords::browsers::windows;

    pub fn store(secret: &str, _app: &str) -> Result<String> {
        let wrapped = windows::protect(secret.as_bytes())
            .context("Windows не смогла защитить ключ паролей")?;
        Ok(hex(&wrapped))
    }

    pub fn lookup(reference: &str, _app: &str) -> Result<Zeroizing<String>> {
        let bytes = windows::unprotect(&decode_hex(reference)?)
            .context("Не удалось получить ключ паролей из этой учётной записи Windows")?;
        Ok(Zeroizing::new(std::str::from_utf8(&bytes)?.to_owned()))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    const UNAVAILABLE: &str = "Для паролей нужен secret-tool (libsecret-tools) и доступная связка ключей Secret Service. Проверьте, что она разблокирована";

    fn tool(app: &str, id: &str, secret: Option<&str>) -> Result<Zeroizing<String>> {
        if !valid_id(id) {
            bail!("Некорректный идентификатор системного ключа");
        }
        let mut cmd = Command::new("/usr/bin/secret-tool");
        if secret.is_some() {
            let label = if app == super::AssistantKey::APP {
                "--label=Silqo Assistant"
            } else if app == super::SyncKey::APP {
                "--label=Silqo Sync"
            } else {
                "--label=Silqo Browser"
            };
            cmd.args(["store", label]).stdin(Stdio::piped());
        } else {
            cmd.arg("lookup").stdin(Stdio::null());
        }
        let mut child = cmd
            .args(["application", app, "vault", id])
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context(UNAVAILABLE)?;
        // В аргументах только случайный идентификатор. Сам ключ передаём по трубе.
        let result = (|| {
            if let Some(key) = secret {
                child
                    .stdin
                    .take()
                    .context(UNAVAILABLE)?
                    .write_all(key.as_bytes())?;
            }
            let start = Instant::now();
            while child.try_wait()?.is_none() {
                if start.elapsed() >= Duration::from_secs(15) {
                    bail!("{UNAVAILABLE}");
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            let mut bytes = Zeroizing::new(Vec::with_capacity(65));
            child
                .stdout
                .take()
                .context(UNAVAILABLE)?
                .take(65)
                .read_to_end(&mut bytes)?;
            if !child.wait()?.success() {
                bail!("{UNAVAILABLE}");
            }
            Ok(Zeroizing::new(std::str::from_utf8(&bytes)?.to_owned()))
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }

    pub fn store(secret: &str, app: &str) -> Result<String> {
        let id = super::super::new_id();
        tool(app, &id, Some(secret))?;
        Ok(id)
    }

    pub fn lookup(reference: &str, app: &str) -> Result<Zeroizing<String>> {
        tool(app, reference, None)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;
    pub fn store(_: &str, _: &str) -> Result<String> {
        bail!("Системное хранилище ключей недоступно")
    }
    pub fn lookup(_: &str, _: &str) -> Result<Zeroizing<String>> {
        bail!("Системное хранилище ключей недоступно")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn assistant_key_reopens_only_for_its_api_url() -> Result<()> {
        let url = "https://one.example/v1";
        let key = AssistantKey::protect(url, "test-secret", None)?;
        let encoded = serde_json::to_string(&key)?;
        assert!(!encoded.contains("test-secret"));
        let restored: AssistantKey = serde_json::from_str(&encoded)?;
        assert_eq!(restored.reveal(url)?.as_str(), "test-secret");
        assert!(restored.reveal("https://two.example/v1").is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn os_key_reopens_and_is_not_replaced_if_lost() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = PasswordStore::automatic(dir.path());
        store.open_automatic()?;
        let id = store.containers()?[0].id.clone();
        let key = dir.path().join("passwords-key.json");
        assert!(!fs::read_to_string(&key)?.contains(store.system_secret(false)?.as_str()));
        store.lock();
        store.open_automatic()?;
        assert_eq!(store.containers()?[0].id, id);
        store.lock();
        fs::remove_file(&key)?;
        assert!(store.open_automatic().is_err());
        assert!(!key.exists());
        Ok(())
    }

    #[test]
    fn old_vault_is_optional_and_read_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut old = PasswordStore::new(dir.path());
        old.create("old secret pass")?;
        let container = old.containers()?[0].id.clone();
        let mut data =
            super::super::tests::draft(&container, "https://example.com", "user", "secret");
        data.note = "note".into();
        let item = old.save(data)?;
        old.lock();
        let path = old.entry_path(&container, &item.id);
        let before = fs::read(&path)?;
        let mut current = PasswordStore::automatic(dir.path());
        current.create("test only secret")?;
        assert!(current.status().legacy);
        assert!(current.import_legacy("wrong").is_err());
        assert!(current.list(None, "")?.is_empty());
        current.import_legacy("old secret pass")?;
        let entries = current.list(None, "")?;
        assert_eq!(entries.len(), 1);
        let entry = current.get(&container, &entries[0].id)?;
        assert_eq!(entry.password, "secret");
        assert_eq!(entry.note, "note");
        assert!(!current.status().legacy);
        assert_eq!(fs::read(path)?, before);
        Ok(())
    }
}
