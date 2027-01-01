//! Настройки обмена не попадают в settings.json, синхронизацию или архивы.
//! Соединение восстанавливается по команде пользователя, без выдачи секретов в WebView.
use super::{Client, Error, Paths, Result, Secret, device, read_checked, write_json_compact};
use crate::storage::{backup::Parts, passwords::SyncKey};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub bookmarks: bool,
    pub collections: bool,
    pub sessions: bool,
    pub notes: bool,
    pub reading: bool,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            bookmarks: true,
            collections: true,
            sessions: true,
            notes: true,
            reading: true,
        }
    }
}
impl Filter {
    pub(super) fn parts(self) -> Parts {
        Parts {
            bookmarks: self.bookmarks,
            collections: self.collections,
            sessions: self.sessions,
            settings: false,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub folder: Option<PathBuf>,
    pub base: String,
    pub token: Secret,
    pub key: Secret,
    pub automatic: bool,
    pub filter: Filter,
    #[serde(default)]
    pub devices: super::devices::Options,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Connection([redacted])")
    }
}

const FILE: &str = "sync-connection.json";
const MAX: u64 = 128 << 10;

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct Remember(Option<SyncKey>);

impl std::fmt::Debug for Remember {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Remember([redacted])")
    }
}

impl Remember {
    fn read(paths: &Paths) -> Result<Option<SyncKey>> {
        Ok(read_checked::<Self>(&paths.root.join(FILE), MAX)
            .map_err(|_| Error::Vault)?
            .and_then(|v| v.0))
    }
    pub fn exists(paths: &Paths) -> bool {
        !matches!(Self::read(paths), Ok(None))
    }
    pub fn save(self, paths: &Paths) -> Result<()> {
        write_json_compact(&paths.root.join(FILE), &self).map_err(|_| Error::Storage)
    }
    pub fn forget(paths: &Paths) -> Result<()> {
        Self(None).save(paths)
    }
}

impl Connection {
    pub fn client(&self, paths: &Paths) -> Result<Client> {
        if !self.devices.valid()
            || (!self.filter.parts().any()
                && !self.filter.notes
                && !self.filter.reading
                && !self.devices.enabled())
        {
            return Err(Error::Format);
        }
        let key = Secret::from_string(self.key.expose().to_owned());
        let mut client = match &self.folder {
            Some(path) if self.token.expose().is_empty() && self.base.is_empty() => {
                Client::folder(paths, path.clone(), key)?
            }
            None => Client::server(
                paths,
                self.base.clone(),
                Secret::from_string(self.token.expose().to_owned()),
                key,
            )?,
            _ => return Err(Error::Format),
        };
        client.filter = self.filter;
        Ok(client)
    }

    fn context(paths: &Paths) -> Result<Vec<u8>> {
        let path = paths.root.canonicalize().map_err(|_| Error::Vault)?;
        let mut aad = format!("silqo-connection-1/{}/", device(paths)?).into_bytes();
        aad.extend_from_slice(path.as_os_str().as_encoded_bytes());
        Ok(aad)
    }

    /// Получение ключа может ждать разблокировки связки ключей Linux.
    /// Вызывать только в фоновом потоке, после успешного обмена.
    pub fn prepare(self, paths: &Paths) -> Result<Remember> {
        #[derive(Serialize)]
        struct Fields<'a> {
            folder: &'a Option<PathBuf>,
            base: &'a str,
            token: &'a str,
            key: &'a str,
            automatic: bool,
            filter: Filter,
            devices: &'a super::devices::Options,
        }
        let bytes = Zeroizing::new(
            serde_json::to_vec(&Fields {
                folder: &self.folder,
                base: &self.base,
                token: self.token.expose(),
                key: self.key.expose(),
                automatic: self.automatic,
                filter: self.filter,
                devices: &self.devices,
            })
            .map_err(|_| Error::Vault)?,
        );
        if bytes.len() > 32768 {
            return Err(Error::Vault);
        }
        let old = Remember::read(paths)?;
        let protected =
            SyncKey::wrap(&Self::context(paths)?, &bytes, old).map_err(|_| Error::Vault)?;
        Ok(Remember(Some(protected)))
    }

    pub fn recall(paths: &Paths) -> Result<Self> {
        let secret = Remember::read(paths)?.ok_or(Error::Vault)?;
        let clear = secret
            .read(&Self::context(paths)?)
            .map_err(|_| Error::Vault)?;
        serde_json::from_slice(&clear).map_err(|_| Error::Vault)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_selection_is_rejected_before_io() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let conn = Connection {
            folder: None,
            base: String::new(),
            key: Secret::default(),
            token: Secret::default(),
            automatic: false,
            devices: crate::storage::sync::devices::Options::default(),
            filter: Filter {
                bookmarks: false,
                collections: false,
                sessions: false,
                notes: false,
                reading: false,
            },
        };
        assert!(matches!(conn.client(&paths), Err(Error::Format)));
        assert!(!paths.root.join("sync-device.json").exists());
        Ok(())
    }

    #[cfg_attr(not(windows), ignore = "needs a private Secret Service session")]
    #[test]
    fn credentials_are_bound_to_this_profile_and_can_be_forgotten() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().join("one"),
        };
        let other = Paths {
            root: d.path().join("two"),
        };
        std::fs::create_dir(&p.root)?;
        std::fs::create_dir(&other.root)?;
        let base = "https://example.test/qa";
        let key = "0123456789abcdef".repeat(4);
        let token = "test-token".repeat(4);
        let conn = Connection {
            folder: None,
            base: base.into(),
            key: Secret::from(key.as_str()),
            token: Secret::from(token.as_str()),
            automatic: true,
            devices: crate::storage::sync::devices::Options {
                startup: true,
                name: "Portable test".into(),
                tabs: true,
                ..Default::default()
            },
            filter: Filter {
                notes: false,
                ..Default::default()
            },
        };
        let _ = conn.client(&p)?;
        conn.prepare(&p)?.save(&p)?;
        assert!(Remember::exists(&p));
        let stored = std::fs::read_to_string(p.root.join(FILE))?;
        for value in [base, &key, &token] {
            assert!(!stored.contains(value));
        }
        let opened = Connection::recall(&p)?;
        assert_eq!(opened.base, base);
        assert!(opened.automatic && !opened.filter.notes);
        assert!(
            opened.devices.startup && opened.devices.tabs && opened.devices.name == "Portable test"
        );
        assert!(opened.key.expose() == key && opened.token.expose() == token);
        for f in [FILE, "sync-device.json"] {
            std::fs::copy(p.root.join(f), other.root.join(f))?;
        }
        assert!(Connection::recall(&other).is_err());
        Remember::forget(&p)?;
        assert!(!Remember::exists(&p));
        assert!(Connection::recall(&p).is_err());
        Ok(())
    }
}
