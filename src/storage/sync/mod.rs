//! Обмен Silqo. Один зашифрованный снимок на устройство в общей папке
//! или на личном сервере. Сетевой поток работает только с копией данных,
//! по выбору пользователя подключение можно сохранить под защитой ОС.

mod connection;
pub mod desks;
pub mod devices;
mod folder;
pub mod journal;
pub mod reading;
pub mod undo;
pub mod workspace;
pub use connection::{Connection, Filter, Remember};
mod server;

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::{
    Paths,
    backup::{Backup, Counts, Plan, Preview},
    bookmarks::Bookmarks,
    notebook::{Entry, Notebook, random_id},
    passwords::Secret,
    profiles::read_checked,
    tab_library::Library,
    write_json_compact,
};
use crate::settings::Settings;

const MAX_DEVICES: usize = 16;
const MAX_FILE: usize = 32 << 20;
const MAX_BATCH: usize = 64 << 20;
const MAGIC: &[u8] = b"SILQO1\0";
const NONCE: usize = 12;

#[derive(Debug, Copy, Clone, Serialize, thiserror::Error, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    #[error("обновите сервер Silqo Sync для обмена между устройствами")]
    Upgrade,
    #[error("не удалось прочитать или записать данные профиля")]
    Storage,
    #[error("системное хранилище ключей недоступно")]
    Vault,
    #[error("проверьте папку")]
    Folder,
    #[error("задан некорректный адрес сервера")]
    Address,
    #[error("сервер недоступен")]
    Network,
    #[error("сервер отказал в доступе")]
    Auth,
    #[error("некорректный формат данных")]
    Format,
    #[error("неверный ключ или повреждённый файл")]
    Key,
    #[error("слишком много устройств или данных")]
    Limit,
    #[error("во время обмена данные изменились")]
    Changed,
    #[error("включите необходимые функции профиля для выбранных категорий")]
    Modules,
    #[error("обмен отключён")]
    Stopped,
}

type Result<T> = std::result::Result<T, Error>;

/// Случайный номер устройства создаётся отдельно для каждого профиля.
fn device(paths: &Paths) -> Result<String> {
    let path = paths.root.join("sync-device.json");
    match read_checked::<String>(&path, 128).map_err(|_| Error::Storage)? {
        Some(id) if valid_id(&id) => Ok(id),
        Some(_) => Err(Error::Storage),
        None => {
            let id = random_id().map_err(|_| Error::Storage)?;
            write_json_compact(&path, &id).map_err(|_| Error::Storage)?;
            Ok(id)
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    library: Backup,
    entries: Vec<Entry>,
}

impl Filter {
    fn includes(self, entry: &Entry) -> bool {
        if entry.body.is_some() {
            self.notes
        } else {
            self.reading
        }
    }
}

impl Snapshot {
    #[cfg(test)]
    fn current(paths: &Paths, marks: &Bookmarks, settings: &Settings) -> Result<Self> {
        Self::selected(paths, marks, settings, Filter::default())
    }

    pub fn selected(
        paths: &Paths,
        marks: &Bookmarks,
        settings: &Settings,
        filter: Filter,
    ) -> Result<Self> {
        let lib = if filter.collections || filter.sessions {
            Library::load(paths).map_err(|_| Error::Storage)?
        } else {
            Library::default()
        };
        let mut entries = if filter.reading || filter.notes {
            Notebook::load(paths).map_err(|_| Error::Storage)?.entries
        } else {
            Vec::new()
        };
        entries.retain(|entry| filter.includes(entry));
        let snapshot = Self {
            library: Backup::exchange(&lib, marks, settings, filter.parts()),
            entries,
        };
        snapshot.check()?;
        Ok(snapshot)
    }

    fn restrict(&mut self, filter: Filter) {
        self.library.restrict(filter.parts());
        self.entries.retain(|e| filter.includes(e));
    }

    fn check(&self) -> Result<()> {
        if self.library.valid_exchange() && Notebook::valid(&self.entries) {
            Ok(())
        } else {
            Err(Error::Format)
        }
    }
}

#[derive(Default, Debug, Clone, Serialize)]
pub struct Report {
    pub devices: usize,
    pub device_list: Vec<String>,
    pub uploaded: bool,
    pub entries: usize,
    pub added: Counts,
    #[serde(skip)]
    pub conflicts: Vec<(String, String)>,
}

#[derive(Clone, Default)]
pub struct Seen(
    BTreeMap<String, String>,
    pub devices::Peers,
    pub devices::Peers<reading::Reading>,
    pub devices::Peers<workspace::Workspace>,
    pub devices::Peers<desks::Desks>,
);

pub struct Received {
    data: Vec<Snapshot>,
    pub report: Report,
    pub seen: Seen,
}

impl std::fmt::Debug for Received {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Received")
            .field("snapshots", &self.data.len())
            .finish()
    }
}

impl Received {
    /// Читаем профиль повторно в главном потоке: за время запроса пользователь
    /// мог добавить закладку, сохранить сессию или отредактировать заметку.
    pub fn apply(
        mut self,
        paths: &Paths,
        marks: &mut Bookmarks,
        settings: &mut Settings,
    ) -> Result<(Report, Seen)> {
        if self.data.is_empty() {
            return Ok((self.report, self.seen));
        }
        let mut book = if self.data.iter().any(|d| !d.entries.is_empty()) {
            Notebook::load(paths).map_err(|_| Error::Storage)?
        } else {
            Notebook::default()
        };
        let mut lib = if self.data.iter().any(|d| {
            let counts = d.library.counts();
            counts.collections > 0 || counts.sessions > 0
        }) {
            Library::load(paths).map_err(|_| Error::Storage)?
        } else {
            Library::default()
        };
        let mut merged = marks.clone();
        let added = &mut self.report.added;
        for data in self.data {
            let plan = data
                .library
                .plan(Backup::EXCHANGE, lib, &merged, settings)
                .map_err(|_| Error::Limit)?;
            lib = plan.library;
            merged = plan.bookmarks;
            self.report.entries += book
                .merge_report(data.entries, &mut self.report.conflicts)
                .map_err(|_| Error::Limit)?;
            let n = plan.preview.added;
            added.bookmarks += n.bookmarks;
            added.sessions += n.sessions;
            added.collections += n.collections;
            added.links += n.links;
        }
        let plan = Plan {
            preview: Preview {
                created: 0,
                total: Counts::default(),
                added: *added,
            },
            bookmarks: merged,
            library: lib,
            settings: settings.clone(),
        };
        let point = undo::State::capture(
            paths,
            marks,
            settings,
            undo::Scope {
                bookmarks: added.bookmarks > 0,
                library: added.sessions + added.links + added.collections > 0,
                notes: self.report.entries > 0,
                ..Default::default()
            },
        )?;
        if self.report.entries > 0 {
            book.save(paths).map_err(|_| Error::Storage)?;
        }
        plan.save(paths, marks, settings)
            .map_err(|_| Error::Storage)?;
        point.commit(paths, marks, settings)?;
        Ok((self.report, self.seen))
    }
}

enum Target {
    Folder(PathBuf),
    Server(server::Server),
}

pub struct Client {
    id: String,
    key: Zeroizing<[u8; 32]>,
    target: Target,
    filter: Filter,
    stop: AtomicBool,
}

impl Client {
    pub fn folder(paths: &Paths, root: PathBuf, key: Secret) -> Result<Self> {
        let target = Target::Folder(folder::destination(paths, &root)?);
        Self::new(paths, target, key)
    }

    pub fn server(paths: &Paths, base: String, token: Secret, key: Secret) -> Result<Self> {
        if key
            .expose()
            .trim()
            .eq_ignore_ascii_case(token.expose().trim())
        {
            return Err(Error::Auth);
        }
        let target = Target::Server(server::Server::connect(base, token)?);
        Self::new(paths, target, key)
    }

    fn new(paths: &Paths, target: Target, secret: Secret) -> Result<Self> {
        let mut key = Zeroizing::new([0u8; 32]);
        let raw = secret.expose().trim();
        if raw.len() != 64 || !raw.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Key);
        }
        for (i, b) in key.iter_mut().enumerate() {
            *b = u8::from_str_radix(&raw[2 * i..2 * i + 2], 16).map_err(|_| Error::Key)?;
        }
        if key.iter().all(|b| *b == key[0]) {
            return Err(Error::Key);
        }
        Ok(Self {
            id: device(paths)?,
            key,
            target,
            filter: Filter::default(),
            stop: AtomicBool::new(false),
        })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    fn running(&self) -> Result<()> {
        if self.stop.load(Ordering::Acquire) {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    }

    fn seal(&self, channel: u8, clear: &[u8]) -> Result<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(self.key.as_ref()).map_err(|_| Error::Key)?;
        let mut nonce = [0u8; NONCE];
        getrandom::fill(&mut nonce).map_err(|_| Error::Storage)?;
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&nonce);
        let aad = format!("silqo-sync-v{channel}/{}", self.id);
        let sealed = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: clear,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| Error::Key)?;
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    fn open(&self, channel: u8, id: &str, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        if bytes.len() > MAX_FILE {
            return Err(Error::Limit);
        }
        let payload = bytes
            .strip_prefix(MAGIC)
            .filter(|v| v.len() >= NONCE + 16)
            .ok_or(Error::Format)?;
        let (nonce, encrypted) = payload.split_at(NONCE);
        let cipher = Aes256Gcm::new_from_slice(self.key.as_ref()).map_err(|_| Error::Key)?;
        let aad = format!("silqo-sync-v{channel}/{id}");
        let clear = cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: encrypted,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| Error::Key)?;
        Ok(Zeroizing::new(clear))
    }

    /// Проверяем все изменившиеся файлы до выгрузки своего. Не затираем
    /// чужой снимок при ошибке ключа, переименовании или повреждении.
    pub fn exchange(&self, mut local: Snapshot, last: Seen) -> Result<Received> {
        self.running()?;
        local.restrict(self.filter);
        let clear = Zeroizing::new(serde_json::to_vec(&local).map_err(|_| Error::Format)?);
        drop(local);
        if clear.len() + MAGIC.len() + NONCE + 16 > MAX_FILE {
            return Err(Error::Limit);
        }
        let mut peers = match &self.target {
            Target::Folder(root) => folder::list(root)?,
            Target::Server(server) => server.list(1)?,
        };
        if peers.len() > MAX_DEVICES {
            return Err(Error::Limit);
        }
        peers.sort();
        let mut ids = HashSet::new();
        if peers
            .iter()
            .any(|id| !valid_id(id) || !ids.insert(id.as_str()))
        {
            return Err(Error::Format);
        }
        if ids.len() == MAX_DEVICES && !ids.contains(self.id.as_str()) {
            return Err(Error::Limit);
        }
        let mut data = Vec::new();
        let mut report = Report::default();
        let mut seen = Seen::default();
        let mut total = 0;
        let mut upload = true;
        let mut own_size = 0;
        for id in peers {
            self.running()?;
            let old = last.0.get(&id);
            let bytes = match &self.target {
                Target::Folder(root) => Some(folder::get(root, &id)?),
                Target::Server(server) => server.get(1, &id, old.filter(|_| id != self.id))?,
            };
            let Some(bytes) = bytes else {
                seen.0.insert(id, old.cloned().ok_or(Error::Format)?);
                continue;
            };
            total += bytes.len();
            if total > MAX_BATCH {
                return Err(Error::Limit);
            }
            let hash = digest(&bytes);
            seen.0.insert(id.clone(), hash.clone());
            if id != self.id && old == Some(&hash) {
                continue;
            }
            let plain = self.open(1, &id, &bytes)?;
            if id == self.id {
                upload = *plain != *clear;
                own_size = bytes.len();
            } else {
                let mut snapshot: Snapshot =
                    serde_json::from_slice(&plain).map_err(|_| Error::Format)?;
                snapshot.check()?;
                snapshot.restrict(self.filter);
                data.push(snapshot);
            }
        }
        self.running()?;
        if upload {
            let encrypted = self.seal(1, &clear)?;
            if total - own_size + encrypted.len() > MAX_BATCH {
                return Err(Error::Limit);
            }
            let prior = seen.0.get(&self.id);
            match &self.target {
                Target::Folder(root) => folder::put(root, &self.id, &encrypted, prior)?,
                Target::Server(server) => server.put(1, &self.id, &encrypted, prior)?,
            }
            seen.0.insert(self.id.clone(), digest(&encrypted));
            report.uploaded = true;
        }
        report.devices = seen.0.len();
        report.device_list.push(self.id[..10].to_owned());
        report.device_list.extend(
            seen.0
                .keys()
                .filter(|id| **id != self.id)
                .map(|id| id[..10].to_owned()),
        );
        Ok(Received { data, report, seen })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::notebook::Flag;
    use serde_json::json;
    use std::{fs, path::Path};

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OTHER: &str = "9abcdef0123456789abcdef0123456789abcdef0123456789abcdef012345678";

    fn profile(parent: &Path, name: &str) -> anyhow::Result<Paths> {
        let root = parent.join(name);
        fs::create_dir(&root)?;
        Ok(Paths { root })
    }

    fn devices_roundtrip(
        a: &Paths,
        b: &Paths,
        first: &Client,
        second: &Client,
    ) -> anyhow::Result<()> {
        use crate::storage::projects::{Board, Edit, Link};
        use devices::{Delivery, Options, Peers, Shared, Transfer};
        let opts = Options {
            name: "Studio".into(),
            tabs: true,
            themes: true,
            settings: true,
            receive: true,
            projects: true,
            startup: false,
            ..Default::default()
        };
        let prefs: Settings = serde_json::from_value(json!({"memory_saver":true,"appearance":{
            "accent":"#733cde","layout":"side","myThemes":[{"name":"Sunset","values":{"mode":"dark"}}],
            "customCss":"private-css","bgImage":"private-image","proxy":"private-proxy"
        },"proxy_custom":"private-server","download_dir":"private-folder"}))?;
        let mut board = Board::default();
        let _ = board.change(
            a,
            0,
            Edit::Create {
                name: "Study project".into(),
                icon: "Q".into(),
                color: "blue".into(),
            },
            None,
        )?;
        let id = board.projects[0].id.clone();
        let selection = Options {
            articles: true,
            project_ids: Some(vec![id.clone()]),
            ..opts.clone()
        };
        let mut more = board.clone();
        more.change(
            a,
            more.revision,
            Edit::Create {
                name: "Other".into(),
                icon: "".into(),
                color: "purple".into(),
            },
            None,
        )?;
        let hidden = more.projects[1].id.clone();
        assert_eq!(
            Shared::current(&selection, &prefs, Some(&more), std::iter::empty())?
                .projects
                .len(),
            1
        );
        assert!(selection.shares_source(Some(&more), None));
        assert!(selection.shares_source(Some(&more), Some(&id)));
        assert!(!selection.shares_source(None, Some(&id)));
        assert!(!selection.shares_source(Some(&more), Some(&hidden)));
        assert!(!Options::default().shares_source(Some(&more), Some(&id)));
        more.archived.insert(id.clone());
        assert!(!selection.shares_source(Some(&more), Some(&id)));
        assert!(
            Shared::current(&selection, &prefs, Some(&more), std::iter::empty())?
                .projects
                .is_empty()
        );
        use crate::storage::{
            offline::Article,
            study::{Cursor, Place, Study},
        };
        let mut study = Study::load(a)?;
        for (page, project) in [("public", id), ("local", hidden)] {
            let url = format!("https://example.test/{page}");
            let article = Article::from_page(
                "Saved",
                &url,
                r#"{"blocks":[["p","Only in v3"]],"clipped":false}"#,
            )?;
            article.save(a)?;
            study.remember(Place {
                url,
                project: Some(project),
                cursor: Cursor {
                    block: 0,
                    offset: 3000,
                    progress: 5500,
                },
                edition: article.edition(),
                updated: 1,
            })?;
        }
        study.save(a)?;
        let r = reading::Reading::current(a, &selection, Some(&board))?;
        assert_eq!(r.articles.len(), 1);
        assert!(r.articles[0].place.url.ends_with("/public"));
        assert!(first.reading(r, Default::default())?.is_empty());
        let remote = second.reading(Default::default(), Default::default())?;
        let chapter = &remote[first.id()].shared.articles[0];
        chapter.prepare(b)?.store(b)?;
        chapter.prepare(b)?.store(b)?;
        assert_eq!(Study::load(b)?.places[0].cursor.progress, 5500);
        assert_eq!(crate::storage::offline::list(b)?.len(), 1);
        let again = second.reading(Default::default(), remote)?;
        assert_eq!(again[first.id()].shared.articles.len(), 1);
        let link = Link {
            title: "Device tab".into(),
            url: "https://silqo.test/read".into(),
        };
        let send = |previous: Peers, message: Option<Delivery>| -> Result<Peers> {
            let mut data = Shared::current(&opts, &prefs, Some(&board), std::iter::empty())?;
            data.tabs.push(link.clone());
            assert!(!serde_json::to_string(&data).is_ok_and(|s| s.contains("private-")));
            first.devices(Transfer {
                data,
                options: opts.clone(),
                previous,
                messages: message.into_iter().collect(),
            })
        };
        let pull = |previous: Peers| -> Result<Peers> {
            let data = Shared::current(
                &opts,
                &Settings::default(),
                Some(&Board::default()),
                std::iter::empty(),
            )?;
            second.devices(Transfer {
                data,
                options: opts.clone(),
                previous,
                messages: vec![],
            })
        };
        assert!(send(Peers::new(), None)?.is_empty());
        let list = pull(Peers::new())?;
        let peer = &list[first.id()].shared;
        assert_eq!(peer.name, "Studio");
        assert_eq!(peer.tabs[0], link);
        assert!(peer.messages.is_empty());
        let mut target = Settings::default();
        peer.settings
            .as_ref()
            .ok_or(Error::Changed)?
            .apply(&mut target);
        peer.theme
            .as_ref()
            .ok_or(Error::Changed)?
            .apply(&mut target);
        assert!(target.memory_saver);
        assert_eq!(target.appearance["layout"], "side");
        assert_eq!(target.appearance["myThemes"][0]["name"], "Sunset");
        assert_eq!(target.proxy_custom, Settings::default().proxy_custom);
        let mut local = Board::default();
        local.accept(b, &peer.projects[0], false)?;
        assert_eq!(local.projects, board.projects);
        let mut updated = peer.projects[0].clone();
        updated.name = "New version".into();
        local.accept(b, &updated, false)?;
        assert_eq!(local.projects.len(), 2);
        assert_eq!(local.projects[1].name, "Study project (2)");
        assert_eq!(local.projects[0].name, "New version");
        assert_ne!(local.projects[0].id, local.projects[1].id);
        assert!(
            send(
                Peers::new(),
                Some(Delivery::new("f".repeat(32), link.clone())?)
            )
            .is_err()
        );
        let m = Delivery::new(second.id.clone(), link.clone())?;
        let mid = m.id.clone();
        let seen = send(Peers::new(), Some(m))?;
        let other = pull(list)?;
        assert_eq!(other[first.id()].shared.messages[0].id, mid);
        let _ = send(seen, None)?;
        let again = pull(other)?;
        assert_eq!(again[first.id()].shared.messages.len(), 1);
        let sent = (0..3)
            .map(|_| Delivery::new(second.id.clone(), link.clone()))
            .collect::<Result<Vec<_>>>()?;
        first.devices(Transfer {
            data: Shared::default(),
            options: opts.clone(),
            previous: Peers::new(),
            messages: sent,
        })?;
        let delivered = pull(again)?;
        assert_eq!(delivered[first.id()].shared.messages.len(), 4);
        let mut sample = Shared::default();
        sample
            .messages
            .push(Delivery::new(first.id.clone(), link.clone())?);
        sample.restrict(&opts, second.id());
        assert!(sample.messages.is_empty());
        let mut old = Delivery::new(second.id.clone(), link.clone())?;
        old.sent = 1;
        sample.messages.push(old);
        sample.restrict(&opts, second.id());
        assert!(sample.messages.is_empty());
        let selected = second.devices(Transfer {
            data: Shared::default(),
            options: Options::default(),
            previous: Peers::new(),
            messages: vec![],
        })?;
        let remote = &selected[first.id()].shared;
        assert!(
            remote.tabs.is_empty()
                && remote.messages.is_empty()
                && remote.projects.is_empty()
                && remote.settings.is_none()
                && remote.theme.is_none()
        );
        assert!(
            send(
                Peers::new(),
                Some(Delivery::new(second.id.clone(), link.clone())?)
            )
            .is_err()
        );
        Ok(())
    }

    fn workspace_roundtrip(
        a: &Paths,
        b: &Paths,
        first: &Client,
        second: &Client,
    ) -> anyhow::Result<()> {
        use crate::storage::{
            projects::{Board, Edit, tasks::Template},
            study::{Color, Kind, Labels, Study},
        };
        use devices::{Options, Peers};
        use workspace::{Window, Workspace, changes};
        let opts = Options {
            name: "Studio".into(),
            quotes: true,
            comments: true,
            tags: true,
            projects: true,
            boards: true,
            windows: true,
            ..Default::default()
        };
        let mut board = Board::load(a)?;
        let pid = board
            .change(
                a,
                board.revision,
                Edit::Template {
                    name: "Board V4".into(),
                    icon: "Q".into(),
                    color: "blue".into(),
                    template: Template::Study,
                    english: true,
                },
                None,
            )?
            .ok_or(Error::Changed)?;
        let mut study = Study::load(a)?;
        let id = study.add(
            "https://a.test/",
            "Source",
            "Only in v4",
            Color::Gold,
            "Comment V4",
        )?;
        study.label(Labels {
            kind: Kind::Quote,
            key: id.clone(),
            tags: vec!["Clips".into()],
        })?;
        study.label(Labels {
            kind: Kind::Article,
            key: "https://a.test/".into(),
            tags: vec!["Study".into()],
        })?;
        study.save(a)?;
        let hide = Options {
            comments: false,
            project_ids: Some(vec![]),
            ..opts.clone()
        };
        let filtered = Workspace::current(a, &hide, Some(&board))?;
        assert!(filtered.quotes.iter().all(|q| q.comment.is_empty()));
        assert!(filtered.boards.is_empty());
        let mut off = opts.clone();
        off.quotes = false;
        assert!(!off.valid());
        off.comments = false;
        let only_tags = Workspace::current(a, &off, Some(&board))?;
        assert!(
            only_tags.quotes.is_empty() && only_tags.tags.iter().all(|t| t.kind != Kind::Quote)
        );
        let session = serde_json::from_value(json!({
            "windows":[{"tabs":5,"active":1,"spaces":[{"id":2,"name":"Research"},{"id":3,"project":pid,"name":"Excluded"}]}],
            "active":1,"tabs":[
                {"url":"https://page.test/one","title":"One","split":0.55,"group":1},
                {"url":"https://page.test/two","title":"Two","group":1},
                {"url":"https://skip.test/","title":"Project","space":3},
                {"url":"https://private.test/","title":"Assistant","ai":true},
                {"url":"silqo://history","title":"History"}],
            "groups":[{"id":1,"name":"Study","color":"blue"}]
        }))?;
        let message = Window::new(second.id.clone(), session, &hide, Some(&board))?;
        assert_eq!(message.session.tabs.len(), 2);
        assert_eq!(message.session.windows[0].spaces.len(), 1);
        assert_eq!(message.session.tabs[0].split, Some(0.55));
        assert_eq!(message.session.active, 1);
        let empty = || Workspace {
            windows: true,
            ..Default::default()
        };
        second.workspace(empty(), opts.clone(), Peers::new(), None)?;
        let shared = Workspace::current(a, &opts, Some(&board))?;
        first.workspace(shared, opts.clone(), Peers::new(), Some(message.clone()))?;
        let remote = second.workspace(empty(), opts.clone(), Peers::new(), None)?;
        let from = &remote[first.id()].shared;
        assert_eq!(from.deliveries[0].session, message.session);
        assert_eq!(from.boards[&pid].len(), 3);
        let rows = from.materials(&Study::load(b)?);
        assert!(!rows.is_empty());
        assert!(changes::select(from.materials(&Study::default()), &[0, 0]).is_err());
        changes::save_materials(Study::load(b)?, rows, b)?;
        let mut local = Study::load(b)?;
        assert!(from.materials(&local).is_empty());
        assert!(
            local
                .quotes
                .iter()
                .any(|q| q.id == id && q.comment == "Comment V4")
        );
        local.edit(&id, Color::Rose, "Private local")?;
        local.save(b)?;
        let restricted = second.workspace(empty(), hide, Peers::new(), None)?;
        let rows = restricted[first.id()].shared.materials(&local);
        changes::save_materials(local, rows, b)?;
        assert!(
            Study::load(b)?
                .quotes
                .iter()
                .any(|q| q.id == id && q.comment == "Private local")
        );
        let mut other = Board::load(b)?;
        assert!(from.tasks(&other).1 > 0);
        other.accept(b, board.get(&pid).ok_or(Error::Changed)?, false)?;
        let (rows, _) = from.tasks(&other);
        changes::save_tasks(&mut other, changes::select(rows, &[1])?, b)?;
        assert_eq!(other.tasks[&pid], vec![board.tasks[&pid][1].clone()]);
        let (rows, _) = from.tasks(&other);
        changes::save_tasks(&mut other, rows, b)?;
        assert_eq!(other.tasks[&pid], board.tasks[&pid]);
        {
            use crate::storage::projects::{
                Link,
                materials::{Desk, Destination},
            };
            use desks::Desks;
            let target = Destination {
                project: pid.clone(),
                task: Some(board.tasks[&pid][0].id.clone()),
            };
            let mut pages = message.session.clone();
            pages.windows[0].spaces.clear();
            pages.tabs[1].parent = Some(0);
            for t in &mut pages.tabs {
                t.space = None;
            }
            board.set_desk(Desk {
                target: target.clone(),
                pages: pages.clone(),
                saved: 12345,
            })?;
            let resource = Link {
                url: "https://pages.test/guide".into(),
                title: "Article".into(),
            };
            board.collect(
                resource.clone(),
                "Task source V5".into(),
                Some(target.clone()),
            )?;
            board.collect(resource, String::new(), Some(target.clone()))?;
            let mut image = board.extras.materials[0].clone();
            image.id = "8".repeat(24);
            image.image = true;
            image.source.url = "https://unused.test/picture".into();
            board.extras.materials.push(image);
            assert!(board.valid());
            let on = Options {
                task_pages: true,
                ..opts.clone()
            };
            let no_quotes = Options {
                quotes: false,
                comments: false,
                ..on.clone()
            };
            let hidden = Options {
                project_ids: Some(vec![]),
                ..on.clone()
            };
            assert!(
                !Options {
                    task_pages: true,
                    ..Default::default()
                }
                .valid()
            );
            assert!(Desks::current(&opts, Some(&board))?.items.is_empty());
            assert!(Desks::current(&hidden, Some(&board))?.items.is_empty());
            assert_eq!(
                Desks::current(&no_quotes, Some(&board))?.items[0]
                    .sources
                    .len(),
                1
            );
            let work = Desks::current(&on, Some(&board))?;
            assert_eq!(work.items[0].sources.len(), 2);
            let mut invalid = work.clone();
            invalid.items[0].desk.pages.tabs[0].url = "file:///not-allowed".into();
            assert!(first.task_pages(invalid, &on, Peers::new()).is_err());
            first.task_pages(work, &on, Peers::new())?;
            let r = second.task_pages(Desks::default(), &no_quotes, Peers::new())?;
            assert_eq!(r[first.id()].shared.items[0].sources.len(), 1);
            let r = second.task_pages(Desks::default(), &hidden, Peers::new())?;
            assert_eq!(r[first.id()].shared.changes(&other, &hidden).0.len(), 1);
            let r = second.task_pages(Desks::default(), &on, Peers::new())?;
            let shared = &r[first.id()].shared;
            assert_eq!(shared.changes(&Board::default(), &on).1, 1);
            // Re-evaluate the options for both the preview and the apply token,
            // even if the cached snapshot was fetched with quotes enabled.
            assert!(shared.changes(&other, &opts).0.is_empty());
            let (filtered, _) = shared.changes(&other, &no_quotes);
            let [changes::Change::Desk { incoming, .. }] = filtered.as_slice() else {
                anyhow::bail!("expected one task workspace");
            };
            assert_eq!(incoming.sources.len(), 1);
            assert!(incoming.sources[0].quote.is_empty());
            let (rows, missing) = shared.changes(&other, &on);
            assert_eq!((rows.len(), missing), (1, 0));
            assert!(other.extras.desks.is_empty());
            desks::apply(&mut other, changes::select(rows, &[0])?, b)?;
            let check = Board::load(b)?;
            assert_eq!(check.extras.desks[0].pages, pages);
            assert_eq!(check.extras.materials.len(), 2);
            assert!(
                check
                    .extras
                    .materials
                    .iter()
                    .all(|m| !m.image && m.destinations.contains(&target))
            );
            assert!(shared.changes(&check, &on).0.is_empty());
            first.task_pages(Desks::default(), &Options::default(), Peers::new())?;
            let withdrawn = second.task_pages(Desks::default(), &on, r)?;
            assert!(withdrawn[first.id()].shared.items.is_empty());
        }
        let cached = second.workspace(empty(), opts.clone(), remote, None)?;
        assert_eq!(cached[first.id()].shared.deliveries.len(), 1);
        first.workspace(Workspace::default(), Options::default(), Peers::new(), None)?;
        let withdrawn = second.workspace(empty(), opts, cached, None)?;
        assert!(!withdrawn[first.id()].shared.visible());
        Ok(())
    }

    fn two_profiles(
        paths: &Paths,
        other: &Paths,
        first: &Client,
        second: &Client,
    ) -> anyhow::Result<()> {
        let mut a: Settings = serde_json::from_value(
            json!({"proxy_custom":"private-proxy","download_dir":"private-path"}),
        )?;
        let mut b: Settings = serde_json::from_value(json!({"proxy_custom":"local-proxy"}))?;
        let mut marks = Bookmarks::default();
        let mut other_marks = Bookmarks::default();
        marks.toggle("https://book.test/", "Bookmark");
        marks.toggle("file:///private-file", "Local");
        marks.toggle("https://user:private-password@example.org/", "Invalid");
        let mut library = Library::default();
        library.begin(0)?;
        library.create_collection("Articles")?;
        library.begin(1)?;
        library.add_site(1, "New", "https://read.test/")?;
        library.begin(2)?;
        library.save_session(
            "Study",
            true,
            serde_json::from_value(json!({
                "active":0,"tabs":[{"title":"Test","url":"https://learn.test/"}]
            }))?,
        )?;
        library.begin(3)?;
        library.save_session(
            "Auto",
            false,
            serde_json::from_value(json!({
                "active":0,"tabs":[{"title":"Private","url":"https://private-work.test/"}]
            }))?,
        )?;
        library.set_auto(4, true)?;
        library.save(paths)?;
        let mut book = Notebook::default();
        book.note("", "", "Note".into(), "Sample text".into(), None)?;
        let page = book.read_later("Page", "https://first.test/")?;
        book.save(paths)?;
        let mut other_book = Notebook::default();
        other_book.note("", "", "Another".into(), "Local text".into(), None)?;
        other_book.save(other)?;

        let snapshot = Snapshot::current(paths, &marks, &a)?;
        let contents = serde_json::to_string(&snapshot)?;
        assert!(
            !contents.contains("private-")
                && !contents.contains("cookie")
                && !contents.contains(KEY)
        );
        let r1 = first.exchange(snapshot, Seen::default())?;
        assert!(r1.report.uploaded);
        let (_, seen_a) = r1.apply(paths, &mut marks, &mut a)?;
        let r2 = second.exchange(Snapshot::current(other, &other_marks, &b)?, Seen::default())?;
        // Добавляем закладку в профиле, пока ответ ещё в пути.
        other_marks.toggle("https://local.test/", "Local");
        let (import, seen_b) = r2.apply(other, &mut other_marks, &mut b)?;
        assert_eq!(import.devices, 2);
        assert_eq!(import.entries, 2);
        assert_eq!(
            import.added,
            Counts {
                bookmarks: 1,
                collections: 1,
                links: 1,
                sessions: 1,
                settings: false
            }
        );
        assert_eq!(other_marks.items().len(), 2);
        assert_eq!(b.proxy_custom, "local-proxy");
        assert!(Library::load(other)?.auto_session.is_none());

        let mut read = Notebook::load(other)?;
        read.flag(&page.id, &page.version, Flag::Read, true)?;
        read.save(other)?;
        let r3 = second.exchange(Snapshot::current(other, &other_marks, &b)?, seen_b)?;
        assert!(r3.report.uploaded);
        let (again, seen_b) = r3.apply(other, &mut other_marks, &mut b)?;
        assert_eq!(again.added, Counts::default());
        let r4 = first.exchange(Snapshot::current(paths, &marks, &a)?, seen_a)?;
        assert!(!r4.report.uploaded);
        let (back, _) = r4.apply(paths, &mut marks, &mut a)?;
        assert_eq!(back.added.bookmarks, 1);
        assert_eq!(back.added.sessions, 0);
        let after = Notebook::load(paths)?;
        assert_eq!(after.entries.len(), 3);
        assert!(after.entries.iter().any(|e| e.id == page.id && e.read));
        let r5 = second.exchange(Snapshot::current(other, &other_marks, &b)?, seen_b)?;
        assert!(!r5.report.uploaded);
        assert!(r5.data.is_empty());
        // После переподключения повторная загрузка снимка тоже не создаёт копий.
        let (again, _) = second
            .exchange(Snapshot::current(other, &other_marks, &b)?, Seen::default())?
            .apply(other, &mut other_marks, &mut b)?;
        assert_eq!(again.added, Counts::default());
        assert_eq!(again.entries, 0);
        Ok(())
    }

    #[test]
    fn bookmarks_only_skip_unselected_files_during_capture_and_merge() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let a = profile(d.path(), "A")?;
        let b = profile(d.path(), "B")?;
        let shared = profile(d.path(), "Shared")?.root;
        let sender = Client::folder(&a, shared.clone(), KEY.into())?;
        let mut receiver = Client::folder(&b, shared, KEY.into())?;
        receiver.filter = Filter {
            bookmarks: true,
            collections: false,
            sessions: false,
            notes: false,
            reading: false,
        };
        let files = ["tab-library.json", "notebook.json"];
        for file in files {
            fs::write(b.root.join(file), "{")?;
        }
        let mut settings = Settings::default();
        let mut marks = Bookmarks::default();
        marks.toggle("https://book.test/", "Shared");
        sender.exchange(Snapshot::current(&a, &marks, &settings)?, Seen::default())?;
        let mut received = Bookmarks::default();
        let snapshot = Snapshot::selected(&b, &received, &settings, receiver.filter)?;
        let data = receiver.exchange(snapshot, Seen::default())?;
        let (report, _) = data.apply(&b, &mut received, &mut settings)?;
        assert_eq!(report.added.bookmarks, 1);
        assert!(received.contains("https://book.test/"));
        for file in files {
            assert_eq!(fs::read_to_string(b.root.join(file))?, "{");
        }
        assert!(matches!(
            Snapshot::current(&b, &received, &settings),
            Err(Error::Storage)
        ));
        Ok(())
    }

    #[test]
    fn categories_filter_both_directions_and_keep_local_data() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let a = profile(d.path(), "A")?;
        let b = profile(d.path(), "B")?;
        let shared = profile(d.path(), "Shared")?.root;
        let mut first = Client::folder(&a, shared.clone(), KEY.into())?;
        let second = Client::folder(&b, shared, KEY.into())?;
        first.filter = Filter {
            notes: false,
            bookmarks: false,
            ..Default::default()
        };
        let mut settings = Settings::default();
        let mut marks = Bookmarks::default();
        marks.toggle("https://a.test/", "Private A");
        let mut a_book = Notebook::default();
        a_book.note("", "", "Local A".into(), "Not sent".into(), None)?;
        a_book.read_later("One", "https://first.test/")?;
        a_book.save(&a)?;
        let one = first.exchange(Snapshot::current(&a, &marks, &settings)?, Seen::default())?;
        assert_eq!(one.report.device_list, vec![first.id[..10].to_string()]);
        let mut other_marks = Bookmarks::default();
        other_marks.toggle("https://b.test/", "Bookmark B");
        let mut b_book = Notebook::default();
        b_book.note("", "", "Private B".into(), "Not accepted".into(), None)?;
        b_book.read_later("Two", "https://second.test/")?;
        b_book.save(&b)?;
        let two = second.exchange(
            Snapshot::current(&b, &other_marks, &settings)?,
            Seen::default(),
        )?;
        let (report, _) = two.apply(&b, &mut other_marks, &mut settings)?;
        assert_eq!(report.device_list.len(), 2);
        assert!(report.device_list[0] == second.id[..10]);
        assert_eq!(other_marks.items().len(), 1);
        assert_eq!(report.entries, 1);
        assert_eq!(Notebook::load(&b)?.entries.len(), 3);
        let back = first.exchange(Snapshot::current(&a, &marks, &settings)?, one.seen)?;
        let (report, _) = back.apply(&a, &mut marks, &mut settings)?;
        assert_eq!(report.entries, 1);
        assert_eq!(marks.items().len(), 1);
        assert_eq!(Notebook::load(&a)?.entries.len(), 3);
        // Новый выбор после переподключения читает прежние файлы заново.
        first.filter = Filter {
            reading: false,
            ..Default::default()
        };
        let all = first.exchange(Snapshot::current(&a, &marks, &settings)?, Seen::default())?;
        let (report, _) = all.apply(&a, &mut marks, &mut settings)?;
        assert_eq!(report.entries, 1);
        assert_eq!(marks.items().len(), 2);
        assert_eq!(Notebook::load(&a)?.entries.len(), 4);
        Ok(())
    }

    #[test]
    fn encrypted_folder_roundtrip_is_repeatable() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let a = profile(d.path(), "A")?;
        let b = profile(d.path(), "B")?;
        let shared = profile(d.path(), "Shared")?.root;
        let first = Client::folder(&a, shared.clone(), KEY.into())?;
        let direct = shared.join("Silqo Sync");
        fs::create_dir(&direct)?;
        let second = Client::folder(&b, direct.clone(), KEY.into())?;
        two_profiles(&a, &b, &first, &second)?;
        devices_roundtrip(&a, &b, &first, &second)?;
        workspace_roundtrip(&a, &b, &first, &second)?;
        assert!(!direct.join("Silqo Sync").exists());
        assert_eq!(folder::list(&direct.canonicalize()?)?.len(), 2);
        let reopened = Client::folder(&a, shared.clone(), KEY.into())?;
        assert_eq!(reopened.id, first.id);
        let dir = shared.join("Silqo Sync");
        let file = dir.join(format!("{}.silqo", first.id));
        let bytes = fs::read(&file)?;
        let raw = String::from_utf8_lossy(&bytes);
        for value in [KEY, "https://", "Sample text", "private-"] {
            assert!(!raw.contains(value));
        }
        let local = || Snapshot::current(&a, &Bookmarks::default(), &Settings::default());
        let wrong = Client::folder(&a, shared, OTHER.into())?;
        assert!(matches!(
            wrong.exchange(local()?, Seen::default()),
            Err(Error::Key)
        ));
        assert_eq!(fs::read(&file)?, bytes);
        assert!(matches!(first.open(1, &second.id, &bytes), Err(Error::Key)));
        let mut damaged = bytes.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        fs::write(&file, &damaged)?;
        assert!(matches!(
            first.exchange(local()?, Seen::default()),
            Err(Error::Key)
        ));
        assert_eq!(fs::read(&file)?, damaged);
        first.stop();
        assert!(matches!(
            first.exchange(local()?, Seen::default()),
            Err(Error::Stopped)
        ));
        Ok(())
    }

    #[test]
    fn rejects_profile_directory_and_unknown_messages() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let a = profile(d.path(), "A")?;
        assert!(matches!(
            Client::folder(&a, a.root.clone(), KEY.into()),
            Err(Error::Folder)
        ));
        let snapshot = Snapshot::current(&a, &Bookmarks::default(), &Settings::default())?;
        let mut data = serde_json::to_value(snapshot)?;
        data["library"]["settings"] = json!({"password":"secret"});
        assert!(serde_json::from_value::<Snapshot>(data).is_err());
        let shared = profile(d.path(), "Shared")?.root;
        assert!(matches!(
            Client::folder(&a, shared.clone(), "short".into()),
            Err(Error::Key)
        ));
        let client = Client::folder(&a, shared.clone(), KEY.into())?;
        fs::create_dir(shared.join("Silqo Sync"))?;
        fs::write(shared.join("Silqo Sync").join("unknown.silqo"), b"unknown")?;
        assert!(matches!(
            client.exchange(
                Snapshot::current(&a, &Bookmarks::default(), &Settings::default())?,
                Seen::default()
            ),
            Err(Error::Format)
        ));
        Ok(())
    }

    #[test]
    #[ignore = "server/silqo-sync/test_sync.py --client launches a private loopback instance"]
    fn loopback_server_roundtrip() -> anyhow::Result<()> {
        let port = std::env::var("SILQO_LOOPBACK_TEST_PORT")?.parse::<u16>()?;
        let base = format!("http://127.0.0.1:{port}");
        let token = std::env::var("SILQO_LOOPBACK_TEST_TOKEN")?;
        let d = tempfile::tempdir()?;
        let a = profile(d.path(), "A")?;
        let b = profile(d.path(), "B")?;
        let first = Client::server(&a, base.clone(), token.as_str().into(), KEY.into())?;
        let second = Client::server(&b, base.clone(), token.as_str().into(), KEY.into())?;
        two_profiles(&a, &b, &first, &second)?;
        devices_roundtrip(&a, &b, &first, &second)?;
        workspace_roundtrip(&a, &b, &first, &second)?;
        let local = || Snapshot::current(&a, &Bookmarks::default(), &Settings::default());
        let denied = Client::server(&a, base.clone(), OTHER.into(), KEY.into())?;
        assert!(matches!(
            denied.exchange(local()?, Seen::default()),
            Err(Error::Auth)
        ));
        let wrong = Client::server(&a, base, token.as_str().into(), OTHER.into())?;
        assert!(matches!(
            wrong.exchange(local()?, Seen::default()),
            Err(Error::Key)
        ));
        Ok(())
    }
}
