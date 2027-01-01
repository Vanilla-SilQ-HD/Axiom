//! Optional task workspaces travel separately from v4 task lists, so older
//! clients can still exchange boards. Nothing arriving here opens a page.
use super::{
    Client, Error, Result,
    devices::{Options, Peers},
    workspace::changes::Change,
};
use crate::storage::{
    Paths,
    projects::{
        Board, Link,
        materials::{Desk, Event, excerpt_ok},
    },
    tab_library::Error as Local,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub source: Link,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Packet {
    pub desk: Desk,
    pub sources: Vec<Source>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Desks {
    pub items: Vec<Packet>,
}
impl Packet {
    fn valid(&self) -> bool {
        let mut sources = HashSet::new();
        self.desk.valid()
            && self.sources.len() <= 1500
            && self.sources.iter().all(|m| {
                m.source.valid()
                    && excerpt_ok(&m.quote)
                    && sources.insert((&m.source.url, &m.quote))
            })
    }
}
impl Desks {
    pub fn current(opts: &Options, board: Option<&Board>) -> Result<Self> {
        let mut data = Self::default();
        if !opts.task_pages {
            return Ok(data);
        }
        if !opts.valid() {
            return Err(Error::Changed);
        }
        let board = board.ok_or(Error::Storage)?;
        let mut bytes = 0;
        for desk in &board.extras.desks {
            if !opts.shares(board, &desk.target.project) {
                continue;
            }
            let mut used = HashSet::new();
            let sources = board
                .extras
                .materials
                .iter()
                .filter(|m| {
                    !m.image
                        && (m.quote.is_empty() || opts.quotes)
                        && m.destinations.contains(&desk.target)
                        && used.insert((&m.source.url, &m.quote))
                })
                .map(|m| Source {
                    source: m.source.clone(),
                    quote: m.quote.clone(),
                })
                .collect();
            let item = Packet {
                desk: desk.clone(),
                sources,
            };
            bytes += serde_json::to_vec(&item).map_err(|_| Error::Format)?.len();
            if bytes > 8 << 20 {
                return Err(Error::Limit);
            }
            data.items.push(item);
        }
        data.validate()?;
        Ok(data)
    }

    fn validate(&self) -> Result<()> {
        let mut unique = HashSet::new();
        if self.items.len() > 256
            || self
                .items
                .iter()
                .any(|d| !unique.insert(&d.desk.target) || !d.valid())
        {
            return Err(Error::Format);
        }
        Ok(())
    }

    fn restrict(&mut self, opts: &Options) {
        if !opts.task_pages || !opts.valid() {
            self.items.clear();
            return;
        }
        // The project picker controls outgoing projects only, as on v2/v4.
        // A receiving device can review workspaces without publishing its own.
        if !opts.quotes {
            for p in &mut self.items {
                p.sources.retain(|s| s.quote.is_empty());
            }
        }
    }

    pub fn changes(&self, b: &Board, opts: &Options) -> (Vec<Change>, usize) {
        if !opts.task_pages || !opts.valid() {
            return (Vec::new(), 0);
        }
        let mut missing = 0;
        let mut out = vec![];
        for item in &self.items {
            let target = &item.desk.target;
            let id = &target.project;
            let Some((project, task)) = b.get(id).filter(|_| !b.archived.contains(id)).zip(
                b.tasks
                    .get(id)
                    .and_then(|list| list.iter().find(|t| Some(&t.id) == target.task.as_ref())),
            ) else {
                missing += 1;
                continue;
            };
            let local = b.extras.desks.iter().find(|d| &d.target == target);
            let mut incoming = item.clone();
            // The preview and its confirmation may use a cached packet.
            incoming.sources.retain(|s| {
                (opts.quotes || s.quote.is_empty())
                    && !b.extras.materials.iter().any(|m| {
                        !m.image
                            && m.source.url == s.source.url
                            && m.quote == s.quote
                            && m.destinations.contains(target)
                    })
            });
            if incoming.sources.is_empty() && local.is_some_and(|d| d.pages == item.desk.pages) {
                continue;
            }
            out.push(Change::Desk {
                name: format!("{} / {}", project.name, task.title),
                incoming: Box::new(incoming),
                local: local.cloned().map(Box::new),
            });
        }
        (out, missing)
    }
}
pub fn apply(board: &mut Board, changes: Vec<Change>, paths: &Paths) -> Result<()> {
    board
        .commit(paths, board.revision, |b| {
            for change in changes {
                let Change::Desk { incoming, .. } = change else {
                    return Err(Local::Changed);
                };
                let Packet { desk, sources } = *incoming;
                let target = desk.target.clone();
                b.set_desk(desk)?;
                for m in sources {
                    b.collect(m.source, m.quote, Some(target.clone()))?;
                }
                b.log(&target.project, Event::Imported, target.task);
            }
            Ok(())
        })
        .map_err(super::workspace::changes::map)
}
impl Client {
    pub fn task_pages(
        &self,
        data: Desks,
        opts: &Options,
        old: Peers<Desks>,
    ) -> Result<Peers<Desks>> {
        self.exchange_aux(
            5,
            old,
            Desks::validate,
            |item| item.restrict(opts),
            |_, _| Ok(data),
        )
    }
}
