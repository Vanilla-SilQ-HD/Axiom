//! Выбор профиля доступен только обычному окну. Открытый процесс профиля
//! получит пустой список адресов через instance и поднимет своё окно.

use super::{App, Win, windows};
use crate::{
    ipc::{TabRef, ToUi},
    storage::profiles::{Entry, Error, Look, Target, web_url},
};

impl App {
    fn show_profile(&self, win: &Win, entry: &Entry, look: Option<&Look>) {
        let title = if entry.name.is_empty() {
            crate::ui::DISPLAY_NAME.to_owned()
        } else {
            format!("{} — {}", crate::ui::DISPLAY_NAME, entry.name)
        };
        win.window.set_title(&title);
        let container = self.profiles.is_container(&entry.id);
        windows::send_ui(
            &win.ui,
            &ToUi::Profile {
                entry,
                look,
                container,
            },
        );
    }

    pub(super) fn profile_ready(&self) {
        if self.win().private {
            return;
        }
        if let Ok(entries) = self.profiles.list()
            && let Some(entry) = entries.iter().find(|e| e.id == self.profiles.current)
        {
            let prefs = self.profiles.preferences().unwrap_or_default();
            self.show_profile(self.win(), entry, prefs.looks.get(&entry.id));
        }
    }

    pub(super) fn profile_list(&self) {
        if self.win().private {
            return;
        }
        let result = self.profiles.list().and_then(|entries| {
            let preferences = self.profiles.preferences()?;
            let containers = entries
                .iter()
                .filter(|e| self.profiles.is_container(&e.id))
                .map(|e| e.id.clone())
                .collect();
            self.send(&ToUi::Profiles {
                containers,
                entries,
                preferences,
            });
            Ok(())
        });
        if result.is_err() {
            self.profile_result(result);
        }
    }

    fn profile_result(&self, result: Result<(), Error>) {
        self.send(&ToUi::ProfileResult {
            error: result.err(),
        });
    }

    fn profile_urls(&self, source: Option<&TabRef>) -> Result<Vec<String>, Error> {
        let Some(source) = source else {
            return Ok(Vec::new());
        };
        let tab = self.tabs.get(source.id).ok_or(Error::Tab)?;
        if tab.win != self.cur || tab.url != source.url || web_url(&tab.url).is_none() {
            return Err(Error::Tab);
        }
        Ok(vec![tab.url.clone()])
    }

    pub(super) fn profile_create(
        &self,
        name: &str,
        look: Option<&Look>,
        tab: Option<&TabRef>,
        container: bool,
    ) {
        if !self.win().private {
            let result = self.profile_urls(tab).and_then(|urls| {
                let id = if container {
                    self.profiles
                        .create_container(name, self.settings.ui_language, look)?
                } else {
                    self.profiles
                        .create(name, self.settings.ui_language, look)?
                };
                launch(&id, &urls)
            });
            self.profile_result(result);
        }
    }

    pub(super) fn profile_open(&self, id: &str, tab: Option<&TabRef>, container: bool) {
        if !self.win().private {
            let result = self.profiles.lookup(id).and_then(|_| {
                if container && !self.profiles.is_container(id) {
                    return Err(Error::Missing);
                }
                if id == self.profiles.current {
                    return Err(Error::Tab);
                }
                launch(id, &self.profile_urls(tab)?)
            });
            self.profile_result(result);
        }
    }

    pub(super) fn profile_rename(&self, name: &str, look: Option<&Look>) {
        if self.win().private {
            return;
        }
        let result = self.profiles.rename(name, look);
        if result.is_ok() {
            let entry = Entry {
                id: self.profiles.current.clone(),
                name: name.trim().into(),
            };
            let prefs = self.profiles.preferences().unwrap_or_default();
            for win in self.wins.iter().filter(|w| !w.private) {
                self.show_profile(win, &entry, prefs.looks.get(&entry.id));
            }
        }
        self.profile_result(result);
    }

    pub(super) fn profile_target(&self, target: Target, id: &str) {
        if !self.win().private {
            self.profile_result(self.profiles.set_target(target, id));
        }
    }

    pub(super) fn profile_site(&self, site: &str, id: Option<&str>) {
        if !self.win().private {
            self.profile_result(self.profiles.set_site(site, id));
        }
    }

    pub(super) fn profile_shortcut(&self, id: &str) {
        if self.win().private {
            return;
        }
        self.profile_result(self.profiles.lookup(id).and_then(|_| {
            let entry = self
                .profiles
                .list()?
                .into_iter()
                .find(|e| e.id == id)
                .ok_or(Error::Missing)?;
            crate::system::profile_shortcut::create(&entry, self.settings.ui_language)
        }));
    }
}

fn launch(id: &str, urls: &[String]) -> Result<(), Error> {
    let mut child = crate::launch::spawn(id, urls).map_err(|_| Error::Launch)?;
    // На Linux даже короткий запуск для активации чужого окна нужно дождаться.
    let _ = std::thread::Builder::new()
        .name("silqo-profile".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}
