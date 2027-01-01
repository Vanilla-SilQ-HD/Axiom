//! Операции с материалами выполняются в обычном окне. Цитату можно взять
//! только из ответа страницы или текста открытой в этом окне статьи.
use super::App;
use crate::{
    ipc::{ToUi, ToolAction, WorkMatch},
    storage::{
        notebook::Notebook,
        now_secs,
        offline::{self, Article},
        study::{Kind, Labels, Place, Study},
        tab_library::{Error, eligible},
    },
};

type Result<T> = std::result::Result<T, Error>;

impl App {
    pub(super) fn show_reader(&mut self, article: Article, offline: bool) {
        let study = Study::load(&self.paths).unwrap_or_default();
        let url = &article.caption.url;
        let edition = article.edition();
        let place = study
            .places
            .iter()
            .find(|p| p.url == *url && p.edition == edition);
        // Позиция из другого проекта сохраняет его ограничения обмена, даже
        // если читатель открыл её из «Устройств» или проект уже в архиве.
        let project = place.and_then(|p| p.project.clone()).or_else(|| {
            self.tabs
                .current_space(self.cur)
                .and_then(|id| self.tabs.space(id)?.project.clone())
        });
        self.send(&ToUi::ReaderText {
            quotes: study
                .quotes
                .iter()
                .filter(|q| q.url == *url)
                .take(200)
                .collect(),
            cursor: place.map(|p| p.cursor),
            article: &article,
            offline,
        });
        let tools = &mut self.win_mut().page_tools;
        tools.article = Some(article);
        tools.article_project = project;
    }

    pub(super) fn last_read(&self, project: &str) -> Option<Article> {
        let study = Study::load(&self.paths).ok()?;
        let mut places: Vec<_> = study
            .places
            .iter()
            .filter(|p| p.project.as_deref() == Some(project))
            .collect();
        if places.is_empty() {
            return None;
        }
        places.sort_by_key(|p| std::cmp::Reverse(p.updated));
        let articles = offline::load(&self.paths).ok()?;
        places
            .into_iter()
            .find_map(|p| {
                articles
                    .iter()
                    .find(|a| a.caption.url == p.url && a.edition() == p.edition)
            })
            .cloned()
    }

    fn study_items(&self) -> Result<Vec<WorkMatch>> {
        let mut items = Vec::new();
        let notes = Notebook::load(&self.paths).map_err(|_| Error::Storage)?;
        for entry in notes
            .entries
            .into_iter()
            .filter(|e| e.body.is_some() && !e.archived)
        {
            items.push(WorkMatch {
                kind: "note",
                id: entry.id,
                title: entry.title,
                hint: entry.body.unwrap_or_default().chars().take(100).collect(),
                url: entry.url.unwrap_or_default(),
            });
        }
        for item in self.bookmarks.items().iter().filter(|b| eligible(&b.url)) {
            items.push(WorkMatch {
                kind: "bookmark",
                id: String::new(),
                title: item.title.chars().take(400).collect(),
                hint: item.folder.chars().take(120).collect(),
                url: item.url.clone(),
            });
        }
        for article in offline::list(&self.paths)? {
            items.push(WorkMatch {
                kind: "article",
                id: article.saved.to_string(),
                title: article.title,
                hint: String::new(),
                url: article.url,
            });
        }
        Ok(items)
    }

    fn checked_labels(&self, item: &Labels) -> Result<()> {
        let found = match item.kind {
            Kind::Bookmark => self.bookmarks.contains(&item.key),
            Kind::Note => Notebook::load(&self.paths)
                .map_err(|_| Error::Storage)?
                .entries
                .iter()
                .any(|e| e.id == item.key && e.body.is_some()),
            Kind::Article => offline::list(&self.paths)?
                .iter()
                .any(|e| e.url == item.key),
            Kind::Quote => false,
        };
        found.then_some(()).ok_or(Error::Changed)
    }

    pub(super) fn study_action(&mut self, op: ToolAction) -> Result<()> {
        if self.win().private {
            return Err(Error::Changed);
        }
        if let ToolAction::SearchArticles { query, request } = op {
            if query.len() > 512 {
                return Err(Error::Limit);
            }
            let ids = self.article_matches(&query);
            self.send(&ToUi::ArticleMatches { ids, request });
            return Ok(());
        }
        let mut study = Study::load(&self.paths)?;
        let current = study.revision;
        let mut added = None;
        let status = match op {
            ToolAction::Study {} => {
                self.send(&ToUi::StudyState {
                    study: &study,
                    items: self.study_items()?,
                });
                return Ok(());
            }
            ToolAction::Remember { url, cursor } => {
                let edition = self
                    .win()
                    .page_tools
                    .article
                    .as_ref()
                    .filter(|a| a.caption.url == url)
                    .ok_or(Error::Changed)?
                    .edition();
                let project = self.win().page_tools.article_project.clone();
                let place = Place {
                    url,
                    project,
                    edition,
                    cursor,
                    updated: now_secs(),
                };
                if study.places.iter().any(|p| {
                    p.url == place.url
                        && p.edition == place.edition
                        && p.cursor == cursor
                        && p.project == place.project
                }) {
                    return Ok(());
                }
                study.remember(place)?;
                study.save(&self.paths)?;
                return Ok(());
            }
            ToolAction::Quote {
                url,
                text,
                color,
                comment,
                tags,
            } => {
                let tools = &self.win().page_tools;
                let title = if let Some(a) = tools
                    .article
                    .as_ref()
                    .filter(|a| a.caption.url == url && a.contains(&text))
                {
                    &a.caption.title
                } else if let Some((id, source, clip)) = &tools.clip
                    && source == &url
                    && clip == &text
                    && let Some(tab) = self
                        .active_tab()
                        .filter(|t| t.id == *id && t.url == url && !t.private && !t.ai)
                {
                    tab.label()
                } else {
                    return Err(Error::Changed);
                };
                let id = study.add(&url, title, &text, color, &comment)?;
                study.label(Labels {
                    kind: Kind::Quote,
                    key: id,
                    tags,
                })?;
                added = study.quotes.first().cloned();
                "quote"
            }
            ToolAction::Comment {
                id,
                color,
                comment,
                revision,
                tags,
            } if revision == current => {
                study.edit(&id, color, &comment)?;
                study.label(Labels {
                    kind: Kind::Quote,
                    key: id,
                    tags,
                })?;
                "edited"
            }
            ToolAction::Tag { item, revision } if revision == current => {
                self.checked_labels(&item)?;
                study.label(item)?;
                "tags"
            }
            _ => return Err(Error::Changed),
        };
        study.save(&self.paths)?;
        if added.is_some() {
            self.win_mut().page_tools.clip = None;
        }
        self.invalidate_search();
        self.send(&ToUi::StudyChanged {
            status,
            quote: added.as_ref(),
        });
        Ok(())
    }
}
