//! Project references are local. File contents and absolute paths never travel
//! through the project or board sync records.
use super::{Board, Error, Link, Result, key, key_ok, tab_library};
use crate::storage::{Paths, now_secs, session::Session};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Destination {
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: String,
    pub source: Link,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    pub image: bool,
    pub destinations: Vec<Destination>,
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Desk {
    pub target: Destination,
    pub pages: Session,
    pub saved: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Created,
    Edited,
    Pages,
    Board,
    Branch,
    Materials,
    TaskPages,
    Archived,
    Returned,
    Imported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub project: String,
    pub time: u64,
    pub event: Event,
    pub task: Option<String>,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extras {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<Material>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub desks: Vec<Desk>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Activity>,
}

pub fn excerpt_ok(text: &str) -> bool {
    text.chars().take(8193).count() <= 8192
        && !text.chars().any(|c| c.is_control() && !c.is_whitespace())
}

impl Destination {
    fn valid(&self, board: &Board) -> bool {
        board.get(&self.project).is_some()
            && self.task.as_ref().is_none_or(|task| {
                board
                    .tasks
                    .get(&self.project)
                    .is_some_and(|v| v.iter().any(|t| t.id == *task))
            })
    }
}

impl Desk {
    pub fn valid(&self) -> bool {
        let s = &self.pages;
        key_ok(&self.target.project)
            && self.target.task.as_ref().is_some_and(|id| key_ok(id))
            && self.saved < (1 << 53)
            && tab_library::valid_session(s)
            && s.windows.len() == 1
            && s.active == s.windows[0].active
            && s.windows[0].spaces.is_empty()
            && s.windows[0].place.is_none()
            && !s.windows[0].maximized
            && s.tabs.iter().all(|t| {
                t.space.is_none()
                    && t.title.chars().count() <= 512
                    && t.volume <= 100
                    && !t.title.chars().any(char::is_control)
            })
            && s.groups.iter().all(|g| {
                g.name.chars().count() <= 128
                    && !g.name.chars().any(char::is_control)
                    && g.color.chars().count() <= 32
                    && !g.color.chars().any(char::is_control)
            })
            && s.clone().normalized().as_ref() == Some(s)
    }
}

impl Extras {
    pub fn empty(&self) -> bool {
        self.materials.is_empty() && self.desks.is_empty() && self.events.is_empty()
    }
    pub(super) fn valid(&self, b: &Board) -> bool {
        let mut ids = HashSet::new();
        let mut bundles = BTreeMap::new();
        let mut keys = HashSet::new();
        self.desks.len() <= 256
            && self.events.len() <= 500
            && self.materials.len() <= 1500
            && self.events.iter().all(|e| {
                b.get(&e.project).is_some()
                    && e.time < (1 << 53)
                    && e.task.as_deref().is_none_or(key_ok)
            })
            && self
                .desks
                .iter()
                .all(|v| v.target.valid(b) && v.valid() && keys.insert(&v.target))
            && self.materials.iter().all(|m| {
                let mut to = HashSet::new();
                key_ok(&m.id)
                    && ids.insert(&m.id)
                    && m.source.valid()
                    && excerpt_ok(&m.quote)
                    && m.created < (1 << 53)
                    && (!m.image || m.quote.is_empty())
                    && m.destinations.len() <= 64
                    && m.destinations.iter().all(|d| to.insert(d) && d.valid(b))
                    && m.bundle.as_ref().is_none_or(|tag| {
                        key_ok(tag)
                            && bundles
                                .insert(tag, &m.source.url)
                                .is_none_or(|url| url == &m.source.url)
                    })
            })
    }
    pub(super) fn import(&mut self, src: Self) -> usize {
        let mut n = 0;
        for m in src.materials {
            if !m.image && !self.materials.iter().any(|r| r.id == m.id) {
                self.materials.push(m);
                n += 1;
            }
        }
        for d in src.desks {
            if !self.desks.iter().any(|v| v.target == d.target) {
                self.desks.push(d);
                n += 1;
            }
        }
        for e in src.events {
            if !self.events.contains(&e) {
                self.events.push(e);
            }
        }
        self.events.sort_by_key(|e| std::cmp::Reverse(e.time));
        self.events.truncate(500);
        n
    }
}

impl Board {
    pub(crate) fn log(&mut self, id: &str, event: Event, task: Option<String>) {
        let now = now_secs();
        if self.extras.events.first().is_some_and(|e| {
            e.project == id && e.event == event && e.task == task && now.saturating_sub(e.time) < 20
        }) {
            return;
        }
        self.extras.events.insert(
            0,
            Activity {
                project: id.to_owned(),
                time: now,
                event,
                task,
            },
        );
        self.extras.events.truncate(500);
    }

    fn destination(&self, to: &Destination) -> Result<()> {
        if to.valid(self) && !self.archived.contains(&to.project) {
            Ok(())
        } else {
            Err(Error::Changed)
        }
    }

    fn insert_material(&mut self, mut m: Material, to: Option<Destination>) -> Result<()> {
        if !m.source.valid() || !excerpt_ok(&m.quote) {
            return Err(Error::Name);
        }
        if let Some(target) = to {
            self.destination(&target)?;
            self.log(&target.project, Event::Materials, target.task.clone());
            m.destinations.push(target);
        }
        self.extras.materials.insert(0, m);
        Ok(())
    }

    pub(crate) fn collect(
        &mut self,
        source: Link,
        quote: String,
        to: Option<Destination>,
    ) -> Result<()> {
        let dest = self
            .extras
            .materials
            .iter()
            .find(|m| !m.image && m.quote == quote && m.source.url == source.url);
        if let Some(found) = dest {
            let id = found.id.clone();
            return self.attach(&id, to.ok_or(Error::Exists)?);
        }
        self.insert_material(
            Material {
                id: key()?,
                source,
                quote,
                image: false,
                destinations: vec![],
                created: now_secs(),
                bundle: None,
            },
            to,
        )
    }

    pub(super) fn attach(&mut self, id: &str, to: Destination) -> Result<()> {
        self.destination(&to)?;
        let item = self
            .extras
            .materials
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or(Error::Changed)?;
        if item.destinations.contains(&to) {
            return Err(Error::Exists);
        }
        item.destinations.push(to.clone());
        self.log(&to.project, Event::Materials, to.task);
        Ok(())
    }

    pub(super) fn bundle(&mut self, ids: &[String], together: bool) -> Result<()> {
        let keys: HashSet<_> = ids.iter().collect();
        if keys.len() != ids.len() || keys.len() < 2 || keys.len() > 1500 {
            return Err(Error::Changed);
        }
        let items: Vec<_> = self
            .extras
            .materials
            .iter()
            .filter(|v| keys.contains(&v.id))
            .collect();
        if items.len() != ids.len() || items.iter().any(|v| v.source.url != items[0].source.url) {
            return Err(Error::Changed);
        }
        let group = if together { Some(key()?) } else { None };
        for m in &mut self.extras.materials {
            if keys.contains(&m.id) {
                m.bundle.clone_from(&group);
            }
        }
        Ok(())
    }

    pub fn keep_image(
        &mut self,
        paths: &Paths,
        source: Link,
        write: impl FnOnce(std::path::PathBuf) -> Result<()>,
    ) -> Result<()> {
        let id = key()?;
        self.commit(paths, self.revision, |board| {
            if board.extras.materials.iter().filter(|m| m.image).count() >= 100 {
                return Err(Error::Limit);
            }
            board.insert_material(
                Material {
                    id: id.clone(),
                    source,
                    quote: String::new(),
                    image: true,
                    destinations: vec![],
                    created: now_secs(),
                    bundle: None,
                },
                None,
            )?;
            board.compact()?;
            write(paths.root.join(format!("clip-{id}.png")))
        })
    }

    pub fn image_path(&self, paths: &Paths, id: &str) -> Result<std::path::PathBuf> {
        if !key_ok(id) || !self.extras.materials.iter().any(|v| v.id == id && v.image) {
            return Err(Error::Changed);
        }
        Ok(paths.root.join(format!("clip-{id}.png")))
    }

    pub(crate) fn set_desk(&mut self, desk: Desk) -> Result<()> {
        self.destination(&desk.target)?;
        if !desk.valid() {
            return Err(Error::Changed);
        }
        self.log(
            &desk.target.project,
            Event::TaskPages,
            desk.target.task.clone(),
        );
        let desks = &mut self.extras.desks;
        if let Some(old) = desks.iter_mut().find(|d| d.target == desk.target) {
            *old = desk;
        } else {
            desks.push(desk);
        }
        Ok(())
    }

    pub(super) fn journal(&mut self, prior: &Board) {
        let mut changes = vec![];
        for p in &self.projects {
            let id = &p.id;
            let event = if let Some(old) = prior.get(id) {
                if self.archived.contains(id) != prior.archived.contains(id) {
                    if self.archived.contains(id) {
                        Event::Archived
                    } else {
                        Event::Returned
                    }
                } else if self.tasks.get(id) != prior.tasks.get(id) {
                    let task = self
                        .tasks
                        .get(id)
                        .and_then(|list| {
                            list.iter().enumerate().find(|(i, t)| {
                                prior.tasks.get(id).and_then(|items| items.get(*i)) != Some(*t)
                            })
                        })
                        .map(|(_, t)| t.id.clone());
                    changes.push((id.clone(), Event::Board, task));
                    continue;
                } else if self.branches.get(id) != prior.branches.get(id) {
                    Event::Branch
                } else if p.saved != old.saved {
                    Event::Pages
                } else if p != old
                    || self.homes.get(id) != prior.homes.get(id)
                    || self.auto.contains(id) != prior.auto.contains(id)
                {
                    Event::Edited
                } else {
                    continue;
                }
            } else {
                Event::Created
            };
            changes.push((id.clone(), event, None));
        }
        for (project, event, task) in changes {
            self.log(&project, event, task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::projects::{Edit, tasks::Template};
    #[test]
    fn collecting_is_additive_and_never_joins_distinct_sources() -> anyhow::Result<()> {
        let mut b = Board::default();
        let id = b
            .edit(
                Edit::Template {
                    name: "Lab".into(),
                    icon: "".into(),
                    color: "purple".into(),
                    template: Template::Study,
                    english: false,
                },
                None,
            )?
            .unwrap_or_default();
        let to = Destination {
            task: Some(b.tasks[&id][0].id.clone()),
            project: id.clone(),
        };
        let link = Link {
            title: "Source".into(),
            url: "https://example.test/article?a=1".into(),
        };
        b.collect(link.clone(), String::new(), None)?;
        b.collect(link.clone(), String::new(), Some(to.clone()))?;
        assert_eq!(b.extras.materials.len(), 1);
        assert!(
            b.collect(link.clone(), String::new(), Some(to.clone()))
                .is_err()
        );
        b.collect(link.clone(), "An important quote".into(), Some(to.clone()))?;
        let ids = b
            .extras
            .materials
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>();
        b.bundle(&ids, true)?;
        assert!(b.extras.materials[0].bundle.is_some());
        b.bundle(&ids, false)?;
        assert_eq!(b.extras.materials.len(), 2);
        assert!(b.extras.materials[0].bundle.is_none());
        let another = Link {
            url: "https://example.test/article?a=2".into(),
            ..link.clone()
        };
        b.collect(another, String::new(), None)?;
        assert!(
            b.bundle(&[ids[0].clone(), b.extras.materials[0].id.clone()], true)
                .is_err()
        );
        assert!(b.valid());
        b.archived.insert(id);
        assert!(b.collect(link, "hidden".into(), Some(to)).is_err());
        assert!(b.valid());
        Ok(())
    }
}
