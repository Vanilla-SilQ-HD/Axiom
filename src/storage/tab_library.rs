//! Именованные сессии и коллекции принадлежат одному профилю. Автоматическая
//! сессия при выходе из браузера не меняет этот файл.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{
    Paths, now_secs,
    profiles::{read_checked, web_url},
    session::{MAX_TABS, Session},
    write_bytes,
};

const FILE: &str = "tab-library.json";
const MAX_BYTES: u64 = 16 << 20;
const MAX_SETS: usize = 200;
const MAX_WINDOWS: usize = 32;
const MAX_LINKS: usize = 2000;
const MAX_ID: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    #[error("не удалось прочитать или сохранить библиотеку вкладок")]
    Storage,
    #[error("недопустимое название")]
    Name,
    #[error("такая запись уже есть")]
    Exists,
    #[error("нет доступных веб-страниц")]
    Empty,
    #[error("достигнут предел библиотеки")]
    Limit,
    #[error("вкладки или записи библиотеки изменились")]
    Changed,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    /// Номер правки служит и уникальным номером созданной записи. Номера
    /// удалённых записей не переиспользуются в других открытых окнах.
    pub revision: u64,
    pub sessions: Vec<NamedSession>,
    pub collections: Vec<Collection>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedSession {
    pub id: u64,
    pub name: String,
    pub created: u64,
    pub favorite: bool,
    pub session: Session,
}

#[derive(Debug, Serialize)]
pub struct Card<'a> {
    id: u64,
    name: &'a str,
    created: u64,
    favorite: bool,
    tabs: usize,
    windows: usize,
}

impl NamedSession {
    pub fn card(&self) -> Card<'_> {
        Card {
            id: self.id,
            name: &self.name,
            created: self.created,
            favorite: self.favorite,
            tabs: self.session.tabs.len(),
            windows: self.session.windows.len(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collection {
    pub id: u64,
    pub name: String,
    pub links: Vec<Link>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: u64,
    pub title: String,
    pub url: String,
}

pub fn eligible(url: &str) -> bool {
    url.len() <= crate::ipc::MAX_INPUT
        && (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(char::is_control)
        && web_url(url).is_some()
}

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && name.chars().count() <= 64
        && !name.chars().any(char::is_control)
}

fn check_name<'a>(name: &str, mut others: impl Iterator<Item = &'a str>) -> Result<String> {
    let name = name.trim();
    if !name_ok(name) {
        return Err(Error::Name);
    }
    let key = name.to_lowercase();
    if others.any(|other| other.to_lowercase() == key) {
        return Err(Error::Exists);
    }
    Ok(name.to_owned())
}

fn valid_session(s: &Session) -> bool {
    !s.tabs.is_empty()
        && s.tabs.len() <= MAX_TABS
        && !s.windows.is_empty()
        && s.windows.len() <= MAX_WINDOWS
        && s.windows.iter().all(|w| {
            w.tabs > 0 && w.tabs <= MAX_TABS && w.active < w.tabs && w.spaces.len() <= MAX_TABS
        })
        && s.windows.iter().map(|w| w.tabs).sum::<usize>() == s.tabs.len()
        && s.groups.len() <= s.tabs.len()
        && s.tabs.iter().all(|t| !t.ai && eligible(&t.url))
}

fn snapshot(mut s: Session) -> Result<Session> {
    let mut count = 0;
    for tab in &mut s.tabs {
        if eligible(&tab.url) {
            count += 1;
            tab.title = tab.title.chars().take(512).collect();
            tab.ai = false;
        } else {
            // normalized пересчитает активные вкладки и разорвёт неполные пары.
            tab.url.clear();
        }
    }
    if count > MAX_TABS {
        return Err(Error::Limit);
    }
    let mut s = s.normalized().ok_or(Error::Empty)?;
    if s.windows.len() > MAX_WINDOWS {
        return Err(Error::Limit);
    }
    for window in &mut s.windows {
        window.place = None;
        window.maximized = false;
    }
    s.groups
        .retain(|g| s.tabs.iter().any(|t| t.group == Some(g.id)));
    Ok(s)
}

impl Library {
    fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut unique = |id| id > 0 && id <= self.revision && ids.insert(id);
        self.revision <= MAX_ID
            && self.sessions.len() <= MAX_SETS
            && self.collections.len() <= MAX_SETS
            && self
                .collections
                .iter()
                .map(|c| c.links.len())
                .sum::<usize>()
                <= MAX_LINKS
            && self
                .sessions
                .iter()
                .all(|s| unique(s.id) && name_ok(&s.name) && valid_session(&s.session))
            && self.collections.iter().all(|c| {
                unique(c.id)
                    && name_ok(&c.name)
                    && c.links.iter().all(|l| unique(l.id) && eligible(&l.url))
            })
    }

    pub fn load(paths: &Paths) -> Result<Self> {
        let library = read_checked::<Self>(&paths.root.join(FILE), MAX_BYTES)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        library.valid().then_some(library).ok_or(Error::Storage)
    }

    /// Проверка версии до изменения: из другого окна могли уже изменить набор
    /// или добавить ссылку в коллекцию, которую сейчас собираются удалить.
    pub fn begin(&mut self, revision: u64) -> Result<()> {
        if self.revision != revision {
            return Err(Error::Changed);
        }
        if revision >= MAX_ID {
            return Err(Error::Limit);
        }
        self.revision += 1;
        Ok(())
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        if !self.valid() {
            return Err(Error::Limit);
        }
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Limit);
        }
        write_bytes(&paths.root.join(FILE), &bytes).map_err(|_| Error::Storage)
    }

    pub fn save_session(&mut self, name: &str, favorite: bool, session: Session) -> Result<()> {
        let name = check_name(name, self.sessions.iter().map(|s| s.name.as_str()))?;
        self.sessions.insert(
            0,
            NamedSession {
                id: self.revision,
                name,
                created: now_secs(),
                favorite,
                session: snapshot(session)?,
            },
        );
        Ok(())
    }

    pub fn create_collection(&mut self, name: &str) -> Result<()> {
        let name = check_name(name, self.collections.iter().map(|c| c.name.as_str()))?;
        self.collections.insert(
            0,
            Collection {
                id: self.revision,
                name,
                links: Vec::new(),
            },
        );
        Ok(())
    }

    pub fn add_site(&mut self, id: u64, title: &str, url: &str) -> Result<()> {
        if !eligible(url) {
            return Err(Error::Changed);
        }
        let collection = self
            .collections
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::Changed)?;
        if collection.links.iter().any(|link| link.url == url) {
            return Err(Error::Exists);
        }
        collection.links.push(Link {
            id: self.revision,
            title: title.chars().take(512).collect(),
            url: url.to_owned(),
        });
        Ok(())
    }

    pub fn rename(&mut self, id: u64, name: &str) -> Result<()> {
        if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
            self.sessions[i].name = check_name(
                name,
                self.sessions
                    .iter()
                    .filter(|s| s.id != id)
                    .map(|s| s.name.as_str()),
            )?;
        } else if let Some(i) = self.collections.iter().position(|c| c.id == id) {
            self.collections[i].name = check_name(
                name,
                self.collections
                    .iter()
                    .filter(|c| c.id != id)
                    .map(|c| c.name.as_str()),
            )?;
        } else {
            return Err(Error::Changed);
        }
        Ok(())
    }

    pub fn favorite(&mut self, id: u64, value: bool) -> Result<()> {
        self.sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(Error::Changed)?
            .favorite = value;
        Ok(())
    }

    pub fn remove(&mut self, id: u64) -> Result<()> {
        if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
            self.sessions.remove(i);
        } else if let Some(i) = self.collections.iter().position(|c| c.id == id) {
            self.collections.remove(i);
        } else {
            for c in &mut self.collections {
                if let Some(i) = c.links.iter().position(|l| l.id == id) {
                    c.links.remove(i);
                    return Ok(());
                }
            }
            return Err(Error::Changed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> serde_json::Result<Session> {
        serde_json::from_value(json!({
            "tabs": [
                {"url":"silqo://newtab","title":""},
                {"url":"https://one.test/","title":"One","pinned":true,"ai":true},
                {"url":"https://two.test/","title":"Two","group":8,"space":7,"split":0.4},
                {"url":"file:///home/test/private","title":"Local","group":9},
                {"url":"https://three.test/","title":"Three","group":8,"space":7},
                {"url":"https://user:password@four.test/","title":"Private"},
                {"url":"http://five.test/path","title":"Five","no_sleep":true,"volume":40}
            ],
            "windows":[
                {"tabs":5,"active":4,"spaces":[{"id":6,"name":"Home"},{"id":7,"name":"Work","active":4}]},
                {"tabs":1}, {"tabs":1}
            ],
            "active":6, "groups":[{"id":8,"name":"Docs","color":"green","collapsed":true},{"id":9,"name":"Local"}]
        }))
    }

    #[test]
    fn snapshot_preserves_layout_and_reindexes_after_skipped_pages() -> anyhow::Result<()> {
        let s = snapshot(sample()?)?;
        assert!(valid_session(&s));
        assert_eq!(s.windows.len(), 2);
        assert_eq!((s.windows[0].tabs, s.windows[0].active), (3, 2));
        assert_eq!(s.windows[0].spaces[1].active, Some(2));
        assert_eq!(s.groups.len(), 1);
        assert!(s.groups[0].collapsed && s.tabs[0].pinned && !s.tabs[0].ai);
        assert_eq!(
            (s.tabs[1].group, s.tabs[1].space, s.tabs[1].split),
            (Some(8), Some(7), None)
        );
        assert!(s.tabs[3].no_sleep && s.tabs[3].volume == 40);
        let mut both = sample()?;
        both.tabs[3].url = "https://paired.test/".into();
        assert_eq!(snapshot(both)?.tabs[1].split, Some(0.4));
        Ok(())
    }

    #[test]
    fn web_only_and_no_silent_truncation() -> anyhow::Result<()> {
        for url in [
            "file:///tmp/x",
            "silqo://settings",
            "javascript:void(0)",
            "https://name@site.test/",
            "http://:pw@site.test/",
            "data:text/html,test",
            "https://example.test/\n",
        ] {
            assert!(!eligible(url));
        }
        assert!(!eligible(&format!(
            "https://example.org/{}",
            "a".repeat(crate::ipc::MAX_INPUT)
        )));
        assert!(matches!(snapshot(Session::default()), Err(Error::Empty)));
        let mut s = sample()?;
        s.tabs = vec![s.tabs[1].clone(); MAX_TABS + 1];
        assert!(matches!(snapshot(s), Err(Error::Limit)));
        let mut invalid = snapshot(sample()?)?;
        invalid.windows[0].tabs = usize::MAX;
        assert!(!valid_session(&invalid));
        Ok(())
    }

    #[test]
    fn window_limit_counts_only_windows_with_web_pages() -> anyhow::Result<()> {
        let mut s = sample()?;
        s.tabs = vec![s.tabs[1].clone(); MAX_WINDOWS + 1];
        s.windows = vec![
            crate::storage::session::SavedWindow {
                tabs: 1,
                ..Default::default()
            };
            s.tabs.len()
        ];
        assert!(matches!(snapshot(s.clone()), Err(Error::Limit)));
        s.tabs[1].url = "silqo://newtab".into();
        let library = snapshot(s)?;
        assert_eq!(library.windows.len(), MAX_WINDOWS);
        assert!(valid_session(&library));
        Ok(())
    }

    #[test]
    fn save_reopen_edit_and_keep_profiles_separate() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        let other = Paths {
            root: dir.path().join("other"),
        };
        let mut lib = Library::load(&paths)?;
        lib.begin(0)?;
        lib.save_session("  Работа ", true, sample()?)?;
        lib.begin(1)?;
        lib.create_collection("Книги")?;
        lib.begin(2)?;
        lib.add_site(2, "A", "https://a.test/")?;
        lib.save(&paths)?;
        assert!(!dir.path().join("session.json").exists());
        assert_eq!(Library::load(&other)?.revision, 0);
        let mut reopened = Library::load(&paths)?;
        assert_eq!(reopened.begin(2), Err(Error::Changed));
        let card = reopened.sessions[0].card();
        assert_eq!(
            (card.name, card.windows, card.tabs, card.favorite),
            ("Работа", 2, 4, true)
        );
        assert!(!serde_json::to_string(&card)?.contains(".test"));
        assert_eq!(reopened.collections[0].links[0].id, 3);
        reopened.begin(3)?;
        reopened.favorite(1, false)?;
        reopened.rename(1, "Документы")?;
        reopened.rename(2, "Лето")?;
        reopened.remove(3)?;
        reopened.save(&paths)?;
        let mut lib = Library::load(&paths)?;
        assert!(lib.collections[0].links.is_empty());
        assert!(!lib.sessions[0].favorite);
        assert_eq!(lib.sessions[0].name, "Документы");
        assert_eq!(lib.collections[0].name, "Лето");
        lib.remove(1)?;
        lib.remove(2)?;
        assert!(lib.collections.is_empty() && lib.sessions.is_empty());
        Ok(())
    }

    #[test]
    fn rejects_duplicates_and_invalid_entries() -> anyhow::Result<()> {
        let mut lib = Library::default();
        lib.begin(0)?;
        lib.create_collection("Планы")?;
        assert_eq!(lib.create_collection("планы "), Err(Error::Exists));
        assert_eq!(lib.rename(1, "  "), Err(Error::Name));
        assert_eq!(lib.rename(1, "а\nб"), Err(Error::Name));
        assert_eq!(lib.create_collection(&"я".repeat(65)), Err(Error::Name));
        lib.begin(1)?;
        lib.add_site(1, "Plan", "https://a.test/")?;
        assert_eq!(
            lib.add_site(1, "Again", "https://a.test/"),
            Err(Error::Exists)
        );
        assert_eq!(
            lib.add_site(1, "Local", "file:///tmp/"),
            Err(Error::Changed)
        );
        lib.begin(2)?;
        lib.save_session("Session", false, sample()?)?;
        assert_eq!(
            lib.save_session("SESSION", false, sample()?),
            Err(Error::Exists)
        );
        assert!(lib.valid());
        lib.sessions[0].id = 2;
        assert!(!lib.valid());
        lib.sessions[0].id = 3;
        lib.collections[0].links[0].url = "file:///tmp/test".into();
        assert!(!lib.valid());
        Ok(())
    }

    #[test]
    fn broken_or_unknown_data_is_not_overwritten() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        let file = paths.root.join(FILE);
        for text in [
            "{",
            r#"{"revision":1,"sessions":[],"collections":[],"future":1}"#,
        ] {
            std::fs::write(&file, text)?;
            assert!(matches!(Library::load(&paths), Err(Error::Storage)));
            assert_eq!(std::fs::read_to_string(&file)?, text);
        }
        Ok(())
    }
}
