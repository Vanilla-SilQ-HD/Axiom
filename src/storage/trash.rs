//! Локальная корзина профиля. Сначала сохраняем объект, затем меняем
//! источник. Повтор восстановления безопасен, действующие записи не заменяются.
use super::{
    Paths,
    backup::Backup,
    bookmarks::{Bookmark, Bookmarks},
    notebook::{Entry, Flag, Notebook, random_id},
    now_secs,
    profiles::read_checked,
    tab_library::{Error, Library},
    write_json_compact,
};
use crate::settings::Settings;
use serde::{Deserialize, Serialize};

const LIMIT: u64 = 24 << 20;
const FILE: &str = "recycle.json";
type Result<T> = std::result::Result<T, Error>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Value {
    Bookmark(Bookmark),
    Entry(Entry),
    Library(Backup),
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Row {
    id: String,
    name: String,
    kind: String,
    time: u64,
}
#[derive(Serialize, Deserialize)]
struct Item {
    row: Row,
    value: Value,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Trash(Vec<Item>);

impl Trash {
    pub fn load(paths: &Paths) -> Result<Self> {
        let trash = read_checked::<Self>(&paths.root.join(FILE), LIMIT)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        if trash.0.len() > 500 {
            return Err(Error::Limit);
        }
        Ok(trash)
    }

    pub fn rows(self) -> Vec<Row> {
        self.0.into_iter().map(|item| item.row).collect()
    }

    fn save(self, paths: &Paths) -> Result<()> {
        if self.0.len() > 500
            || serde_json::to_vec(&self).map_err(|_| Error::Storage)?.len() as u64 > LIMIT
        {
            return Err(Error::Limit);
        }
        write_json_compact(&paths.root.join(FILE), &self).map_err(|_| Error::Storage)
    }

    fn keep(paths: &Paths, kind: &str, name: &str, value: Value) -> Result<()> {
        let mut trash = Self::load(paths)?;
        let row = Row {
            id: random_id().map_err(|_| Error::Storage)?,
            kind: kind.into(),
            name: name.chars().take(240).collect(),
            time: now_secs(),
        };
        trash.0.insert(0, Item { row, value });
        trash.save(paths)
    }

    pub fn bookmark(paths: &Paths, item: &Bookmark) -> Result<()> {
        Self::keep(
            paths,
            "bookmark",
            if item.title.is_empty() {
                &item.url
            } else {
                &item.title
            },
            Value::Bookmark(item.clone()),
        )
    }
    pub fn library(paths: &Paths, lib: &Library, id: u64) -> Result<()> {
        let (data, kind, title) = Backup::removed(lib, id)?;
        if !data.valid() {
            return Err(Error::Storage);
        }
        Self::keep(paths, kind, &title, Value::Library(data))
    }
    pub fn entry(paths: &Paths, id: &str, version: &str) -> Result<()> {
        let mut book = Notebook::load(paths).map_err(|_| Error::Storage)?;
        let pos = book
            .entries
            .iter()
            .position(|v| v.id == id && v.version == version && v.archived)
            .ok_or(Error::Changed)?;
        let row = book.entries.remove(pos);
        let kind = if row.body.is_some() {
            "note"
        } else {
            "reading"
        };
        let name = if row.title.is_empty() {
            row.body
                .as_deref()
                .or(row.url.as_deref())
                .unwrap_or_default()
        } else {
            &row.title
        };
        Self::keep(paths, kind, name, Value::Entry(row.clone()))?;
        book.save(paths).map_err(|_| Error::Storage)
    }
    pub fn discard(mut self, paths: &Paths, id: &str) -> Result<()> {
        let pos = self
            .0
            .iter()
            .position(|item| item.row.id == id)
            .ok_or(Error::Changed)?;
        self.0.remove(pos);
        self.save(paths)
    }
    pub fn restore(
        mut self,
        paths: &Paths,
        id: &str,
        marks: &mut Bookmarks,
        settings: &mut Settings,
    ) -> Result<()> {
        let pos = self
            .0
            .iter()
            .position(|item| item.row.id == id)
            .ok_or(Error::Changed)?;
        let item = self.0.remove(pos);
        match item.value {
            Value::Bookmark(b) => {
                if marks.items().iter().any(|current| {
                    current.url == b.url && (current.title != b.title || current.folder != b.folder)
                }) {
                    return Err(Error::Exists);
                }
                let mut next = marks.clone();
                if next.merge(vec![b]) > 0 {
                    if serde_json::to_vec_pretty(next.items())
                        .map_err(|_| Error::Storage)?
                        .len() as u64
                        > super::MAX_JSON
                    {
                        return Err(Error::Limit);
                    }
                    next.save(paths).map_err(|_| Error::Storage)?;
                    *marks = next;
                }
            }
            Value::Entry(e) => {
                let mut book = Notebook::load(paths).map_err(|_| Error::Storage)?;
                if book
                    .entries
                    .iter()
                    .any(|row| row.id == e.id && row.version != e.version)
                {
                    return Err(Error::Exists);
                }
                let changed = book.merge(vec![e.clone()]).map_err(|_| Error::Storage)? > 0;
                if e.archived {
                    book.flag(&e.id, &e.version, Flag::Archived, false)
                        .map_err(|_| Error::Storage)?;
                }
                if changed || e.archived {
                    book.save(paths).map_err(|_| Error::Storage)?;
                }
            }
            Value::Library(data) => {
                if !data.valid() || data.parts().settings || data.parts().bookmarks {
                    return Err(Error::Storage);
                }
                let plan = data.plan(data.parts(), Library::load(paths)?, marks, settings)?;
                plan.save(paths, marks, settings)?;
            }
        }
        self.save(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_keeps_a_conflicting_bookmark_in_trash() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().into(),
        };
        let mut marks = Bookmarks::default();
        marks.toggle("https://docs.example/", "First title");
        Trash::bookmark(&p, &marks.items()[0])?;
        marks.remove("https://docs.example/");
        marks.toggle("https://docs.example/", "Current title");
        let id = &Trash::load(&p)?.rows()[0].id;
        assert_eq!(
            Trash::load(&p)?.restore(&p, id, &mut marks, &mut Settings::default()),
            Err(Error::Exists)
        );
        assert_eq!(marks.items()[0].title, "Current title");
        assert_eq!(&Trash::load(&p)?.rows()[0].id, id);
        Ok(())
    }

    #[test]
    fn protected_restore_keeps_both_local_and_recovered_sites() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().into(),
        };
        let mut lib = Library::default();
        lib.begin(0)?;
        lib.create_collection("Docs")?;
        lib.begin(1)?;
        lib.add_site(1, "A", "https://a.example/")?;
        Trash::library(&p, &lib, 1)?;
        lib.remove(1)?;
        lib.begin(2)?;
        lib.create_collection("Docs")?;
        lib.begin(3)?;
        lib.add_site(3, "B", "https://b.example/")?;
        lib.save(&p)?;
        let mut marks = Bookmarks::default();
        marks.toggle("https://a.example/", "A");
        Trash::bookmark(&p, &marks.items()[0])?;
        marks.remove("https://a.example/");
        let mut book = Notebook::default();
        let entry = book.note("", "", "Title".into(), "Example".into(), None)?;
        book.save(&p)?;
        assert_eq!(
            Trash::entry(&p, &entry.id, "wrong version"),
            Err(Error::Changed)
        );
        assert_eq!(
            Trash::entry(&p, &entry.id, &entry.version),
            Err(Error::Changed)
        );
        let entry = book.flag(&entry.id, &entry.version, Flag::Archived, true)?;
        book.save(&p)?;
        Trash::entry(&p, &entry.id, &entry.version)?;
        assert!(Notebook::load(&p)?.entries.is_empty());
        let mut settings = Settings::default();
        for row in Trash::load(&p)?.rows() {
            Trash::load(&p)?.restore(&p, &row.id, &mut marks, &mut settings)?;
            assert_eq!(
                Trash::load(&p)?.restore(&p, &row.id, &mut marks, &mut settings),
                Err(Error::Changed)
            );
        }
        assert!(marks.contains("https://a.example/"));
        assert_eq!(Library::load(&p)?.collections[0].links.len(), 2);
        let restored = Notebook::load(&p)?;
        assert_eq!(restored.entries[0].title, "Title");
        assert!(!restored.entries[0].archived);
        assert_ne!(restored.entries[0].version, entry.version);
        assert!(Trash::load(&p)?.rows().is_empty());
        Ok(())
    }
}
