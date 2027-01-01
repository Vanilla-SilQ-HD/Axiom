//! Именованные сессии и коллекции принадлежат одному профилю. Автоматическая
//! запись при выходе меняет только выбранную пользователем сессию.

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
    #[error("выбранные страницы уже открыты")]
    AlreadyOpen,
    #[error("не удалось прочитать или сохранить историю сессий")]
    Archive,
    #[error("неверный файл резервной копии")]
    Backup,
    #[error("не удалось записать копию, выберите новое имя файла")]
    SaveCopy,
    #[error("не удалось сохранить все разделы, повторите импорт")]
    Partial,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_session: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedSession {
    pub id: u64,
    pub name: String,
    pub created: u64,
    pub favorite: bool,
    pub session: Session,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Version>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub created: u64,
    pub session: Session,
}

#[derive(Debug, Serialize)]
pub struct Card {
    id: u64,
    name: String,
    created: u64,
    favorite: bool,
    tabs: usize,
    windows: usize,
    previous: Option<u64>,
}

impl NamedSession {
    pub fn card(&self) -> Card {
        Card {
            id: self.id,
            name: self.name.clone(),
            created: self.created,
            favorite: self.favorite,
            tabs: self.session.tabs.len(),
            windows: self.session.windows.len(),
            previous: self.previous.as_ref().map(|p| p.created),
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

pub(super) fn name_ok(name: &str) -> bool {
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

pub(super) fn valid_session(s: &Session) -> bool {
    !s.tabs.is_empty()
        && s.tabs.len() <= MAX_TABS
        && !s.windows.is_empty()
        && s.windows.len() <= MAX_WINDOWS
        && s.windows.iter().all(|w| {
            w.tabs > 0 && w.tabs <= MAX_TABS && w.active < w.tabs && w.spaces.len() <= MAX_TABS
        })
        && s.windows.iter().map(|w| w.tabs).sum::<usize>() == s.tabs.len()
        && s.groups.len() <= s.tabs.len()
        && s.tabs.iter().all(|t| {
            !t.ai
                && eligible(&t.url)
                && super::session::valid_alias(&t.alias)
                && t.panes
                    .is_none_or(|n| t.split.is_some() && (3..=4).contains(&n))
        })
}

pub fn snapshot(mut s: Session) -> Result<Session> {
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

/// У открытых заново окон другие номера групп и пространств. Смена активной
/// вкладки или заголовка страницы не должна расходовать единственную точку отката.
pub(super) fn same_layout(a: &Session, b: &Session) -> bool {
    if a.tabs.len() != b.tabs.len()
        || a.windows.len() != b.windows.len()
        || !a
            .groups
            .iter()
            .map(|g| (&g.name, &g.color, g.collapsed))
            .eq(b.groups.iter().map(|g| (&g.name, &g.color, g.collapsed)))
    {
        return false;
    }
    let group =
        |s: &Session, id: Option<u64>| id.and_then(|id| s.groups.iter().position(|g| g.id == id));
    let space = |w: &super::session::SavedWindow, id: Option<u64>| {
        id.and_then(|id| w.spaces.iter().position(|p| p.id == id))
            .unwrap_or(0)
    };
    a.windows().zip(b.windows()).all(|((x, left), (y, right))| {
        x.tabs == y.tabs
            && x.spaces
                .iter()
                .map(|p| (&p.name, &p.icon, &p.color))
                .eq(y.spaces.iter().map(|p| (&p.name, &p.icon, &p.color)))
            && left.iter().zip(right).all(|(l, r)| {
                l.url == r.url
                    && l.parent == r.parent
                    && l.pinned == r.pinned
                    && l.no_sleep == r.no_sleep
                    && l.volume == r.volume
                    && l.split == r.split
                    && l.panes == r.panes
                    && l.alias == r.alias
                    && group(a, l.group) == group(b, r.group)
                    && space(x, l.space) == space(y, r.space)
            })
    })
}

impl Library {
    pub fn favorites(&self) -> Vec<Card> {
        self.sessions
            .iter()
            .filter(|s| s.favorite)
            .map(|s| s.card())
            .collect()
    }

    fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut unique = |id| id > 0 && id <= self.revision && ids.insert(id);
        self.revision <= MAX_ID
            && self
                .auto_session
                .is_none_or(|id| self.sessions.iter().any(|s| s.id == id))
            && self.sessions.len() <= MAX_SETS
            && self.collections.len() <= MAX_SETS
            && self
                .collections
                .iter()
                .map(|c| c.links.len())
                .sum::<usize>()
                <= MAX_LINKS
            && self.sessions.iter().all(|s| {
                unique(s.id)
                    && name_ok(&s.name)
                    && valid_session(&s.session)
                    && s.previous
                        .as_ref()
                        .is_none_or(|v| valid_session(&v.session))
            })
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

    pub(super) fn encoded(&self) -> Result<Vec<u8>> {
        if !self.valid() {
            return Err(Error::Limit);
        }
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Limit);
        }
        Ok(bytes)
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        write_bytes(&paths.root.join(FILE), &self.encoded()?).map_err(|_| Error::Storage)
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
                previous: None,
            },
        );
        Ok(())
    }

    /// Не создаём пустую версию и не затираем точку отката при том же составе.
    pub fn replace_session(&mut self, id: u64, session: Session) -> Result<bool> {
        let saved = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(Error::Changed)?;
        let next = snapshot(session)?;
        if saved.session == next {
            return Ok(false);
        }
        let previous = std::mem::replace(&mut saved.session, next);
        if !same_layout(&previous, &saved.session) {
            saved.previous = Some(Version {
                created: saved.created,
                session: previous,
            });
        }
        saved.created = now_secs();
        Ok(true)
    }

    pub fn set_auto(&mut self, id: u64, enabled: bool) -> Result<()> {
        if !self.sessions.iter().any(|s| s.id == id) || (!enabled && self.auto_session != Some(id))
        {
            return Err(Error::Changed);
        }
        self.auto_session = enabled.then_some(id);
        Ok(())
    }

    /// Обмен обратим. Следующая фоновая запись не должна отменить откат.
    pub fn rollback(&mut self, id: u64) -> Result<()> {
        let saved = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(Error::Changed)?;
        let previous = saved.previous.as_mut().ok_or(Error::Changed)?;
        std::mem::swap(&mut saved.session, &mut previous.session);
        std::mem::swap(&mut saved.created, &mut previous.created);
        if self.auto_session == Some(id) {
            self.auto_session = None;
        }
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
            if self.auto_session == Some(id) {
                self.auto_session = None;
            }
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
    fn replacing_keeps_one_reversible_revision_and_preserves_identity() -> anyhow::Result<()> {
        let mut lib = Library::default();
        lib.begin(0)?;
        lib.save_session("Work", true, sample()?)?;
        let old = lib.sessions[0].session.clone();
        let legacy = serde_json::to_value(&lib)?;
        assert!(legacy.get("auto_session").is_none());
        assert!(legacy["sessions"][0].get("previous").is_none());
        let mut lib: Library = serde_json::from_value(legacy)?;
        lib.set_auto(1, true)?;
        assert!(lib.replace_session(1, Session::default()).is_err());
        assert_eq!(lib.sessions[0].session, old);
        let mut changed = sample()?;
        changed.tabs[1].url = "https://new.test/".into();
        assert!(lib.replace_session(1, changed.clone())?);
        assert!(!lib.replace_session(1, changed.clone())?);
        changed.tabs[1].title = "Изменилось количество уведомлений".into();
        changed.windows[0].active = 1;
        changed.groups[0].id = 92;
        changed.windows[0].spaces[1].id = 58;
        for t in &mut changed.tabs {
            if t.group == Some(8) {
                t.group = Some(92);
            }
            if t.space == Some(7) {
                t.space = Some(58);
            }
        }
        let reopened = snapshot(changed.clone())?;
        assert!(same_layout(&lib.sessions[0].session, &reopened));
        assert!(lib.replace_session(1, changed)?);
        assert_eq!(lib.sessions[0].session, reopened);
        let mut moved = reopened.clone();
        moved.tabs[1].space = None;
        assert!(!same_layout(&reopened, &moved));
        let mut ungrouped = reopened.clone();
        ungrouped.tabs[1].group = None;
        assert!(!same_layout(&reopened, &ungrouped));
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().to_owned(),
        };
        lib.save(&p)?;
        let mut lib = Library::load(&p)?;
        assert_eq!(lib.auto_session, Some(1));
        lib.rollback(1)?;
        assert_eq!(lib.sessions[0].session, old);
        assert_eq!(lib.auto_session, None);
        assert!(lib.sessions[0].favorite);
        lib.rollback(1)?;
        assert_eq!(lib.sessions[0].session.tabs[0].url, "https://new.test/");
        lib.set_auto(1, true)?;
        lib.remove(1)?;
        assert_eq!(lib.auto_session, None);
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
        let favorites = reopened.favorites();
        assert_eq!(favorites.len(), 1);
        let card = &favorites[0];
        assert_eq!(
            (card.name.as_str(), card.windows, card.tabs, card.favorite),
            ("Работа", 2, 4, true)
        );
        assert!(!serde_json::to_string(card)?.contains(".test"));
        assert_eq!(reopened.collections[0].links[0].id, 3);
        reopened.begin(3)?;
        reopened.favorite(1, false)?;
        assert!(reopened.favorites().is_empty());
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
