//! Подключение по команде обычного окна либо явно включённый автозапуск. Фоновый поток
//! не имеет доступа к профилю или окнам браузера.
mod review;
mod workspace;
use crate::storage::sync::{
    desks::Desks,
    devices::{Delivery, Options, Shared, Transfer},
    journal::{Journal, Outcome},
    workspace::{Window, Workspace},
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{App, UserEvent, Win, WinId, windows::send_ui};
use crate::{
    ipc::{SyncAction, SyncMode, ToUi},
    storage::{
        notebook::Notebook,
        now_secs,
        sync::{Client, Connection, Error, Filter, Received, Remember, Report, Seen, Snapshot},
        tab_library::Library,
    },
    system::dialog::{Pick, pick},
    ui::Language,
};

const INTERVAL: Duration = Duration::from_secs(300);

// Никогда не сокращаем ранее подтверждённый набор обмена молча.
// Проверим его до создания клиента и записи файла подключения.
fn compatible(active: crate::settings::Modules, options: &Options, filter: Filter) -> bool {
    active.sync
        && (active.tabs || !(filter.sessions || filter.collections))
        && (active.projects || !(options.projects || options.boards || options.task_pages))
        && (active.tools
            || !(options.articles || options.quotes || options.tags || options.comments))
}

fn due(now: Instant, next: Instant, background: bool) -> bool {
    now >= next && (!background || now.duration_since(next) >= INTERVAL)
}

#[derive(Default)]
pub(super) struct Sync {
    client: Option<Arc<Client>>,
    generation: u64,
    busy: bool,
    mode: Option<SyncMode>,
    automatic: bool,
    folder: Option<(WinId, PathBuf)>,
    base: String,
    last: u64,
    next: Option<Instant>,
    report: Option<Report>,
    error: Option<Error>,
    seen: Seen,
    filter: Filter,
    saved: bool,
    pending: Option<Connection>,
    devices: Options,
    startup_checked: bool,
    recalling_auto: bool,
    saving_auto: bool,
    journal: Journal,
    sending: Vec<Delivery>,
    window: Option<Window>,
    withdrawing: bool,
}

impl Sync {
    pub(super) fn load(paths: &crate::storage::Paths) -> Self {
        Self {
            saved: Remember::exists(paths),
            journal: Journal::load(paths),
            ..Self::default()
        }
    }
    fn send(&self, win: &Win) {
        if win.private {
            return;
        }
        let folder = self
            .folder
            .as_ref()
            .filter(|(owner, _)| *owner == win.id || self.mode == Some(SyncMode::Folder))
            .map(|(_, path)| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        send_ui(
            &win.ui,
            &ToUi::SyncStatus {
                mode: self.mode,
                saved: self.saved,
                devices: &self.devices,
                startup: self.saved && self.journal.startup,
                filter: self.filter,
                folder,
                base: &self.base,
                busy: self.busy,
                automatic: self.automatic,
                last: self.last,
                report: self.report.as_ref(),
                error: self.error,
            },
        );
    }

    fn disconnect(&mut self) {
        if let Some(client) = self.client.take() {
            client.stop();
        }
        self.generation = self.generation.wrapping_add(1);
        self.mode = None;
        self.pending = None;
        self.devices = Options::default();
        self.sending.clear();
        self.window = None;
        self.recalling_auto = false;
        self.saving_auto = false;
        self.withdrawing = false;
        self.automatic = false;
        self.next = None;
        self.busy = false;
        self.seen = Seen::default();
    }
}

impl App {
    pub(super) fn start_sync(&mut self) {
        if self.win().private || self.sync.startup_checked {
            return;
        }
        self.sync.startup_checked = true;
        if self.sync.saved
            && self.sync.journal.startup
            && self.sync.client.is_none()
            && !self.sync.busy
        {
            self.sync.recalling_auto = true;
            self.sync_action(SyncAction::Recall {});
        }
    }

    fn publish_sync(&self) {
        for win in &self.wins {
            self.sync.send(win);
        }
    }

    pub(super) fn sync_action(&mut self, action: SyncAction) {
        if self.win().private {
            return;
        }
        match action {
            SyncAction::Status {} => {
                self.sync.send(self.win());
                return;
            }
            SyncAction::Disconnect {} => {
                self.sync.disconnect();
                self.sync.journal.startup = false;
                self.sync.error = self.sync.journal.save(&self.paths).err();
                self.sync.report = None;
                self.sync.last = 0;
            }
            SyncAction::Pick {} if self.sync.client.is_none() && !self.sync.busy => {
                let title = if self.settings.ui_language == Language::En {
                    "Select a shared folder for Silqo"
                } else {
                    "Выберите общую папку для Silqo"
                };
                if let Some(path) = pick(
                    &self.win().window,
                    Pick::Folder(self.settings.ui_language),
                    title,
                    None,
                    None,
                ) {
                    self.sync.folder = Some((self.cur, path));
                    self.sync.error = None;
                }
                self.sync.send(self.win());
                return;
            }
            SyncAction::Connect {
                mode,
                key,
                base,
                token,
                automatic,
                remember,
                devices,
                filter,
            } if self.sync.client.is_none() && !self.sync.busy => {
                let folder = if mode == SyncMode::Folder {
                    let Some((_, path)) = self.sync.folder.as_ref().filter(|(w, _)| *w == self.cur)
                    else {
                        self.sync.error = Some(Error::Folder);
                        self.publish_sync();
                        return;
                    };
                    Some(path.clone())
                } else {
                    None
                };
                if devices.startup && !remember {
                    self.sync.error = Some(Error::Vault);
                    self.publish_sync();
                    return;
                }
                self.connect_sync(
                    Connection {
                        devices,
                        folder,
                        key,
                        base,
                        token,
                        automatic,
                        filter,
                    },
                    remember,
                );
            }
            SyncAction::Recall {}
                if self.sync.saved && !self.sync.busy && self.sync.client.is_none() =>
            {
                let id = self.sync.generation;
                let paths = self.paths.clone();
                let events = self.events.clone();
                self.sync.busy = true;
                self.sync.error = None;
                if std::thread::Builder::new()
                    .name("silqo-sync-open".into())
                    .spawn(move || {
                        let result = Connection::recall(&paths);
                        let _ = events.send_event(UserEvent::SyncRecall(id, Box::new(result)));
                    })
                    .is_err()
                {
                    self.sync.busy = false;
                    self.sync.error = Some(Error::Vault);
                }
            }
            SyncAction::Forget {} if !self.sync.busy && self.sync.saved => {
                self.sync.journal.startup = false;
                self.sync.error = Remember::forget(&self.paths)
                    .and_then(|_| self.sync.journal.save(&self.paths))
                    .err();
                self.sync.saved = Remember::exists(&self.paths);
            }
            SyncAction::Run {} if !self.sync.busy => self.exchange(),
            _ => (),
        }
        self.publish_sync();
    }

    fn connect_sync(&mut self, data: Connection, remember: bool) {
        if !compatible(self.modules, &data.devices, data.filter) {
            self.sync.error = Some(Error::Modules);
            return;
        }
        match data.client(&self.paths) {
            Ok(client) => {
                self.sync.client = Some(Arc::new(client));
                self.sync.mode = Some(if data.folder.is_some() {
                    SyncMode::Folder
                } else {
                    SyncMode::Server
                });
                self.sync.automatic = data.automatic;
                self.sync.filter = data.filter;
                self.sync.devices = data.devices.clone();
                self.sync.report = None;
                self.sync.last = 0;
                self.sync.folder = data.folder.clone().map(|p| (self.cur, p));
                self.sync.base = data.base.clone();
                self.sync.pending = remember.then_some(data);
                self.exchange();
            }
            Err(e) => self.sync.error = Some(e),
        }
    }

    pub(super) fn sync_recalled(&mut self, id: u64, result: Result<Connection, Error>) {
        if self.sync.generation != id || !self.sync.busy {
            return;
        }
        self.sync.busy = false;
        if !self.wins.iter().any(|w| !w.private) {
            return;
        }
        let auto = std::mem::take(&mut self.sync.recalling_auto);
        match result {
            Ok(data) if !auto || (self.sync.journal.startup && data.devices.startup) => {
                self.connect_sync(data, false)
            }
            Ok(_) => self.sync.error = Some(Error::Stopped),
            Err(e) => self.sync.error = Some(e),
        }
        self.publish_sync();
    }

    fn remember_sync(&mut self, data: Connection) {
        self.sync.saving_auto = data.devices.startup;
        let paths = self.paths.clone();
        let id = self.sync.generation;
        let events = self.events.clone();
        self.sync.busy = true;
        if std::thread::Builder::new()
            .name("silqo-sync-store".into())
            .spawn(move || {
                let value = data.prepare(&paths);
                let _ = events.send_event(UserEvent::SyncSave(id, Box::new(value)));
            })
            .is_err()
        {
            self.sync.busy = false;
            self.sync.error = Some(Error::Vault);
        }
    }

    pub(super) fn sync_saved(&mut self, id: u64, result: Result<Remember, Error>) {
        if self.sync.generation != id || !self.sync.busy {
            return;
        }
        self.sync.busy = false;
        self.sync.error = result
            .and_then(|v| {
                self.sync.journal.startup = false;
                self.sync.journal.save(&self.paths)?;
                v.save(&self.paths)?;
                if self.sync.saving_auto {
                    self.sync.journal.startup = true;
                    self.sync.journal.save(&self.paths)?;
                }
                Ok(())
            })
            .err();
        self.sync.saving_auto = false;
        self.sync.saved = Remember::exists(&self.paths);
        self.publish_sync();
    }

    pub(super) fn tick_sync(&mut self) {
        if self.sync.automatic
            && !self.sync.busy
            && self.sync.next.is_some_and(|t| {
                due(
                    Instant::now(),
                    t,
                    self.power.budget(&self.settings).energy
                        || self.wins.iter().filter(|w| !w.private).all(|w| w.minimized),
                )
            })
            && self.wins.iter().any(|w| !w.private)
        {
            self.exchange();
            self.publish_sync();
        }
    }

    fn exchange(&mut self) {
        let Some(client) = self.sync.client.clone() else {
            return;
        };
        let snapshot = match Snapshot::selected(
            &self.paths,
            &self.bookmarks,
            &self.settings,
            self.sync.filter,
        ) {
            Ok(data) => data,
            Err(e) => {
                self.sync.error = Some(e);
                self.sync.disconnect();
                return;
            }
        };
        let events = self.events.clone();
        let seen = self.sync.seen.clone();
        let options = self.sync.devices.clone();
        let reading = if options.articles {
            let current = if self.sync.withdrawing {
                Ok(Default::default())
            } else {
                crate::storage::sync::reading::Reading::current(
                    &self.paths,
                    &options,
                    self.board.as_ref(),
                )
            };
            match current {
                Ok(data) => Some((data, seen.2.clone())),
                Err(e) => {
                    self.sync.error = Some(e);
                    self.sync.disconnect();
                    return;
                }
            }
        } else {
            None
        };
        let work = if options.workspace() {
            let (current, access) = if self.sync.withdrawing {
                (Workspace::default(), Options::default())
            } else {
                let data = match Workspace::current(&self.paths, &options, self.board.as_ref()) {
                    Ok(data) => data,
                    Err(e) => {
                        self.sync.error = Some(e);
                        self.sync.disconnect();
                        return;
                    }
                };
                (data, options.clone())
            };
            Some((current, access, seen.3.clone(), self.sync.window.clone()))
        } else {
            None
        };
        let desks = if options.task_pages {
            let access = if self.sync.withdrawing {
                Options::default()
            } else {
                options.clone()
            };
            match Desks::current(&access, self.board.as_ref()) {
                Ok(data) => Some((data, access, seen.4.clone())),
                Err(e) => {
                    self.sync.error = Some(e);
                    self.sync.disconnect();
                    return;
                }
            }
        } else {
            None
        };
        let extra = if options.enabled() {
            let data = if self.sync.withdrawing {
                Shared::default()
            } else {
                match Shared::current(
                    &options,
                    &self.settings,
                    self.board.as_ref(),
                    self.tabs.iter().filter(|tab| {
                        let space = self.tabs.space(tab.space);
                        options.shares_source(
                            self.board.as_ref(),
                            space.and_then(|s| s.project.as_deref()),
                        )
                    }),
                ) {
                    Ok(data) => data,
                    Err(e) => {
                        self.sync.error = Some(e);
                        self.sync.disconnect();
                        return;
                    }
                }
            };
            let options = if self.sync.withdrawing {
                Options::default()
            } else {
                options
            };
            Some(Transfer {
                data,
                options,
                previous: seen.1.clone(),
                messages: self.sync.sending.clone(),
            })
        } else {
            None
        };
        let id = self.sync.generation;
        self.sync.busy = true;
        self.sync.error = None;
        if std::thread::Builder::new()
            .name("silqo-sync".into())
            .spawn(move || {
                let result = client.exchange(snapshot, seen).and_then(|mut data| {
                    if let Some((pages, old)) = reading {
                        data.seen.2 = client.reading(pages, old)?;
                    }
                    if let Some(extra) = extra {
                        data.seen.1 = client.devices(extra)?;
                    }
                    if let Some((current, access, old, window)) = work {
                        data.seen.3 = client.workspace(current, access, old, window)?;
                    }
                    if let Some((pages, access, old)) = desks {
                        data.seen.4 = client.task_pages(pages, &access, old)?;
                    }
                    Ok(data)
                });
                let _ = events.send_event(UserEvent::Sync(id, Box::new(result)));
            })
            .is_err()
        {
            self.sync.error = Some(Error::Storage);
            self.sync.disconnect();
        }
    }

    pub(super) fn synced(&mut self, id: u64, result: Result<Received, Error>) {
        if id != self.sync.generation || !self.sync.busy {
            return;
        }
        self.sync.busy = false;
        self.sync.next = Some(Instant::now() + INTERVAL);
        match result
            .and_then(|data| data.apply(&self.paths, &mut self.bookmarks, &mut self.settings))
        {
            Ok((report, seen)) => {
                self.notify_event(crate::storage::notices::Kind::Sync);
                self.sync.seen = seen;
                self.sync.last = now_secs();
                if report.added.bookmarks > 0 {
                    self.push_bookmarks();
                }
                if report.added.sessions + report.added.links + report.added.collections > 0
                    && let Ok(lib) = Library::load(&self.paths)
                {
                    self.publish_library(&lib);
                }
                if report.entries > 0 {
                    self.invalidate_search();
                }
                if report.entries > 0
                    && let Ok(book) = Notebook::load(&self.paths)
                {
                    for win in self.wins.iter().filter(|w| w.notebook_open && !w.private) {
                        send_ui(
                            &win.ui,
                            &ToUi::Notebook {
                                entries: &book.entries,
                            },
                        );
                    }
                }
                let action = if self.sync.withdrawing {
                    Outcome::Withdrawn
                } else if self.sync.window.take().is_some()
                    || !std::mem::take(&mut self.sync.sending).is_empty()
                {
                    Outcome::Sent
                } else {
                    Outcome::Exchanged
                };
                if self.sync.withdrawing {
                    self.sync.disconnect();
                    self.sync.journal.startup = false;
                }
                self.sync.error = self
                    .sync
                    .journal
                    .append(&self.paths, action, Some(&report))
                    .err();
                self.sync.report = Some(report);
                if let Some(data) = self.sync.pending.take() {
                    self.remember_sync(data);
                }
            }
            Err(error) => {
                self.notify_event(crate::storage::notices::Kind::SyncError);
                let _ = self.sync.journal.append(&self.paths, Outcome::Failed, None);
                self.sync.sending.clear();
                self.sync.window = None;
                self.sync.withdrawing = false;
                self.sync.error = Some(error);
                if self.sync.last == 0 || !matches!(error, Error::Network | Error::Changed) {
                    self.sync.disconnect();
                }
            }
        }
        self.publish_sync();
    }
}

#[cfg(test)]
mod budget_tests {
    use super::*;
    use crate::settings::Modules;
    #[test]
    fn background_wait_is_bounded_and_manual_sync_is_separate() {
        let next = Instant::now();
        assert!(!due(next, next + INTERVAL, false));
        assert!(due(next, next, false));
        assert!(!due(next + INTERVAL - Duration::from_secs(1), next, true));
        assert!(due(next + INTERVAL, next, true));
    }

    #[test]
    fn saved_connection_waits_for_disabled_modules() {
        let mut active = Modules {
            sync: true,
            tabs: true,
            ..Default::default()
        };
        let mut options = Options::default();
        let filter = Filter::default();
        assert!(compatible(active, &options, filter));
        options.projects = true;
        assert!(!compatible(active, &options, filter));
        active.projects = true;
        assert!(compatible(active, &options, filter));
        options.articles = true;
        assert!(!compatible(active, &options, filter));
        active.tools = true;
        assert!(compatible(active, &options, filter));
        active.tabs = false;
        assert!(!compatible(active, &options, filter));
        let basic = Filter {
            collections: false,
            sessions: false,
            ..filter
        };
        assert!(compatible(active, &options, basic));
        active.sync = false;
        assert!(!compatible(active, &options, basic));
    }
}
