//! Отдельный канал Sync 4.0. Обе стороны выбирают категории независимо.
//! Разрешение обмена окнами само по себе ничего не отправляет.
use super::{
    Client, Error, Paths, Result,
    devices::{Options, Peers},
    valid_id,
};
use crate::storage::{
    notebook::random_id,
    now_secs,
    projects::{
        Board,
        tasks::{Task, valid_board},
    },
    session::Session,
    study::{Kind, Labels, Quote, Study},
    tab_library::{self, valid_session},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub mod changes;

const WEEK: u64 = 7 * 24 * 3600;
const WINDOWS: usize = 8;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub id: String,
    pub to: String,
    pub sent: u64,
    pub session: Session,
}

impl Window {
    pub fn new(
        to: String,
        mut session: Session,
        opts: &Options,
        board: Option<&Board>,
    ) -> Result<Self> {
        if !opts.windows || session.windows.len() != 1 || !valid_id(&to) {
            return Err(Error::Changed);
        }
        let spaces = &session.windows[0].spaces;
        for tab in &mut session.tabs {
            let space = match tab.space {
                Some(id) => spaces.iter().find(|s| s.id == id),
                None => spaces.first(),
            };
            if tab.ai
                || (!spaces.is_empty() && space.is_none())
                || !opts.shares_source(board, space.and_then(|s| s.project.as_deref()))
            {
                tab.url.clear();
            }
            tab.title.retain(|c| !c.is_control());
        }
        let mut session = tab_library::snapshot(session).map_err(|_| Error::Changed)?;
        let spaces = &mut session.windows[0].spaces;
        let first = spaces.first().map(|s| s.id);
        spaces.retain(|s| session.tabs.iter().any(|t| t.space.or(first) == Some(s.id)));
        // Принятое окно не должно переключить чужой проект на автосохранение.
        for space in spaces {
            space.project = None;
        }
        let data = Self {
            id: random_id().map_err(|_| Error::Storage)?,
            to,
            sent: now_secs(),
            session,
        };
        if !data.valid() {
            return Err(Error::Format);
        }
        Ok(data)
    }

    fn valid(&self) -> bool {
        let s = &self.session;
        let label = |s: &str, n: usize| s.chars().count() <= n && !s.chars().any(char::is_control);
        valid_id(&self.id)
            && valid_id(&self.to)
            && self.sent < (1 << 53)
            && valid_session(s)
            && s.windows.len() == 1
            && s.active == s.windows[0].active
            && s.windows[0].place.is_none()
            && !s.windows[0].maximized
            && s.windows[0].spaces.iter().all(|v| {
                v.project.is_none()
                    && label(&v.name, 128)
                    && label(&v.color, 32)
                    && label(&v.icon, 16)
            })
            && s.groups
                .iter()
                .all(|g| label(&g.name, 128) && label(&g.color, 32))
            && s.tabs
                .iter()
                .all(|t| label(&t.title, 512) && t.volume <= 100)
            && s.clone().normalized().as_ref() == Some(s)
    }
    pub fn live(&self) -> bool {
        let now = now_secs();
        self.sent <= now + 86400 && now.saturating_sub(self.sent) < WEEK
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub name: String,
    pub comments: bool,
    pub quotes: Vec<Quote>,
    pub tags: Vec<Labels>,
    pub boards: BTreeMap<String, Vec<Task>>,
    pub windows: bool,
    pub deliveries: Vec<Window>,
}

impl Workspace {
    pub fn current(paths: &Paths, opts: &Options, board: Option<&Board>) -> Result<Self> {
        let mut data = Self {
            name: opts.name.trim().to_owned(),
            comments: opts.comments,
            windows: opts.windows,
            ..Self::default()
        };
        if opts.quotes || opts.tags {
            let study = Study::load(paths).map_err(|_| Error::Storage)?;
            data.quotes = study.quotes;
            data.tags = study.tags;
        }
        if opts.boards {
            let board = board.ok_or(Error::Storage)?;
            for (id, tasks) in &board.tasks {
                if !tasks.is_empty() && opts.shares(board, id) {
                    data.boards.insert(id.clone(), tasks.clone());
                }
            }
        }
        data.restrict(opts, "");
        data.validate()?;
        Ok(data)
    }

    pub fn visible(&self) -> bool {
        self.windows || !self.quotes.is_empty() || !self.tags.is_empty() || !self.boards.is_empty()
    }

    fn restrict(&mut self, opts: &Options, me: &str) {
        self.windows &= opts.windows;
        self.deliveries
            .retain(|w| self.windows && w.to == me && w.live());
        if !opts.boards {
            self.boards.clear();
        }
        if !opts.quotes {
            self.quotes.clear();
        }
        self.comments &= opts.comments;
        if !self.comments {
            for quote in &mut self.quotes {
                quote.comment.clear();
            }
        }
        self.tags
            .retain(|item| opts.tags && (opts.quotes || item.kind != Kind::Quote));
    }
    fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        if self.name.chars().count() > 40
            || self.name.chars().any(char::is_control)
            || (!self.comments && self.quotes.iter().any(|q| !q.comment.is_empty()))
            || (!self.windows && !self.deliveries.is_empty())
            || self.deliveries.len() > WINDOWS
            || !self
                .deliveries
                .iter()
                .all(|w| w.valid() && ids.insert(&w.id))
            || self.boards.len() > 64
            || self.boards.values().map(Vec::len).sum::<usize>() > 2048
            || self.boards.iter().any(|(id, t)| {
                id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) || !valid_board(t)
            })
        {
            return Err(Error::Format);
        }
        let study = Study {
            quotes: self.quotes.clone(),
            tags: self.tags.clone(),
            ..Study::default()
        };
        if !study.valid() {
            return Err(Error::Format);
        }
        Ok(())
    }
}

impl Client {
    pub fn workspace(
        &self,
        mut data: Workspace,
        opts: Options,
        previous: Peers<Workspace>,
        send: Option<Window>,
    ) -> Result<Peers<Workspace>> {
        self.exchange_aux(
            4,
            previous,
            Workspace::validate,
            |item| item.restrict(&opts, self.id()),
            |own, others| {
                if data.windows
                    && let Some(old) = own
                {
                    data.deliveries = old.deliveries.into_iter().filter(Window::live).collect();
                }
                if let Some(window) = send {
                    if !data.windows || !others.get(&window.to).is_some_and(|p| p.shared.windows) {
                        return Err(Error::Changed);
                    }
                    if data.deliveries.len() >= WINDOWS {
                        return Err(Error::Limit);
                    }
                    data.deliveries.push(window);
                }
                Ok(data)
            },
        )
    }
}
