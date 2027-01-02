//! Проекты принадлежат профилю. Правила перемещения вкладок действуют только
//! на этом устройстве, даже если пользователь принял проект другого устройства.
use super::{
    Paths, now_secs,
    profiles::read_checked,
    session::Session,
    tab_library::{self, Error, eligible, name_ok, valid_session},
    write_bytes,
};
use crate::tabs::{group_color, space_icon};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub mod materials;
pub mod tasks;
use tasks::{Lane, Task, Template};

const FILE: &str = "projects.json";
const CURRENT_BYTES: u64 = 8 << 20;
pub(super) const MAX_BYTES: u64 = 24 << 20;
const PER_PROJECT: usize = 12;
const HISTORY: usize = 120;
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Branch {
    pub key: String,
    pub name: String,
    pub pages: Session,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    #[serde(default, skip_serializing_if = "materials::Extras::empty")]
    pub extras: materials::Extras,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub branches: BTreeMap<String, Vec<Branch>>,
    pub projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tasks: BTreeMap<String, Vec<Task>>,
    pub rules: Vec<Rule>,
    pub by_site: bool,
    pub gestures: bool,
    pub previews: bool,
    pub pins: Vec<Link>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub auto: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub archived: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub homes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<Project>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: String,
    pub version: String,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub notes: Vec<Note>,
    pub links: Vec<Link>,
    pub saved: Option<Session>,
    pub updated: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub host: String,
    pub group: String,
    pub project: String,
    pub subdomains: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Collect {
        source: Link,
        quote: String,
        to: Option<materials::Destination>,
    },
    Attach {
        id: String,
        to: materials::Destination,
    },
    Bundle {
        ids: Vec<String>,
        together: bool,
    },
    SaveDesk {
        target: materials::Destination,
        tabs: Vec<crate::ipc::TabRef>,
        replace: bool,
    },
    Task {
        id: String,
        task: Task,
    },
    MoveTask {
        id: String,
        task: String,
        lane: Lane,
        before: Option<String>,
    },
    Template {
        name: String,
        icon: String,
        color: String,
        template: Template,
        english: bool,
    },
    Preferences {
        id: String,
        home: String,
        auto: bool,
    },
    Archive {
        id: String,
        archived: bool,
    },
    Restore {
        id: String,
        version: String,
    },
    Create {
        name: String,
        icon: String,
        color: String,
    },
    Style {
        id: String,
        name: String,
        icon: String,
        color: String,
    },
    Note {
        id: String,
        index: Option<usize>,
        title: String,
        text: String,
    },
    Bookmark {
        id: String,
        link: Link,
    },
    Capture {
        id: String,
    },
    Rules {
        rules: Vec<Rule>,
        by_site: bool,
        previews: bool,
        gestures: bool,
    },
    Pin {
        link: Link,
    },
    Unpin {
        url: String,
    },
}

fn key() -> Result<String> {
    let mut b = [0; 12];
    getrandom::fill(&mut b).map_err(|_| Error::Storage)?;
    Ok(b.iter().map(|n| format!("{n:02x}")).collect())
}

pub(crate) fn key_ok(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

impl Link {
    pub fn valid(&self) -> bool {
        eligible(&self.url) && self.title.len() <= 2048 && !self.title.chars().any(char::is_control)
    }
}

fn add_link(list: &mut Vec<Link>, mut link: Link) -> Result<()> {
    link.title = link
        .title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(400)
        .collect();
    if !link.valid() {
        return Err(Error::Empty);
    }
    if list.iter().any(|l| l.url == link.url) {
        return Err(Error::Exists);
    }
    list.push(link);
    Ok(())
}

pub fn host(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 2048 || value.chars().any(char::is_whitespace) {
        return None;
    }
    let parsed = if value.contains("://") {
        url::Url::parse(value)
    } else {
        url::Url::parse(&format!("https://{value}"))
    }
    .ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let s = parsed
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    (!s.is_empty()
        && s.len() <= 253
        && !s.contains('*')
        && !s.contains("..")
        && !s.starts_with('.'))
    .then_some(s)
}

impl Project {
    pub fn valid(&self) -> bool {
        key_ok(&self.id)
            && key_ok(&self.version)
            && name_ok(&self.name)
            && group_color(&self.color).is_some()
            && space_icon(&self.icon).as_ref() == Some(&self.icon)
            && self.links.len() <= 256
            && self.links.iter().all(Link::valid)
            && self.notes.len() <= 128
            && self
                .notes
                .iter()
                .all(|n| name_ok(&n.title) && n.text.len() <= 65536 && !n.text.contains('\0'))
            && self.saved.as_ref().is_none_or(|s| {
                valid_session(s)
                    && s.windows.len() == 1
                    && s.windows[0].spaces.len() == 1
                    && s.active < s.tabs.len()
                    && s.windows[0].place.is_none()
                    && s.windows[0].spaces[0].project.is_none()
                    && s.tabs.iter().all(|t| t.title.chars().count() <= 512)
                    && s.groups
                        .iter()
                        .all(|g| g.name.chars().count() <= 64 && group_color(&g.color).is_some())
            })
    }

    pub fn for_open(&self) -> Option<Session> {
        let mut s = self.saved.clone()?;
        let win = s.windows.first_mut()?;
        let space = win.spaces.first_mut()?;
        space.project = Some(self.id.clone());
        space.name = self.name.clone();
        space.color = self.color.clone();
        space.icon = self.icon.clone();
        Some(s)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub tabs: Vec<usize>,
    pub links: Vec<usize>,
    pub notes: Vec<usize>,
}

impl Selection {
    pub fn filter(self, local: &Project, incoming: &Project) -> Result<Project> {
        fn checked(rows: Vec<usize>, len: usize) -> Result<HashSet<usize>> {
            let count = rows.len();
            let set: HashSet<_> = rows.into_iter().collect();
            if set.len() != count || set.iter().any(|&i| i >= len) {
                return Err(Error::Changed);
            }
            Ok(set)
        }
        if local.id != incoming.id
            || self.tabs.is_empty() && self.links.is_empty() && self.notes.is_empty()
        {
            return Err(Error::Changed);
        }
        let notes = checked(self.notes, incoming.notes.len())?;
        let links = checked(self.links, incoming.links.len())?;
        let tabs = checked(
            self.tabs,
            incoming.saved.as_ref().map_or(0, |s| s.tabs.len()),
        )?;
        let mut out = incoming.clone();
        out.notes = incoming
            .notes
            .iter()
            .enumerate()
            .filter(|(i, _)| notes.contains(i))
            .map(|(_, n)| n.clone())
            .collect();
        out.links = incoming
            .links
            .iter()
            .enumerate()
            .filter(|(i, _)| links.contains(i))
            .map(|(_, n)| n.clone())
            .collect();
        if out.notes.iter().any(|n| local.notes.contains(n))
            || out
                .links
                .iter()
                .any(|l| local.links.iter().any(|old| old.url == l.url))
        {
            return Err(Error::Changed);
        }
        out.saved = if tabs.is_empty() {
            None
        } else {
            let mut s = out.saved.ok_or(Error::Changed)?;
            for (i, t) in s.tabs.iter_mut().enumerate() {
                if !tabs.contains(&i) {
                    t.url.clear();
                } else if local
                    .saved
                    .as_ref()
                    .is_some_and(|v| v.tabs.iter().any(|old| old.url == t.url))
                {
                    return Err(Error::Changed);
                }
            }
            Some(tab_library::snapshot(s)?)
        };
        Ok(out)
    }
}

fn merge_tabs(current: &mut Session, incoming: &Session) -> Result<()> {
    let mut extra = incoming.clone();
    let mut urls: HashSet<_> = current.tabs.iter().map(|t| t.url.clone()).collect();
    for tab in &mut extra.tabs {
        if !urls.insert(tab.url.clone()) {
            tab.url.clear();
        }
        tab.space = None;
        tab.pinned = false;
    }
    if extra.tabs.iter().all(|t| t.url.is_empty()) {
        return Ok(());
    }
    // snapshot разрывает неполные группы разделённого вида. Ни одна старая
    // панель не должна получить в соседи случайную вкладку.
    let mut extra = tab_library::snapshot(extra)?;
    let mut used: HashSet<_> = current
        .groups
        .iter()
        .map(|g| g.id)
        .chain(current.tabs.iter().filter_map(|t| t.group))
        .collect();
    let mut remap = BTreeMap::new();
    let mut next = 1;
    for mut group in extra.groups {
        if remap.contains_key(&group.id) {
            continue;
        }
        while !used.insert(next) {
            next += 1
        }
        remap.insert(group.id, next);
        group.id = next;
        current.groups.push(group);
    }
    for tab in &mut extra.tabs {
        tab.parent = tab
            .parent
            .filter(|i| *i < 500)
            .map(|i| i + current.tabs.len());
        tab.group = tab.group.and_then(|id| remap.get(&id).copied());
    }
    current.tabs.append(&mut extra.tabs);
    current.windows[0].tabs = current.tabs.len();
    *current = tab_library::snapshot(std::mem::take(current))?;
    Ok(())
}

/// Снимок ровно одного пространства. Остальные адреса, служебные страницы
/// и положение окна на экране не должны попасть в проект или в обмен.
pub fn capture(mut s: Session, space: u64) -> Result<Session> {
    let w = s.windows.first_mut().ok_or(Error::Empty)?;
    let first = w.spaces.first().map_or(space, |v| v.id);
    let mut saved = w
        .spaces
        .iter()
        .find(|p| p.id == space)
        .cloned()
        .unwrap_or_default();
    if !w.spaces.is_empty() && saved.id != space {
        return Err(Error::Changed);
    }
    saved.id = space;
    saved.project = None;
    if let Some(active) = saved.active.filter(|i| *i < w.tabs) {
        w.active = active;
        s.active = active;
    }
    w.spaces = vec![saved];
    for t in &mut s.tabs {
        if t.ai || t.space.unwrap_or(first) != space {
            t.url.clear();
        }
        t.space = None;
    }
    tab_library::snapshot(s)
}

#[derive(Debug, Serialize)]
pub struct Card<'a> {
    id: &'a str,
    name: &'a str,
    icon: &'a str,
    color: &'a str,
    updated: u64,
    tabs: usize,
    notes: usize,
}
impl<'a> From<&'a Project> for Card<'a> {
    fn from(p: &'a Project) -> Self {
        Self {
            id: &p.id,
            name: &p.name,
            icon: &p.icon,
            color: &p.color,
            updated: p.updated,
            tabs: p.saved.as_ref().map_or(0, |s| s.tabs.len()),
            notes: p.notes.len(),
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Version<'a> {
    #[serde(flatten)]
    card: Card<'a>,
    version: &'a str,
    links: usize,
}
#[derive(Debug, Serialize)]
pub struct View<'a> {
    extras: &'a materials::Extras,
    branches: &'a BTreeMap<String, Vec<Branch>>,
    revision: u64,
    projects: &'a [Project],
    tasks: &'a BTreeMap<String, Vec<Task>>,
    rules: &'a [Rule],
    by_site: bool,
    previews: bool,
    gestures: bool,
    auto: &'a BTreeSet<String>,
    archived: &'a BTreeSet<String>,
    homes: &'a BTreeMap<String, String>,
    timeline: Vec<Version<'a>>,
}
impl Board {
    pub fn cards(&self) -> Vec<Card<'_>> {
        let mut cards: Vec<_> = self
            .projects
            .iter()
            .filter(|p| !self.archived.contains(&p.id))
            .map(Card::from)
            .collect();
        cards.sort_by_key(|p| std::cmp::Reverse(p.updated));
        cards
    }
    pub fn view(&self) -> View<'_> {
        View {
            branches: &self.branches,
            extras: &self.extras,
            revision: self.revision,
            projects: &self.projects,
            tasks: &self.tasks,
            rules: &self.rules,
            by_site: self.by_site,
            gestures: self.gestures,
            previews: self.previews,
            auto: &self.auto,
            archived: &self.archived,
            homes: &self.homes,
            timeline: self
                .timeline
                .iter()
                .map(|p| Version {
                    card: p.into(),
                    version: &p.version,
                    links: p.links.len(),
                })
                .collect(),
        }
    }

    pub fn load(paths: &Paths) -> Result<Self> {
        let b = read_checked::<Self>(&paths.root.join(FILE), MAX_BYTES)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        b.valid().then_some(b).ok_or(Error::Storage)
    }

    pub(super) fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut domains = HashSet::new();
        self.revision < 1 << 53
            && self.projects.len() <= 64
            && self
                .projects
                .iter()
                .all(|p| p.valid() && ids.insert(p.id.as_str()))
            && self
                .auto
                .iter()
                .chain(&self.archived)
                .all(|id| ids.contains(id.as_str()))
            && self
                .homes
                .iter()
                .all(|(id, url)| ids.contains(id.as_str()) && eligible(url))
            && self.extras.valid(self)
            && self.branches.iter().all(|(id, rows)| {
                let mut unique = HashSet::new();
                ids.contains(id.as_str())
                    && rows.len() <= 24
                    && rows.iter().all(|b| {
                        key_ok(&b.key)
                            && unique.insert(&b.key)
                            && tab_library::name_ok(&b.name)
                            && tab_library::valid_session(&b.pages)
                            && b.pages.windows.len() == 1
                            && b.pages.windows[0].spaces.is_empty()
                    })
            })
            && self.tasks.values().map(Vec::len).sum::<usize>() <= 2048
            && self
                .tasks
                .iter()
                .all(|(id, items)| ids.contains(id.as_str()) && tasks::valid_board(items))
            && self.timeline.len() <= HISTORY
            && self
                .timeline
                .iter()
                .all(|p| ids.contains(p.id.as_str()) && p.valid())
            && self.pins.len() <= 12
            && self.pins.iter().all(Link::valid)
            && self.rules.len() <= 128
            && self.rules.iter().all(|r| {
                host(&r.host).as_ref() == Some(&r.host)
                    && domains.insert(&r.host)
                    && (r.project.is_empty() || ids.contains(r.project.as_str()))
                    && (r.group.is_empty() || name_ok(&r.group))
                    && !(r.group.is_empty() && r.project.is_empty())
            })
    }

    pub fn get(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn rule(&self, site: &str) -> Option<&Rule> {
        self.rules
            .iter()
            .filter(|r| !self.archived.contains(&r.project))
            .filter(|r| {
                r.host == site
                    || (r.subdomains
                        && site.strip_suffix(&r.host).is_some_and(|s| s.ends_with('.')))
            })
            .max_by_key(|r| r.host.len())
    }

    fn unique(&self, id: &str, name: &str) -> Result<()> {
        if !name_ok(name) {
            return Err(Error::Name);
        }
        if self
            .projects
            .iter()
            .any(|p| p.id != id && p.name.to_lowercase() == name.to_lowercase())
        {
            return Err(Error::Exists);
        }
        Ok(())
    }

    /// При замене с несовпадающей версией оставляем рядом независимую
    /// копию локального проекта. Все изменения — одной записью доски.
    pub fn accept(&mut self, paths: &Paths, incoming: &Project, copy: bool) -> Result<()> {
        self.commit(paths, self.revision, |board| {
            if !incoming.valid() {
                return Err(Error::Changed);
            }
            let existing = board.projects.iter().position(|p| p.id == incoming.id);
            let mut item = incoming.clone();
            if copy {
                item = board.duplicate(item)?;
            } else if let Some(i) = existing {
                if board.projects[i] == item {
                    return Ok(());
                }
                board.unique(&item.id, &item.name)?;
                let saved = board.duplicate(board.projects[i].clone())?;
                // В ещё открытом окне могут остаться предыдущие вкладки.
                board.auto.remove(&item.id);
                board.projects[i] = item;
                board.projects.push(saved);
                return Ok(());
            }
            board.unique("", &item.name)?;
            board.projects.push(item);
            Ok(())
        })
    }

    /// В спорных местах оставляем местное расположение. Добавляем отсутствующие
    /// адреса и все отличающиеся заметки, включая одноимённые правки.
    pub fn merge_project(&mut self, paths: &Paths, incoming: &Project) -> Result<()> {
        self.commit(paths, self.revision, |board| {
            if !incoming.valid() || board.archived.contains(&incoming.id) {
                return Err(Error::Changed);
            }
            let local = board.touch(&incoming.id)?;
            for note in &incoming.notes {
                if !local.notes.contains(note) {
                    local.notes.push(note.clone());
                }
            }
            for link in &incoming.links {
                if !local.links.iter().any(|l| l.url == link.url) {
                    local.links.push(link.clone());
                }
            }
            if let Some(extra) = &incoming.saved {
                if let Some(current) = &mut local.saved {
                    merge_tabs(current, extra)?;
                } else {
                    local.saved = Some(extra.clone());
                }
            }
            board.auto.remove(&incoming.id);
            Ok(())
        })
    }

    fn duplicate(&self, mut p: Project) -> Result<Project> {
        let base = p.name.chars().take(55).collect::<String>();
        for i in 2..=67 {
            let name = format!("{} ({i})", base.trim());
            if self.unique("", &name).is_ok() {
                p.id = key()?;
                p.version = key()?;
                p.name = name;
                p.updated = now_secs();
                return Ok(p);
            }
        }
        Err(Error::Limit)
    }

    fn touch(&mut self, id: &str) -> Result<&mut Project> {
        let p = self
            .projects
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(Error::Changed)?;
        p.version = key()?;
        p.updated = now_secs();
        Ok(p)
    }

    fn edit(&mut self, edit: Edit, snapshot: Option<Session>) -> Result<Option<String>> {
        match edit {
            Edit::Collect { source, quote, to } => self.collect(source, quote, to)?,
            Edit::Attach { id, to } => self.attach(&id, to)?,
            Edit::Bundle { ids, together } => self.bundle(&ids, together)?,
            Edit::SaveDesk {
                target, replace, ..
            } => {
                if !replace && self.extras.desks.iter().any(|d| d.target == target) {
                    return Err(Error::Exists);
                }
                self.set_desk(materials::Desk {
                    target,
                    pages: snapshot.ok_or(Error::Empty)?,
                    saved: now_secs(),
                })?;
            }
            Edit::Preferences { id, home, auto } => {
                self.get(&id).ok_or(Error::Changed)?;
                if home.is_empty() {
                    self.homes.remove(&id);
                } else if eligible(&home) {
                    self.homes.insert(id.clone(), home);
                } else {
                    return Err(Error::Name);
                }
                if auto {
                    self.auto.insert(id);
                } else {
                    self.auto.remove(&id);
                }
            }
            Edit::Archive { id, archived } => {
                self.get(&id).ok_or(Error::Changed)?;
                if archived {
                    self.archived.insert(id);
                } else {
                    self.archived.remove(&id);
                }
            }
            Edit::Restore { id, version } => {
                let mut copy = self
                    .timeline
                    .iter()
                    .find(|p| p.id == id && p.version == version)
                    .cloned()
                    .ok_or(Error::Changed)?;
                self.unique(&id, &copy.name)?;
                let dest = self.touch(&id)?;
                copy.version.clone_from(&dest.version);
                copy.updated = dest.updated;
                *dest = copy;
                self.auto.remove(&id);
            }
            Edit::Task { id, task } => self.put_task(&id, task)?,
            Edit::MoveTask {
                id,
                task,
                lane,
                before,
            } => self.move_task(&id, &task, lane, before)?,
            Edit::Template {
                name,
                icon,
                color,
                template,
                english,
            } => {
                let id = self
                    .edit(Edit::Create { name, icon, color }, None)?
                    .ok_or(Error::Storage)?;
                self.fill_template(&id, template, english)?;
                return Ok(Some(id));
            }
            Edit::Create { name, icon, color } => {
                self.unique("", &name)?;
                let id = key()?;
                self.auto.insert(id.clone());
                self.projects.push(Project {
                    id: id.clone(),
                    version: key()?,
                    name,
                    color,
                    icon,
                    notes: vec![],
                    links: vec![],
                    saved: None,
                    updated: now_secs(),
                });
                return Ok(Some(id));
            }
            Edit::Style {
                id,
                name,
                icon,
                color,
            } => {
                self.unique(&id, &name)?;
                let p = self.touch(&id)?;
                (p.name, p.icon, p.color) = (name, icon, color);
            }
            Edit::Note {
                id,
                index,
                title,
                text,
            } => {
                if !name_ok(&title) {
                    return Err(Error::Name);
                }
                let p = self.touch(&id)?;
                let note = Note { title, text };
                if let Some(i) = index {
                    *p.notes.get_mut(i).ok_or(Error::Changed)? = note
                } else {
                    p.notes.push(note)
                }
            }
            Edit::Bookmark { id, link } => add_link(&mut self.touch(&id)?.links, link)?,
            Edit::Capture { id } => self.touch(&id)?.saved = Some(snapshot.ok_or(Error::Empty)?),
            Edit::Rules {
                mut rules,
                by_site,
                gestures,
                previews,
            } => {
                let mut used = HashSet::new();
                for r in &mut rules {
                    r.host = host(&r.host).ok_or(Error::Name)?;
                    if !used.insert(r.host.clone()) {
                        return Err(Error::Exists);
                    }
                }
                (self.rules, self.by_site, self.gestures, self.previews) =
                    (rules, by_site, gestures, previews);
            }
            Edit::Pin { link } => add_link(&mut self.pins, link)?,
            Edit::Unpin { url } => self.pins.retain(|l| l.url != url),
        }
        Ok(None)
    }

    pub fn keep_branch(
        &mut self,
        paths: &Paths,
        revision: u64,
        project: &str,
        name: &str,
        pages: Session,
    ) -> Result<()> {
        self.commit(paths, revision, |b| {
            if !tab_library::name_ok(name) {
                return Err(Error::Name);
            }
            if b.archived.contains(project) || b.get(project).is_none() {
                return Err(Error::Changed);
            }
            let rows = b.branches.entry(project.to_owned()).or_default();
            if rows.iter().any(|v| v.name.eq_ignore_ascii_case(name)) {
                return Err(Error::Exists);
            }
            rows.insert(
                0,
                Branch {
                    key: key()?,
                    name: name.to_owned(),
                    pages,
                },
            );
            Ok(())
        })
    }

    pub fn autosave(
        &mut self,
        paths: &Paths,
        snapshots: BTreeMap<String, Session>,
    ) -> Result<bool> {
        let updates: Vec<_> = snapshots
            .into_iter()
            .filter(|(id, new)| {
                self.auto.contains(id)
                    && !self.archived.contains(id)
                    && self.get(id).is_some_and(|p| {
                        p.saved.as_ref().is_none_or(|old| {
                            old.active != new.active || !tab_library::same_layout(old, new)
                        })
                    })
            })
            .collect();
        if updates.is_empty() {
            return Ok(false);
        }
        self.commit(paths, self.revision, |board| {
            for (id, new) in updates {
                board.touch(&id)?.saved = Some(new);
            }
            Ok(true)
        })
    }

    pub fn change(
        &mut self,
        paths: &Paths,
        revision: u64,
        edit: Edit,
        snapshot: Option<Session>,
    ) -> Result<Option<String>> {
        self.commit(paths, revision, |b| b.edit(edit, snapshot))
    }

    pub(super) fn for_archive(&self) -> Self {
        Self {
            projects: self.projects.clone(),
            branches: self.branches.clone(),
            extras: {
                let mut extras = self.extras.clone();
                extras.materials.retain(|m| !m.image);
                extras
            },
            tasks: self.tasks.clone(),
            rules: self.rules.clone(),
            by_site: self.by_site,
            homes: self.homes.clone(),
            auto: self.auto.clone(),
            archived: self.archived.clone(),
            timeline: self.timeline.clone(),
            ..Self::default()
        }
    }

    pub(super) fn import(&mut self, other: Self) -> Result<usize> {
        if !other.valid() {
            return Err(Error::Backup);
        }
        let mut added = 0;
        for mut p in other.projects {
            if let Some(local) = self.get(&p.id) {
                // Разные версии одного проекта можно выбрать в истории после импорта.
                if local.version != p.version
                    && !self
                        .timeline
                        .iter()
                        .any(|v| v.id == p.id && v.version == p.version)
                {
                    self.timeline.insert(0, p);
                    added += 1;
                }
                continue;
            }
            if self.unique("", &p.name).is_err() {
                p.name = self.duplicate(p.clone())?.name;
            }
            if other.auto.contains(&p.id) {
                self.auto.insert(p.id.clone());
            }
            if other.archived.contains(&p.id) {
                self.archived.insert(p.id.clone());
            }
            if let Some(home) = other.homes.get(&p.id) {
                self.homes.insert(p.id.clone(), home.clone());
            }
            self.projects.push(p);
            added += 1;
        }
        for (id, branches) in other.branches {
            let dest = self.branches.entry(id).or_default();
            for branch in branches {
                if !dest.iter().any(|b| b.key == branch.key) {
                    dest.push(branch);
                    added += 1;
                }
            }
        }
        for (id, incoming) in other.tasks {
            let list = self.tasks.entry(id).or_default();
            for task in incoming {
                if !list.iter().any(|t| t.id == task.id) {
                    list.push(task);
                    added += 1;
                }
            }
        }
        added += self.extras.import(other.extras);
        for r in other.rules {
            if !self.rules.iter().any(|old| old.host == r.host) {
                self.rules.push(r);
                added += 1;
            }
        }
        if other.by_site && !self.by_site {
            self.by_site = true;
            added += 1;
        }
        for v in other.timeline {
            if self.get(&v.id).is_some_and(|p| p.version != v.version)
                && !self
                    .timeline
                    .iter()
                    .any(|old| v.id == old.id && v.version == old.version)
                && self.timeline.iter().filter(|old| old.id == v.id).count() < PER_PROJECT
                && self.timeline.len() < HISTORY
            {
                self.timeline.push(v);
                added += 1;
            }
        }
        if added > 0 {
            self.revision += 1;
            self.compact()?;
        }
        Ok(added)
    }
    pub(super) fn save_import(&mut self, paths: &Paths) -> Result<()> {
        write_bytes(&paths.root.join(FILE), &self.compact()?).map_err(|_| Error::Storage)
    }

    fn compact(&mut self) -> Result<Vec<u8>> {
        let history = std::mem::take(&mut self.timeline);
        let mut used = serde_json::to_vec(self).map_err(|_| Error::Storage)?.len() as u64;
        if used > CURRENT_BYTES {
            return Err(Error::Limit);
        }
        let mut per = BTreeMap::new();
        // Храним свежие версии. Ограничения на историю не мешают записать сам проект.
        for old in history {
            let count = per.entry(old.id.clone()).or_insert(0);
            if *count >= PER_PROJECT {
                continue;
            }
            let size = serde_json::to_vec(&old).map_err(|_| Error::Storage)?.len() as u64 + 1;
            if used + size + 32 > MAX_BYTES {
                break;
            }
            used += size;
            *count += 1;
            self.timeline.push(old);
            if self.timeline.len() == HISTORY {
                break;
            }
        }
        if !self.valid() {
            return Err(Error::Limit);
        }
        serde_json::to_vec(self).map_err(|_| Error::Storage)
    }

    pub(super) fn commit<T>(
        &mut self,
        paths: &Paths,
        revision: u64,
        apply: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        if self.revision != revision {
            return Err(Error::Changed);
        }
        let mut next = self.clone();
        let value = apply(&mut next)?;
        next.journal(self);
        next.revision += 1;
        for old in &self.projects {
            if next.get(&old.id).is_some_and(|p| p.version != old.version) {
                next.timeline.insert(0, old.clone());
            }
        }
        let bytes = next.compact()?;
        write_bytes(&paths.root.join(FILE), &bytes).map_err(|_| Error::Storage)?;
        *self = next;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::session::{SavedSpace, SavedTab, SavedWindow};

    #[test]
    fn exact_site_has_priority_and_domain_suffix_requires_a_dot() {
        let mut b = Board::default();
        for (domain, label) in [("example.com", "all"), ("news.example.com", "news")] {
            b.rules.push(Rule {
                host: domain.into(),
                group: label.into(),
                project: String::new(),
                subdomains: true,
            });
        }
        assert!(b.valid());
        assert_eq!(
            host("HTTPS://ExAmple.com:443/x?v=1").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            host("https://пример.рф/").as_deref(),
            Some("xn--e1afmkfd.xn--p1ai")
        );
        assert!(host("file:///C:/test").is_none());
        assert!(host("https://somebody@site.example/").is_none());
        assert_eq!(
            b.rule("docs.news.example.com").map(|r| r.group.as_str()),
            Some("news")
        );
        assert!(b.rule("notexample.com").is_none());
        assert!(b.rule("example.com.something.test").is_none());
    }

    #[test]
    fn failed_or_stale_edits_preserve_notes_and_saved_work() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths::open(d.path().join("test"))?;
        let mut b = Board::load(&paths)?;
        let create = || Edit::Create {
            name: "Work".into(),
            icon: "W".into(),
            color: "purple".into(),
        };
        let id = b.change(&paths, 0, create(), None)?.unwrap_or_default();
        assert_eq!(b.change(&paths, 0, create(), None), Err(Error::Changed));
        assert_eq!(b.change(&paths, 1, create(), None), Err(Error::Exists));
        b.change(
            &paths,
            1,
            Edit::Note {
                id: id.clone(),
                title: "Plan".into(),
                text: "example".into(),
                index: None,
            },
            None,
        )?;
        let previous = b.clone();
        let bad = Link {
            title: "Bad link".into(),
            url: "javascript:void(0)".into(),
        };
        assert!(
            b.change(&paths, 2, Edit::Bookmark { id, link: bad }, None)
                .is_err()
        );
        assert_eq!(b, previous);
        assert_eq!(Board::load(&paths)?, previous);
        Ok(())
    }

    #[test]
    fn project_merge_keeps_both_edits_and_reassigns_groups() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::open(dir.path().join("test"))?;
        let mut b = Board::default();
        let id = b
            .change(
                &paths,
                0,
                Edit::Create {
                    name: "Project".into(),
                    icon: "".into(),
                    color: "purple".into(),
                },
                None,
            )?
            .ok_or(Error::Changed)?;
        let sample = |host: &str| -> anyhow::Result<Session> {
            Ok(serde_json::from_value(serde_json::json!({
                "tabs":[{"url":"https://common.test","title":"A","group":1,"split":0.5},
                        {"url":format!("https://{host}.test"),"title":"B","group":1}],
                "active":0,"windows":[{"tabs":2,"spaces":[{"id":2}]}],
                "groups":[{"id":1,"name":host,"color":"blue"}]
            }))?)
        };
        b.autosave(&paths, BTreeMap::from([(id.clone(), sample("local")?)]))?;
        b.change(
            &paths,
            b.revision,
            Edit::Note {
                id: id.clone(),
                title: "Plan".into(),
                text: "My text".into(),
                index: None,
            },
            None,
        )?;
        let before = b.projects[0].clone();
        let mut other = before.clone();
        other.saved = Some(sample("other")?);
        other.notes[0].text = "Other text".into();
        other.links.push(Link {
            title: "Doc".into(),
            url: "https://docs.test/".into(),
        });
        let pick = |tabs| {
            Selection {
                notes: vec![0],
                links: vec![],
                tabs,
            }
            .filter(&before, &other)
        };
        assert!(pick(vec![0]).is_err());
        assert!(pick(vec![1, 1]).is_err());
        assert!(pick(vec![2]).is_err());
        let filtered = pick(vec![1])?;
        assert!(filtered.links.is_empty());
        assert_eq!(filtered.notes, other.notes);
        let selected = filtered.saved.as_ref().ok_or(Error::Changed)?;
        assert_eq!(selected.tabs.len(), 1);
        assert_eq!(selected.tabs[0].url, "https://other.test");
        assert!(selected.tabs[0].split.is_none());
        assert!(filtered.valid());
        b.merge_project(&paths, &other)?;
        assert_eq!(b.timeline[0], before);
        assert!(!b.auto.contains(&id));
        let p = &b.projects[0];
        let saved = p.saved.as_ref().ok_or(Error::Changed)?;
        assert_eq!(p.notes.len(), 2);
        assert_eq!(saved.tabs.len(), 3);
        assert_eq!(saved.tabs[0].split, Some(0.5));
        assert_eq!(saved.tabs[2].split, None);
        assert_ne!(saved.tabs[1].group, saved.tabs[2].group);
        b.merge_project(&paths, &other)?;
        assert_eq!(b.projects[0].notes.len(), 2);
        assert_eq!(b.projects[0].links.len(), 1);
        assert_eq!(b, Board::load(&paths)?);
        Ok(())
    }

    #[test]
    fn versioned_autosave_and_archive_are_local_and_reversible() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::open(dir.path().join("test"))?;
        let mut b = Board::default();
        let id = b
            .change(
                &paths,
                0,
                Edit::Create {
                    name: "Test".into(),
                    icon: "".into(),
                    color: "purple".into(),
                },
                None,
            )?
            .unwrap_or_default();
        assert!(b.auto.contains(&id));
        let sample = |n: usize| -> anyhow::Result<_> {
            let mut s: Session = serde_json::from_value(
                serde_json::json!({"tabs":[{"url":format!("https://example.test/{n}"),"title":"A","alias":"Custom"}],"active":0,"windows":[{"tabs":1,"spaces":[{"id":2}]}]}),
            )?;
            s.tabs[0].space = Some(2);
            Ok(BTreeMap::from([(id.clone(), capture(s, 2)?)]))
        };
        assert!(b.autosave(&paths, sample(1)?)?);
        assert!(!b.autosave(&paths, sample(1)?)?);
        let before = b.clone();
        assert!(
            b.change(
                &paths,
                b.revision,
                Edit::Preferences {
                    id: id.clone(),
                    home: "file:///not-allowed".into(),
                    auto: false
                },
                None
            )
            .is_err()
        );
        assert_eq!(b, before);
        for n in 2..18 {
            assert!(b.autosave(&paths, sample(n)?)?);
        }
        assert_eq!(b.timeline.len(), PER_PROJECT);
        b.change(
            &paths,
            b.revision,
            Edit::Archive {
                id: id.clone(),
                archived: true,
            },
            None,
        )?;
        assert!(!b.autosave(&paths, sample(19)?)?);
        assert!(b.cards().is_empty());
        b.change(
            &paths,
            b.revision,
            Edit::Archive {
                id: id.clone(),
                archived: false,
            },
            None,
        )?;
        let version = b.timeline[0].version.clone();
        let prev = b.timeline[0].saved.clone();
        b.change(
            &paths,
            b.revision,
            Edit::Restore {
                id: id.clone(),
                version,
            },
            None,
        )?;
        assert_eq!(b.projects[0].saved, prev);
        assert!(!b.auto.contains(&id));
        assert_eq!(Board::load(&paths)?, b);
        let mut old = serde_json::to_value(&b)?;
        if let Some(o) = old.as_object_mut() {
            o.remove("timeline");
        }
        let old: Board = serde_json::from_value(old)?;
        assert!(old.auto.is_empty() && old.timeline.is_empty());
        Ok(())
    }

    #[test]
    fn capture_keeps_only_the_selected_workspace_and_http_tabs() -> Result<()> {
        let mut s = Session::default();
        s.windows.push(SavedWindow {
            tabs: 6,
            active: 0,
            spaces: vec![
                SavedSpace {
                    id: 1,
                    ..Default::default()
                },
                SavedSpace {
                    id: 2,
                    active: Some(2),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        for (url, space) in [
            ("https://other.invalid", None),
            ("https://app.test/a", Some(2)),
            ("https://app.test/b", Some(2)),
            ("silqo://newtab", Some(2)),
            ("https://assistant.test/private", Some(2)),
            ("https://user:pass@credentials.test/", Some(2)),
        ] {
            s.tabs.push(SavedTab {
                parent: None,
                url: url.into(),
                space,
                title: String::new(),
                ai: false,
                no_sleep: false,
                volume: 100,
                pinned: false,
                group: None,
                split: None,
                alias: String::new(),
                panes: None,
                pane_layout: None,
            });
        }
        s.tabs[1].split = Some(0.42);
        s.tabs[4].ai = true;
        let picked = capture(s, 2)?;
        assert_eq!(picked.tabs.len(), 2);
        assert_eq!(picked.tabs[0].split, Some(0.42));
        assert_eq!(picked.active, 1);
        assert!(
            picked
                .tabs
                .iter()
                .all(|t| t.url.starts_with("https://app.test/"))
        );
        assert!(picked.windows[0].spaces[0].project.is_none());
        Ok(())
    }
}
