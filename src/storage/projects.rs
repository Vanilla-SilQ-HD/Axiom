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
use std::collections::HashSet;

const FILE: &str = "projects.json";
const MAX_BYTES: u64 = 8 << 20;
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub revision: u64,
    pub projects: Vec<Project>,
    pub rules: Vec<Rule>,
    pub by_site: bool,
    pub gestures: bool,
    pub previews: bool,
    pub pins: Vec<Link>,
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

fn key_ok(id: &str) -> bool {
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

impl Board {
    pub fn load(paths: &Paths) -> Result<Self> {
        let b = read_checked::<Self>(&paths.root.join(FILE), MAX_BYTES)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        b.valid().then_some(b).ok_or(Error::Storage)
    }

    fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut domains = HashSet::new();
        self.revision < 1 << 53
            && self.projects.len() <= 64
            && self
                .projects
                .iter()
                .all(|p| p.valid() && ids.insert(p.id.as_str()))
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
                board.projects[i] = item;
                board.projects.push(saved);
                return Ok(());
            }
            board.unique("", &item.name)?;
            board.projects.push(item);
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
            Edit::Create { name, icon, color } => {
                self.unique("", &name)?;
                let id = key()?;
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

    pub fn change(
        &mut self,
        paths: &Paths,
        revision: u64,
        edit: Edit,
        snapshot: Option<Session>,
    ) -> Result<Option<String>> {
        self.commit(paths, revision, |b| b.edit(edit, snapshot))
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
        next.revision += 1;
        if !next.valid() {
            return Err(Error::Limit);
        }
        let bytes = serde_json::to_vec(&next).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Limit);
        }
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
                url: url.into(),
                space,
                title: String::new(),
                ai: false,
                no_sleep: false,
                volume: 100,
                pinned: false,
                group: None,
                split: None,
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
