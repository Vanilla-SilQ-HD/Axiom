//! Заметки и очередь чтения одного профиля. У заметки произвольный номер,
//! у страницы — постоянный номер по адресу, поэтому повторное добавление
//! возвращает её в очередь. Редактор передаёт версию открытой записи.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

use super::{Paths, now_secs, profiles::read_checked, tab_library::eligible, write_bytes};

const FILE: &str = "notebook.json";
const MAX_BYTES: u64 = 8 << 20;
const MAX_ENTRIES: usize = 1500;
const MAX_DEVICES: usize = 64;
const MAX_TIME: u64 = 253_402_300_799;

#[derive(Debug, Copy, Clone, Serialize, thiserror::Error, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    #[error("не удалось открыть или сохранить записи")]
    Storage,
    #[error("запись изменилась в другом окне")]
    Changed,
    #[error("достигнут предел записей")]
    Limit,
    #[error("недопустимая запись")]
    Invalid,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Notebook {
    device: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub version: String,
    pub title: String,
    /// None — ссылка для чтения. Текст заметки может быть пустым, если есть заголовок.
    pub body: Option<String>,
    pub url: Option<String>,
    pub read: bool,
    pub pinned: bool,
    pub archived: bool,
    pub modified: u64,
    // Счётчик правок каждого устройства позволяет отличить параллельные правки
    // от последовательных, даже если на устройствах расходятся часы.
    clock: BTreeMap<String, u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flag {
    Read,
    Pinned,
    Archived,
}

fn hex(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(super) fn random_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Storage)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

fn page_id(url: &str) -> String {
    format!("p{:x}", Sha256::digest(url.as_bytes()))
}

impl Entry {
    fn valid(&self) -> bool {
        self.url.as_deref().is_none_or(eligible)
            && self.title.chars().count() <= 240
            && !self.title.chars().any(char::is_control)
            && self.modified <= MAX_TIME
            && hex(&self.version)
            && !self.clock.is_empty()
            && self.clock.len() <= MAX_DEVICES
            && self
                .clock
                .iter()
                .all(|(id, n)| hex(id) && (1..=1_000_000_000_000).contains(n))
            && match &self.body {
                Some(text) => {
                    self.id.strip_prefix('n').is_some_and(hex)
                        && !self.read
                        && text.chars().count() <= 32_000
                        && !text.contains('\0')
                        && (!self.title.trim().is_empty() || !text.trim().is_empty())
                }
                None => self.url.as_ref().is_some_and(|url| self.id == page_id(url)),
            }
    }

    fn touch(&mut self, device: &str) -> Result<()> {
        self.version = random_id()?;
        self.modified = now_secs();
        *self.clock.entry(device.to_owned()).or_default() += 1;
        if !self.valid() {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

impl Notebook {
    pub fn load(paths: &Paths) -> Result<Self> {
        let data = read_checked::<Self>(&paths.root.join(FILE), MAX_BYTES)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        if (!data.device.is_empty() || !data.entries.is_empty()) && !hex(&data.device)
            || !Self::valid(&data.entries)
        {
            return Err(Error::Storage);
        }
        Ok(data)
    }

    pub fn valid(entries: &[Entry]) -> bool {
        let mut ids = HashSet::new();
        entries.len() <= MAX_ENTRIES && entries.iter().all(|e| e.valid() && ids.insert(&e.id))
    }

    /// Включаем последующие правки. У параллельных правок текста сохраняем
    /// обе версии. Номер копии детерминирован, повторный обмен её не удвоит.
    pub fn merge(&mut self, incoming: Vec<Entry>) -> Result<usize> {
        self.merge_report(incoming, &mut vec![])
    }

    pub fn merge_report(
        &mut self,
        incoming: Vec<Entry>,
        conflicts: &mut Vec<(String, String)>,
    ) -> Result<usize> {
        if !Self::valid(&incoming) {
            return Err(Error::Invalid);
        }
        let mut changed = 0;
        for mut other in incoming {
            let Some(index) = self.entries.iter().position(|e| e.id == other.id) else {
                if self.entries.len() >= MAX_ENTRIES {
                    return Err(Error::Limit);
                }
                self.entries.push(other);
                changed += 1;
                continue;
            };
            let here = &self.entries[index];
            let ahead = |a: &Entry, b: &Entry| {
                a.clock
                    .iter()
                    .any(|(id, n)| *n > b.clock.get(id).copied().unwrap_or_default())
            };
            let local = ahead(here, &other);
            let remote = ahead(&other, here);
            if !remote && (local || here == &other) {
                continue;
            }
            if local || !remote {
                let mut copy = here.clone();
                if (here.modified, &here.version) > (other.modified, &other.version) {
                    std::mem::swap(&mut other, &mut copy);
                }
                for (id, value) in &copy.clock {
                    let counter = other.clock.entry(id.clone()).or_default();
                    *counter = (*counter).max(*value);
                }
                if other.clock.len() > MAX_DEVICES {
                    return Err(Error::Limit);
                }
                if copy.body.is_some()
                    && (copy.body != other.body
                        || copy.title != other.title
                        || copy.url != other.url)
                {
                    copy.id = format!("n{}", copy.version);
                    copy.archived = false;
                    if !self.entries.iter().any(|e| e.id == copy.id) {
                        if self.entries.len() >= MAX_ENTRIES {
                            return Err(Error::Limit);
                        }
                        conflicts.push((other.id.clone(), copy.id.clone()));
                        self.entries.push(copy);
                        changed += 1;
                    }
                }
            }
            if self.entries[index] != other {
                self.entries[index] = other;
                changed += 1;
            }
        }
        Ok(changed)
    }

    fn ensure_device(&mut self) -> Result<()> {
        if self.device.is_empty() {
            self.device = random_id()?;
        }
        Ok(())
    }

    pub(super) fn encoded(&mut self) -> Result<Vec<u8>> {
        self.ensure_device()?;
        if !hex(&self.device) || !Self::valid(&self.entries) {
            return Err(Error::Limit);
        }
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Limit);
        }
        Ok(bytes)
    }

    pub fn save(&mut self, paths: &Paths) -> Result<()> {
        write_bytes(&paths.root.join(FILE), &self.encoded()?).map_err(|_| Error::Storage)
    }

    fn put(&mut self, mut entry: Entry) -> Result<Entry> {
        self.ensure_device()?;
        entry.touch(&self.device)?;
        if let Some(old) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *old = entry.clone();
        } else if self.entries.len() >= MAX_ENTRIES {
            return Err(Error::Limit);
        } else {
            self.entries.push(entry.clone());
        }
        Ok(entry)
    }

    fn checked(&self, id: &str, version: &str) -> Result<Entry> {
        self.entries
            .iter()
            .find(|e| e.id == id && e.version == version)
            .cloned()
            .ok_or(Error::Changed)
    }

    pub fn note(
        &mut self,
        id: &str,
        version: &str,
        title: String,
        body: String,
        url: Option<String>,
    ) -> Result<Entry> {
        let mut entry = if id.is_empty() && version.is_empty() {
            Entry {
                id: format!("n{}", random_id()?),
                version: String::new(),
                title: String::new(),
                body: Some(String::new()),
                url: None,
                read: false,
                pinned: false,
                archived: false,
                modified: 0,
                clock: BTreeMap::new(),
            }
        } else {
            self.checked(id, version)?
        };
        if entry.body.is_none() {
            return Err(Error::Invalid);
        }
        entry.title = title.trim().to_owned();
        entry.body = Some(body);
        entry.url = url;
        self.put(entry)
    }

    pub fn read_later(&mut self, title: &str, url: &str) -> Result<Entry> {
        if !eligible(url) {
            return Err(Error::Invalid);
        }
        let id = page_id(url);
        let mut entry = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .unwrap_or_else(|| Entry {
                id,
                version: String::new(),
                title: String::new(),
                body: None,
                url: Some(url.into()),
                read: false,
                pinned: false,
                archived: false,
                modified: 0,
                clock: BTreeMap::new(),
            });
        entry.title = title
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect();
        entry.archived = false;
        entry.read = false;
        self.put(entry)
    }

    pub fn flag(&mut self, id: &str, version: &str, flag: Flag, value: bool) -> Result<Entry> {
        let mut entry = self.checked(id, version)?;
        match flag {
            Flag::Read if entry.body.is_none() => entry.read = value,
            Flag::Read => return Err(Error::Invalid),
            Flag::Pinned => entry.pinned = value,
            Flag::Archived => entry.archived = value,
        }
        self.put(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versioned_notes_survive_restart_and_reject_stale_saves() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        let mut book = Notebook::load(&paths)?;
        let first = book.note("", "", "Работа".into(), "Черновик 📝".into(), None)?;
        let second = book.note(
            &first.id,
            &first.version,
            "A".into(),
            "B".into(),
            Some("https://a.test/".into()),
        )?;
        assert_eq!(
            book.note(&first.id, &first.version, "C".into(), "D".into(), None),
            Err(Error::Changed)
        );
        assert_eq!(
            book.flag(&second.id, &second.version, Flag::Read, true),
            Err(Error::Invalid)
        );
        let pinned = book.flag(&second.id, &second.version, Flag::Pinned, true)?;
        assert!(pinned.pinned);
        assert!(
            book.flag(&pinned.id, &pinned.version, Flag::Archived, true)?
                .archived
        );
        book.save(&paths)?;
        assert_eq!(book, Notebook::load(&paths)?);
        assert!(
            Notebook::load(&Paths {
                root: dir.path().join("different")
            })?
            .entries
            .is_empty()
        );
        Ok(())
    }

    #[test]
    fn reading_queue_is_deduplicated_and_never_opens_arbitrary_schemes() -> anyhow::Result<()> {
        let mut book = Notebook::default();
        for url in [
            "file:///tmp/x",
            "javascript:alert(1)",
            "https://a:b@site.test/",
            "silqo://settings",
        ] {
            assert_eq!(book.read_later("", url), Err(Error::Invalid));
            assert_eq!(
                book.note("", "", "".into(), "Some text".into(), Some(url.into())),
                Err(Error::Invalid)
            );
        }
        let url = "https://a.test/article";
        let item = book.read_later("Title", url)?;
        let read = book.flag(&item.id, &item.version, Flag::Read, true)?;
        assert!(read.read);
        assert!(
            book.flag(&read.id, &read.version, Flag::Archived, true)?
                .archived
        );
        let queued = book.read_later("Revisited", url)?;
        assert_eq!(item.id, queued.id);
        assert!(!queued.archived && !queued.read);
        assert_eq!(book.entries.len(), 1);
        assert_eq!(
            book.note("", "", "".into(), " ".into(), None),
            Err(Error::Invalid)
        );
        assert_eq!(
            book.note("", "", "".into(), "x".repeat(32_001), None),
            Err(Error::Invalid)
        );
        Ok(())
    }

    #[test]
    fn simultaneous_edits_keep_both_texts_and_converge() -> anyhow::Result<()> {
        let mut first = Notebook::default();
        let mut second = Notebook::default();
        let original = first.note("", "", "One".into(), "Draft".into(), None)?;
        assert_eq!(second.merge(first.entries.clone())?, 1);
        first.note(
            &original.id,
            &original.version,
            "One".into(),
            "Laptop".into(),
            None,
        )?;
        second.note(
            &original.id,
            &original.version,
            "One".into(),
            "Desktop".into(),
            None,
        )?;
        let from_first = first.entries.clone();
        let from_second = second.entries.clone();
        first.merge(from_second.clone())?;
        second.merge(from_first.clone())?;
        assert_eq!(first.entries, second.entries);
        assert_eq!(first.entries.len(), 2);
        for body in ["Laptop", "Desktop"] {
            assert!(
                first
                    .entries
                    .iter()
                    .any(|e| e.body.as_deref() == Some(body))
            );
        }
        assert_eq!(first.merge(from_second)?, 0);
        assert_eq!(first.merge(from_first)?, 0);
        let entry = first.entries[0].clone();
        first.flag(&entry.id, &entry.version, Flag::Pinned, true)?;
        assert_eq!(second.merge(first.entries.clone())?, 1);
        assert_eq!(first.entries, second.entries);
        assert_eq!(first.merge(second.entries.clone())?, 0);
        Ok(())
    }

    #[test]
    fn corrupt_notebook_stays_untouched() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        std::fs::write(paths.root.join(FILE), "{")?;
        assert_eq!(Notebook::load(&paths), Err(Error::Storage));
        assert_eq!(std::fs::read_to_string(paths.root.join(FILE))?, "{");
        Ok(())
    }
}
