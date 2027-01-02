//! Библиотека вкладок. Интерфейс получает список только на время открытия
//! библиотеки, а на новую вкладку — только карточки избранных сессий.

use std::{collections::HashSet, rc::Rc};

use super::{
    App, Win,
    windows::{NewWindow, Then, send_ui},
};
use crate::{
    ipc::{LibraryAction, LibraryEdit, LibraryTab, TabRef, ToUi},
    storage::tab_library::{Error, Library, eligible},
    tabs::{Tab, TabId, TabStore},
};

fn selected<'a>(tabs: &'a TabStore, source: &TabRef) -> Result<&'a Tab, Error> {
    tabs.get(source.id)
        .filter(|t| !t.private && t.url == source.url && eligible(&t.url))
        .ok_or(Error::Changed)
}

fn protected(tabs: &TabStore, t: &Tab, kept: &[String], mini: Option<TabId>) -> bool {
    t.pinned
        || tabs.is_active(t.id)
        || tabs.partner(t.id).is_some()
        || t.loading
        || t.is_waking()
        || t.sound.on()
        || t.keep_alive
        || t.kept_awake(kept)
        || mini == Some(t.id)
}

/// Проверяем всю выбранную группу до первого закрытия. Даже если вкладка
/// успела перейти по ссылке или стала активной в другом окне, ничего не закроем.
fn check_duplicates(
    tabs: &TabStore,
    keep: &TabRef,
    ids: &[TabId],
    kept: &[String],
    mini: Option<TabId>,
) -> Result<(), Error> {
    let original = selected(tabs, keep)?;
    let mut seen = HashSet::from([keep.id]);
    for &id in ids {
        let t = tabs.get(id).ok_or(Error::Changed)?;
        if !seen.insert(id) || t.private || t.url != original.url || protected(tabs, t, kept, mini)
        {
            return Err(Error::Changed);
        }
    }
    Ok(())
}

impl App {
    pub(super) fn library_ready(&self) {
        if !self.win().private {
            self.send_favorites(self.win());
        }
    }

    fn send_favorites(&self, win: &Win) {
        send_ui(
            &win.ui,
            &ToUi::LibraryFavorites {
                sessions: &self.recovery.favorites,
            },
        );
    }

    pub(super) fn send_library(win: &Win, library: &Library) {
        send_ui(
            &win.ui,
            &ToUi::Library {
                revision: library.revision,
                auto_session: library.auto_session,
                sessions: library.sessions.iter().map(|s| s.card()).collect(),
                collections: &library.collections,
            },
        );
    }

    pub(super) fn send_library_tabs(&self, win: &Win) {
        if win.private {
            return;
        }
        let mut tabs = Vec::new();
        for (i, w) in self.wins.iter().filter(|w| !w.private).enumerate() {
            for t in self.tabs.in_window(w.id).filter(|t| !t.private) {
                let web = eligible(&t.url);
                tabs.push(LibraryTab {
                    id: t.id,
                    window: i + 1,
                    here: w.id == win.id,
                    space: self.tabs.space(t.space).map_or("", |s| s.name.as_str()),
                    group: t
                        .group
                        .and_then(|id| self.tabs.group(id))
                        .map(|g| g.name.as_str()),
                    title: &t.title,
                    url: if web || t.is_internal() { &t.url } else { "" },
                    active: self.tabs.is_active(t.id),
                    pinned: t.pinned,
                    web,
                    protected: protected(
                        &self.tabs,
                        t,
                        &self.settings.no_sleep_sites,
                        self.mini.as_ref().map(|m| m.id),
                    ),
                });
            }
        }
        send_ui(
            &win.ui,
            &ToUi::LibraryTabs {
                tabs,
                recent: self.recent_items(),
            },
        );
    }

    pub(super) fn library_action(&mut self, action: LibraryAction) {
        if self.win().private {
            return;
        }
        let origin = self.cur;
        let result = self.run_library_action(action);
        if matches!(result, Err(Error::Changed)) && self.win().library_open {
            self.send_library_tabs(self.win());
            if let Ok(library) = Library::load(&self.paths) {
                Self::send_library(self.win(), &library);
            }
        }
        if let Err(error) = result {
            self.send_to(origin, &ToUi::LibraryResult { error: Some(error) });
        }
    }

    fn run_library_action(&mut self, action: LibraryAction) -> Result<(), Error> {
        if !self.win().library_open
            && !matches!(
                action,
                LibraryAction::Focus { .. }
                    | LibraryAction::Open { .. }
                    | LibraryAction::Watch { .. }
            )
        {
            return Err(Error::Changed);
        }
        match action {
            LibraryAction::Watch { open } => {
                self.recovery.forget_backup(self.cur);
                self.win_mut().library_open = open;
                if open {
                    self.send_library_tabs(self.win());
                    self.send_history_cards(self.win());
                    Self::send_library(self.win(), &Library::load(&self.paths)?);
                }
            }
            LibraryAction::Focus { id } => {
                if !self.tabs.get(id).is_some_and(|t| !t.private) {
                    return Err(Error::Changed);
                }
                self.activate(id);
                self.focus_switched();
            }
            LibraryAction::Open { id } => self.open_saved(id)?,
            LibraryAction::Inspect { source } => {
                let session = self.saved_copy(source)?;
                self.send(&ToUi::LibraryPreview {
                    source,
                    session: &session,
                });
                self.send(&ToUi::LibraryResult { error: None });
            }
            LibraryAction::Restore {
                source,
                indices,
                skip_open,
            } => self.restore_selection(source, &indices, skip_open)?,
            LibraryAction::FindWindows { query } => {
                self.send(&ToUi::LibraryWindowMatches {
                    query: &query,
                    windows: self.recent_windows(&query),
                });
            }
            LibraryAction::Reopen { id } => {
                let closed = self.tabs.take_recent(id).ok_or(Error::Changed)?;
                self.send(&ToUi::LibraryResult { error: None });
                self.restore_closed_tab(closed);
                self.focus_switched();
            }
            LibraryAction::ConfigureHistory { policy } => self.configure_history(policy)?,
            LibraryAction::ExportBackup { parts } => self.export_backup(parts)?,
            LibraryAction::ReadBackup => self.read_backup()?,
            LibraryAction::ImportBackup { token, parts, .. } => self.import_backup(token, parts)?,
            LibraryAction::CancelBackup => self.recovery.forget_backup(self.cur),
            LibraryAction::CloseDuplicates { keep, ids, .. } => {
                check_duplicates(
                    &self.tabs,
                    &keep,
                    &ids,
                    &self.settings.no_sleep_sites,
                    self.mini.as_ref().map(|m| m.id),
                )?;
                // Только фоновые вкладки вне разделённого вида. Не перестраиваем
                // панели всех окон для каждого из сотен возможных дубликатов.
                let back = self.cur;
                for id in ids.into_iter().rev() {
                    if let Some(win) = self.tabs.win_of(id) {
                        self.enter(win);
                        self.remove_tab(id, true);
                    }
                }
                self.enter(back);
                self.push_state();
                self.send(&ToUi::LibraryResult { error: None });
            }
            LibraryAction::Edit { revision, change } => {
                let mut library = Library::load(&self.paths)?;
                library.begin(revision)?;
                self.change_library(&mut library, change)?;
                library.save(&self.paths)?;
                self.publish_library(&library);
                self.send(&ToUi::LibraryResult { error: None });
            }
        }
        Ok(())
    }

    pub(super) fn publish_library(&mut self, library: &Library) {
        if !self.modules.tabs {
            return;
        }
        self.recovery.track(library.auto_session);
        self.recovery.favorites = library.favorites();
        for win in self.wins.iter().filter(|w| !w.private) {
            if win.library_open {
                Self::send_library(win, library);
            }
            self.send_favorites(win);
        }
    }

    fn change_library(&self, library: &mut Library, change: LibraryEdit) -> Result<(), Error> {
        match change {
            LibraryEdit::Replace { id, all, .. } => library
                .replace_session(id, self.capture_session((!all).then_some(self.cur)))
                .map(|_| ()),
            LibraryEdit::AutoUpdate { id, enabled, .. } => library.set_auto(id, enabled),
            LibraryEdit::Rollback { id, .. } => library.rollback(id),
            LibraryEdit::SaveSession {
                name,
                all,
                favorite,
            } => {
                let session = self.capture_session((!all).then_some(self.cur));
                library.save_session(&name, favorite, session)
            }
            LibraryEdit::CreateCollection { name, tab } => {
                library.create_collection(&name)?;
                if let Some(tab) = tab {
                    let source = selected(&self.tabs, &tab)?;
                    let id = library.revision;
                    library.begin(id)?;
                    library.add_site(id, &source.title, &source.url)?;
                }
                Ok(())
            }
            LibraryEdit::AddSite { id, tab } => {
                let source = selected(&self.tabs, &tab)?;
                library.add_site(id, &source.title, &source.url)
            }
            LibraryEdit::Rename { id, name } => library.rename(id, &name),
            LibraryEdit::Favorite { id, value } => library.favorite(id, value),
            LibraryEdit::Remove { id, .. } => {
                crate::storage::trash::Trash::library(&self.paths, library, id)?;
                library.remove(id)
            }
        }
    }

    pub(super) fn queue_session(&mut self, session: crate::storage::session::Session) {
        self.queue_with_reader(session, None);
    }

    pub(super) fn queue_with_reader(
        &mut self,
        session: crate::storage::session::Session,
        reader: Option<u64>,
    ) {
        let session = Rc::new(session);
        for index in 0..session.windows.len() {
            self.pending_windows.push(NewWindow {
                tabs: Vec::new(),
                at: None,
                private: false,
                then: Some(Then::Library(
                    Rc::clone(&session),
                    index,
                    reader.filter(|_| index == 0),
                )),
            });
        }
    }

    fn open_saved(&mut self, id: u64) -> Result<(), Error> {
        let library = Library::load(&self.paths)?;
        if let Some(saved) = library.sessions.into_iter().find(|s| s.id == id) {
            self.queue_session(saved.session);
            return Ok(());
        }
        let link = library
            .collections
            .into_iter()
            .flat_map(|c| c.links)
            .find(|l| l.id == id)
            .ok_or(Error::Changed)?;
        self.add_page_tab(self.untracked(link.url), false, self.active(), false);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const URL: &str = "https://example.org/page?view=1#topic";

    fn add(tabs: &mut TabStore, win: u64) -> TabId {
        tabs.add(win, URL.into(), String::new(), false, None)
    }

    #[test]
    fn duplicates_require_the_same_live_address_and_an_untouched_original() -> Result<(), Error> {
        let mut tabs = TabStore::default();
        let keep = TabRef {
            id: add(&mut tabs, 1),
            url: URL.into(),
        };
        tabs.set_active(keep.id);
        let a = add(&mut tabs, 1);
        let b = add(&mut tabs, 2);
        assert!(check_duplicates(&tabs, &keep, &[a, b], &[], None).is_ok());
        for ids in [vec![a, a], vec![a, keep.id], vec![a, 9999]] {
            assert_eq!(
                check_duplicates(&tabs, &keep, &ids, &[], None),
                Err(Error::Changed)
            );
        }
        for changed in [
            "https://example.org/page?view=2#topic",
            "https://example.org/page?view=1#other",
        ] {
            tabs.get_mut(b).ok_or(Error::Changed)?.url = changed.into();
            assert!(check_duplicates(&tabs, &keep, &[a, b], &[], None).is_err());
        }
        tabs.get_mut(keep.id).ok_or(Error::Changed)?.url = "https://example.org/".into();
        assert!(check_duplicates(&tabs, &keep, &[a], &[], None).is_err());
        assert!(selected(&tabs, &keep).is_err());
        Ok(())
    }

    #[test]
    fn duplicate_that_started_playing_or_is_kept_by_site_rule_blocks_the_whole_batch()
    -> Result<(), Error> {
        let mut tabs = TabStore::default();
        let keep = TabRef {
            id: add(&mut tabs, 1),
            url: URL.into(),
        };
        let extra = add(&mut tabs, 1);
        let audio = add(&mut tabs, 1);
        let ids = [extra, audio];
        check_duplicates(&tabs, &keep, &ids, &[], None)?;
        assert!(check_duplicates(&tabs, &keep, &ids, &["example.org".into()], None).is_err());
        tabs.get_mut(audio)
            .ok_or(Error::Changed)?
            .sound
            .heard(true, std::time::Instant::now());
        assert!(check_duplicates(&tabs, &keep, &ids, &[], None).is_err());
        check_duplicates(&tabs, &keep, &[extra], &[], None)?;
        Ok(())
    }

    #[test]
    fn private_and_busy_tabs_are_never_removed() -> Result<(), Error> {
        let mut tabs = TabStore::default();
        let keep = TabRef {
            id: add(&mut tabs, 1),
            url: URL.into(),
        };
        let spare = add(&mut tabs, 1);
        tabs.mark_private(2);
        let private = TabRef {
            id: add(&mut tabs, 2),
            url: URL.into(),
        };
        assert!(selected(&tabs, &private).is_err());
        assert!(check_duplicates(&tabs, &private, &[spare], &[], None).is_err());
        assert!(check_duplicates(&tabs, &keep, &[private.id], &[], None).is_err());
        assert!(check_duplicates(&tabs, &keep, &[spare], &[], Some(spare)).is_err());
        let locked = |tabs: &TabStore| check_duplicates(tabs, &keep, &[spare], &[], None).is_err();
        for change in [
            |t: &mut Tab| t.pinned = true,
            |t: &mut Tab| t.keep_alive = true,
            |t: &mut Tab| t.no_sleep = true,
            |t: &mut Tab| t.loading = true,
        ] {
            let t = tabs.get_mut(spare).ok_or(Error::Changed)?;
            t.pinned = false;
            t.keep_alive = false;
            t.no_sleep = false;
            t.loading = false;
            change(t);
            assert!(locked(&tabs));
        }
        tabs.get_mut(spare).ok_or(Error::Changed)?.loading = false;
        tabs.set_active(spare);
        assert!(locked(&tabs));
        tabs.set_active(keep.id);
        assert!(tabs.split(keep.id, spare, 0.5));
        assert!(locked(&tabs));
        Ok(())
    }
}
