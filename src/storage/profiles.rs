//! Локальные профили Silqo. Основной остаётся на месте, остальные живут в
//! profiles/<id>. Имя служит только подписью и никогда не участвует в пути.

#[cfg(test)]
mod tests;

mod preferences;
pub use preferences::{ASK, Look, Preferences, Target, web_url};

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

impl Entry {
    fn primary() -> Self {
        Self {
            id: DEFAULT.into(),
            name: String::new(),
        }
    }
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
    #[error("недопустимый цвет или аватар")]
    Appearance,
    #[error("недопустимый адрес сайта")]
    Site,
    #[error("слишком много правил для сайтов")]
    Limit,
    #[error("вкладка недоступна")]
    Tab,
    #[error("не удалось создать ярлык")]
    Shortcut,
    #[error("ярлык с этим именем уже существует")]
    Exists,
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

// В отличие от read_json, не откладываем непонятный файл в сторону.
// Иначе при следующем сохранении можно потерять все профили или правила.
pub(super) fn read_checked<T: serde::de::DeserializeOwned>(
    path: &Path,
    max: u64,
) -> Result<Option<T>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && plain(&m) && m.len() <= max => {}
        _ => return Err(Error::Storage),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|_| Error::Storage)?;
    if bytes.len() as u64 > max {
        return Err(Error::Storage);
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| Error::Storage)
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
        let Some(entries) = read_checked::<Vec<Entry>>(&path, MAX_INDEX)? else {
            if self.current != DEFAULT {
                return Err(Error::Missing);
            }
            return Ok(vec![Entry::primary()]);
        };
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

    /// Предлагаем только доступные папки. При повреждении списка можно явно
    /// выбрать основной профиль, не перезаписывая сам список.
    pub fn startup_choices(&self) -> Vec<Entry> {
        let mut entries = self.list().unwrap_or_else(|_| vec![Entry::primary()]);
        entries.retain(|entry| entry.id == DEFAULT || self.named_root(&entry.id).is_ok());
        entries
    }

    /// Отдельный маркер сохраняет совместимость общих индексов с Preview 15.
    pub fn is_container(&self, id: &str) -> bool {
        id != DEFAULT
            && valid_id(id)
            && self.named_root(id).is_ok_and(|root| {
                matches!(
                    read_checked::<bool>(&root.join("container.json"), 8),
                    Ok(Some(true))
                )
            })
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

    pub fn create(&self, name: &str, language: Language, look: Option<&Look>) -> Result<String> {
        self.change(name, Some(language), look, false)
    }

    pub fn create_container(
        &self,
        name: &str,
        language: Language,
        look: Option<&Look>,
    ) -> Result<String> {
        self.change(name, Some(language), look, true)
    }

    pub fn rename(&self, name: &str, look: Option<&Look>) -> Result<()> {
        self.change(name, None, look, false).map(drop)
    }

    /// Замок общий для всех окон и процессов. Перечитываем список уже под ним.
    fn change(
        &self,
        name: &str,
        create: Option<Language>,
        look: Option<&Look>,
        container: bool,
    ) -> Result<String> {
        let name = name.trim();
        if look.is_some_and(|style| !style.valid()) {
            return Err(Error::Appearance);
        }
        // У основного профиля без имени подпись зависит от языка интерфейса.
        // При смене аватара не закрепляем «Основной» или «Default» как имя.
        let keep_default =
            create.is_none() && self.current == DEFAULT && name.is_empty() && look.is_some();
        if !valid_name(name) && !keep_default {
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
        let (id, index_changed) = if create.is_some() {
            let n = getrandom::u64().map_err(|_| Error::Storage)?;
            let id = format!("{n:016x}");
            if entries.iter().any(|e| e.id == id) {
                return Err(Error::Storage);
            }
            entries.push(Entry {
                id: id.clone(),
                name: name.into(),
            });
            (id, true)
        } else {
            let entry = entries
                .iter_mut()
                .find(|e| e.id == self.current)
                .ok_or(Error::Missing)?;
            if keep_default && !entry.name.is_empty() {
                return Err(Error::Name);
            }
            let changed = entry.name != name;
            entry.name = name.into();
            (entry.id.clone(), changed)
        };
        let bytes = serde_json::to_vec_pretty(&entries).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_INDEX {
            return Err(Error::Storage);
        }
        let mut prefs = self.preferences()?;
        let old = prefs.looks.get(&id).cloned();
        let style_change = look.is_some_and(|style| {
            Some(style) != old.as_ref() && (old.is_some() || style != &Look::default())
        });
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
            if container {
                write_bytes(&root.join("container.json"), b"true").map_err(|_| Error::Storage)?;
                settings.adblock_strict = true;
                settings.search_suggest = false;
                settings.restore_tabs = false;
            }
            settings.save(&Paths { root }).map_err(|_| Error::Storage)?;
        }
        if let Some(style) = look.filter(|_| style_change) {
            prefs.looks.insert(id.clone(), style.clone());
            prefs.save(self)?;
        }
        if index_changed && write_bytes(&self.base.root.join(INDEX), &bytes).is_err() {
            if style_change {
                if let Some(style) = old {
                    prefs.looks.insert(id, style);
                } else {
                    prefs.looks.remove(&id);
                }
                let _ = prefs.save(self);
            }
            return Err(Error::Storage);
        }
        Ok(id)
    }
}
