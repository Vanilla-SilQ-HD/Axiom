//! Просмотр и подтверждение передачи из обычного окна. Содержимое строк
//! повторно берём из текущей версии данных, а не из сообщения интерфейса.
use super::{App, Error, Outcome, ToUi, Window, review::version};
use crate::{
    ipc::{WorkspacePart as Part, WorkspaceRequest},
    storage::{
        study::Study,
        sync::{
            undo::{Scope, State},
            workspace::{Workspace, changes},
        },
    },
};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Error>;
const PAGE: usize = 40;

impl App {
    pub(super) fn workspace_summary(&self, peer: &str, current: &Workspace) -> Value {
        let incoming: Vec<_> = current
            .deliveries
            .iter()
            .filter(|w| w.live() && !self.sync.journal.done(&w.id))
            .map(|w| json!({"id":w.id,"sent":w.sent,"tabs":w.session.tabs.len()}))
            .collect();
        json!({"windows":current.windows,"incoming":incoming,"quotes":current.quotes.len(),
            "tags":current.tags.len(),"boards":current.boards.len(),
            "desks":self.sync.seen.4.get(peer).map_or(0,|p|p.shared.items.len())})
    }

    pub(super) fn workspace_action(&mut self, req: WorkspaceRequest) -> Result<()> {
        let WorkspaceRequest {
            peer,
            part,
            window,
            offset,
            apply,
        } = req;
        let snapshot = self.sync.seen.3.get(&peer).ok_or(Error::Changed)?;
        let other = &snapshot.shared;
        if matches!(part, Part::Outgoing | Part::Incoming) {
            if !self.sync.devices.windows || !other.windows {
                return Err(Error::Changed);
            }
            let outgoing = part == Part::Outgoing;
            let item = if outgoing {
                Window::new(
                    peer.clone(),
                    self.capture_session(Some(self.cur)),
                    &self.sync.devices,
                    self.board.as_ref(),
                )?
            } else {
                other
                    .deliveries
                    .iter()
                    .find(|w| {
                        Some(&w.id) == window.as_ref() && w.live() && !self.sync.journal.done(&w.id)
                    })
                    .ok_or(Error::Changed)?
                    .clone()
            };
            let s = &item.session;
            let token = version((&peer, part, &window, s));
            if let Some(approval) = apply {
                if approval.token != token {
                    return Err(Error::Changed);
                }
                if outgoing {
                    self.sync.window = Some(item);
                    self.exchange();
                } else {
                    self.sync.journal.mark(item.id);
                    self.sync.journal.save(&self.paths)?;
                    if approval.open {
                        self.queue_session(item.session);
                    }
                }
            } else {
                let tabs: Vec<_> = s
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        json!({
                            "name":if t.alias.is_empty(){&t.title}else{&t.alias},"url":t.url,
                            "active":i==s.active,"pinned":t.pinned,
                            "group":s.groups.iter().find(|g|Some(g.id)==t.group).map(|g|&g.name),
                            "space":s.windows[0].spaces.iter().find(|p|Some(p.id)==t.space)
                                .or_else(||s.windows[0].spaces.first()).map(|p|&p.name)
                        })
                    })
                    .collect();
                self.send(&ToUi::WorkspacePreview {
                    view: json!({"peer":peer,"name":other.name,
                    "part":part,"window":window,"token":token,"rows":tabs}),
                });
            }
            return Ok(());
        }
        let materials = part == Part::Materials;
        let mut book = Study::default();
        let mut hash = &snapshot.hash;
        let (rows, missing, rev) = if part == Part::Desks {
            if !self.sync.devices.task_pages {
                return Err(Error::Changed);
            }
            let data = self.sync.seen.4.get(&peer).ok_or(Error::Changed)?;
            hash = &data.hash;
            let b = self.board.as_ref().ok_or(Error::Storage)?;
            let (rows, missing) = data.shared.changes(b, &self.sync.devices);
            (rows, missing, b.revision)
        } else if materials {
            if !self.sync.devices.quotes && !self.sync.devices.tags {
                return Err(Error::Changed);
            }
            book = Study::load(&self.paths).map_err(|_| Error::Storage)?;
            (other.materials(&book), 0, book.revision)
        } else {
            if !self.sync.devices.boards {
                return Err(Error::Changed);
            }
            let b = self.board.as_ref().ok_or(Error::Storage)?;
            let (rows, missing) = other.tasks(b);
            (rows, missing, b.revision)
        };
        let token = version((&peer, part, hash, rev, &rows));
        let end = offset.saturating_add(PAGE).min(rows.len());
        let Some(page) = rows.get(offset..end) else {
            return Err(Error::Changed);
        };
        let Some(approval) = apply else {
            self.send(&ToUi::WorkspacePreview {
                view: json!({
                    "part":part,"peer":peer,"name":other.name,"token":token,"rows":page,
                    "missing":missing,"offset":offset,"total":rows.len(),"page":PAGE
                }),
            });
            return Ok(());
        };
        if approval.token != token || approval.indexes.iter().any(|&i| i < offset || i >= end) {
            return Err(Error::Changed);
        }
        let selected = changes::select(rows, &approval.indexes)?;
        let point = State::capture(
            &self.paths,
            &self.bookmarks,
            &self.settings,
            Scope {
                materials,
                projects: !materials,
                ..Default::default()
            },
        )?;
        if materials {
            changes::save_materials(book, selected, &self.paths)?;
            self.invalidate_search();
        } else {
            let board = self.board.as_mut().ok_or(Error::Storage)?;
            if part == Part::Desks {
                crate::storage::sync::desks::apply(board, selected, &self.paths)?;
            } else {
                changes::save_tasks(board, selected, &self.paths)?;
            }
            self.board_changed();
        }
        point.commit(&self.paths, &self.bookmarks, &self.settings)?;
        self.notify_event(crate::storage::notices::Kind::Import);
        self.sync
            .journal
            .append(&self.paths, Outcome::Applied, None)
    }
}
