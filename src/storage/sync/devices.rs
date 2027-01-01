//! Не меняем формат библиотек v1. Устройства, обмен вкладками и предлагаемые
//! изменения используют отдельный набор файлов. Записывает только их владелец.
use super::{Client, Error, MAX_BATCH, MAX_DEVICES, Result, Target, digest, folder, valid_id};
use crate::{
    settings::Settings,
    storage::{
        archive::personal::{palette, portable},
        import::axiom::allowed,
        notebook::random_id,
        now_secs,
        projects::{Board, Link, Project},
    },
    system::power::Energy,
    tabs::Tab,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};
use zeroize::Zeroizing;

const LIFETIME: u64 = 7 * 24 * 3600;
const LIMIT: usize = 10 << 20;
pub const TAB_LIMIT: usize = 100;

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub name: String,
    pub receive: bool,
    pub tabs: bool,
    pub settings: bool,
    pub themes: bool,
    pub projects: bool,
    pub startup: bool,
}
impl Options {
    pub fn enabled(&self) -> bool {
        self.receive || self.tabs || self.settings || self.themes || self.projects
    }
    pub fn valid(&self) -> bool {
        valid_label(&self.name)
    }
}
fn valid_label(name: &str) -> bool {
    name.chars().count() <= 40 && !name.chars().any(char::is_control)
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    memory_saver: bool,
    energy_saver: Energy,
    appearance: Map<String, Value>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Theme(Map<String, Value>);

fn theme_value(k: &str, v: &Value) -> bool {
    (palette(k, v) && !(k == "bgKind" && v == "image"))
        || (k == "myThemes" && portable(k, v))
        || (k == "preset" && allowed(k, v))
}
fn preference(k: &str, v: &Value) -> bool {
    k != "myThemes" && k != "preset" && !palette(k, v) && (portable(k, v) || allowed(k, v))
}
fn values(settings: &Settings, test: fn(&str, &Value) -> bool) -> Map<String, Value> {
    settings
        .appearance
        .iter()
        .filter(|(k, v)| test(k, v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

impl Preferences {
    pub fn collect(settings: &Settings) -> Self {
        Self {
            memory_saver: settings.memory_saver,
            energy_saver: settings.energy_saver,
            appearance: values(settings, preference),
        }
    }
    fn valid(&self) -> bool {
        self.appearance.iter().all(|(k, v)| preference(k, v))
    }
    pub fn apply(&self, settings: &mut Settings) {
        settings.memory_saver = self.memory_saver;
        settings.energy_saver = self.energy_saver;
        settings.appearance.extend(self.appearance.clone());
    }
}

impl Theme {
    pub fn collect(settings: &Settings) -> Self {
        Self(values(settings, theme_value))
    }
    fn valid(&self) -> bool {
        self.0.iter().all(|(k, v)| theme_value(k, v))
    }
    pub fn apply(&self, settings: &mut Settings) {
        settings.appearance.extend(self.0.clone());
    }
}

pub fn tab_link(tab: &Tab) -> Option<Link> {
    if tab.private || tab.ai {
        return None;
    }
    let link = Link {
        title: tab
            .title
            .chars()
            .filter(|c| !c.is_control())
            .take(360)
            .collect(),
        url: tab.url.clone(),
    };
    link.valid().then_some(link)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub id: String,
    pub to: String,
    pub link: Link,
    pub sent: u64,
}
impl Delivery {
    pub fn new(to: String, link: Link) -> Result<Self> {
        if !valid_id(&to) || !link.valid() {
            return Err(Error::Changed);
        }
        Ok(Self {
            id: random_id().map_err(|_| Error::Storage)?,
            to,
            link,
            sent: now_secs(),
        })
    }
    pub fn live(&self) -> bool {
        let now = now_secs();
        self.sent <= now + 86400 && now.saturating_sub(self.sent) < LIFETIME
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shared {
    pub name: String,
    pub receive: bool,
    pub tabs: Vec<Link>,
    pub projects: Vec<Project>,
    pub settings: Option<Preferences>,
    pub theme: Option<Theme>,
    pub messages: Vec<Delivery>,
}

impl Shared {
    pub fn current<'a>(
        opts: &Options,
        settings: &Settings,
        board: Option<&Board>,
        tabs: impl Iterator<Item = &'a Tab>,
    ) -> Result<Self> {
        let mut active = HashSet::new();
        let data = Self {
            name: opts.name.trim().to_owned(),
            receive: opts.receive,
            tabs: if opts.tabs {
                tabs.filter_map(tab_link)
                    .filter(|l| active.insert(l.url.clone()))
                    .take(TAB_LIMIT)
                    .collect()
            } else {
                vec![]
            },
            projects: if opts.projects {
                board.ok_or(Error::Storage)?.projects.clone()
            } else {
                vec![]
            },
            settings: opts.settings.then(|| Preferences::collect(settings)),
            theme: opts.themes.then(|| Theme::collect(settings)),
            messages: vec![],
        };
        data.validate()?;
        Ok(data)
    }

    fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        if valid_label(&self.name)
            && self.tabs.len() <= TAB_LIMIT
            && self.tabs.iter().all(Link::valid)
            && self.messages.len() <= 64
            && self.messages.iter().all(|m| {
                valid_id(&m.id)
                    && ids.insert(&m.id)
                    && valid_id(&m.to)
                    && m.link.valid()
                    && m.sent < (1 << 53)
            })
            && self.projects.len() <= 64
            && self.projects.iter().all(|p| p.valid() && ids.insert(&p.id))
            && self.settings.as_ref().is_none_or(Preferences::valid)
            && self.theme.as_ref().is_none_or(Theme::valid)
        {
            Ok(())
        } else {
            Err(Error::Format)
        }
    }

    pub fn restrict(&mut self, options: &Options, me: &str) {
        self.messages
            .retain(|d| options.receive && d.to == me && d.live());
        if !options.tabs {
            self.tabs.clear();
        }
        if !options.projects {
            self.projects.clear();
        }
        if !options.settings {
            self.settings = None;
        }
        if !options.themes {
            self.theme = None;
        }
    }
    pub fn visible(&self) -> bool {
        self.receive
            || !self.name.is_empty()
            || !self.tabs.is_empty()
            || !self.projects.is_empty()
            || !self.messages.is_empty()
            || self.theme.is_some()
            || self.settings.is_some()
    }
}

pub struct Peer {
    size: usize,
    pub hash: String,
    pub shared: Shared,
}
pub type Peers = BTreeMap<String, Arc<Peer>>;

pub struct Transfer {
    pub data: Shared,
    pub options: Options,
    pub previous: Peers,
    pub message: Option<Delivery>,
}

impl Client {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn devices(&self, transfer: Transfer) -> Result<Peers> {
        self.running()?;
        let Transfer {
            mut data,
            previous,
            options,
            message,
        } = transfer;
        let dir = match &self.target {
            Target::Folder(root) => Some(root.join("devices-v2")),
            _ => None,
        };
        let mut ids = match (&self.target, &dir) {
            (Target::Server(s), _) => s.list(2)?,
            (Target::Folder(root), Some(path)) => {
                folder::list(root)?;
                folder::list(path)?
            }
            _ => return Err(Error::Folder),
        };
        if ids.len() > MAX_DEVICES || (ids.len() == MAX_DEVICES && !ids.contains(&self.id)) {
            return Err(Error::Limit);
        }
        ids.sort();
        if ids.windows(2).any(|p| p[0] == p[1]) || !ids.iter().all(|s| valid_id(s)) {
            return Err(Error::Format);
        }
        let mut others = Peers::new();
        let mut prior = None;
        let mut unchanged = None;
        let mut total = 0usize;
        for id in ids {
            self.running()?;
            let old = previous.get(&id);
            let bytes = match (&self.target, &dir) {
                (Target::Folder(_), Some(path)) => Some(folder::get(path, &id)?),
                (Target::Server(s), _) => s.get(2, &id, old.map(|p| &p.hash))?,
                _ => return Err(Error::Folder),
            };
            let Some(bytes) = bytes else {
                let peer = old.ok_or(Error::Changed)?;
                total += peer.size;
                if total > MAX_BATCH {
                    return Err(Error::Limit);
                }
                others.insert(id, peer.clone());
                continue;
            };
            if bytes.len() > LIMIT {
                return Err(Error::Limit);
            }
            if id != self.id {
                total += bytes.len();
            }
            if total > MAX_BATCH {
                return Err(Error::Limit);
            }
            let hash = digest(&bytes);
            if let Some(peer) = old.filter(|p| p.hash == hash) {
                others.insert(id, peer.clone());
                continue;
            }
            let clear = self.open(2, &id, &bytes)?;
            let mut item: Shared = serde_json::from_slice(&clear).map_err(|_| Error::Format)?;
            item.validate()?;
            if id == self.id {
                prior = Some(hash);
                unchanged = Some(digest(&clear));
                if options.receive {
                    data.messages = item.messages.into_iter().filter(Delivery::live).collect();
                }
            } else {
                item.restrict(&options, &self.id);
                others.insert(
                    id,
                    Arc::new(Peer {
                        hash,
                        shared: item,
                        size: bytes.len(),
                    }),
                );
            }
        }
        if let Some(msg) = message {
            if !options.receive || !others.get(&msg.to).is_some_and(|p| p.shared.receive) {
                return Err(Error::Changed);
            }
            if data.messages.len() >= 64 {
                return Err(Error::Limit);
            }
            data.messages.push(msg);
        }
        data.validate()?;
        let plain = Zeroizing::new(serde_json::to_vec(&data).map_err(|_| Error::Format)?);
        if plain.len() > LIMIT {
            return Err(Error::Limit);
        }
        if unchanged != Some(digest(&plain)) {
            let bytes = self.seal(2, &plain)?;
            if bytes.len() > LIMIT || total + bytes.len() > MAX_BATCH {
                return Err(Error::Limit);
            }
            self.running()?;
            match (&self.target, &dir) {
                (Target::Folder(_), Some(path)) => {
                    folder::put(path, &self.id, &bytes, prior.as_ref())?
                }
                (Target::Server(s), _) => s.put(2, &self.id, &bytes, prior.as_ref())?,
                _ => return Err(Error::Folder),
            }
        }
        Ok(others)
    }
}
