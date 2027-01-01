//! Веб-интерфейс выбирает предложение, а не присылает настройки, проект или
//! текст чужих заметок. Перед применением повторно сверяем обе стороны.
use super::{App, Delivery, Error, Journal, Notebook, Outcome, ToUi, send_ui};
use crate::{
    ipc::{Decision, DeviceAction},
    storage::{
        notebook::{Entry, Flag},
        projects::Project,
        sync::{
            devices::{Preferences, Theme, tab_link},
            digest,
        },
    },
};
use serde::Serialize;
use serde_json::{Value, json};
type Result<T> = std::result::Result<T, Error>;

enum Proposal<'a> {
    Project(&'a Project),
    Settings(&'a Preferences),
    Theme(&'a Theme),
    Conflict(&'a Entry, &'a Entry),
}
struct Offer<'a> {
    id: String,
    proposed: Proposal<'a>,
    detail: Value,
}
fn version<T: Serialize>(v: T) -> String {
    digest(&serde_json::to_vec(&v).unwrap_or_default())
}
fn summary(p: &Project) -> Value {
    json!({"title":p.name,"tabs":p.saved.as_ref().map_or(0,|s|s.tabs.len()),"links":p.links.len(),"notes":p.notes.len(),"updated":p.updated,"color":p.color})
}
fn note_summary(e: &Entry) -> Value {
    json!({"title":e.title,"text":e.body.as_deref().unwrap_or_default().chars().take(500).collect::<String>(),"modified":e.modified})
}
fn note_offers<'a>(journal: &Journal, book: &'a Notebook) -> Vec<Offer<'a>> {
    let mut list = vec![];
    for (a, b) in &journal.conflicts {
        let find = |id: &str| {
            book.entries
                .iter()
                .find(|e| e.id == id && e.body.is_some() && !e.archived)
        };
        if let (Some(first), Some(second)) = (find(a), find(b)) {
            let id = version((a, b, &first.version, &second.version));
            list.push(Offer{id,proposed:Proposal::Conflict(first,second),detail:json!({"kind":"note","local":note_summary(first),"remote":note_summary(second)})});
        }
    }
    list
}

impl App {
    fn offers<'a>(&'a self, book: &'a Notebook) -> Vec<Offer<'a>> {
        let mut result = note_offers(&self.sync.journal, book);
        // Одна и та же редакция часто приходит от нескольких устройств.
        // Решение относится к данным с обеих сторон, а не к имени отправителя.
        let mut seen = std::collections::HashSet::new();
        let mut pending = |id: &String| !self.sync.journal.done(id) && seen.insert(id.clone());
        for (peer, snapshot) in &self.sync.seen.1 {
            let shared = &snapshot.shared;
            if let Some(board) = &self.board {
                for project in &shared.projects {
                    let local = board.get(&project.id);
                    if local == Some(project) {
                        continue;
                    }
                    let collision = board.projects.iter().find(|p| {
                        p.id != project.id && p.name.to_lowercase() == project.name.to_lowercase()
                    });
                    let id = version(("project", project, local, collision));
                    if !pending(&id) {
                        continue;
                    }
                    let detail = json!({"peer":peer,"kind":"project","remote":summary(project),"local":local.or(collision).map(summary),"unique":collision.is_none()});
                    result.push(Offer {
                        id,
                        proposed: Proposal::Project(project),
                        detail,
                    });
                }
            }
            if let Some(prefs) = &shared.settings {
                let mut next = self.settings.clone();
                prefs.apply(&mut next);
                if next != self.settings {
                    let local = Preferences::collect(&self.settings);
                    let id = version(("settings", prefs, &local));
                    if pending(&id) {
                        let detail =
                            json!({"peer":peer,"kind":"settings","local":local,"remote":prefs});
                        result.push(Offer {
                            id,
                            proposed: Proposal::Settings(prefs),
                            detail,
                        });
                    }
                }
            }
            if let Some(theme) = &shared.theme {
                let mut next = self.settings.clone();
                theme.apply(&mut next);
                if next != self.settings {
                    let local = Theme::collect(&self.settings);
                    let id = version(("theme", theme, &local));
                    if pending(&id) {
                        let detail =
                            json!({"peer":peer,"kind":"theme","local":local,"remote":theme});
                        result.push(Offer {
                            id,
                            proposed: Proposal::Theme(theme),
                            detail,
                        });
                    }
                }
            }
        }
        result
    }

    fn device_book(&self) -> Result<Notebook> {
        if self.sync.journal.conflicts.is_empty() {
            return Ok(Notebook::default());
        }
        Notebook::load(&self.paths).map_err(|_| Error::Storage)
    }

    fn devices_view(&self) -> Result<()> {
        let book = self.device_book()?;
        let sync = &self.sync;
        let peers: Vec<_> = sync
            .seen
            .1
            .iter()
            .filter(|(_, peer)| peer.shared.visible())
            .map(|(id, peer)| {
                let s = &peer.shared;
                let messages: Vec<_> = s
                    .messages
                    .iter()
                    .filter(|d| d.live() && !sync.journal.done(&d.id))
                    .collect();
                json!({"id":id,"name":s.name,"receive":s.receive,"tabs":s.tabs,"messages":messages})
            })
            .collect();
        let offers: Vec<_> = self
            .offers(&book)
            .into_iter()
            .take(100)
            .map(|o| json!({"token":o.id,"details":o.detail}))
            .collect();
        self.send(&ToUi::DeviceState{view:json!({
            "connected":sync.client.is_some(),"id":sync.client.as_ref().map(|c|c.id()),"options":sync.devices,
            "advanced":sync.devices.enabled(),"busy":sync.busy,"startup":sync.saved&&sync.journal.startup,
            "error":sync.error,"peers":peers,"offers":offers,"history":sync.journal.history,
        })});
        Ok(())
    }

    pub(in crate::app) fn devices_action(&mut self, action: DeviceAction) {
        if self.win().private {
            return;
        }
        let refresh = matches!(action, DeviceAction::Show {});
        let result = if refresh {
            self.devices_view()
        } else {
            self.device_command(action)
        };
        if !refresh || result.is_err() {
            self.send(&ToUi::DeviceResult {
                error: result.err(),
            });
        }
    }

    fn device_command(&mut self, action: DeviceAction) -> Result<()> {
        if self.sync.busy {
            return Err(Error::Changed);
        }
        match action {
            DeviceAction::Show {} => (),
            DeviceAction::Send { to, tab } => {
                if !self.sync.devices.receive
                    || !self.sync.seen.1.get(&to).is_some_and(|p| p.shared.receive)
                {
                    return Err(Error::Changed);
                }
                let link = self
                    .active_tab()
                    .filter(|t| t.id == tab.id && t.url == tab.url)
                    .and_then(tab_link)
                    .ok_or(Error::Changed)?;
                self.sync.sending = Some(Delivery::new(to, link)?);
                self.exchange();
            }
            DeviceAction::Withdraw {} => {
                if !self.sync.devices.enabled() || self.sync.client.is_none() {
                    return Err(Error::Changed);
                }
                self.sync.withdrawing = true;
                self.exchange();
            }
            DeviceAction::StopStartup {} => {
                self.sync.journal.startup = false;
                self.sync.journal.save(&self.paths)?;
            }
            DeviceAction::Read { id } => {
                if !self
                    .sync
                    .seen
                    .1
                    .values()
                    .any(|p| p.shared.messages.iter().any(|m| m.id == id && m.live()))
                {
                    return Err(Error::Changed);
                }
                self.sync.journal.mark(id);
                self.sync.journal.save(&self.paths)?;
            }
            DeviceAction::Choose { token, choice } => self.apply_offer(&token, choice)?,
        }
        self.publish_sync();
        Ok(())
    }

    fn apply_offer(&mut self, token: &str, choice: Decision) -> Result<()> {
        let mut book = self.device_book()?;
        let offer = self
            .offers(&book)
            .into_iter()
            .find(|o| o.id == token)
            .ok_or(Error::Changed)?;
        let mut outcome = Outcome::Applied;
        let mut next = self.settings.clone();
        match (offer.proposed, choice) {
            (Proposal::Conflict(a, b), Decision::First | Decision::Second | Decision::Both) => {
                let ids = (a.id.clone(), b.id.clone());
                if choice != Decision::Both {
                    let archive = if choice == Decision::First { b } else { a };
                    let (id, version) = (archive.id.clone(), archive.version.clone());
                    book.flag(&id, &version, Flag::Archived, true)
                        .map_err(|_| Error::Changed)?;
                    book.save(&self.paths).map_err(|_| Error::Storage)?;
                    self.invalidate_search();
                    for w in self.wins.iter().filter(|w| !w.private && w.notebook_open) {
                        send_ui(
                            &w.ui,
                            &ToUi::Notebook {
                                entries: &book.entries,
                            },
                        );
                    }
                }
                self.sync.journal.conflicts.retain(|pair| pair != &ids);
                outcome = Outcome::Resolved;
            }
            (Proposal::Conflict(..), _) => return Err(Error::Changed),
            (_, Decision::Keep) => outcome = Outcome::Kept,
            (Proposal::Settings(prefs), Decision::Apply) => prefs.apply(&mut next),
            (Proposal::Theme(theme), Decision::Apply) => theme.apply(&mut next),
            (Proposal::Project(p), Decision::Apply | Decision::Copy) => {
                let p = p.clone();
                let board = self.board.as_mut().ok_or(Error::Storage)?;
                let copy = choice == Decision::Copy;
                if copy {
                    outcome = Outcome::Copied;
                }
                board
                    .accept(&self.paths, &p, copy)
                    .map_err(|err| match err {
                        crate::storage::tab_library::Error::Limit => Error::Limit,
                        crate::storage::tab_library::Error::Storage => Error::Storage,
                        _ => Error::Changed,
                    })?;
                self.board_changed();
            }
            _ => return Err(Error::Changed),
        }
        if next != self.settings {
            next.save(&self.paths).map_err(|_| Error::Storage)?;
            self.settings = next;
            crate::ui::hotkeys::configure(&self.settings);
            self.power.refresh(self.settings.energy_saver);
            self.push_power();
            self.settings_to_other_windows();
            self.send(&ToUi::Settings {
                settings: &self.settings,
            });
            self.push_state();
        }
        self.sync.journal.mark(token.to_owned());
        self.sync.journal.append(&self.paths, outcome, None)
    }
}
