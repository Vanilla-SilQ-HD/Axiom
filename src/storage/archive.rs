//! Зашифрованный перенос данных одного обычного профиля. Архив содержит
//! типизированные записи, а не дерево файлов или команды для распаковки.
pub(super) mod personal;

use super::{
    Paths,
    backup::{Backup, Parts},
    bookmarks::Bookmarks,
    history::{self, History},
    notebook::{Entry, Notebook},
    now_secs,
    offline::{self, Article},
    passwords::{ArchiveEnvelope, Secret},
    pinned::{self, Pin, Pinned},
    profiles::read_checked,
    projects::Board,
    study::Study,
    tab_library::{Error, Library, eligible},
};
use crate::settings::Settings;
use personal::Personal;
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};
use zeroize::Zeroizing;
const MAX: u64 = 48 << 20;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub bookmarks: bool,
    pub collections: bool,
    pub sessions: bool,
    pub settings: bool,
    pub notes: bool,
    pub reading: bool,
    pub history: bool,
    pub pins: bool,
    #[serde(default)]
    pub projects: bool,
    #[serde(default)]
    pub offline: bool,
    #[serde(default)]
    pub study: bool,
}
impl Selection {
    fn parts(self) -> Parts {
        Parts {
            bookmarks: self.bookmarks,
            collections: self.collections,
            sessions: self.sessions,
            settings: self.settings,
        }
    }
    pub fn any(self) -> bool {
        self.parts().any()
            || self.notes
            || self.reading
            || self.history
            || self.pins
            || self.projects
            || self.offline
            || self.study
    }
}

#[derive(Debug, Serialize, Default, PartialEq, Eq)]
pub struct Summary {
    pub bookmarks: usize,
    pub collections: usize,
    pub links: usize,
    pub sessions: usize,
    pub settings: usize,
    pub notes: usize,
    pub reading: usize,
    pub history: usize,
    pub pins: usize,
    pub projects: usize,
    pub offline: usize,
    pub study: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    created: u64,
    data: Option<Backup>,
    personal: Option<Personal>,
    entries: Vec<Entry>,
    visits: Vec<history::Entry>,
    pins: Vec<Pin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    projects: Option<Board>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    offline: Vec<Article>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    study: Option<Study>,
}
impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Archive([private])")
    }
}

#[derive(Debug)]
pub enum Finished {
    Written(Summary),
    Opened(Box<Archive>),
}

pub struct Profile<'a> {
    pub paths: &'a Paths,
    pub bookmarks: &'a mut Bookmarks,
    pub settings: &'a mut Settings,
    pub history: &'a mut History,
    pub pins: &'a mut Pinned,
}

impl Archive {
    pub fn collect(p: Profile<'_>, s: Selection) -> Result<Self> {
        if !s.any() {
            return Err(Error::Empty);
        }
        let data = if s.parts().any() {
            Some(Backup::collect(
                s.parts(),
                &Library::load(p.paths)?,
                p.bookmarks,
                p.settings,
            ))
        } else {
            None
        };
        let entries = if s.notes || s.reading {
            Notebook::load(p.paths)
                .map_err(|_| Error::Storage)?
                .entries
                .into_iter()
                .filter(|e| if e.body.is_some() { s.notes } else { s.reading })
                .collect()
        } else {
            Vec::new()
        };
        let visits = if s.history {
            p.history.for_archive()
        } else {
            Vec::new()
        };
        let pins = if s.pins {
            p.pins.pins().to_vec()
        } else {
            Vec::new()
        };
        Ok(Self {
            created: now_secs(),
            data,
            personal: s.settings.then(|| Personal::collect(p.settings)),
            entries,
            visits,
            pins,
            projects: if s.projects {
                Some(Board::load(p.paths)?.for_archive())
            } else {
                None
            },
            offline: if s.offline {
                offline::load(p.paths)?
            } else {
                vec![]
            },
            study: if s.study {
                Some(Study::load(p.paths)?)
            } else {
                None
            },
        })
    }

    fn valid(&self) -> bool {
        self.data.as_ref().is_none_or(Backup::valid)
            && self.personal.as_ref().is_none_or(|prefs| {
                self.data.as_ref().is_some_and(|b| b.parts().settings) && prefs.valid()
            })
            && self.projects.as_ref().is_none_or(Board::valid)
            && self.study.as_ref().is_none_or(Study::valid)
            && offline::valid(&self.offline)
            && Notebook::valid(&self.entries)
            && self.visits.len() <= history::MAX_ENTRIES
            && self
                .visits
                .iter()
                .all(|v| eligible(&v.url) && v.title.len() <= 8192 && v.last <= 253_402_300_799)
            && self.pins.len() <= pinned::TILES
            && self.pins.iter().all(|p| {
                pinned::normalize(&p.url).as_deref() == Some(&p.url)
                    && p.title.chars().count() <= 80
            })
    }

    pub fn summary(&self) -> Summary {
        let c = self.data.as_ref().map(Backup::counts).unwrap_or_default();
        let notes = self.entries.iter().filter(|e| e.body.is_some()).count();
        Summary {
            bookmarks: c.bookmarks,
            collections: c.collections,
            links: c.links,
            sessions: c.sessions,
            settings: c.settings.into(),
            notes,
            reading: self.entries.len() - notes,
            history: self.visits.len(),
            pins: self.pins.len(),
            projects: self.projects.as_ref().map_or(0, |b| {
                b.projects.len() + b.rules.len() + b.timeline.len() + usize::from(b.by_site)
            }),
            offline: self.offline.len(),
            study: self.study.as_ref().map_or(0, Study::count),
        }
    }

    pub fn save(self, path: &Path, secret: Secret) -> Result<Summary> {
        if !self.valid()
            || secret.expose().trim().chars().count() < 12
            || secret.expose().len() > 1024
        {
            return Err(Error::Backup);
        }
        let counts = self.summary();
        if counts == Summary::default() {
            return Err(Error::Empty);
        }
        let data = Zeroizing::new(serde_json::to_vec(&self).map_err(|_| Error::Backup)?);
        if data.len() as u64 > MAX {
            return Err(Error::Limit);
        }
        let envelope = ArchiveEnvelope::encrypt(&secret, &data).map_err(|_| Error::Backup)?;
        let dir = path.parent().ok_or(Error::SaveCopy)?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| Error::SaveCopy)?;
        serde_json::to_writer(&mut file, &envelope).map_err(|_| Error::SaveCopy)?;
        file.flush()
            .and_then(|_| file.as_file().sync_all())
            .map_err(|_| Error::SaveCopy)?;
        file.persist_noclobber(path).map_err(|_| Error::SaveCopy)?;
        Ok(counts)
    }

    pub fn open(path: &Path, secret: Secret) -> Result<Self> {
        if secret.expose().len() > 1024 {
            return Err(Error::Backup);
        }
        let envelope = read_checked::<ArchiveEnvelope>(path, MAX * 2 + 1024)
            .map_err(|_| Error::Backup)?
            .ok_or(Error::Backup)?;
        let data = envelope.decrypt(&secret).map_err(|_| Error::Backup)?;
        let value: Self = serde_json::from_slice(&data).map_err(|_| Error::Backup)?;
        if !value.valid() {
            return Err(Error::Backup);
        }
        Ok(value)
    }

    pub fn import(self, p: Profile<'_>, s: Selection) -> Result<Summary> {
        if !s.any() || !self.valid() {
            return Err(Error::Backup);
        }
        let mut changed = Summary::default();
        let mut book = if s.notes || s.reading {
            Some(Notebook::load(p.paths).map_err(|_| Error::Storage)?)
        } else {
            None
        };
        if let Some(b) = &mut book {
            let (notes, reading) = self
                .entries
                .into_iter()
                .partition::<Vec<_>, _>(|e| e.body.is_some());
            if s.notes {
                changed.notes = b.merge(notes).map_err(|_| Error::Limit)?;
            }
            if s.reading {
                changed.reading = b.merge(reading).map_err(|_| Error::Limit)?;
            }
        }
        let mut visits = p.history.clone();
        if s.history {
            let (added, skipped) = visits.merge(self.visits);
            if skipped > 0
                || serde_json::to_vec(&visits.for_archive())
                    .map_err(|_| Error::Storage)?
                    .len() as u64
                    > super::MAX_JSON
            {
                return Err(Error::Limit);
            }
            changed.history = added;
        }
        let mut pins = p.pins.clone();
        if s.pins {
            let expected = self.pins.iter().filter(|v| !pins.contains(&v.url)).count();
            pins.merge_pins(self.pins);
            changed.pins = pins.pins().len() - p.pins.pins().len();
            if changed.pins != expected {
                return Err(Error::Limit);
            }
        }
        let mut projects = None;
        if s.projects
            && let Some(src) = self.projects
        {
            let mut board = Board::load(p.paths)?;
            changed.projects = board.import(src)?;
            if changed.projects != 0 {
                projects = Some(board);
            }
        }
        let mut articles = None;
        if s.offline && !self.offline.is_empty() {
            let mut data = offline::load(p.paths)?;
            changed.offline = offline::merge(&mut data, self.offline)?;
            if changed.offline != 0 {
                articles = Some(data);
            }
        }
        let mut study = None;
        if s.study
            && let Some(src) = self.study
        {
            let mut dst = Study::load(p.paths)?;
            changed.study = dst.merge(src)?;
            if changed.study != 0 {
                study = Some(dst);
            }
        }
        if let Some(data) = self.data.filter(|_| s.parts().any()) {
            let mut plan =
                data.plan(s.parts(), Library::load(p.paths)?, p.bookmarks, p.settings)?;
            if s.settings
                && let Some(prefs) = self.personal
            {
                prefs.apply(&mut plan.settings);
                plan.preview.added.settings = plan.settings != *p.settings;
            }
            let n = plan.save(p.paths, p.bookmarks, p.settings)?;
            changed.bookmarks = n.bookmarks;
            changed.sessions = n.sessions;
            changed.collections = n.collections;
            changed.links = n.links;
            changed.settings = n.settings.into();
        }
        if let Some(mut book) = book
            && changed.notes + changed.reading > 0
        {
            book.save(p.paths).map_err(|_| Error::Partial)?;
        }
        if changed.history > 0 {
            visits.save_all(p.paths).map_err(|_| Error::Partial)?;
            *p.history = visits;
        }
        if changed.pins > 0 {
            pins.save(p.paths).map_err(|_| Error::Partial)?;
            *p.pins = pins;
        }
        if let Some(mut board) = projects {
            board.save_import(p.paths).map_err(|_| Error::Partial)?;
        }
        if let Some(articles) = articles {
            offline::persist(p.paths, &articles).map_err(|_| Error::Partial)?;
        }
        if let Some(mut study) = study {
            study.save(p.paths).map_err(|_| Error::Partial)?;
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_selective_and_idempotent() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = Paths {
            root: dir.path().to_owned(),
        };
        let file = root.root.join("protected.json");
        let mut marks = Bookmarks::default();
        let mut settings = Settings::default();
        let mut history = History::default();
        let mut pins = Pinned::default();
        let s = Selection {
            bookmarks: true,
            collections: true,
            sessions: true,
            settings: true,
            notes: true,
            reading: true,
            history: true,
            pins: true,
            projects: true,
            offline: true,
            study: true,
        };
        let mut library = Library::default();
        library.begin(0)?;
        library.create_collection("Project")?;
        library.begin(1)?;
        library.add_site(1, "Secret link", "https://reference.test/")?;
        library.save(&root)?;
        settings.memory_saver = true;
        settings
            .appearance
            .insert("shortcuts".into(), "BFEYA".into());
        marks.toggle("https://example.test/", "Confidential title");
        history.record("https://foo.test/", "Private history");
        let mut book = Notebook::default();
        book.note("", "", "Tester".into(), "Not in clear".into(), None)?;
        book.save(&root)?;
        let mut board = Board::default();
        board.change(
            &root,
            0,
            super::super::projects::Edit::Create {
                name: "Private project".into(),
                icon: "".into(),
                color: "purple".into(),
            },
            None,
        )?;
        Article::from_page(
            "Title",
            "https://example.test/a",
            r#"{"blocks":[["p","Private article"]],"clipped":false}"#,
        )?
        .save(&root)?;
        let mut study = Study::default();
        study.add(
            "https://example.test/a",
            "Title",
            "Private quote",
            super::super::study::Color::Gold,
            "Comment",
        )?;
        study.save(&root)?;
        let pass = || Secret::from("a secret phrase for a real test");
        let archive = Archive::collect(
            Profile {
                paths: &root,
                bookmarks: &mut marks,
                settings: &mut settings,
                history: &mut history,
                pins: &mut pins,
            },
            s,
        )?;
        assert_eq!(archive.save(&file, pass())?.notes, 1);
        let text = std::fs::read_to_string(&file)?;
        for word in [
            "Confidential",
            "Secret link",
            "example.test",
            "Tester",
            "Not in clear",
            "Private history",
            "Private project",
            "Private quote",
            "Private article",
            pass().expose(),
        ] {
            assert!(!text.contains(word));
        }
        assert!(Archive::open(&file, Secret::from("a different password")).is_err());
        let target = Paths {
            root: dir.path().join("fresh"),
        };
        std::fs::create_dir(&target.root)?;
        let mut existing = Library::default();
        existing.begin(0)?;
        existing.create_collection("Project")?;
        existing.save(&target)?;
        let mut m = Bookmarks::default();
        let mut h = History::default();
        let mut settings = Settings::default();
        for n in [1, 0] {
            let a = Archive::open(&file, pass())?;
            let report = a.import(
                Profile {
                    paths: &target,
                    bookmarks: &mut m,
                    settings: &mut settings,
                    history: &mut h,
                    pins: &mut pins,
                },
                Selection {
                    history: false,
                    ..s
                },
            )?;
            assert_eq!(report.projects, n);
            assert_eq!(report.offline, n);
            assert_eq!(report.study, n);
            assert_eq!(Board::load(&target)?.projects[0].name, "Private project");
            assert_eq!(Study::load(&target)?.quotes[0].text, "Private quote");
            assert_eq!(offline::load(&target)?[0].search_text(), "Private article");
            assert_eq!(report.collections, 0);
            assert_eq!(report.settings, n);
            assert!(settings.memory_saver);
            assert_eq!(settings.appearance["shortcuts"], "BFEYA");
            assert_eq!(report.links, n);
            assert_eq!(report.notes, n);
            assert_eq!(report.bookmarks, n);
            assert_eq!(h.len(), 0);
            assert_eq!(m.items().len(), 1);
        }
        Ok(())
    }
}
