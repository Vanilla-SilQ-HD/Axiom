//! Веб-интерфейс выбирает предложение, а не присылает настройки, проект или
//! текст чужих заметок. Перед применением повторно сверяем обе стороны.
use super::{App, Delivery, Error, Journal, Notebook, Outcome, ToUi, send_ui};
use crate::{
    ipc::{Decision, DeviceAction},
    storage::{
        notebook::{Entry, Flag},
        projects::{Board, Project, Selection},
        study::Study,
        sync::{
            devices::{Preferences, Theme, tab_link},
            digest,
            reading::Chapter,
            undo::{self, Scope, State},
        },
    },
};
use serde::Serialize;
use serde_json::{Value, json};
type Result<T> = std::result::Result<T, Error>;

enum Proposal<'a> {
    Project(&'a Project, Option<&'a Project>, Option<&'a Chapter>),
    Settings(&'a Preferences),
    Theme(&'a Theme),
    Conflict(&'a Entry, &'a Entry),
}
struct Offer<'a> {
    id: String,
    proposed: Proposal<'a>,
    detail: Value,
}
pub(super) fn version<T: Serialize>(v: T) -> String {
    digest(&serde_json::to_vec(&v).unwrap_or_default())
}
fn summary(p: &Project) -> Value {
    json!({"title":p.name,"tabs":p.saved.as_ref().map_or(0,|s|s.tabs.len()),"links":p.links.len(),"notes":p.notes.len(),"updated":p.updated,"color":p.color})
}
// По запросу показываем отличающиеся строки с обеих сторон. Номер отражает
// порядок вкладок, а отпечаток учитывает и часть текста за пределами выдержки.
fn comparison(local: Option<&Project>, remote: &Project, allow_merge: bool) -> Value {
    fn rows(p: Option<&Project>) -> Vec<Vec<(String, Value)>> {
        let mut tabs = Vec::new();
        let mut links = Vec::new();
        let mut notes = Vec::new();
        if let Some(p) = p {
            if let Some(s) = &p.saved {
                for (i, t) in s.tabs.iter().enumerate() {
                    let group = s.groups.iter().find(|g| Some(g.id) == t.group);
                    tabs.push((version((t,group,s.active==i)),json!({"position":i+1,"active":s.active==i,
                        "name":if t.alias.is_empty(){&t.title}else{&t.alias},"text":t.url.chars().take(1024).collect::<String>(),
                        "group":group.map(|g|&g.name),"panes":t.split.map(|_|t.panes.unwrap_or(2)),"pin":t.pinned})));
                }
            }
            for link in &p.links {
                links.push((version(link),json!({"name":link.title,"text":link.url.chars().take(1024).collect::<String>()})))
            }
            for note in &p.notes {
                notes.push((version(note),json!({"name":note.title,"text":note.text.chars().take(600).collect::<String>(),"more":note.text.chars().count()>600})))
            }
        }
        vec![tabs, links, notes]
    }
    let sections: Vec<_> = rows(local)
        .into_iter()
        .zip(rows(Some(remote)))
        .enumerate()
        .map(|(section, (a, b))| {
            let mut diff = vec![];
            for i in 0..a.len().max(b.len()) {
                let x = a.get(i);
                let y = b.get(i);
                if x.map(|(key, _)| key) != y.map(|(key, _)| key) {
                    let pick = local.filter(|_| allow_merge && y.is_some()).and_then(|p| {
                        let new = match section {
                            0 => remote.saved.as_ref()?.tabs.get(i).is_some_and(|t| {
                                !p.saved
                                    .as_ref()
                                    .is_some_and(|s| s.tabs.iter().any(|old| old.url == t.url))
                            }),
                            1 => !p.links.iter().any(|old| old.url == remote.links[i].url),
                            _ => !p.notes.contains(&remote.notes[i]),
                        };
                        new.then_some(i)
                    });
                    diff.push(
                        json!({"local":x.map(|(_,v)|v),"remote":y.map(|(_,v)|v),"pick":pick}),
                    );
                }
            }
            diff
        })
        .collect();
    json!(sections)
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
        let mut study = None;
        let mut pending = |id: &String| !self.sync.journal.done(id) && seen.insert(id.clone());
        for (peer, snapshot) in &self.sync.seen.1 {
            let shared = &snapshot.shared;
            if let Some(board) = &self.board {
                for project in &shared.projects {
                    let local = board.get(&project.id);
                    let same = local == Some(project);
                    let collision = board.projects.iter().find(|p| {
                        p.id != project.id && p.name.to_lowercase() == project.name.to_lowercase()
                    });
                    let chapter = self.sync.seen.2.get(peer).and_then(|other| {
                        other
                            .shared
                            .articles
                            .iter()
                            .find(|c| c.place.project.as_ref() == Some(&project.id))
                    });
                    let can_open = (local.is_none() || same)
                        && collision.is_none()
                        && project.saved.is_some()
                        && !board.archived.contains(&project.id);
                    let chapter = chapter.filter(|c| {
                        can_open
                            && study
                                .get_or_insert_with(|| Study::load(&self.paths).ok())
                                .as_ref()
                                .is_some_and(|s| c.advances(s))
                    });
                    if same && chapter.is_none() {
                        continue;
                    }
                    let id = version(("project", project, local, collision, chapter.map(version)));
                    if !pending(&id) {
                        continue;
                    }
                    let detail = json!({"peer":peer,"kind":"project","remote":summary(project),"local":local.or(collision).map(summary),"unique":collision.is_none(),"merge":!same&&local.is_some()&&!board.archived.contains(&project.id),
                        "resume":can_open,"position_only":same,"article":chapter.map(|c|&c.article.caption.title),
                        "progress":chapter.map(|c|c.place.cursor.progress)});
                    result.push(Offer {
                        id,
                        proposed: Proposal::Project(project, local.or(collision), chapter),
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
            .filter(|(id, peer)| peer.shared.visible() || sync.seen.4.get(*id).is_some_and(|p|!p.shared.items.is_empty()) || sync.seen.3.get(*id).is_some_and(|p|p.shared.visible()) || sync.seen.2.get(*id).is_some_and(|p|!p.shared.articles.is_empty()))
            .map(|(id, peer)| {
                let s = &peer.shared;
                let messages: Vec<_> = s
                    .messages
                    .iter()
                    .filter(|d| d.live() && !sync.journal.done(&d.id))
                    .collect();
                let articles:Vec<_>=sync.seen.2.get(id).into_iter().flat_map(|p|&p.shared.articles).map(|c|json!({
                    "token":version(c),"caption":c.article.caption,"place":c.place
                })).collect();
                let workspace=sync.seen.3.get(id).map(|p|self.workspace_summary(id,&p.shared));
                json!({"id":id,"name":s.name,"receive":s.receive,"tabs":s.tabs,"messages":messages,"articles":articles,"workspace":workspace})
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
            "points":undo::summaries(&self.paths).unwrap_or_default(),
        })});
        Ok(())
    }

    pub(in crate::app) fn devices_action(&mut self, action: DeviceAction) {
        if self.win().private {
            return;
        }
        let refresh = matches!(action, DeviceAction::Show {});
        let compare = matches!(action, DeviceAction::Compare { .. })
            || matches!(&action,DeviceAction::Workspace{request} if request.apply.is_none());
        let result = if refresh {
            self.devices_view()
        } else {
            self.device_command(action)
        };
        if !(refresh || compare) || result.is_err() {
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
            DeviceAction::Workspace { request } => {
                let preview = request.apply.is_none();
                self.workspace_action(request)?;
                if preview {
                    return Ok(());
                }
            }
            DeviceAction::Compare { token } => {
                let book = self.device_book()?;
                let offer = self
                    .offers(&book)
                    .into_iter()
                    .find(|o| o.id == token)
                    .ok_or(Error::Changed)?;
                let Proposal::Project(remote, local, _) = offer.proposed else {
                    return Err(Error::Changed);
                };
                self.send(&ToUi::DeviceDiff {
                    token,
                    comparison: comparison(local, remote, offer.detail["merge"] == true),
                });
                return Ok(());
            }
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
                self.sync.sending = vec![Delivery::new(to, link)?];
                self.exchange();
            }
            DeviceAction::SendTabs { to, tabs } => {
                if !self.sync.devices.receive
                    || !self.sync.seen.1.get(&to).is_some_and(|p| p.shared.receive)
                {
                    return Err(Error::Changed);
                }
                if tabs.is_empty() || tabs.len() > 32 {
                    return Err(Error::Limit);
                }
                let mut ids = std::collections::HashSet::new();
                let mut batch = Vec::new();
                for tab in tabs {
                    let link = self
                        .tabs
                        .get(tab.id)
                        .filter(|t| {
                            t.win == self.cur
                                && !self.tabs.off_space(t)
                                && t.url == tab.url
                                && ids.insert(t.id)
                        })
                        .and_then(tab_link)
                        .ok_or(Error::Changed)?;
                    batch.push(Delivery::new(to.clone(), link)?);
                }
                self.sync.sending = batch;
                self.exchange();
            }
            DeviceAction::ReadArticle { peer, token } => {
                let chapter = self
                    .sync
                    .seen
                    .2
                    .get(&peer)
                    .and_then(|p| p.shared.articles.iter().find(|c| version(c) == token))
                    .ok_or(Error::Changed)?;
                let point = State::capture(
                    &self.paths,
                    &self.bookmarks,
                    &self.settings,
                    Scope {
                        reading: true,
                        ..Default::default()
                    },
                )?;
                let article = chapter.prepare(&self.paths)?.store(&self.paths);
                point.commit(&self.paths, &self.bookmarks, &self.settings)?;
                self.invalidate_search();
                self.show_reader(article?, true);
            }
            DeviceAction::Undo { token } => {
                let restored =
                    undo::restore(&self.paths, &mut self.bookmarks, &mut self.settings, &token)?;
                self.sync.disconnect();
                self.sync.journal.startup = false;
                if self.modules.projects && restored.projects {
                    self.board = Some(Board::load(&self.paths).map_err(|_| Error::Storage)?);
                    self.board_changed();
                }
                if restored.appearance {
                    self.power.refresh(self.settings.energy_saver);
                }
                self.refresh_data(restored.appearance);
                self.sync
                    .journal
                    .append(&self.paths, Outcome::Restored, None)?;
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
            DeviceAction::Choose { token, choice } => self.apply_offer(&token, choice, None)?,
            DeviceAction::MergeRows { token, rows } => {
                self.apply_offer(&token, Decision::Merge, Some(rows))?
            }
        }
        self.publish_sync();
        Ok(())
    }

    fn apply_offer(
        &mut self,
        token: &str,
        choice: Decision,
        selection: Option<Selection>,
    ) -> Result<()> {
        let mut book = self.device_book()?;
        let offer = self
            .offers(&book)
            .into_iter()
            .find(|o| o.id == token)
            .ok_or(Error::Changed)?;
        let mut outcome = Outcome::Applied;
        let mut next = self.settings.clone();
        let mut scope = Scope::default();
        match (&offer.proposed, choice) {
            (
                Proposal::Project(remote, local, chapter),
                Decision::Apply | Decision::Copy | Decision::Merge | Decision::Resume,
            ) => {
                scope.projects = *local != Some(*remote);
                if !scope.projects && choice != Decision::Resume {
                    return Err(Error::Changed);
                }
                scope.reading = choice == Decision::Resume && chapter.is_some();
            }
            (Proposal::Conflict(..), Decision::First | Decision::Second) => scope.notes = true,
            (Proposal::Settings(_) | Proposal::Theme(_), Decision::Apply) => {
                scope.appearance = true
            }
            _ => (),
        }
        let point = State::capture(&self.paths, &self.bookmarks, &self.settings, scope)?;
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
            (
                Proposal::Project(p, local, chapter),
                Decision::Apply | Decision::Copy | Decision::Merge | Decision::Resume,
            ) => {
                let same = local == Some(p);
                let resume = if choice == Decision::Resume {
                    if local.is_some() && !same || same && chapter.is_none() {
                        return Err(Error::Changed);
                    }
                    Some((
                        p.for_open().ok_or(Error::Changed)?,
                        chapter.map(|c| c.prepare(&self.paths)).transpose()?,
                    ))
                } else {
                    None
                };
                if !same {
                    let p = if let Some(rows) = selection {
                        rows.filter(local.ok_or(Error::Changed)?, p)
                            .map_err(|_| Error::Changed)?
                    } else {
                        p.clone()
                    };
                    let board = self.board.as_mut().ok_or(Error::Storage)?;
                    let copy = choice == Decision::Copy;
                    if copy {
                        outcome = Outcome::Copied;
                    }
                    let result = if choice == Decision::Merge {
                        outcome = Outcome::Merged;
                        board.merge_project(&self.paths, &p)
                    } else {
                        board.accept(&self.paths, &p, copy)
                    };
                    result.map_err(|err| match err {
                        crate::storage::tab_library::Error::Limit => Error::Limit,
                        crate::storage::tab_library::Error::Storage => Error::Storage,
                        _ => Error::Changed,
                    })?;
                    self.board_changed();
                }
                if let Some((saved, chapter)) = resume {
                    let stored = chapter.map(|c| c.store(&self.paths)).transpose();
                    self.invalidate_search();
                    if let Err(err) = stored {
                        point.commit(&self.paths, &self.bookmarks, &self.settings)?;
                        return Err(err);
                    }
                    self.queue_with_reader(saved, stored?.map(|a| a.caption.saved));
                }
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
        point.commit(&self.paths, &self.bookmarks, &self.settings)?;
        self.sync.journal.mark(token.to_owned());
        self.sync.journal.append(&self.paths, outcome, None)
    }
}
