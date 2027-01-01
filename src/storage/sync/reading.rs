//! Отдельный канал v3. Старые клиенты читают только библиотеки v1 и устройства v2.
//! Только текст явно сохранённых статей и позиция, без заметок и комментариев.
use super::{
    Client, Error, Paths, Result,
    devices::{Options, Peers},
};
use crate::storage::{
    offline::{self, Article},
    projects::Board,
    study::{Place, Study},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chapter {
    pub article: Article,
    pub place: Place,
}
impl Chapter {
    fn valid(&self) -> bool {
        self.article.valid()
            && self.place.valid()
            && self.place.url == self.article.caption.url
            && self.place.edition == self.article.edition()
    }
    /// При продолжении проекта не перезаписываем более свежую позицию
    /// или закладку чтения, привязанную к другому проекту.
    pub fn advances(&self, study: &Study) -> bool {
        advances(&self.place, study)
    }

    /// Проверяем место для статьи и позиции до записи проекта.
    pub fn prepare(&self, paths: &Paths) -> Result<Prepared> {
        if !self.valid() {
            return Err(Error::Format);
        }
        let mut articles = offline::load(paths).map_err(|_| Error::Storage)?;
        let mut study = Study::load(paths).map_err(|_| Error::Storage)?;
        let added =
            offline::merge(&mut articles, vec![self.article.clone()]).map_err(|_| Error::Limit)?;
        let stored = articles
            .iter()
            .find(|a| a.caption.url == self.place.url && a.edition() == self.place.edition)
            .ok_or(Error::Changed)?
            .clone();
        if added == 0 && study.places.iter().any(|p| p == &self.place) {
            return Ok(Prepared {
                article: stored,
                articles: None,
                study: None,
            });
        }
        study
            .remember(self.place.clone())
            .map_err(|_| Error::Limit)?;
        study.encode().map_err(|_| Error::Limit)?;
        Ok(Prepared {
            article: stored,
            articles: (added > 0).then_some(articles),
            study: Some(study),
        })
    }
}

pub struct Prepared {
    article: Article,
    articles: Option<Vec<Article>>,
    study: Option<Study>,
}

impl Prepared {
    pub fn store(self, paths: &Paths) -> Result<Article> {
        if let Some(articles) = self.articles {
            offline::persist(paths, &articles).map_err(|_| Error::Storage)?;
        }
        if let Some(mut study) = self.study {
            study.save(paths).map_err(|_| Error::Storage)?;
        }
        Ok(self.article)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub articles: Vec<Chapter>,
}
impl Reading {
    pub fn current(paths: &Paths, opts: &Options, board: Option<&Board>) -> Result<Self> {
        if !opts.articles {
            return Ok(Self::default());
        }
        let mut study = Study::load(paths).map_err(|_| Error::Storage)?;
        if study.places.is_empty() {
            return Ok(Self::default());
        }
        let saved = offline::load(paths).map_err(|_| Error::Storage)?;
        study.places.sort_by_key(|p| std::cmp::Reverse(p.updated));
        let articles = study
            .places
            .into_iter()
            .filter(|p| opts.shares_source(board, p.project.as_deref()))
            .filter_map(|place| {
                let article = saved
                    .iter()
                    .find(|a| a.caption.url == place.url && a.edition() == place.edition)?
                    .clone();
                Some(Chapter { article, place })
            })
            .take(8)
            .collect();
        Ok(Self { articles })
    }
    fn validate(&self) -> Result<()> {
        let mut urls = HashSet::new();
        if self.articles.len() > 8
            || !self
                .articles
                .iter()
                .all(|c| c.valid() && urls.insert(&c.place.url))
        {
            return Err(Error::Format);
        }
        Ok(())
    }
}
impl Client {
    pub fn reading(&self, data: Reading, previous: Peers<Reading>) -> Result<Peers<Reading>> {
        self.exchange_aux(3, previous, Reading::validate, |_| {}, |_, _| Ok(data))
    }
}

fn advances(next: &Place, study: &Study) -> bool {
    next.project.is_some()
        && !study.places.iter().any(|local| {
            local.project == next.project && local.updated >= next.updated
                || local.url == next.url
                    && (local.project != next.project
                        || local.edition == next.edition && local.cursor == next.cursor)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::study::Cursor;

    #[test]
    fn resume_requires_a_newer_distinct_position_from_the_same_project() -> anyhow::Result<()> {
        let mut study = Study::default();
        let mut next = Place {
            url: "https://example.test/guide".into(),
            project: Some("a".repeat(24)),
            edition: "1".repeat(64),
            cursor: Cursor {
                block: 1,
                offset: 0,
                progress: 10,
            },
            updated: 10,
        };
        assert!(advances(&next, &study));
        study.remember(next.clone())?;
        next.updated += 1;
        assert!(!advances(&next, &study));
        next.cursor.block = 2;
        assert!(advances(&next, &study));
        next.updated -= 2;
        assert!(!advances(&next, &study));
        next.updated += 5;
        next.project = Some("b".repeat(24));
        assert!(!advances(&next, &study));
        next.project = None;
        assert!(!advances(&next, &study));
        Ok(())
    }
}
