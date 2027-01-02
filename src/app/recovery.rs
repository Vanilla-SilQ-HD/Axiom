//! Жизненный цикл восстановления. В памяти закрытых окон нет инкогнито.
//! На диск попадают только явно включённые история и рабочая сессия.
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use super::{App, Win, WinId, windows::send_ui};
use crate::{
    ipc::{RecentItem, SessionSource, ToUi},
    storage::{
        Paths,
        backup::{Backup, Parts, Preview},
        now_secs,
        recovery::{self, Archive, Policy},
        session::Session,
        tab_library::{Card, Error, Library, snapshot},
    },
    system::dialog::{Pick, pick},
    ui::Language,
};

struct ClosedWindow {
    id: WinId,
    closed_at: u64,
    members: Vec<u64>,
    session: Session,
}

struct Pending {
    owner: WinId,
    token: u64,
    revision: u64,
    backup: Backup,
    preview: Preview,
}

pub(super) struct Recovery {
    windows: Vec<ClosedWindow>,
    policy: Policy,
    history_at: Instant,
    pub(super) favorites: Vec<Card>,
    auto: Option<u64>,
    auto_at: Instant,
    failed: bool,
    pending: Option<Pending>,
    sequence: u64,
}

impl Recovery {
    pub(super) fn load(paths: &Paths, enabled: bool) -> Self {
        let archive = if enabled {
            Archive::load(paths).map(|a| a.policy)
        } else {
            Ok(Policy::default())
        };
        let library = if enabled {
            Library::load(paths).ok()
        } else {
            None
        };
        Self {
            windows: Vec::new(),
            failed: archive.is_err(),
            policy: archive.unwrap_or_default(),
            history_at: Instant::now(),
            favorites: library.as_ref().map(Library::favorites).unwrap_or_default(),
            auto: library.and_then(|l| l.auto_session),
            auto_at: Instant::now(),
            pending: None,
            sequence: 0,
        }
    }

    pub(super) fn track(&mut self, active: Option<u64>) {
        if active != self.auto {
            self.auto = active;
            self.auto_at = Instant::now();
        }
    }

    pub(super) fn forget_backup(&mut self, win: WinId) {
        if self.pending.as_ref().is_some_and(|p| p.owner == win) {
            self.pending = None;
        }
    }
}

impl App {
    pub(super) fn remember_window(&mut self, win: WinId) {
        if !self.modules.tabs {
            return;
        }
        if let Ok(session) = snapshot(self.capture_session(Some(win))) {
            let members = self
                .tabs
                .in_window(win)
                .filter(|t| !t.private && crate::storage::tab_library::eligible(&t.url))
                .map(|t| t.id)
                .collect();
            let windows = &mut self.recovery.windows;
            windows.insert(
                0,
                ClosedWindow {
                    id: win,
                    closed_at: now_secs(),
                    members,
                    session,
                },
            );
            windows.truncate(10);
        }
    }

    // Поиск по всем страницам выполняем только по запросу. Не пересылаем
    // содержимое десяти закрытых окон при каждом изменении открытых вкладок.
    pub(super) fn recent_windows(&self, query: &str) -> Vec<RecentItem<'_>> {
        let q = query.to_lowercase();
        let words: Vec<_> = q.split_whitespace().collect();
        self.recovery
            .windows
            .iter()
            .filter_map(|w| {
                let active = &w.session.tabs[w.session.windows[0].active];
                let hit = if words.is_empty() {
                    active
                } else {
                    w.session.tabs.iter().find(|t| {
                        let title = t.title.to_lowercase();
                        let url = t.url.to_lowercase();
                        words
                            .iter()
                            .all(|word| title.contains(word) || url.contains(word))
                    })?
                };
                Some(RecentItem {
                    id: w.id,
                    title: &hit.title,
                    url: &hit.url,
                    closed_at: w.closed_at,
                    window: true,
                    tabs: w.session.tabs.len(),
                })
            })
            .collect()
    }

    pub(super) fn recent_items(&self) -> Vec<RecentItem<'_>> {
        let mut items: Vec<_> = self
            .recent_windows("")
            .into_iter()
            .chain(self.tabs.recently_closed().map(|t| RecentItem {
                id: t.id,
                title: &t.title,
                url: &t.url,
                closed_at: t.closed_at,
                window: false,
                tabs: 1,
            }))
            .collect();
        items.sort_by_key(|r| std::cmp::Reverse(r.closed_at));
        items
    }

    pub(super) fn saved_copy(&self, source: SessionSource) -> Result<Session, Error> {
        match source {
            SessionSource::Saved { id, revision } => {
                let lib = Library::load(&self.paths)?;
                if lib.revision != revision {
                    return Err(Error::Changed);
                }
                lib.sessions
                    .into_iter()
                    .find(|s| s.id == id)
                    .map(|s| s.session)
                    .ok_or(Error::Changed)
            }
            SessionSource::Point { id } => Archive::load(&self.paths)?.get(id),
            SessionSource::Window { id } => self
                .recovery
                .windows
                .iter()
                .find(|w| w.id == id)
                .map(|w| w.session.clone())
                .ok_or(Error::Changed),
        }
    }

    pub(super) fn restore_selection(
        &mut self,
        source: SessionSource,
        indices: &[usize],
        skip_open: bool,
    ) -> Result<(), Error> {
        let full = self.saved_copy(source)?;
        let total = full.tabs.len();
        let open: HashSet<_> = self
            .tabs
            .iter()
            .filter(|t| skip_open && !t.private)
            .map(|t| t.url.as_str())
            .collect();
        let chosen = recovery::select(full, indices, &open)?;
        if let SessionSource::Window { id } = source
            && chosen.tabs.len() == total
            && let Some(i) = self.recovery.windows.iter().position(|w| w.id == id)
        {
            let w = self.recovery.windows.remove(i);
            self.tabs.forget_restored_window(id, &w.members);
        }
        self.queue_session(chosen);
        self.send(&ToUi::LibraryResult { error: None });
        Ok(())
    }

    pub(super) fn send_history_cards(&self, win: &Win) {
        let archive = Archive::load(&self.paths).ok();
        self.send_archive(win, archive.as_ref());
    }

    fn send_archive(&self, win: &Win, archive: Option<&Archive>) {
        if win.private || !win.library_open {
            return;
        }
        send_ui(
            &win.ui,
            &ToUi::LibraryHistory {
                policy: archive.map(|a| a.policy),
                points: archive.map(Archive::list).unwrap_or_default(),
                failed: self.recovery.failed,
            },
        );
    }

    pub(super) fn configure_history(&mut self, policy: Policy) -> Result<(), Error> {
        let mut archive = Archive::load(&self.paths)?;
        archive.configure(policy)?;
        if policy.enabled {
            archive.record(self.capture_session(None), false)?;
        }
        archive.save(&self.paths)?;
        self.recovery.policy = policy;
        self.recovery.history_at = Instant::now();
        self.recovery.failed = false;
        for win in &self.wins {
            self.send_archive(win, Some(&archive));
        }
        self.send(&ToUi::LibraryResult { error: None });
        Ok(())
    }

    pub(super) fn checkpoint(&mut self, exit: bool) {
        // Не заменяем автосохранённый набор, если предыдущую сессию не удалось прочитать.
        if !self.modules.tabs || self.session_source.check().is_err() {
            return;
        }
        let state = &self.recovery;
        let history =
            state.policy.enabled && (exit || state.history_at.elapsed() >= state.policy.interval());
        let auto = state.auto.is_some()
            && (exit || state.auto_at.elapsed() >= Duration::from_secs(5 * 60));
        if (!history && !auto) || self.wins.iter().all(|w| w.private) {
            return;
        }
        let current = self.capture_session(None);
        let mut failed = false;
        if history {
            self.recovery.history_at = Instant::now();
            let recorded = Archive::load(&self.paths).and_then(|mut archive| {
                if archive.record(current.clone(), exit)? {
                    archive.save(&self.paths)?;
                    if !exit {
                        for win in &self.wins {
                            self.send_archive(win, Some(&archive));
                        }
                    }
                }
                Ok(())
            });
            failed = recorded.is_err();
        }
        if auto {
            self.recovery.auto_at = Instant::now();
            let saved = Library::load(&self.paths).and_then(|mut library| {
                self.recovery.track(library.auto_session);
                if let Some(id) = library.auto_session {
                    match library.replace_session(id, current) {
                        Ok(true) => {
                            library.begin(library.revision)?;
                            library.save(&self.paths)?;
                            if !exit {
                                self.publish_library(&library);
                            }
                        }
                        Err(Error::Empty) | Ok(false) => {}
                        Err(error) => return Err(error),
                    }
                }
                Ok(())
            });
            failed |= saved.is_err();
        }
        if self.recovery.failed != failed && !exit {
            self.recovery.failed = failed;
            for win in self.wins.iter().filter(|w| w.library_open && !w.private) {
                self.send_history_cards(win);
            }
        }
    }

    pub(super) fn export_backup(&mut self, parts: Parts) -> Result<(), Error> {
        let language = self.settings.ui_language;
        let title = if language == Language::En {
            "Save a Silqo backup"
        } else {
            "Сохранить резервную копию Silqo"
        };
        let name = format!("Silqo-{}.json", now_secs());
        if let Some(mut file) = pick(
            &self.win().window,
            Pick::SaveBackup(language),
            title,
            crate::downloads::folder().as_deref(),
            Some(&name),
        ) {
            if file.extension().is_none() {
                file.set_extension("json");
            }
            if !file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                return Err(Error::SaveCopy);
            }
            let lib = if parts.collections || parts.sessions {
                Library::load(&self.paths)?
            } else {
                Library::default()
            };
            let backup = Backup::collect(parts, &lib, &self.bookmarks, &self.settings);
            backup.export(&file)?;
            self.send(&ToUi::LibraryBackup {
                file: &file.file_name().unwrap_or_default().to_string_lossy(),
                token: 0,
                preview: None,
                written: Some(backup.counts()),
            });
        }
        self.send(&ToUi::LibraryResult { error: None });
        Ok(())
    }

    pub(super) fn read_backup(&mut self) -> Result<(), Error> {
        self.recovery.forget_backup(self.cur);
        let language = self.settings.ui_language;
        let title = if language == Language::En {
            "Open a Silqo backup"
        } else {
            "Открыть резервную копию Silqo"
        };
        if let Some(file) = pick(
            &self.win().window,
            Pick::OpenBackup(language),
            title,
            crate::downloads::folder().as_deref(),
            None,
        ) {
            let backup = Backup::read(&file)?;
            let lib = Library::load(&self.paths)?;
            let revision = lib.revision;
            let preview = backup
                .plan(backup.parts(), lib, &self.bookmarks, &self.settings)?
                .preview;
            self.recovery.sequence += 1;
            let token = self.recovery.sequence;
            self.send(&ToUi::LibraryBackup {
                file: &file.file_name().unwrap_or_default().to_string_lossy(),
                token,
                preview: Some(&preview),
                written: None,
            });
            self.recovery.pending = Some(Pending {
                owner: self.cur,
                token,
                revision,
                backup,
                preview,
            });
        }
        self.send(&ToUi::LibraryResult { error: None });
        Ok(())
    }

    pub(super) fn import_backup(&mut self, token: u64, parts: Parts) -> Result<(), Error> {
        let pending = self
            .recovery
            .pending
            .as_ref()
            .filter(|p| p.owner == self.cur && p.token == token)
            .ok_or(Error::Changed)?;
        let lib = Library::load(&self.paths)?;
        if lib.revision != pending.revision {
            return Err(Error::Changed);
        }
        let plan = pending
            .backup
            .plan(parts, lib, &self.bookmarks, &self.settings)?;
        let changed = plan.preview.added;
        let seen = pending.preview.added;
        if (parts.bookmarks && seen.bookmarks != changed.bookmarks)
            || (parts.settings && seen.settings != changed.settings)
            || (parts.sessions && seen.sessions != changed.sessions)
            || (parts.collections
                && (seen.collections, seen.links) != (changed.collections, changed.links))
        {
            return Err(Error::Changed);
        }
        self.recovery.pending = None;
        let result = plan.save(&self.paths, &mut self.bookmarks, &mut self.settings);
        if changed.bookmarks > 0 {
            self.push_bookmarks();
        }
        if changed.settings {
            self.limit_live_tabs();
            self.push_power();
            crate::ui::hotkeys::configure(&self.settings);
            self.sync_spaces_setting();
            self.send(&ToUi::Settings {
                settings: &self.settings,
            });
            self.settings_to_other_windows();
        }
        if changed.collections + changed.links + changed.sessions > 0 {
            self.publish_library(&Library::load(&self.paths)?);
        }
        self.push_state();
        self.send(&ToUi::LibraryBackup {
            file: "",
            token,
            preview: None,
            written: Some(result?),
        });
        self.send(&ToUi::LibraryResult { error: None });
        Ok(())
    }
}
