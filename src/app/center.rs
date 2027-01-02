//! Локальные инструменты данных. Парольная фраза и содержимое архива
//! не входят в сообщения состояния интерфейса.
use super::{App, UserEvent, WinId, windows::send_ui};
use crate::{
    ipc::{CenterAction, ToUi},
    storage::{
        archive::{Archive, Finished, Profile},
        notebook::Notebook,
        now_secs,
        tab_library::{Error, Library},
    },
    system::dialog::{Pick, pick},
    ui::Language,
};
type Result<T> = std::result::Result<T, Error>;

#[derive(Default)]
pub(super) struct Center {
    owner: Option<WinId>,
    busy: bool,
    token: u64,
    archive: Option<Box<Archive>>,
}
impl Center {
    pub(super) fn dismiss(&mut self, win: WinId) {
        if self.owner == Some(win) {
            self.archive = None;
            self.owner = None;
        }
    }
}

impl App {
    fn profile_data(&mut self) -> Profile<'_> {
        Profile {
            paths: &self.paths,
            settings: &mut self.settings,
            history: &mut self.history,
            bookmarks: &mut self.bookmarks,
            pins: &mut self.pinned,
        }
    }

    pub(super) fn refresh_data(&mut self, settings: bool) {
        if self.modules.tabs
            && let Ok(lib) = Library::load(&self.paths)
        {
            self.publish_library(&lib);
        }
        self.invalidate_search();
        if let Ok(book) = Notebook::load(&self.paths) {
            for w in self.wins.iter().filter(|w| !w.private && w.notebook_open) {
                send_ui(
                    &w.ui,
                    &ToUi::Notebook {
                        entries: &book.entries,
                    },
                );
            }
        }
        self.push_bookmarks();
        if settings {
            self.limit_live_tabs();
            self.push_power();
            crate::ui::hotkeys::configure(&self.settings);
            self.sync_spaces_setting();
            self.send(&ToUi::Settings {
                settings: &self.settings,
            });
            self.settings_to_other_windows();
        }
        self.push_state();
    }

    pub(super) fn center_action(&mut self, action: CenterAction) {
        if self.win().private {
            return;
        }
        if let Err(error) = self.handle_center(action) {
            self.send(&ToUi::CenterError { error });
        }
    }

    fn handle_center(&mut self, action: CenterAction) -> Result<()> {
        use CenterAction::*;
        match action {
            Widgets => {
                let enabled = |k: &str| {
                    self.settings.appearance.get(k).and_then(|v| v.as_bool()) == Some(true)
                };
                let article = self.modules.tools && enabled("homeArticle");
                if !enabled("homeNotes") && !enabled("homeReading") && !article {
                    return Ok(());
                }
                let book = Notebook::load(&self.paths).map_err(|_| Error::Storage)?;
                let notes = book
                    .entries
                    .iter()
                    .filter(|e| enabled("homeNotes") && !e.archived && e.body.is_some());
                let reading = book.entries.iter().filter(|e| {
                    enabled("homeReading") && !e.archived && !e.read && e.body.is_none()
                });
                let recent = if article {
                    let articles = crate::storage::offline::load(&self.paths)?;
                    let study = crate::storage::study::Study::load(&self.paths)?;
                    study
                        .places
                        .iter()
                        .filter(|p| p.cursor.progress < 10000)
                        .filter_map(|p| {
                            let a = &articles
                                .iter()
                                .find(|a| a.caption.url == p.url && a.edition() == p.edition)?
                                .caption;
                            Some((p.updated, (a.saved, a.title.clone(), p.cursor.progress)))
                        })
                        .max_by_key(|(updated, _)| *updated)
                        .map(|(_, data)| data)
                } else {
                    None
                };
                self.send(&ToUi::HomeWidgets {
                    recent,
                    notes: notes.clone().count(),
                    reading: reading.clone().count(),
                    pinned: notes
                        .filter(|e| e.pinned && !e.title.is_empty())
                        .max_by_key(|e| e.modified)
                        .map(|v| v.title.as_str()),
                    article: reading
                        .filter(|e| !e.title.is_empty())
                        .max_by_key(|e| e.modified)
                        .map(|v| v.title.as_str()),
                });
            }
            Diagnostics => {
                let u = self.updater.view(false, false);
                let mut tabs = 0;
                let mut sleeping = 0;
                for t in self.tabs.iter().filter(|t| !t.private) {
                    tabs += 1;
                    sleeping += usize::from(t.is_sleeping());
                }
                self.send(&ToUi::Diagnostics {
                    version: crate::update::current_string(),
                    os: std::env::consts::OS,
                    arch: std::env::consts::ARCH,
                    ram: crate::system::memory::ram(),
                    tabs,
                    sleeping,
                    crashed: crate::reports::crashed_before(),
                    check: u.checked,
                    failed: u.phase == crate::update::Phase::Failed,
                    preview: self.updater.beta(),
                    automatic: self.settings.check_updates,
                });
            }
            Tasks => self.open_tasks(),
            Recycle { id, version } => {
                if !self.win().notebook_open {
                    return Err(Error::Changed);
                }
                crate::storage::trash::Trash::entry(&self.paths, &id, &version)?;
                self.refresh_data(false);
                self.send(&ToUi::Toast {
                    text: "Перемещено в корзину",
                });
            }
            Trash | Restore { .. } | Discard { .. } => {
                let load = crate::storage::trash::Trash::load;
                match action {
                    Restore { id } => {
                        load(&self.paths)?.restore(
                            &self.paths,
                            &id,
                            &mut self.bookmarks,
                            &mut self.settings,
                        )?;
                        self.refresh_data(false);
                        self.send(&ToUi::Toast {
                            text: "Восстановлено из корзины",
                        });
                    }
                    Discard { id, confirm: true } => {
                        load(&self.paths)?.discard(&self.paths, &id)?
                    }
                    Discard { .. } => return Err(Error::Changed),
                    _ => {}
                }
                self.send(&ToUi::Recycle {
                    items: load(&self.paths)?.rows(),
                });
            }
            Dismiss => self.center.dismiss(self.cur),
            Import {
                token,
                parts,
                confirm,
            } => {
                if !confirm
                    || self.center.owner != Some(self.cur)
                    || token != self.center.token
                    || !parts.any()
                {
                    return Err(Error::Changed);
                }
                let archive = self.center.archive.take().ok_or(Error::Changed)?;
                self.center.owner = None;
                let changes = archive.import(self.profile_data(), parts);
                if parts.projects
                    && self.modules.projects
                    && let Ok(board) = crate::storage::projects::Board::load(&self.paths)
                {
                    self.board = Some(board);
                    self.board_changed();
                }
                self.refresh_data(parts.settings);
                self.send(&ToUi::ArchiveResult {
                    stage: "imported",
                    token,
                    counts: Some(changes?),
                });
            }
            Export { .. } | Unlock { .. } => {
                if self.center.busy || self.center.owner.is_some_and(|id| id != self.cur) {
                    return Err(Error::Changed);
                }
                self.center.dismiss(self.cur);
                let write = matches!(action, Export { .. });
                let lang = self.settings.ui_language;
                let title = match (lang, write) {
                    (Language::En, true) => "Save an encrypted Silqo archive",
                    (Language::En, false) => "Open an encrypted Silqo archive",
                    (_, true) => "Сохранить зашифрованный архив Silqo",
                    (_, false) => "Открыть зашифрованный архив Silqo",
                };
                let name = format!("Silqo-private-{}.json", now_secs());
                let Some(mut file) = pick(
                    &self.win().window,
                    if write {
                        Pick::SaveBackup(lang)
                    } else {
                        Pick::OpenBackup(lang)
                    },
                    title,
                    crate::downloads::folder().as_deref(),
                    write.then_some(&name),
                ) else {
                    self.send(&ToUi::ArchiveResult {
                        stage: "cancel",
                        token: 0,
                        counts: None,
                    });
                    return Ok(());
                };
                if write && file.extension().is_none() {
                    file.set_extension("json");
                }
                if write
                    && (file.exists()
                        || !file
                            .extension()
                            .is_some_and(|s| s.eq_ignore_ascii_case("json")))
                {
                    return Err(Error::SaveCopy);
                }
                let (secret, data) = match action {
                    Export { secret, parts } => {
                        (secret, Some(Archive::collect(self.profile_data(), parts)?))
                    }
                    Unlock { secret } => (secret, None),
                    _ => return Err(Error::Changed),
                };
                let events = self.events.clone();
                let token = self.center.token.wrapping_add(1);
                std::thread::Builder::new()
                    .name("silqo-archive".into())
                    .spawn(move || {
                        let result = if let Some(a) = data {
                            a.save(&file, secret).map(Finished::Written)
                        } else {
                            Archive::open(&file, secret).map(|a| Finished::Opened(Box::new(a)))
                        };
                        let _ = events.send_event(UserEvent::Archive(token, Box::new(result)));
                    })
                    .map_err(|_| Error::Storage)?;
                self.center.token = token;
                self.center.owner = Some(self.cur);
                self.center.busy = true;
                self.send(&ToUi::ArchiveResult {
                    stage: "working",
                    token,
                    counts: None,
                });
            }
        }
        Ok(())
    }

    pub(super) fn archive_ready(&mut self, token: u64, result: Result<Finished>) {
        if token != self.center.token {
            return;
        }
        self.center.busy = false;
        let Some(win) = self.center.owner.take() else {
            return;
        };
        if !self.wins.iter().any(|w| w.id == win && !w.private) {
            return;
        }
        let (stage, counts) = match result {
            Ok(Finished::Opened(data)) => {
                let summary = data.summary();
                self.center.owner = Some(win);
                self.center.archive = Some(data);
                ("preview", summary)
            }
            Ok(Finished::Written(summary)) => ("saved", summary),
            Err(error) => {
                self.send_to(win, &ToUi::CenterError { error });
                return;
            }
        };
        self.send_to(
            win,
            &ToUi::ArchiveResult {
                stage,
                token,
                counts: Some(counts),
            },
        );
    }
}
