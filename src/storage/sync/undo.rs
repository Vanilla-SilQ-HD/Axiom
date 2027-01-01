//! До пяти локальных точек восстановления. Пишем отдельно от журнала,
//! только затронутые разделы. Настройки подключения и секреты сюда не попадают.
use super::{Bookmarks, Error, Library, Notebook, Paths, Result, Settings, digest, read_checked};
use crate::{
    storage::{
        archive::personal::portable,
        import::axiom::allowed,
        now_secs,
        offline::{self, Article},
        projects::Board,
        study::{Labels, Place, Quote, Study},
        write_limited,
    },
    system::power::Energy,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const FILE: &str = "sync-restore.json";
const MAX: u64 = 48 << 20;
const POINTS: usize = 5;

#[derive(Default, Debug, Serialize, PartialEq, Eq)]
pub struct Scope {
    pub bookmarks: bool,
    pub library: bool,
    pub notes: bool,
    pub projects: bool,
    pub reading: bool,
    pub materials: bool,
    pub appearance: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    memory_saver: bool,
    energy_saver: Energy,
    values: Map<String, Value>,
}
fn visible(k: &str, v: &Value) -> bool {
    portable(k, v) || allowed(k, v)
}
impl Look {
    fn collect(settings: &Settings) -> Self {
        Self {
            memory_saver: settings.memory_saver,
            energy_saver: settings.energy_saver,
            values: settings
                .appearance
                .iter()
                .filter(|(k, v)| visible(k, v))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }
    fn restore(self, settings: &Settings) -> Result<Settings> {
        if self.values.iter().any(|(k, v)| !visible(k, v)) {
            return Err(Error::Format);
        }
        let mut next = settings.clone();
        next.appearance.retain(|k, v| !visible(k, v));
        next.appearance.extend(self.values);
        next.energy_saver = self.energy_saver;
        next.memory_saver = self.memory_saver;
        Ok(next)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    marks: Option<(usize, String)>,
    library: Option<Library>,
    book: Option<Notebook>,
    board: Option<Board>,
    reading: Option<Reading>,
    // Не меняем представление старых точек, от него зависит проверка версии.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    materials: Option<(Vec<Quote>, Vec<Labels>)>,
    look: Option<Look>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    time: u64,
    expected: String,
    original: String,
    before: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    List(Vec<Record>),
    Legacy(Box<Record>),
}

#[derive(Serialize)]
pub struct Summary {
    time: u64,
    scope: Scope,
    token: String,
}
fn version<T: Serialize + ?Sized>(v: &T) -> Result<String> {
    Ok(digest(&serde_json::to_vec(v).map_err(|_| Error::Storage)?))
}

// Синхронизация может добавить одну редакцию статьи и изменить место
// чтения. Тексты статей, цитаты, комментарии и теги копировать незачем.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    ids: Vec<u64>,
    catalog: String,
    study: String,
    places: Vec<Place>,
}

struct ReadingPlan {
    study: Option<Study>,
    articles: Option<Vec<Article>>,
}

impl Reading {
    fn capture(paths: &Paths) -> Result<Self> {
        let study = Study::load(paths).map_err(|_| Error::Storage)?;
        let articles = offline::load(paths).map_err(|_| Error::Storage)?;
        Ok(Self {
            ids: articles.iter().map(|a| a.caption.saved).collect(),
            catalog: version(&articles)?,
            study: version(&study)?,
            places: study.places,
        })
    }

    fn plan(self, paths: &Paths, current: &Self) -> Result<ReadingPlan> {
        let articles = if self.catalog != current.catalog {
            let mut list = offline::load(paths).map_err(|_| Error::Storage)?;
            if self.ids.len() >= list.len() || version(&list)? != current.catalog {
                return Err(Error::Changed);
            }
            list.retain(|a| self.ids.contains(&a.caption.saved));
            if list.len() != self.ids.len() || version(&list)? != self.catalog {
                return Err(Error::Changed);
            }
            offline::encode(&list).map_err(|_| Error::Format)?;
            Some(list)
        } else {
            None
        };
        let study = if self.study != current.study {
            let mut study = Study::load(paths).map_err(|_| Error::Storage)?;
            if version(&study)? != current.study {
                return Err(Error::Changed);
            }
            study.places = self.places;
            study.revision += 1;
            study.encode().map_err(|_| Error::Format)?;
            study.revision -= 1;
            Some(study)
        } else {
            None
        };
        Ok(ReadingPlan { study, articles })
    }
}

impl State {
    pub fn capture(
        paths: &Paths,
        marks: &Bookmarks,
        settings: &Settings,
        scope: Scope,
    ) -> Result<Self> {
        Ok(Self {
            marks: if scope.bookmarks {
                Some((marks.items().len(), version(marks.items())?))
            } else {
                None
            },
            library: scope
                .library
                .then(|| Library::load(paths))
                .transpose()
                .map_err(|_| Error::Storage)?,
            book: scope
                .notes
                .then(|| Notebook::load(paths))
                .transpose()
                .map_err(|_| Error::Storage)?,
            board: scope
                .projects
                .then(|| Board::load(paths))
                .transpose()
                .map_err(|_| Error::Storage)?,
            reading: if scope.reading {
                Some(Reading::capture(paths)?)
            } else {
                None
            },
            materials: if scope.materials {
                let study = Study::load(paths).map_err(|_| Error::Storage)?;
                Some((study.quotes, study.tags))
            } else {
                None
            },
            look: scope.appearance.then(|| Look::collect(settings)),
        })
    }

    fn scope(&self) -> Scope {
        Scope {
            bookmarks: self.marks.is_some(),
            library: self.library.is_some(),
            notes: self.book.is_some(),
            projects: self.board.is_some(),
            reading: self.reading.is_some(),
            materials: self.materials.is_some(),
            appearance: self.look.is_some(),
        }
    }

    pub fn commit(self, paths: &Paths, marks: &Bookmarks, settings: &Settings) -> Result<()> {
        let scope = self.scope();
        if scope == Scope::default() {
            return Ok(());
        }
        let expected = version(&Self::capture(paths, marks, settings, scope)?)?;
        let original = version(&self)?;
        if expected == original {
            return Ok(());
        }
        let mut points = Record::load(paths)?;
        // Несколько последовательных обменов одного раздела можно откатить
        // за один раз. Через локальную правку такую цепочку не продолжаем.
        for point in &mut points {
            if point.expected == original && point.before.scope() == self.scope() {
                point.expected.clone_from(&expected);
            }
        }
        let data = Record {
            id: Some(super::random_id().map_err(|_| Error::Storage)?),
            time: now_secs(),
            expected,
            original,
            before: self,
        };
        points.insert(0, data);
        points.truncate(POINTS);
        Record::save(paths, points)
    }

    fn restore(
        mut self,
        paths: &Paths,
        marks: &mut Bookmarks,
        settings: &mut Settings,
        current: &Self,
    ) -> Result<()> {
        // Все проверки выполняются до первой записи. Номера ревизий продолжают расти,
        // чтобы команды старого окна не совпали с восстановленной версией.
        let prefix = if let Some((len, old)) = self.marks {
            let prefix = marks.prefix(len).ok_or(Error::Changed)?;
            if old != version(prefix.items())? {
                return Err(Error::Changed);
            }
            Some(prefix)
        } else {
            None
        };
        if let Some(lib) = &mut self.library {
            lib.revision = current.library.as_ref().ok_or(Error::Changed)?.revision + 1;
            lib.encoded().map_err(|_| Error::Format)?;
        }
        if let Some(book) = &mut self.book {
            book.encoded().map_err(|_| Error::Format)?;
        }
        if let Some(board) = &mut self.board {
            let now = current.board.as_ref().ok_or(Error::Changed)?;
            board.revision = now.revision + 1;
            board
                .auto
                .retain(|id| board.projects.iter().find(|p| &p.id == id) == now.get(id));
            if !board.valid() {
                return Err(Error::Format);
            }
        }
        let reading = self
            .reading
            .map(|old| old.plan(paths, current.reading.as_ref().ok_or(Error::Changed)?))
            .transpose()?;
        let materials = if let Some((quotes, tags)) = self.materials {
            if reading.is_some() {
                return Err(Error::Format);
            }
            let mut study = Study::load(paths).map_err(|_| Error::Storage)?;
            study.quotes = quotes;
            study.tags = tags;
            study.revision += 1;
            study.encode().map_err(|_| Error::Format)?;
            study.revision -= 1;
            Some(study)
        } else {
            None
        };
        let next = self.look.map(|look| look.restore(settings)).transpose()?;
        if let Some(lib) = self.library {
            lib.save(paths).map_err(|_| Error::Storage)?;
        }
        if let Some(mut book) = self.book {
            book.save(paths).map_err(|_| Error::Storage)?;
        }
        if let Some(prefix) = prefix {
            prefix.save(paths).map_err(|_| Error::Storage)?;
            *marks = prefix;
        }
        if let Some(mut board) = self.board {
            board.save_import(paths).map_err(|_| Error::Storage)?;
        }
        if let Some(reading) = reading {
            if let Some(articles) = reading.articles {
                offline::persist(paths, &articles).map_err(|_| Error::Storage)?;
            }
            if let Some(mut study) = reading.study {
                study.save(paths).map_err(|_| Error::Storage)?;
            }
        }
        if let Some(mut study) = materials {
            study.save(paths).map_err(|_| Error::Storage)?;
        }
        if let Some(next) = next {
            next.save(paths).map_err(|_| Error::Storage)?;
            *settings = next;
        }
        Ok(())
    }
}

impl Record {
    fn load(paths: &Paths) -> Result<Vec<Self>> {
        match read_checked::<Option<Stored>>(&paths.root.join(FILE), MAX)
            .map_err(|_| Error::Storage)?
            .flatten()
        {
            Some(Stored::List(points)) if points.len() <= POINTS => Ok(points),
            Some(Stored::List(_)) => Err(Error::Format),
            Some(Stored::Legacy(record)) => Ok(vec![*record]),
            None => Ok(vec![]),
        }
    }
    fn save(paths: &Paths, mut points: Vec<Record>) -> Result<()> {
        loop {
            let bytes = serde_json::to_vec(&points).map_err(|_| Error::Storage)?;
            if bytes.len() <= MAX as usize {
                return write_limited(&paths.root.join(FILE), &bytes, MAX)
                    .map_err(|_| Error::Storage);
            }
            if points.len() <= 1 {
                return Err(Error::Limit);
            }
            points.pop();
        }
    }
    fn token(&self) -> Result<String> {
        version(&(self.time, &self.original, &self.expected, &self.id))
    }
}
pub fn summaries(paths: &Paths) -> Result<Vec<Summary>> {
    Record::load(paths)?
        .into_iter()
        .map(|r| {
            Ok(Summary {
                time: r.time,
                scope: r.before.scope(),
                token: r.token()?,
            })
        })
        .collect()
}
pub fn restore(
    paths: &Paths,
    marks: &mut Bookmarks,
    settings: &mut Settings,
    token: &str,
) -> Result<Scope> {
    let mut points = Record::load(paths)?;
    let index = points
        .iter()
        .position(|p| p.token().is_ok_and(|t| t == token))
        .ok_or(Error::Changed)?;
    let record = points.remove(index);
    if version(&record.before)? != record.original {
        return Err(Error::Changed);
    }
    let scope = record.before.scope();
    let current = State::capture(paths, marks, settings, record.before.scope())?;
    if version(&current)? != record.expected {
        return Err(Error::Changed);
    }
    record.before.restore(paths, marks, settings, &current)?;
    // Новые ревизии восстановленных разделов сохраняют связь с более
    // ранними точками. Другие разделы и их проверки остаются независимыми.
    let mut restored = None;
    let mut keep = Vec::new();
    for (i, mut point) in points.into_iter().enumerate() {
        if point.expected == record.expected && point.before.scope() == scope {
            if i < index {
                continue;
            }
            if restored.is_none() {
                restored = Some(version(&State::capture(
                    paths,
                    marks,
                    settings,
                    point.before.scope(),
                )?)?);
            }
            if let Some(hash) = &restored {
                point.expected.clone_from(hash);
            }
        }
        keep.push(point);
    }
    Record::save(paths, keep)?;
    Ok(scope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn summary(paths: &Paths) -> Result<Option<Summary>> {
        Ok(summaries(paths)?.into_iter().next())
    }

    #[test]
    fn preview_30_single_checkpoint_can_be_extended_and_restored() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let mut settings = Settings::default();
        let mut marks = Bookmarks::default();
        // Preserve the serialized field order used by Preview 30, including its empty Board.
        let old_json = |revision, by_site| {
            format!(
                r#"{{"marks":null,"library":null,"book":null,"board":{{"revision":{revision},"projects":[],"rules":[],"by_site":{by_site},"gestures":false,"previews":false,"pins":[]}},"reading":null,"look":null}}"#
            )
        };
        let before = old_json(0, false);
        let old_point = json!({
            "time": 42,
            "original": digest(before.as_bytes()),
            "expected": digest(old_json(1, true).as_bytes()),
            "before": serde_json::from_str::<Value>(&before)?,
        });
        std::fs::write(paths.root.join(FILE), serde_json::to_vec(&old_point)?)?;
        let mut board = Board {
            revision: 1,
            by_site: true,
            ..Default::default()
        };
        board.save_import(&paths)?;
        assert_eq!(summaries(&paths)?.len(), 1);
        let p = State::capture(
            &paths,
            &marks,
            &settings,
            Scope {
                projects: true,
                ..Default::default()
            },
        )?;
        board.revision = 2;
        board.gestures = true;
        board.save_import(&paths)?;
        p.commit(&paths, &marks, &settings)?;
        let points = summaries(&paths)?;
        assert_eq!(points.len(), 2);
        assert_eq!(points[1].time, 42);
        restore(&paths, &mut marks, &mut settings, &points[1].token)?;
        let restored = Board::load(&paths)?;
        assert!(!restored.by_site && !restored.gestures);
        assert_eq!(restored.revision, 3);
        assert!(summaries(&paths)?.is_empty());
        Ok(())
    }

    #[test]
    fn points_can_jump_back_or_step_back_but_never_replace_local_changes() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let mut marks = Bookmarks::default();
        let mut settings = Settings::default();
        let mut study = Study::default();
        for n in 1..=7 {
            let point = State::capture(
                &paths,
                &marks,
                &settings,
                Scope {
                    materials: true,
                    ..Default::default()
                },
            )?;
            study.add(
                "https://test.invalid/",
                "Page",
                &format!("Quote {n}"),
                crate::storage::study::Color::Gold,
                "",
            )?;
            study.save(&paths)?;
            point.commit(&paths, &marks, &settings)?;
        }
        let all = summaries(&paths)?;
        assert_eq!(all.len(), POINTS);
        let token = &all[2].token;
        restore(&paths, &mut marks, &mut settings, token)?;
        assert_eq!(Study::load(&paths)?.quotes.len(), 4);
        let left = summaries(&paths)?;
        assert_eq!(left.len(), 2);
        restore(&paths, &mut marks, &mut settings, &left[0].token)?;
        let mut study = Study::load(&paths)?;
        assert_eq!(study.quotes.len(), 3);
        study.quotes[0].comment = "Local comment".into();
        study.save(&paths)?;
        assert_eq!(
            restore(
                &paths,
                &mut marks,
                &mut settings,
                &summaries(&paths)?[0].token
            ),
            Err(Error::Changed)
        );
        Ok(())
    }

    #[test]
    fn undo_matches_only_the_affected_sections_and_is_single_use() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let mut settings = Settings::default();
        settings
            .appearance
            .insert("customCss".into(), json!("sensitive_local_value"));
        settings.appearance.insert("bgKind".into(), json!("image"));
        let mut marks = Bookmarks::default();
        marks.toggle("https://local.test/", "Keep me");
        let p = State::capture(
            &paths,
            &marks,
            &settings,
            Scope {
                bookmarks: true,
                appearance: true,
                ..Default::default()
            },
        )?;
        marks.toggle("https://new.test/", "Received");
        settings
            .appearance
            .insert("bgKind".into(), json!("gradient"));
        settings
            .appearance
            .insert("accent".into(), json!("#f3af00"));
        p.commit(&paths, &marks, &settings)?;
        let token = summary(&paths)?.ok_or(Error::Changed)?.token;
        let raw = std::fs::read_to_string(paths.root.join(FILE))?;
        assert!(!raw.contains("sensitive_local") && !raw.contains("local.test"));
        assert_eq!(
            restore(&paths, &mut marks, &mut settings, "old"),
            Err(Error::Changed)
        );
        marks.toggle("https://later.test/", "Added later");
        assert_eq!(
            restore(&paths, &mut marks, &mut settings, &token),
            Err(Error::Changed)
        );
        assert_eq!(settings.appearance["bgKind"], "gradient");
        marks.toggle("https://later.test/", "Added later");
        settings
            .appearance
            .insert("customCss".into(), json!("later_local"));
        restore(&paths, &mut marks, &mut settings, &token)?;
        assert_eq!(marks.items().len(), 1);
        assert!(marks.contains("https://local.test/"));
        assert_eq!(settings.appearance["customCss"], "later_local");
        assert_eq!(settings.appearance["bgKind"], "image");
        assert!(!settings.appearance.contains_key("accent"));
        assert!(summary(&paths)?.is_none());
        assert_eq!(
            restore(&paths, &mut marks, &mut settings, &token),
            Err(Error::Changed)
        );
        Ok(())
    }

    #[test]
    fn undo_reading_keeps_local_text_out_of_the_record_and_skips_unchanged_files()
    -> anyhow::Result<()> {
        use crate::storage::{
            study::{Color, Cursor},
            sync::reading::Chapter,
        };
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let mut settings = Settings::default();
        let mut marks = Bookmarks::default();
        let url = "https://local.test/read";
        let article = Article::from_page(
            "Welcome",
            url,
            r#"{"blocks":[["p","Private text"]],"clipped":false}"#,
        )?;
        let mut study = Study::default();
        study.add(
            url,
            "Welcome",
            "Private quote",
            Color::Sky,
            "Private comment",
        )?;
        study.save(&paths)?;
        let mut c = Chapter {
            place: Place {
                url: url.into(),
                project: None,
                edition: article.edition(),
                cursor: Cursor {
                    block: 0,
                    offset: 700,
                    progress: 700,
                },
                updated: 1,
            },
            article,
        };
        let scope = || Scope {
            reading: true,
            ..Default::default()
        };
        let point = State::capture(&paths, &marks, &settings, scope())?;
        c.prepare(&paths)?.store(&paths)?;
        point.commit(&paths, &marks, &settings)?;
        let key = summary(&paths)?.ok_or(Error::Changed)?.token;
        restore(&paths, &mut marks, &mut settings, &key)?;
        assert!(offline::load(&paths)?.is_empty());
        let reverted = Study::load(&paths)?;
        assert_eq!(reverted.quotes, study.quotes);
        assert!(reverted.places.is_empty());

        c.prepare(&paths)?.store(&paths)?;
        let original = c.place.clone();
        let path = paths.root.join("offline.json");
        let bytes = serde_json::to_vec_pretty(&offline::load(&paths)?)?;
        std::fs::write(&path, &bytes)?;
        let point = State::capture(&paths, &marks, &settings, scope())?;
        c.place.cursor.progress = 5300;
        c.place.updated += 1;
        c.prepare(&paths)?.store(&paths)?;
        point.commit(&paths, &marks, &settings)?;
        let record = std::fs::read_to_string(paths.root.join(FILE))?;
        assert!(!record.contains("Private"));
        let key = summary(&paths)?.ok_or(Error::Changed)?.token;
        restore(&paths, &mut marks, &mut settings, &key)?;
        assert_eq!(std::fs::read(&path)?, bytes);
        assert_eq!(Study::load(&paths)?.places, vec![original]);
        Ok(())
    }

    #[test]
    fn unchanged_exchange_does_not_replace_checkpoint() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let mut settings = Settings::default();
        let mut marks = Bookmarks::default();
        let capture = || {
            State::capture(
                &paths,
                &marks,
                &settings,
                Scope {
                    notes: true,
                    ..Default::default()
                },
            )
        };
        let p = capture()?;
        let mut book = Notebook::default();
        book.note("", "", "Sample".into(), "Body".into(), None)?;
        book.save(&paths)?;
        p.commit(&paths, &marks, &settings)?;
        let token = summary(&paths)?.ok_or(Error::Changed)?.token;
        capture()?.commit(&paths, &marks, &settings)?;
        marks.toggle("https://unrelated.test/", "New");
        restore(&paths, &mut marks, &mut settings, &token)?;
        assert!(Notebook::load(&paths)?.entries.is_empty());
        assert_eq!(marks.items().len(), 1);
        Ok(())
    }
}
