//! Выбор профиля доступен только обычному окну. Открытый процесс профиля
//! получит пустой список адресов через instance и поднимет своё окно.

use std::process::Command;

use super::{App, Win, windows};
use crate::{
    ipc::ToUi,
    storage::profiles::{Entry, Error, Profiles},
};

impl App {
    fn show_profile(win: &Win, entry: &Entry) {
        let title = if entry.name.is_empty() {
            crate::ui::DISPLAY_NAME.to_owned()
        } else {
            format!("{} — {}", crate::ui::DISPLAY_NAME, entry.name)
        };
        win.window.set_title(&title);
        windows::send_ui(&win.ui, &ToUi::Profile { entry });
    }

    pub(super) fn profile_ready(&self) {
        if self.win().private {
            return;
        }
        if let Ok(entries) = self.profiles.list()
            && let Some(entry) = entries.iter().find(|e| e.id == self.profiles.current)
        {
            Self::show_profile(self.win(), entry);
        }
    }

    pub(super) fn profile_list(&self) {
        if self.win().private {
            return;
        }
        match self.profiles.list() {
            Ok(entries) => self.send(&ToUi::Profiles { entries }),
            Err(error) => self.profile_result(Err(error)),
        }
    }

    fn profile_result(&self, result: Result<(), Error>) {
        self.send(&ToUi::ProfileResult {
            error: result.err(),
        });
    }

    pub(super) fn profile_create(&self, name: &str) {
        if !self.win().private {
            let result = self
                .profiles
                .create(name, self.settings.ui_language)
                .and_then(|id| launch(&id));
            self.profile_result(result);
        }
    }

    pub(super) fn profile_open(&self, id: &str) {
        if !self.win().private {
            let result = self.profiles.lookup(id).and_then(|_| launch(id));
            self.profile_result(result);
        }
    }

    pub(super) fn profile_rename(&self, name: &str) {
        if self.win().private {
            return;
        }
        let result = self.profiles.rename(name);
        if result.is_ok() {
            let entry = Entry {
                id: self.profiles.current.clone(),
                name: name.trim().into(),
            };
            for win in self.wins.iter().filter(|w| !w.private) {
                Self::show_profile(win, &entry);
            }
        }
        self.profile_result(result);
    }
}

fn launch(id: &str) -> Result<(), Error> {
    let exe = std::env::current_exe().map_err(|_| Error::Launch)?;
    let mut child = Command::new(exe)
        .args(Profiles::argument(id))
        .spawn()
        .map_err(|_| Error::Launch)?;
    // На Linux даже короткий запуск для активации чужого окна нужно дождаться.
    let _ = std::thread::Builder::new()
        .name("silqo-profile".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}
