//! По сети приходят только предложения. Индексы, выбранные в интерфейсе,
//! применяются к заново построенному и проверенному списку.
use super::{Board, Error, Kind, Labels, Paths, Quote, Result, Study, Task, Workspace};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    Desk {
        name: String,
        incoming: Box<crate::storage::sync::desks::Packet>,
        local: Option<Box<crate::storage::projects::materials::Desk>>,
    },
    Quote {
        incoming: Quote,
        local: Option<Quote>,
        add: Vec<String>,
    },
    Tags {
        labels: Labels,
        existing: Vec<String>,
    },
    Task {
        project: String,
        name: String,
        index: usize,
        old_index: Option<usize>,
        incoming: Task,
        local: Option<Task>,
    },
}

fn additional(existing: &[String], tags: &[String]) -> Vec<String> {
    tags.iter()
        .filter(|v| {
            !existing
                .iter()
                .any(|old| old.to_lowercase() == v.to_lowercase())
        })
        .cloned()
        .collect()
}

impl Workspace {
    pub fn materials(&self, local: &Study) -> Vec<Change> {
        let mut rows = Vec::new();
        let tags = |s: &[Labels]| {
            s.iter()
                .map(|t| ((t.kind, t.key.clone()), t.tags.clone()))
                .collect::<HashMap<_, _>>()
        };
        let current = tags(&local.tags);
        let remote = tags(&self.tags);
        let by_id: HashMap<_, _> = local.quotes.iter().map(|q| (&q.id, q)).collect();
        for q in &self.quotes {
            let here = by_id.get(&q.id).copied();
            let key = (Kind::Quote, q.id.clone());
            let add = additional(
                current.get(&key).map_or(&[], Vec::as_slice),
                remote.get(&key).map_or(&[], Vec::as_slice),
            );
            let mut incoming = q.clone();
            if let Some(old) = here {
                if !self.comments {
                    incoming.comment.clone_from(&old.comment);
                }
                incoming.updated = old.updated;
                if incoming == *old && add.is_empty() {
                    continue;
                }
                incoming.updated = old.updated.max(q.updated);
            }
            rows.push(Change::Quote {
                incoming,
                local: here.cloned(),
                add,
            });
        }
        for item in self.tags.iter().filter(|t| t.kind != Kind::Quote) {
            let existing = current
                .get(&(item.kind, item.key.clone()))
                .cloned()
                .unwrap_or_default();
            let tags = additional(&existing, &item.tags);
            if !tags.is_empty() {
                rows.push(Change::Tags {
                    labels: Labels {
                        tags,
                        ..item.clone()
                    },
                    existing,
                });
            }
        }
        rows
    }

    pub fn tasks(&self, board: &Board) -> (Vec<Change>, usize) {
        let mut rows = Vec::new();
        let mut missing = 0;
        for (project, tasks) in &self.boards {
            let Some(p) = board
                .get(project)
                .filter(|_| !board.archived.contains(project))
            else {
                missing += 1;
                continue;
            };
            let current = board.tasks.get(project).map_or(&[][..], Vec::as_slice);
            for (index, t) in tasks.iter().enumerate() {
                let old_index = current.iter().position(|v| v.id == t.id);
                let local = old_index.map(|i| current[i].clone());
                if local.as_ref() != Some(t) || old_index != Some(index) {
                    rows.push(Change::Task {
                        project: project.clone(),
                        name: p.name.clone(),
                        index,
                        old_index,
                        incoming: t.clone(),
                        local,
                    });
                }
            }
        }
        (rows, missing)
    }
}

pub fn select(rows: Vec<Change>, indexes: &[usize]) -> Result<Vec<Change>> {
    let picks: HashSet<_> = indexes.iter().copied().collect();
    if picks.is_empty() || picks.len() != indexes.len() || picks.iter().any(|&i| i >= rows.len()) {
        return Err(Error::Changed);
    }
    Ok(rows
        .into_iter()
        .enumerate()
        .filter(|(i, _)| picks.contains(i))
        .map(|(_, r)| r)
        .collect())
}

pub fn save_materials(mut study: Study, rows: Vec<Change>, paths: &Paths) -> Result<()> {
    for row in rows.into_iter().rev() {
        let labels = match row {
            Change::Quote { incoming, add, .. } => {
                let key = incoming.id.clone();
                if let Some(current) = study.quotes.iter_mut().find(|q| q.id == key) {
                    *current = incoming;
                } else {
                    study.quotes.insert(0, incoming);
                }
                if add.is_empty() {
                    continue;
                }
                Labels {
                    kind: Kind::Quote,
                    key,
                    tags: add,
                }
            }
            Change::Tags { labels, .. } => labels,
            _ => return Err(Error::Changed),
        };
        if let Some(old) = study
            .tags
            .iter_mut()
            .find(|t| t.kind == labels.kind && t.key == labels.key)
        {
            old.tags.extend(labels.tags);
        } else {
            study.tags.push(labels);
        }
    }
    study.save(paths).map_err(map)
}
pub(in crate::storage::sync) fn map(e: crate::storage::tab_library::Error) -> Error {
    use crate::storage::tab_library::Error as Source;
    match e {
        Source::Limit => Error::Limit,
        Source::Storage => Error::Storage,
        _ => Error::Changed,
    }
}

pub fn save_tasks(board: &mut Board, rows: Vec<Change>, paths: &Paths) -> Result<()> {
    board
        .commit(paths, board.revision, |b| {
            for row in &rows {
                let Change::Task {
                    project, incoming, ..
                } = row
                else {
                    return Err(crate::storage::tab_library::Error::Changed);
                };
                if b.archived.contains(project) || b.get(project).is_none() {
                    return Err(crate::storage::tab_library::Error::Changed);
                }
                b.tasks
                    .entry(project.clone())
                    .or_default()
                    .retain(|t| t.id != incoming.id);
            }
            for row in rows {
                if let Change::Task {
                    project,
                    index,
                    incoming,
                    ..
                } = row
                {
                    let list = b.tasks.entry(project).or_default();
                    list.insert(index.min(list.len()), incoming);
                }
            }
            Ok(())
        })
        .map_err(map)
}
