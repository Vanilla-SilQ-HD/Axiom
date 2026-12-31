//! Локальные профили Silqo. Основной остаётся на месте, остальные живут в
//! profiles/<id>. Имя служит только подписью и никогда не участвует в пути.

#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{Paths, open_private, private_dir, write_bytes};
use crate::{settings::Settings, ui::Language};

pub const DEFAULT: &str = "default";
const INDEX: &str = "profiles.json";
const MAX_INDEX: u64 = 1 << 20;
const DIR: &str = "profiles";

#[derive(Debug)]
pub struct Profiles {
    base: Paths,
    pub current: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    /// Пустое имя основного профиля интерфейс переводит на свой язык.
    pub name: String,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    #[error("недопустимое имя профиля")]
    Name,
    #[error("это имя профиля уже занято")]
    Duplicate,
    #[error("профиль не найден")]
    Missing,
    #[error("список профилей занят")]
    Busy,
    #[error("не удалось прочитать или сохранить профили")]
    Storage,
    #[error("не удалось запустить профиль")]
    Launch,
}

type Result<T> = std::result::Result<T, Error>;

pub fn valid_id(id: &str) -> bool {
    id == DEFAULT || (id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 40
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\u{200b}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
                )
        })
}

// На Windows переход в другую папку возможен и через junction.
fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & REPARSE_POINT == 0
    }
    #[cfg(not(windows))]
    {
        !meta.is_symlink()
    }
}

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && plain(&m))
}

impl Profiles {
    pub fn select(base: Paths, id: &str) -> Result<(Self, Paths)> {
        let profiles = Self {
            base,
            current: id.to_owned(),
        };
        // Даже повреждённый список не должен закрыть доступ к старым данным.
        let paths = if id == DEFAULT {
            profiles.base.clone()
        } else {
            let root = profiles.lookup(id)?;
            Paths::open(root).map_err(|_| Error::Storage)?
        };
        Ok((profiles, paths))
    }

    pub fn argument(id: &str) -> Option<String> {
        (id != DEFAULT).then(|| format!("--profile={id}"))
    }

    pub fn list(&self) -> Result<Vec<Entry>> {
        let path = self.base.root.join(INDEX);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if self.current != DEFAULT {
                    return Err(Error::Missing);
                }
                return Ok(vec![Entry {
                    id: DEFAULT.into(),
                    name: String::new(),
                }]);
            }
            Ok(m) if m.is_file() && plain(&m) && m.len() <= MAX_INDEX => {}
            _ => return Err(Error::Storage),
        }
        // read_json откладывает непонятный файл в сторону. Здесь это потеряло бы
        // список всех профилей при следующем создании.
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(MAX_INDEX + 1).read_to_end(&mut bytes))
            .map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_INDEX {
            return Err(Error::Storage);
        }
        let entries: Vec<Entry> = serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?;
        let mut ids = HashSet::new();
        if entries.first().is_none_or(|e| e.id != DEFAULT)
            || entries.iter().any(|e| {
                !valid_id(&e.id)
                    || !ids.insert(&e.id)
                    || e.name.trim() != e.name
                    || (!(e.id == DEFAULT && e.name.is_empty()) && !valid_name(&e.name))
            })
        {
            return Err(Error::Storage);
        }
        if !ids.contains(&self.current) {
            return Err(Error::Missing);
        }
        Ok(entries)
    }

    pub fn lookup(&self, id: &str) -> Result<PathBuf> {
        if id == DEFAULT {
            return Ok(self.base.root.clone());
        }
        if !valid_id(id) || !self.list()?.iter().any(|e| e.id == id) {
            return Err(Error::Missing);
        }
        self.named_root(id)
    }

    fn named_root(&self, id: &str) -> Result<PathBuf> {
        let parent = self.base.root.join(DIR);
        let path = parent.join(id);
        if !directory(&parent) || !directory(&path) {
            return Err(Error::Missing);
        }
        Ok(path)
    }

    fn lock(&self) -> Result<File> {
        let lock =
            open_private(&self.base.root.join("profiles.lock")).map_err(|_| Error::Storage)?;
        lock.try_lock().map_err(|_| Error::Busy)?;
        Ok(lock)
    }

    /// Проверка перед скачиванием и повторно при замене exe. Во время самого
    /// скачивания другие профили можно открывать и закрывать как обычно.
    pub fn reserve_update(&self) -> Result<Vec<File>> {
        if self.current == DEFAULT
            && !self
                .base
                .root
                .join(INDEX)
                .try_exists()
                .map_err(|_| Error::Storage)?
        {
            return Ok(Vec::new());
        }
        let mut locks = vec![self.lock()?];
        for entry in self.list()? {
            if entry.id == self.current {
                continue;
            }
            let root = if entry.id == DEFAULT {
                self.base.root.clone()
            } else if let Ok(root) = self.named_root(&entry.id) {
                root
            } else {
                continue;
            };
            locks.push(crate::instance::reserve(&root).ok_or(Error::Busy)?);
        }
        Ok(locks)
    }

    pub fn create(&self, name: &str, language: Language) -> Result<String> {
        self.change(name, Some(language))
    }

    pub fn rename(&self, name: &str) -> Result<()> {
        self.change(name, None).map(drop)
    }

    /// Замок общий для всех окон и процессов. Перечитываем список уже под ним.
    fn change(&self, name: &str, create: Option<Language>) -> Result<String> {
        let name = name.trim();
        if !valid_name(name) {
            return Err(Error::Name);
        }
        let _lock = self.lock()?;
        let mut entries = self.list()?;
        let key = name.to_lowercase();
        if entries.iter().any(|entry| {
            (create.is_some() || entry.id != self.current)
                && (entry.name.to_lowercase() == key
                    || (entry.name.is_empty() && matches!(key.as_str(), "основной" | "default")))
        }) {
            return Err(Error::Duplicate);
        }
        let id = if create.is_some() {
            let n = getrandom::u64().map_err(|_| Error::Storage)?;
            let id = format!("{n:016x}");
            if entries.iter().any(|e| e.id == id) {
                return Err(Error::Storage);
            }
            entries.push(Entry {
                id: id.clone(),
                name: name.into(),
            });
            id
        } else {
            let entry = entries
                .iter_mut()
                .find(|e| e.id == self.current)
                .ok_or(Error::Missing)?;
            entry.name = name.into();
            entry.id.clone()
        };
        let bytes = serde_json::to_vec_pretty(&entries).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_INDEX {
            return Err(Error::Storage);
        }
        if let Some(ui_language) = create {
            let parent = self.base.root.join(DIR);
            private_dir(&parent).map_err(|_| Error::Storage)?;
            if !directory(&parent) {
                return Err(Error::Storage);
            }
            let root = parent.join(&id);
            let mut builder = fs::DirBuilder::new();
            super::owner::dir_mode(&mut builder);
            // Никогда не подхватываем существующий каталог, даже если его нет в списке.
            builder.create(&root).map_err(|_| Error::Storage)?;
            let mut settings = Settings::default();
            settings.ui_language = ui_language;
            settings.save(&Paths { root }).map_err(|_| Error::Storage)?;
        }
        write_bytes(&self.base.root.join(INDEX), &bytes).map_err(|_| Error::Storage)?;
        Ok(id)
    }
}
