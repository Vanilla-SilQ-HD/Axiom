//! Изменения рассылаются только обычным окнам с открытой панелью.
//! Ненулевой номер запроса получает лишь то окно, из которого сделана правка.

use super::{App, windows::send_ui};
use crate::{
    ipc::{NotebookAction, ToUi},
    storage::notebook::{Error, Notebook},
};

impl App {
    pub(super) fn notebook_action(&mut self, request: u32, action: NotebookAction) {
        if self.win().private || request == 0 {
            return;
        }
        if let Err(error) = self.edit_notebook(request, action) {
            self.send_to(
                self.cur,
                &ToUi::NotebookChange {
                    request,
                    entry: None,
                    error: Some(error),
                },
            );
            if error == Error::Changed
                && self.win().notebook_open
                && let Ok(book) = Notebook::load(&self.paths)
            {
                self.send_to(
                    self.cur,
                    &ToUi::Notebook {
                        entries: &book.entries,
                    },
                );
            }
        }
    }

    fn edit_notebook(&mut self, request: u32, action: NotebookAction) -> Result<(), Error> {
        if let NotebookAction::Unsaved { value } = action {
            self.win_mut().notebook_unsaved = self.win().notebook_open && value;
            return Ok(());
        }
        if let NotebookAction::Watch { open } = action {
            self.win_mut().notebook_open = open;
            if !open {
                self.win_mut().notebook_unsaved = false;
            } else {
                let book = Notebook::load(&self.paths)?;
                self.send_to(
                    self.cur,
                    &ToUi::Notebook {
                        entries: &book.entries,
                    },
                );
            }
            return Ok(());
        }
        let mut book = Notebook::load(&self.paths)?;
        let entry = match action {
            NotebookAction::Queue { tab } => {
                let page = self
                    .tabs
                    .in_window(self.cur)
                    .find(|t| t.id == tab.id && !t.private && t.url == tab.url)
                    .ok_or(Error::Changed)?;
                book.read_later(&page.title, &page.url)?
            }
            _ if !self.win().notebook_open => return Err(Error::Changed),
            NotebookAction::Save {
                id,
                version,
                title,
                body,
                url,
            } => book.note(&id, &version, title, body, url)?,
            NotebookAction::Set {
                id,
                version,
                flag,
                value,
            } => book.flag(&id, &version, flag, value)?,
            NotebookAction::Open { id, version } => {
                let link = book
                    .entries
                    .iter()
                    .find(|e| e.id == id && e.version == version)
                    .and_then(|e| e.url.as_deref())
                    .ok_or(Error::Changed)?;
                self.new_tab(Some(link));
                return Ok(());
            }
            NotebookAction::Watch { .. } | NotebookAction::Unsaved { .. } => return Ok(()),
        };
        book.save(&self.paths)?;
        self.invalidate_search();
        for win in self
            .wins
            .iter()
            .filter(|w| !w.private && (w.notebook_open || w.id == self.cur))
        {
            send_ui(
                &win.ui,
                &ToUi::NotebookChange {
                    request: if win.id == self.cur { request } else { 0 },
                    entry: Some(&entry),
                    error: None,
                },
            );
        }
        Ok(())
    }
}
