//! Подключение только по явной команде обычного окна. Фоновый поток
//! не имеет доступа к профилю или окнам браузера.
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
        sync::{Client, Error, Received, Report, Seen, Snapshot},
        tab_library::Library,
    },
    system::dialog::{Pick, pick},
    ui::Language,
};

const INTERVAL: Duration = Duration::from_secs(300);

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
}

impl Sync {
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
        self.automatic = false;
        self.next = None;
        self.busy = false;
        self.seen = Seen::default();
    }
}

impl App {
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
                self.sync.error = None;
                self.sync.report = None;
                self.sync.last = 0;
            }
            SyncAction::Pick {} if self.sync.client.is_none() => {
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
            } if self.sync.client.is_none() => {
                let client = match mode {
                    SyncMode::Folder => self
                        .sync
                        .folder
                        .as_ref()
                        .filter(|(w, _)| *w == self.cur)
                        .ok_or(Error::Folder)
                        .and_then(|(_, path)| Client::folder(&self.paths, path.clone(), key)),
                    SyncMode::Server => Client::server(&self.paths, base.clone(), token, key),
                };
                match client {
                    Ok(client) => {
                        self.sync.client = Some(Arc::new(client));
                        self.sync.mode = Some(mode);
                        self.sync.automatic = automatic;
                        self.sync.report = None;
                        self.sync.last = 0;
                        if mode == SyncMode::Server {
                            self.sync.base = base;
                        }
                        self.exchange();
                    }
                    Err(e) => self.sync.error = Some(e),
                }
            }
            SyncAction::Run {} if !self.sync.busy => self.exchange(),
            _ => (),
        }
        self.publish_sync();
    }

    pub(super) fn tick_sync(&mut self) {
        if self.sync.automatic
            && !self.sync.busy
            && self.sync.next.is_some_and(|t| Instant::now() >= t)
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
        let snapshot = match Snapshot::current(&self.paths, &self.bookmarks, &self.settings) {
            Ok(data) => data,
            Err(e) => {
                self.sync.error = Some(e);
                self.sync.disconnect();
                return;
            }
        };
        let events = self.events.clone();
        let seen = self.sync.seen.clone();
        let id = self.sync.generation;
        self.sync.busy = true;
        self.sync.error = None;
        if std::thread::Builder::new()
            .name("silqo-sync".into())
            .spawn(move || {
                let result = client.exchange(snapshot, seen);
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
                self.sync.report = Some(report);
            }
            Err(error) => {
                self.sync.error = Some(error);
                if self.sync.last == 0 || !matches!(error, Error::Network | Error::Changed) {
                    self.sync.disconnect();
                }
            }
        }
        self.publish_sync();
    }
}
