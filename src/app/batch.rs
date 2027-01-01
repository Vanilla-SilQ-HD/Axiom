//! Выбор хранится в интерфейсе. При применении повторно проверяем окно,
//! пространство и адрес каждой вкладки, прежде чем менять первую.
use super::{App, windows::send_ui};
use crate::{
    ipc::{BatchAction, TabRef, ToUi},
    storage::{
        reminders,
        session::valid_alias,
        tab_library::{self, Error, Library, eligible},
    },
    tabs::{MAX_GROUP_NAME, TabId, TabStore, WinId},
};
use std::collections::HashSet;

pub(super) fn selected(tabs: &TabStore, win: WinId, refs: &[TabRef]) -> Result<Vec<TabId>, Error> {
    if refs.is_empty() || refs.len() > 500 {
        return Err(Error::Limit);
    }
    let mut ids = HashSet::with_capacity(refs.len());
    for r in refs {
        let tab = tabs.get(r.id).ok_or(Error::Changed)?;
        if !ids.insert(r.id)
            || tab.win != win
            || tabs.off_space(tab)
            || !eligible(&r.url)
            || tab.url != r.url
            || tab.ai
        {
            return Err(Error::Changed);
        }
    }
    Ok(tabs
        .in_window(win)
        .filter(|t| ids.contains(&t.id))
        .map(|t| t.id)
        .collect())
}

impl App {
    pub(super) fn reminders(&self, all: bool) {
        if (!all && self.win().private) || self.safe {
            return;
        }
        if let Ok(rows) = reminders::list(&self.paths) {
            for w in self
                .wins
                .iter()
                .filter(|w| !w.private && (all || w.id == self.cur))
            {
                send_ui(&w.ui, &ToUi::Reminders { rows: &rows });
            }
        }
    }

    pub(super) fn tab_batch(&mut self, action: BatchAction, refs: &[TabRef]) {
        let win = self.cur;
        let result = self.apply_batch(action, refs);
        self.send_to(
            win,
            &ToUi::BatchResult {
                count: result.unwrap_or_default(),
                error: result.err(),
            },
        );
    }

    /// Reuse the same snapshot filtering for branches and task workspaces. Omit
    /// space bindings so opening a copy cannot redirect a project's autosave.
    pub(super) fn page_subset(
        &self,
        ids: &[TabId],
    ) -> Result<crate::storage::session::Session, Error> {
        if self.win().private || self.safe || ids.is_empty() || ids.len() > 500 {
            return Err(Error::Changed);
        }
        let keep: HashSet<_> = ids.iter().copied().collect();
        let mut s = self.capture_session(Some(self.cur));
        if s.windows.len() != 1 {
            return Err(Error::Changed);
        }
        s.windows[0].spaces.clear();
        for (page, tab) in s.tabs.iter_mut().zip(self.tabs.in_window(self.cur)) {
            if !keep.contains(&tab.id) || tab.private || tab.ai {
                page.url.clear();
            }
            page.title.retain(|c| !c.is_control());
            page.space = None;
        }
        let s = tab_library::snapshot(s)?;
        if s.tabs.len() != ids.len() {
            return Err(Error::Changed);
        }
        Ok(s)
    }

    fn close_batch(&mut self, ids: &[TabId]) {
        if self.tabs.visible(self.cur).all(|t| ids.contains(&t.id)) {
            let blank = self.tabs.add(
                self.cur,
                crate::tabs::omnibox::NEWTAB.into(),
                String::new(),
                false,
                None,
            );
            self.activate(blank);
        }
        // Активную закрываем последней, иначе можно разбудить соседние.
        let active = self.active();
        for &id in ids.iter().filter(|&&id| Some(id) != active) {
            self.remove_tab(id, true);
        }
        if let Some(id) = active.filter(|id| ids.contains(id)) {
            self.close_tab(id);
        }
    }

    fn apply_batch(&mut self, action: BatchAction, refs: &[TabRef]) -> Result<usize, Error> {
        if let BatchAction::Remind { id, url, open } = action {
            if self.win().private || self.safe || !refs.is_empty() {
                return Err(Error::Changed);
            }
            let item = reminders::take(&self.paths, id, &url)?;
            self.reminders(true);
            if open {
                self.new_tab(Some(&item.url));
            }
            return Ok(1);
        }
        let ids = selected(&self.tabs, self.cur, refs)?;
        let first = ids[0];
        let full_grid = ids.iter().all(|&id| {
            self.tabs
                .split_of(id)
                .is_none_or(|s| s.ids().all(|t| ids.contains(&t)))
        });
        let unpinned = ids
            .iter()
            .all(|&id| self.tabs.get(id).is_some_and(|t| !t.pinned));
        match action {
            BatchAction::Branch {
                name,
                project,
                revision,
                close,
                confirmed,
            } => {
                let name = name.trim();
                if self.safe
                    || self.win().private
                    || name.is_empty()
                    || name.chars().count() > 64
                    || name.chars().any(char::is_control)
                {
                    return Err(Error::Name);
                }
                if close
                    && (!confirmed
                        || project.is_some()
                        || !full_grid
                        || !unpinned
                        || ids.iter().any(|&id| {
                            self.downloads.is_busy(id)
                                || self.tabs.get(id).is_none_or(|t| {
                                    t.keep_alive
                                        || t.no_sleep
                                        || t.sound.on()
                                        || t.loading
                                        || t.is_waking()
                                })
                        }))
                {
                    return Err(Error::Changed);
                }
                let pages = self.page_subset(&ids)?;
                if let Some(project) = project {
                    self.board.as_mut().ok_or(Error::Storage)?.keep_branch(
                        &self.paths,
                        revision,
                        &project,
                        name,
                        pages,
                    )?;
                    self.board_changed();
                } else {
                    let mut library = Library::load(&self.paths)?;
                    library.begin(library.revision)?;
                    let title = format!(
                        "↳ {} · {}",
                        name.chars().take(42).collect::<String>().trim(),
                        library.revision
                    );
                    library.save_session(&title, false, pages)?;
                    library.save(&self.paths)?;
                    self.publish_library(&library);
                    if close {
                        self.close_batch(&ids);
                    }
                }
            }
            BatchAction::Grid {} => {
                if !full_grid || !self.tabs.grid(&ids, 0.5) {
                    return Err(Error::Changed);
                }
                let active = self.active().filter(|id| ids.contains(id)).unwrap_or(first);
                self.activate(active);
            }
            BatchAction::Rename { name } => {
                let name = name.trim();
                if ids.len() != 1 || !valid_alias(name) {
                    return Err(Error::Name);
                }
                self.tabs.get_mut(first).ok_or(Error::Changed)?.alias = name.to_owned();
            }
            BatchAction::Move { space } => {
                if !self.tabs.spaces_enabled()
                    || !full_grid
                    || !unpinned
                    || space.is_some_and(|s| self.tabs.space(s).is_none_or(|p| p.win != self.cur))
                {
                    return Err(Error::Changed);
                }
                let destination = space.unwrap_or_else(|| self.tabs.new_space(self.cur));
                for tab in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
                    tab.group = None;
                    tab.group_exempt = true;
                    tab.space = destination;
                }
                self.tabs.settle(self.cur);
                let active = self.active().filter(|id| ids.contains(id)).unwrap_or(first);
                self.activate(active);
            }
            BatchAction::Group { name } => {
                let name = name.trim();
                if !full_grid
                    || !unpinned
                    || ids
                        .iter()
                        .any(|&id| self.tabs.space_of(id) != self.tabs.space_of(first))
                {
                    return Err(Error::Changed);
                }
                if name.chars().count() > MAX_GROUP_NAME || name.chars().any(char::is_control) {
                    return Err(Error::Name);
                }
                let group = self.tabs.new_group(self.cur);
                if let Some(g) = self.tabs.group_mut(group) {
                    g.name = name.into();
                }
                for tab in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
                    tab.group = Some(group);
                    tab.group_exempt = false;
                }
                self.tabs.settle(self.cur);
            }
            BatchAction::Sleep {} => {
                let ready: Vec<_> = self
                    .sleep_candidates()
                    .into_iter()
                    .map(|(_, id)| id)
                    .filter(|id| {
                        ids.contains(id)
                            && self
                                .tabs
                                .get(*id)
                                .is_some_and(|t| !t.loading && !t.is_waking())
                    })
                    .collect();
                for &id in &ready {
                    self.request_sleep(id);
                }
                return Ok(ready.len());
            }
            BatchAction::Later { when, close } => {
                if self.safe
                    || self.win().private
                    || close
                        && (!full_grid
                            || !unpinned
                            || ids.iter().any(|&id| {
                                self.downloads.is_busy(id)
                                    || self.tabs.get(id).is_none_or(|t| {
                                        t.keep_alive || t.sound.on() || t.loading || t.is_waking()
                                    })
                            }))
                {
                    return Err(Error::Changed);
                }
                reminders::schedule(
                    &self.paths,
                    when,
                    ids.iter()
                        .filter_map(|&id| self.tabs.get(id))
                        .map(|t| (t.label(), t.url.as_str())),
                )?;
                self.reminders(true);
                if close {
                    self.close_batch(&ids);
                }
            }
            BatchAction::Remind { .. } => return Err(Error::Changed),
        }
        self.session_dirty = true;
        self.push_state();
        Ok(ids.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selections_reject_stale_duplicate_or_foreign_targets() -> anyhow::Result<()> {
        let mut tabs = TabStore::default();
        let url = "https://one.example/";
        let a = tabs.add(1, url.into(), String::new(), false, None);
        let b = tabs.add(2, url.into(), String::new(), false, None);
        let target = |id| TabRef {
            id,
            url: url.into(),
        };
        assert_eq!(selected(&tabs, 1, &[target(a)])?, [a]);
        assert!(selected(&tabs, 1, &[target(a), target(b)]).is_err());
        assert!(selected(&tabs, 1, &[target(a), target(a)]).is_err());
        if let Some(t) = tabs.get_mut(a) {
            t.url.push_str("other");
        }
        assert!(selected(&tabs, 1, &[target(a)]).is_err());
        Ok(())
    }
}
