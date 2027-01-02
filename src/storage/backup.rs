//! Переносимые данные — отдельный формат с явным списком полей. Никогда не
//! копируем папку профиля, системные пути, окружение сайтов и сетевые настройки.
use std::{io::Write, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{
    Paths,
    bookmarks::{Bookmark, Bookmarks},
    import::axiom::allowed,
    now_secs,
    profiles::read_checked,
    session::Session,
    tab_library::{Error, Library, eligible, name_ok, valid_session},
};
use crate::{settings::Settings, tabs::omnibox::Engine};

const MAX_SIZE: u64 = 32 << 20;
const FORMAT: &str = "silqo-backup";

#[derive(Debug, Copy, Clone, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Parts {
    pub bookmarks: bool,
    pub collections: bool,
    pub sessions: bool,
    pub settings: bool,
}

impl Parts {
    pub fn any(self) -> bool {
        self.bookmarks || self.collections || self.sessions || self.settings
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backup {
    format: String,
    version: u16,
    created: u64,
    bookmarks: Option<Vec<Bookmark>>,
    collections: Option<Vec<Sites>>,
    sessions: Option<Vec<Saved>>,
    settings: Option<Preferences>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sites {
    name: String,
    links: Vec<Site>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Site {
    title: String,
    url: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    name: String,
    created: u64,
    favorite: bool,
    session: Session,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    appearance: Map<String, Value>,
    engine: Option<Engine>,
    restore_tabs: bool,
    start_maximized: bool,
    newtab_single: bool,
    sleep_minutes: u32,
    live_tabs: u32,
}

impl Preferences {
    fn from_settings(s: &Settings) -> Self {
        Self {
            appearance: s
                .appearance
                .iter()
                .filter(|(k, v)| allowed(k, v))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            engine: (s.search_engine != Engine::Custom).then_some(s.search_engine),
            restore_tabs: s.restore_tabs,
            start_maximized: s.start_maximized,
            newtab_single: s.newtab_single,
            sleep_minutes: s.sleep_minutes,
            live_tabs: s.live_tabs,
        }
    }

    fn apply(&self, s: &mut Settings) {
        s.appearance.extend(self.appearance.clone());
        if let Some(engine) = self.engine {
            s.search_engine = engine;
        }
        s.restore_tabs = self.restore_tabs;
        s.start_maximized = self.start_maximized;
        s.newtab_single = self.newtab_single;
        s.sleep_minutes = self.sleep_minutes;
        s.live_tabs = self.live_tabs;
    }
}

#[derive(Debug, Default, Serialize, PartialEq, Eq, Clone, Copy)]
pub struct Counts {
    pub bookmarks: usize,
    pub collections: usize,
    pub links: usize,
    pub sessions: usize,
    pub settings: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Preview {
    pub created: u64,
    pub total: Counts,
    pub added: Counts,
}

pub struct Plan {
    pub preview: Preview,
    pub library: Library,
    pub bookmarks: Bookmarks,
    pub settings: Settings,
}

fn acceptable(s: &Session) -> bool {
    valid_session(s)
        && s.tabs.iter().all(|t| {
            t.title.len() <= 4096
                && t.volume <= 100
                && t.split
                    .is_none_or(|v| v.is_finite() && (0.0..1.0).contains(&v))
        })
        && s.windows.iter().all(|w| {
            w.spaces
                .iter()
                .all(|p| p.name.len() <= 1024 && p.icon.len() <= 256 && p.color.len() <= 64)
        })
        && s.groups
            .iter()
            .all(|g| g.name.len() <= 1024 && g.color.len() <= 64)
}

fn transferable(b: &Bookmark) -> bool {
    eligible(&b.url)
        && b.title.len() <= 8192
        && b.folder.len() <= 4096
        && b.folder.split(" / ").count() <= 256
}

impl Backup {
    /// В корзину записываем только удаляемый набор или одну ссылку.
    pub(super) fn removed(lib: &Library, id: u64) -> Result<(Self, &'static str, String), Error> {
        let mut data = Self {
            format: FORMAT.into(),
            version: 1,
            created: now_secs(),
            bookmarks: None,
            collections: None,
            sessions: None,
            settings: None,
        };
        if let Some(s) = lib.sessions.iter().find(|s| s.id == id) {
            data.sessions = Some(vec![Saved {
                name: s.name.clone(),
                created: s.created,
                favorite: s.favorite,
                session: s.session.clone(),
            }]);
            return Ok((data, "session", s.name.clone()));
        }
        let c = lib
            .collections
            .iter()
            .find(|c| c.id == id || c.links.iter().any(|l| l.id == id))
            .ok_or(Error::Changed)?;
        let links = c
            .links
            .iter()
            .filter(|l| c.id == id || l.id == id)
            .map(|l| Site {
                title: l.title.clone(),
                url: l.url.clone(),
            })
            .collect();
        data.collections = Some(vec![Sites {
            name: c.name.clone(),
            links,
        }]);
        if c.id == id {
            return Ok((data, "collection", c.name.clone()));
        }
        let link = c.links.iter().find(|l| l.id == id).ok_or(Error::Changed)?;
        Ok((
            data,
            "link",
            if link.title.is_empty() {
                link.url.clone()
            } else {
                link.title.clone()
            },
        ))
    }

    pub fn collect(
        parts: Parts,
        lib: &Library,
        bookmarks: &Bookmarks,
        settings: &Settings,
    ) -> Self {
        Self {
            format: FORMAT.into(),
            version: 1,
            created: now_secs(),
            bookmarks: parts.bookmarks.then(|| {
                bookmarks
                    .items()
                    .iter()
                    .filter(|b| transferable(b))
                    .cloned()
                    .collect()
            }),
            collections: parts.collections.then(|| {
                lib.collections
                    .iter()
                    .map(|c| Sites {
                        name: c.name.clone(),
                        links: c
                            .links
                            .iter()
                            .map(|l| Site {
                                title: l.title.clone(),
                                url: l.url.clone(),
                            })
                            .collect(),
                    })
                    .collect()
            }),
            sessions: parts.sessions.then(|| {
                lib.sessions
                    .iter()
                    .map(|s| Saved {
                        name: s.name.clone(),
                        created: s.created,
                        favorite: s.favorite,
                        session: s.session.clone(),
                    })
                    .collect()
            }),
            settings: parts.settings.then(|| Preferences::from_settings(settings)),
        }
    }

    /// Обмен использует только явно сохранённые наборы. Параметры, откат,
    /// автоматически обновляемую сессию и историю окон не отправляем.
    pub(super) fn exchange(
        lib: &Library,
        marks: &Bookmarks,
        settings: &Settings,
        mut parts: Parts,
    ) -> Self {
        parts.settings = false;
        let mut data = Self::collect(parts, lib, marks, settings);
        // Пустые списки сохраняют совместимость со старыми клиентами.
        data.restrict(parts);
        data.created = 0;
        if let Some(id) = lib.auto_session
            && let Some(i) = lib.sessions.iter().position(|s| s.id == id)
            && let Some(rows) = data.sessions.as_mut()
        {
            rows.remove(i);
        }
        data
    }

    pub(super) const EXCHANGE: Parts = Parts {
        bookmarks: true,
        collections: true,
        sessions: true,
        settings: false,
    };

    /// Сохраняем пустые массивы для совместимости со снимками Preview 15.
    pub(super) fn restrict(&mut self, parts: Parts) {
        if !parts.bookmarks {
            self.bookmarks = Some(Vec::new());
        }
        if !parts.collections {
            self.collections = Some(Vec::new());
        }
        if !parts.sessions {
            self.sessions = Some(Vec::new());
        }
    }

    pub(super) fn valid_exchange(&self) -> bool {
        self.parts() == Self::EXCHANGE && self.valid()
    }

    pub(super) fn valid(&self) -> bool {
        self.format == FORMAT
            && self.version == 1
            && (self.bookmarks.is_some()
                || self.collections.is_some()
                || self.sessions.is_some()
                || self.settings.is_some())
            && self
                .bookmarks
                .as_ref()
                .is_none_or(|b| b.len() <= 100_000 && b.iter().all(transferable))
            && self.sessions.as_ref().is_none_or(|s| {
                s.len() <= 200 && s.iter().all(|v| name_ok(&v.name) && acceptable(&v.session))
            })
            && self.collections.as_ref().is_none_or(|c| {
                c.len() <= 200
                    && c.iter().map(|v| v.links.len()).sum::<usize>() <= 2000
                    && c.iter().all(|v| {
                        name_ok(&v.name)
                            && v.links
                                .iter()
                                .all(|l| l.title.len() <= 4096 && eligible(&l.url))
                    })
            })
            && self.settings.as_ref().is_none_or(|s| {
                s.engine != Some(Engine::Custom)
                    && s.sleep_minutes <= 1440
                    && s.live_tabs <= 30
                    && s.appearance.iter().all(|(k, v)| allowed(k, v))
            })
    }

    pub fn read(path: &Path) -> Result<Self, Error> {
        read_checked::<Self>(path, MAX_SIZE)
            .map_err(|_| Error::Backup)?
            .filter(Self::valid)
            .ok_or(Error::Backup)
    }

    pub fn export(&self, path: &Path) -> Result<(), Error> {
        if !self.valid() {
            return Err(Error::Backup);
        }
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Backup)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err(Error::Limit);
        }
        let dir = path.parent().ok_or(Error::SaveCopy)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| Error::SaveCopy)?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| Error::SaveCopy)?;
        temp.persist_noclobber(path).map_err(|_| Error::SaveCopy)?;
        Ok(())
    }

    pub fn counts(&self) -> Counts {
        Counts {
            bookmarks: self.bookmarks.as_ref().map_or(0, Vec::len),
            collections: self.collections.as_ref().map_or(0, Vec::len),
            links: self
                .collections
                .iter()
                .flatten()
                .map(|v| v.links.len())
                .sum(),
            sessions: self.sessions.as_ref().map_or(0, Vec::len),
            settings: self.settings.is_some(),
        }
    }

    pub fn parts(&self) -> Parts {
        Parts {
            bookmarks: self.bookmarks.is_some(),
            collections: self.collections.is_some(),
            sessions: self.sessions.is_some(),
            settings: self.settings.is_some(),
        }
    }

    /// Предпросмотр и применение используют один алгоритм. Идентификаторы
    /// источника не пересекаются с местными, автообновление не включается.
    pub fn plan(
        &self,
        parts: Parts,
        mut library: Library,
        bookmarks: &Bookmarks,
        settings: &Settings,
    ) -> Result<Plan, Error> {
        let mut added = Counts::default();
        let mut marks = bookmarks.clone();
        let mut prefs = settings.clone();
        if parts.bookmarks
            && let Some(entries) = &self.bookmarks
        {
            added.bookmarks = marks.merge(entries.clone());
        }
        if parts.settings
            && let Some(values) = &self.settings
        {
            values.apply(&mut prefs);
            added.settings = prefs != *settings;
        }
        if parts.collections
            && let Some(sets) = &self.collections
        {
            for c in sets.iter().rev() {
                let key = c.name.to_lowercase();
                let id = if let Some(existing) = library
                    .collections
                    .iter()
                    .find(|item| item.name.to_lowercase() == key)
                {
                    existing.id
                } else {
                    library.begin(library.revision)?;
                    library.create_collection(&c.name)?;
                    added.collections += 1;
                    library.revision
                };
                for link in &c.links {
                    if library.collections.iter().any(|entry| {
                        entry.id == id && entry.links.iter().any(|l| l.url == link.url)
                    }) {
                        continue;
                    }
                    library.begin(library.revision)?;
                    library.add_site(id, &link.title, &link.url)?;
                    added.links += 1;
                }
            }
        }
        if parts.sessions
            && let Some(rows) = &self.sessions
        {
            for s in rows.iter().rev() {
                let normalized = super::tab_library::snapshot(s.session.clone())?;
                if library
                    .sessions
                    .iter()
                    .any(|e| super::tab_library::same_layout(&e.session, &normalized))
                {
                    continue;
                }
                let mut name = s.name.clone();
                let mut n = 1;
                while library
                    .sessions
                    .iter()
                    .any(|e| e.name.to_lowercase() == name.to_lowercase())
                {
                    n += 1;
                    let suffix = format!(" ({n})");
                    name = s.name.chars().take(64 - suffix.len()).collect::<String>() + &suffix;
                }
                library.begin(library.revision)?;
                library.save_session(&name, s.favorite, normalized)?;
                library.sessions[0].created = s.created;
                added.sessions += 1;
            }
        }
        Ok(Plan {
            preview: Preview {
                created: self.created,
                total: self.counts(),
                added,
            },
            library,
            bookmarks: marks,
            settings: prefs,
        })
    }
}

impl Plan {
    pub fn save(
        self,
        paths: &Paths,
        bookmarks: &mut Bookmarks,
        settings: &mut Settings,
    ) -> Result<Counts, Error> {
        let added = self.preview.added;
        let library_changed = added.collections + added.links + added.sessions > 0;
        // Проверяем размеры до первой записи. Каждый раздел пишется атомарно;
        // при сбое повторный импорт безопасен и не добавит копии уже записанного.
        if library_changed {
            self.library.encoded()?;
        }
        if added.bookmarks > 0
            && serde_json::to_vec_pretty(self.bookmarks.items())
                .map_err(|_| Error::Storage)?
                .len() as u64
                > super::MAX_JSON
        {
            return Err(Error::Limit);
        }
        if library_changed {
            self.library.save(paths)?;
        }
        if added.bookmarks > 0 {
            self.bookmarks.save(paths).map_err(|_| Error::Partial)?;
            *bookmarks = self.bookmarks;
        }
        if added.settings {
            self.settings.save(paths).map_err(|_| Error::Partial)?;
            *settings = self.settings;
        }
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    const ALL: Parts = Parts {
        bookmarks: true,
        collections: true,
        sessions: true,
        settings: true,
    };

    fn sample() -> anyhow::Result<Backup> {
        let mut settings: Settings = serde_json::from_value(json!({
            "proxy_custom":"secret-proxy","search_custom":"secret-search","search_engine":"custom",
            "download_dir":"secret-path","sleep_minutes":17
        }))?;
        settings.appearance.insert("mode".into(), json!("dark"));
        settings
            .appearance
            .insert("userCss".into(), json!("secret-css"));
        let mut marks = Bookmarks::default();
        for address in [
            "https://a.example/",
            "file:///secret-file",
            "https://name:secret-pw@b.example/",
        ] {
            marks.toggle(address, "Title");
        }
        let mut lib = Library::default();
        lib.begin(0)?;
        lib.create_collection("One")?;
        lib.begin(1)?;
        lib.add_site(1, "B", "https://b.example/")?;
        lib.begin(2)?;
        lib.save_session(
            "Work",
            true,
            serde_json::from_value(
                json!({"active":0,"tabs":[{"title":"Test","url":"https://c.example/"}]}),
            )?,
        )?;
        lib.set_auto(3, true)?;
        Ok(Backup::collect(ALL, &lib, &marks, &settings))
    }

    #[test]
    fn backup_roundtrip_is_explicit_and_never_overwrites_a_file() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("test.json");
        let copy = sample()?;
        copy.export(&path)?;
        let json = fs::read_to_string(&path)?;
        assert!(
            !json.contains("secret-")
                && !json.contains("auto_session")
                && !json.contains("password")
        );
        assert!(matches!(copy.export(&path), Err(Error::SaveCopy)));
        assert_eq!(json, fs::read_to_string(&path)?);
        let reopened = Backup::read(&path)?;
        assert_eq!(
            reopened.counts(),
            Counts {
                bookmarks: 1,
                collections: 1,
                sessions: 1,
                links: 1,
                settings: true
            }
        );
        Ok(())
    }

    #[test]
    fn preview_merge_and_repeat_import_are_idempotent() -> anyhow::Result<()> {
        let src = sample()?;
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().to_owned(),
        };
        let mut marks = Bookmarks::default();
        let mut prefs: Settings =
            serde_json::from_value(json!({"proxy_custom":"keep","search_engine":"bing"}))?;
        let mut lib = Library::default();
        lib.begin(0)?;
        lib.create_collection("ONE")?;
        lib.begin(1)?;
        lib.save_session(
            "Work",
            false,
            serde_json::from_value(
                json!({"active":0,"tabs":[{"title":"First","url":"https://existing.example/"}]}),
            )?,
        )?;
        let plan = src.plan(ALL, lib, &marks, &prefs)?;
        assert_eq!(
            plan.preview.added,
            Counts {
                bookmarks: 1,
                collections: 0,
                sessions: 1,
                links: 1,
                settings: true
            }
        );
        assert_eq!(fs::read_dir(d.path())?.count(), 0);
        plan.save(&paths, &mut marks, &mut prefs)?;
        let lib = Library::load(&paths)?;
        assert_eq!(lib.sessions[0].name, "Work (2)");
        assert!(lib.sessions[0].favorite && lib.auto_session.is_none());
        assert_eq!(prefs.proxy_custom, "keep");
        assert_eq!(prefs.search_engine, Engine::Bing);
        assert_eq!(prefs.sleep_minutes, 17);
        assert_eq!(prefs.appearance.get("mode"), Some(&json!("dark")));
        let again = src.plan(ALL, lib, &marks, &prefs)?;
        assert_eq!(again.preview.added, Counts::default());
        let marks_only = src.plan(
            Parts {
                bookmarks: true,
                ..Parts::default()
            },
            Library::default(),
            &Bookmarks::default(),
            &Settings::default(),
        )?;
        assert_eq!(
            marks_only.preview.added,
            Counts {
                bookmarks: 1,
                ..Counts::default()
            }
        );
        Ok(())
    }

    #[test]
    fn malformed_backups_reject_unsafe_addresses_settings_and_counts() -> anyhow::Result<()> {
        let file = serde_json::to_value(sample()?)?;
        let d = tempfile::tempdir()?;
        let p = d.path().join("bad.json");
        for (ptr, value) in [
            ("/version", json!(2)),
            ("/format", json!("unknown")),
            ("/bookmarks/0/url", json!("https://name:pass@example.org/")),
            ("/collections/0/links/0/url", json!("file:///private")),
            (
                "/sessions/0/session/tabs/0/url",
                json!("javascript:void(0)"),
            ),
            ("/sessions/0/session/windows/0/tabs", json!(u64::MAX)),
            ("/settings/appearance", json!({"customCss":"unsafe"})),
            ("/settings/engine", json!("custom")),
        ] {
            let mut bad = file.clone();
            *bad.pointer_mut(ptr).ok_or(Error::Changed)? = value;
            fs::write(&p, serde_json::to_vec(&bad)?)?;
            assert!(matches!(Backup::read(&p), Err(Error::Backup)), "{ptr}");
        }
        Ok(())
    }
}
