//! Команды и поиск выполняются в обычном окне. Индекс заметок живёт только
//! пока открыта палитра, запросы не уходят в поисковую систему.
use super::{App, windows::send_ui};
use crate::{
    ipc::{ToUi, WorkAction, WorkMatch, WorkScope},
    storage::{
        notebook::Notebook,
        notices::{History as Notices, Kind as Notice},
        offline,
        projects::{self, Board, Edit, Project},
        study::{Kind, Study},
        tab_library::{Error, eligible},
    },
    tabs::{self, SpaceId, TabId, TabStore, WinId},
};

mod markdown;

fn gestures(tab: &tabs::Tab, enabled: bool) {
    if !tab.private
        && eligible(&tab.url)
        && let Some(view) = &tab.webview
    {
        tabs::script::run(
            view,
            if enabled {
                include_str!("../tabs/gestures.js")
            } else {
                "window.dispatchEvent(new Event('silqo:stopMouseGestures'));"
            },
        );
    }
}

fn query_match(words: &[String], parts: &[&str]) -> bool {
    let haystack = parts.join("\n").to_lowercase();
    words.iter().all(|w| haystack.contains(w))
}

// Не передаём весь projects.json при вызове поиска, в том числе сохранённые
// сессии. Текст индексируем один раз и освобождаем при закрытии палитры.
pub(super) struct LocalIndex {
    has_articles: bool,
    has_study: bool,
    notes: Vec<(String, WorkMatch)>,
    projects: Vec<(String, WorkMatch)>,
    tasks: Vec<(String, WorkMatch)>,
    articles: Vec<(String, WorkMatch)>,
    quotes: Vec<(String, WorkMatch)>,
    bookmarks: std::collections::HashMap<String, String>,
}

impl LocalIndex {
    fn new(notes: Notebook, board: Option<&Board>) -> Self {
        let notes = notes
            .entries
            .into_iter()
            .filter(|n| !n.archived)
            .map(|n| {
                let body = n.body.as_deref().unwrap_or_default();
                let url = n.url.unwrap_or_default();
                let key = [n.title.as_str(), body, &url].join("\n").to_lowercase();
                (
                    key,
                    WorkMatch {
                        kind: if n.body.is_some() { "note" } else { "reading" },
                        id: n.id,
                        title: n.title.chars().take(200).collect(),
                        hint: body.chars().take(96).collect(),
                        url,
                    },
                )
            })
            .collect();
        let projects = board
            .into_iter()
            .flat_map(|b| b.projects.iter().filter(|p| !b.archived.contains(&p.id)))
            .map(|p| {
                let text = std::iter::once(p.name.as_str())
                    .chain(
                        p.notes
                            .iter()
                            .flat_map(|n| [n.title.as_str(), n.text.as_str()]),
                    )
                    .chain(
                        p.links
                            .iter()
                            .flat_map(|l| [l.title.as_str(), l.url.as_str()]),
                    )
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_lowercase();
                (
                    text,
                    WorkMatch {
                        kind: "project",
                        id: p.id.clone(),
                        title: p.name.clone(),
                        hint: p.icon.clone(),
                        url: String::new(),
                    },
                )
            })
            .collect();
        let mut tasks = Vec::new();
        if let Some(b) = board {
            for p in b.projects.iter().filter(|p| !b.archived.contains(&p.id)) {
                if let Some(rows) = b.tasks.get(&p.id) {
                    for row in rows {
                        let key = [&p.name, &row.title, &row.body]
                            .into_iter()
                            .chain(row.checks.iter().map(|c| &c.text))
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .join("\n")
                            .to_lowercase();
                        tasks.push((
                            key,
                            WorkMatch {
                                kind: "task",
                                id: format!("{}:{}", p.id, row.id),
                                title: row.title.clone(),
                                hint: p.name.clone(),
                                url: String::new(),
                            },
                        ));
                    }
                }
            }
        }
        Self {
            has_articles: false,
            has_study: false,
            tasks,
            notes,
            projects,
            articles: Vec::new(),
            quotes: Vec::new(),
            bookmarks: Default::default(),
        }
    }

    fn with_reading(mut self, study: Study, articles: Vec<offline::Article>) -> Self {
        self.has_study = true;
        let tags: std::collections::HashMap<_, _> = study
            .tags
            .into_iter()
            .map(|l| ((l.kind, l.key), l.tags.join(" ").to_lowercase()))
            .collect();
        let topic = |kind, key: &str| tags.get(&(kind, key.to_owned())).map_or("", String::as_str);
        for (text, m) in &mut self.notes {
            text.push('\n');
            text.push_str(topic(Kind::Note, &m.id));
        }
        for a in articles {
            let tag = topic(Kind::Article, &a.caption.url);
            let text = a.search_text();
            let key = [&a.caption.title, &a.caption.url, tag, &text]
                .join("\n")
                .to_lowercase();
            self.articles.push((
                key,
                WorkMatch {
                    kind: "article",
                    id: a.caption.saved.to_string(),
                    title: a.caption.title,
                    hint: text.chars().take(120).collect(),
                    url: a.caption.url,
                },
            ));
        }
        for q in study.quotes {
            let key = [
                &q.text,
                &q.url,
                &q.title,
                &q.comment,
                topic(Kind::Quote, &q.id),
            ]
            .join("\n")
            .to_lowercase();
            self.quotes.push((
                key,
                WorkMatch {
                    kind: "quote",
                    id: q.id,
                    title: q.text.chars().take(140).collect(),
                    hint: q.comment.chars().take(120).collect(),
                    url: q.url,
                },
            ));
        }
        self.bookmarks = tags
            .into_iter()
            .filter_map(|((k, key), words)| (k == Kind::Bookmark).then_some((key, words)))
            .collect();
        self
    }

    fn matches<'a>(
        &'a self,
        words: &'a [String],
        scope: Option<WorkScope>,
    ) -> impl Iterator<Item = WorkMatch> + 'a {
        [
            (Some(WorkScope::Note), &self.notes),
            (Some(WorkScope::Project), &self.projects),
            (Some(WorkScope::Task), &self.tasks),
            (None, &self.articles),
            (Some(WorkScope::Quote), &self.quotes),
        ]
        .into_iter()
        .filter(move |(kind, _)| scope.is_none() || scope == *kind)
        .flat_map(move |(_, entries)| {
            entries
                .iter()
                .filter(move |(text, m)| {
                    (scope != Some(WorkScope::Note) || m.kind == "note")
                        && words.iter().all(|w| text.contains(w))
                })
                .take(16)
                .map(|(_, m)| m.clone())
        })
    }
}

fn project_space(tabs: &mut TabStore, win: WinId, p: &Project) -> SpaceId {
    let found = tabs
        .spaces_in(win)
        .find(|s| s.project.as_ref() == Some(&p.id))
        .map(|s| s.id);
    if let Some(id) = found {
        return id;
    }
    let id = tabs.make_space(
        win,
        p.name.clone(),
        p.icon.clone(),
        tabs::group_color(&p.color).unwrap_or("blue"),
    );
    if let Some(space) = tabs.space_mut(id) {
        space.project = Some(p.id.clone())
    }
    id
}

pub(super) fn restore_binding(space: &mut tabs::Space, id: Option<&str>, board: Option<&Board>) {
    let Some(id) = id else { return };
    if let Some(project) = board.and_then(|b| b.get(id)) {
        space.project = Some(project.id.clone());
        space.name = project.name.clone();
        space.icon = project.icon.clone();
        space.color = tabs::group_color(&project.color).unwrap_or("blue");
    } else if board.is_none() && projects::key_ok(id) {
        // Без модуля проектов не читаем доску, но сохраняем связь в сессии.
        space.project = Some(id.to_owned());
    }
}

pub(super) fn apply_style(tabs: &mut TabStore, win: WinId, board: &Board) {
    let ids: Vec<_> = tabs
        .spaces_in(win)
        .filter_map(|s| Some((s.id, board.get(s.project.as_deref()?)?)))
        .collect();
    for (id, p) in ids {
        if let Some(s) = tabs.space_mut(id) {
            s.name = p.name.clone();
            s.icon = p.icon.clone();
            s.color = tabs::group_color(&p.color).unwrap_or("blue");
        }
    }
}

fn arrange(tabs: &mut TabStore, id: TabId, b: &Board, manual: bool) -> bool {
    if !b.by_site && b.rules.is_empty() {
        return false;
    }
    let Some(t) = tabs.get(id) else { return false };
    if t.private || t.pinned || t.ai || tabs.split_of(id).is_some() || !eligible(&t.url) {
        return false;
    }
    let Some(host) = projects::host(&t.url) else {
        return false;
    };
    if !manual && t.routed_site.as_ref() == Some(&host) {
        return false;
    }
    let (win, oldspace, oldgroup) = (t.win, t.space, t.group);
    let active = tabs.is_active(id);
    if let Some(t) = tabs.get_mut(id) {
        t.routed_site = Some(host.clone());
        t.group_exempt = false;
    }
    // Ручные группы не трогаем. У закреплённых и у пар своё место в полосе.
    if oldgroup
        .and_then(|g| tabs.group(g))
        .is_some_and(|g| !g.automatic)
    {
        return false;
    }
    let rule = b.rule(&host);
    let mut space = oldspace;
    if tabs.spaces_enabled()
        && let Some(p) = rule.and_then(|r| b.get(&r.project))
    {
        space = project_space(tabs, win, p);
        if space != oldspace {
            tabs.move_to_space(id, space);
            if active {
                tabs.set_active(id);
            }
        }
    }
    let explicit = rule.map(|r| r.group.as_str()).filter(|s| !s.is_empty());
    let name = explicit
        .map(str::to_owned)
        .or_else(|| (b.by_site && host.chars().count() <= 64).then(|| host.clone()));
    if oldgroup.is_some()
        && let Some(group) = tabs.group_of(id).and_then(|g| tabs.group(g))
    {
        if name.as_deref() == Some(&group.name) {
            return oldspace != space;
        }
        tabs.set_group(id, None);
    }
    let Some(name) = name else {
        return oldspace != space || oldgroup.is_some();
    };
    let existing = tabs
        .groups_in(win)
        .into_iter()
        .find(|g| g.automatic && g.name == name && tabs.group_space(g.id) == Some(space))
        .map(|g| g.id);
    let mut others = Vec::new();
    if explicit.is_none() && existing.is_none() {
        others = tabs
            .in_window(win)
            .filter(|t| {
                t.space == space
                    && t.id != id
                    && (manual || !t.group_exempt)
                    && !t.pinned
                    && !t.private
                    && !t.ai
                    && t.group.is_none()
                    && tabs.split_of(t.id).is_none()
                    && eligible(&t.url)
                    && projects::host(&t.url).as_deref() == Some(&host)
            })
            .map(|t| t.id)
            .collect();
        if others.is_empty() {
            return oldspace != space || oldgroup.is_some();
        }
    }
    let group = existing.unwrap_or_else(|| {
        let color = tabs::GROUP_COLORS
            [name.bytes().map(usize::from).sum::<usize>() % tabs::GROUP_COLORS.len()];
        let g = tabs.make_group(win, None, name, color);
        if let Some(created) = tabs.group_mut(g) {
            created.automatic = true
        }
        g
    });
    for other in others {
        tabs.set_group(other, Some(group));
    }
    tabs.set_group(id, Some(group));
    if active {
        tabs.set_active(id)
    }
    true
}

fn ready(board: &Board, autosaved: bool) -> ToUi<'_> {
    ToUi::WorkReady {
        agenda: board.alarms(),
        deadlines: board.deadlines(),
        projects: board.cards(),
        autosaved,
        revision: board.revision,
        previews: board.previews,
        gestures: board.gestures,
        pins: &board.pins,
    }
}

impl App {
    pub(super) fn project_home(&self, space: Option<SpaceId>) -> Option<String> {
        if self.safe || self.win().private || !self.tabs.spaces_enabled() {
            return None;
        }
        let board = self.board.as_ref()?;
        let id = self.tabs.space(space?)?.project.as_ref()?;
        if board.archived.contains(id) {
            return None;
        }
        board.homes.get(id).cloned()
    }

    pub(super) fn save_projects(&mut self, session: &crate::storage::session::Session) {
        use std::collections::BTreeMap;
        let Some(board) = &self.board else { return };
        if self.safe
            || board.auto.is_empty()
            || !self.tabs.spaces_enabled()
            || self.session_source.check().is_err()
        {
            return;
        }
        let mut snapshots = BTreeMap::new();
        // При двух копиях одного проекта последнее активное окно записано последним.
        for (window, tabs) in session.windows() {
            for space in &window.spaces {
                let Some(id) = space
                    .project
                    .as_ref()
                    .filter(|k| board.auto.contains(*k) && !board.archived.contains(*k))
                else {
                    continue;
                };
                let item = crate::storage::session::Session {
                    tabs: tabs.to_vec(),
                    active: window.active,
                    windows: vec![window.clone()],
                    groups: session.groups.clone(),
                };
                if let Ok(saved) = projects::capture(item, space.id) {
                    snapshots.insert(id.clone(), saved);
                }
            }
        }
        let Some(board) = &mut self.board else { return };
        match board.autosave(&self.paths, snapshots) {
            Ok(false) => {}
            Ok(true) => {
                let message = ready(board, true);
                for win in self.wins.iter().filter(|w| !w.private) {
                    send_ui(&win.ui, &message);
                }
            }
            Err(error) => {
                for win in self.wins.iter().filter(|w| !w.private) {
                    send_ui(&win.ui, &ToUi::WorkError { error });
                }
            }
        }
    }

    pub(super) fn work_ready(&self) {
        if !self.win().private
            && let Some(b) = &self.board
        {
            self.send(&ready(b, false));
        }
    }

    pub(super) fn board_changed(&mut self) {
        self.invalidate_search();
        let Some(board) = &self.board else { return };
        for w in self.wins.iter().filter(|w| !w.private) {
            apply_style(&mut self.tabs, w.id, board);
            send_ui(&w.ui, &ready(board, false));
        }
        self.session_dirty = true;
        self.push_state();
    }

    pub(super) fn arrange_page(&mut self, id: TabId) {
        if self.board.as_ref().is_some_and(|b| b.gestures)
            && let Some(tab) = self.tabs.get(id)
        {
            gestures(tab, true);
        }
        if let Some(b) = &self.board
            && arrange(&mut self.tabs, id, b, false)
        {
            self.session_dirty = true;
        }
    }

    pub(super) fn invalidate_search(&mut self) {
        for win in &mut self.wins {
            win.search_index = None;
        }
    }

    pub(crate) fn notify_event(&self, kind: Notice) {
        self.record_event(kind, None);
    }

    fn record_event(&self, kind: Notice, alarm: Option<u64>) {
        if self.safe || !self.modules.projects {
            return;
        }
        if let Ok(mut h) = Notices::load(&self.paths)
            && h.add(kind, alarm)
        {
            let _ = h.save(&self.paths);
        }
    }

    pub(super) fn work_action(&mut self, action: WorkAction) {
        if self.win().private {
            return;
        }
        if let Err(error) = self.handle_work(action) {
            self.send(&ToUi::WorkError { error });
        }
    }

    fn handle_work(&mut self, action: WorkAction) -> Result<(), Error> {
        let mut created = None;
        let mut changed = false;
        match action {
            WorkAction::Alarm { task, at } => {
                self.record_event(if task { Notice::Task } else { Notice::Reminder }, Some(at));
                return Ok(());
            }
            WorkAction::Notices {} | WorkAction::ReadNotices { .. } => {
                if self.safe {
                    return Err(Error::Changed);
                }
                let mut h = Notices::load(&self.paths)?;
                if let WorkAction::ReadNotices { through } = action {
                    h.read(through)?;
                    h.save(&self.paths)?;
                }
                self.send(&ToUi::Notices {
                    items: &h.items,
                    seen: h.seen,
                });
                return Ok(());
            }
            WorkAction::Branches {} => {
                let library = crate::storage::tab_library::Library::load(&self.paths)?;
                let rows = library
                    .sessions
                    .iter()
                    .filter(|s| s.name.starts_with("↳ "))
                    .map(|s| s.card())
                    .collect();
                self.send(&ToUi::ClosedBranches { rows });
                return Ok(());
            }
            WorkAction::OpenDesk { target } => {
                let board = self.board.as_ref().ok_or(Error::Storage)?;
                let saved = board
                    .extras
                    .desks
                    .iter()
                    .find(|r| r.target == target && !board.archived.contains(&target.project))
                    .ok_or(Error::Changed)?;
                self.queue_session(saved.pages.clone());
                return Ok(());
            }
            WorkAction::OpenBranch { project, key } => {
                let b = self.board.as_ref().ok_or(Error::Storage)?;
                let v = b
                    .branches
                    .get(&project)
                    .filter(|_| !b.archived.contains(&project))
                    .and_then(|list| list.iter().find(|r| r.key == key))
                    .ok_or(Error::Changed)?;
                self.queue_session(v.pages.clone());
                return Ok(());
            }
            WorkAction::Find {
                request,
                query,
                scope,
            } => {
                let results = self.find_local(&query, scope);
                self.send(&ToUi::WorkMatches { request, results });
                return Ok(());
            }
            WorkAction::Dismiss {} => {
                self.win_mut().search_index = None;
                return Ok(());
            }
            WorkAction::Markdown { project, revision } => {
                return self.export_markdown(project.as_deref(), revision);
            }
            WorkAction::Show {} => {}
            WorkAction::Move { id, tab } => {
                if !self.tabs.spaces_enabled()
                    || !self.tabs.get(tab.id).is_some_and(|t| {
                        t.win == self.cur
                            && !t.private
                            && !t.pinned
                            && !t.ai
                            && t.group.is_none()
                            && t.url == tab.url
                            && eligible(&t.url)
                    })
                    || self.tabs.split_of(tab.id).is_some()
                {
                    return Err(Error::Changed);
                }
                let p = self
                    .board
                    .as_ref()
                    .and_then(|b| b.get(&id).filter(|_| !b.archived.contains(&id)))
                    .ok_or(Error::Changed)?;
                let dest = project_space(&mut self.tabs, self.cur, p);
                self.tabs.move_to_space(tab.id, dest);
                self.activate(tab.id);
                self.focus_switched();
                self.session_dirty = true;
                return Ok(());
            }
            WorkAction::Resume { id } => {
                let board = self.board.as_ref().ok_or(Error::Storage)?;
                let project = board
                    .get(&id)
                    .filter(|_| !board.archived.contains(&id))
                    .ok_or(Error::Changed)?;
                let here = self
                    .tabs
                    .spaces_in(self.cur)
                    .find(|s| s.project.as_ref() == Some(&id))
                    .map(|s| s.id);
                let reading = self.last_read(&id);
                if let Some(space) = here.filter(|_| self.tabs.spaces_enabled()) {
                    self.switch_space(space);
                } else if let Some(saved) = project.for_open() {
                    self.queue_with_reader(saved, reading.map(|a| a.caption.saved));
                    return Ok(());
                } else if self.tabs.spaces_enabled() {
                    let dest = project_space(&mut self.tabs, self.cur, project);
                    self.switch_space(dest);
                } else {
                    return Err(Error::Changed);
                }
                if let Some(article) = reading {
                    self.show_reader(article, true);
                }
                return Ok(());
            }
            WorkAction::Switch { id } => {
                if !self.tabs.spaces_enabled() {
                    return Err(Error::Changed);
                }
                let p = self
                    .board
                    .as_ref()
                    .and_then(|b| b.get(&id).filter(|_| !b.archived.contains(&id)))
                    .ok_or(Error::Changed)?;
                let dest = project_space(&mut self.tabs, self.cur, p);
                self.switch_space(dest);
                self.session_dirty = true;
                return Ok(());
            }
            WorkAction::Reopen { id } => {
                let saved = self
                    .board
                    .as_ref()
                    .and_then(|b| b.get(&id).filter(|_| !b.archived.contains(&id)))
                    .and_then(Project::for_open)
                    .ok_or(Error::Empty)?;
                self.queue_session(saved);
                return Ok(());
            }
            WorkAction::Arrange {} => {
                let b = self.board.as_ref().ok_or(Error::Storage)?;
                let ids: Vec<_> = self.tabs.in_window(self.cur).map(|t| t.id).collect();
                let count = ids
                    .into_iter()
                    .filter(|&id| arrange(&mut self.tabs, id, b, true))
                    .count();
                if count > 0 {
                    self.session_dirty = true;
                    self.push_state();
                }
                self.send(&ToUi::WorkArranged { count });
                return Ok(());
            }
            WorkAction::Change { revision, edit } => {
                let snap = if let Edit::SaveDesk { tabs, .. } = &edit {
                    let ids = super::batch::selected(&self.tabs, self.cur, tabs)?;
                    Some(self.page_subset(&ids)?)
                } else if let Edit::Capture { id } = &edit {
                    let space = self
                        .tabs
                        .spaces_in(self.cur)
                        .find(|s| s.project.as_ref() == Some(id))
                        .ok_or(Error::Changed)?;
                    Some(projects::capture(
                        self.capture_session(Some(self.cur)),
                        space.id,
                    )?)
                } else {
                    None
                };
                let board = self.board.as_mut().ok_or(Error::Storage)?;
                let notice = match &edit {
                    Edit::Collect { .. } | Edit::Attach { .. } => Some(Notice::Material),
                    Edit::SaveDesk { .. } => Some(Notice::Workspace),
                    _ => None,
                };
                let had_gestures = board.gestures;
                created = board.change(&self.paths, revision, edit, snap)?;
                if board.gestures != had_gestures {
                    for tab in self.tabs.iter() {
                        gestures(tab, board.gestures);
                    }
                }
                changed = true;
                if let Some(kind) = notice {
                    self.notify_event(kind);
                }
                self.board_changed();
            }
        }
        let board = self.board.as_ref().ok_or(Error::Storage)?;
        self.send(&ToUi::WorkState {
            board: board.view(),
            created,
            changed,
        });
        Ok(())
    }

    fn index_local(&mut self, scope: Option<WorkScope>) {
        // Address-bar queries should not read the offline article archive.
        // Upgrade the index only if a broader query actually needs it.
        let projects_only = matches!(scope, Some(WorkScope::Task | WorkScope::Project));
        if self.win().search_index.as_ref().is_some_and(|index| {
            projects_only || index.has_articles || (scope.is_some() && index.has_study)
        }) {
            return;
        }
        let index = if projects_only {
            LocalIndex::new(Notebook::default(), self.board.as_ref())
        } else {
            let notes = Notebook::load(&self.paths).unwrap_or_default();
            let study = if self.modules.tools {
                Study::load(&self.paths).unwrap_or_default()
            } else {
                Study::default()
            };
            let articles = if self.modules.tools && scope.is_none() {
                offline::load(&self.paths).unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut index =
                LocalIndex::new(notes, self.board.as_ref()).with_reading(study, articles);
            index.has_articles = scope.is_none();
            index
        };
        self.win_mut().search_index = Some(index);
    }

    pub(super) fn article_matches(&mut self, query: &str) -> Vec<u64> {
        self.index_local(None);
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        self.win()
            .search_index
            .iter()
            .flat_map(|i| &i.articles)
            .filter(|(key, _)| words.iter().all(|w| key.contains(w)))
            .filter_map(|(_, m)| m.id.parse().ok())
            .collect()
    }

    fn find_local(&mut self, query: &str, scope: Option<WorkScope>) -> Vec<WorkMatch> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut list = Vec::new();
        if words.is_empty() || self.win().private {
            return list;
        }
        if scope.is_none() || scope == Some(WorkScope::Tab) {
            for t in self
                .wins
                .iter()
                .filter(|w| !w.private)
                .flat_map(|w| self.tabs.in_window(w.id))
            {
                if t.private || !(eligible(&t.url) || t.is_internal()) {
                    continue;
                }
                let space = self.tabs.space(t.space).map_or("", |s| &s.name);
                if query_match(&words, &[&t.title, t.label(), &t.url, space]) {
                    list.push(WorkMatch {
                        kind: "tab",
                        id: t.id.to_string(),
                        title: t.label().chars().take(240).collect(),
                        url: t.url.clone(),
                        hint: space.to_owned(),
                    });
                    if list.len() >= 24 {
                        break;
                    }
                }
            }
            if scope == Some(WorkScope::Tab) {
                return list;
            }
        }
        if scope != Some(WorkScope::History) {
            self.index_local(scope);
            if scope.is_none() || scope == Some(WorkScope::Bookmark) {
                let tags = |url: &str| {
                    self.win()
                        .search_index
                        .as_ref()
                        .and_then(|i| i.bookmarks.get(url))
                        .map_or("", String::as_str)
                };
                list.extend(
                    self.bookmarks
                        .items()
                        .iter()
                        .filter(|b| {
                            eligible(&b.url)
                                && query_match(&words, &[&b.title, &b.url, &b.folder, tags(&b.url)])
                        })
                        .take(16)
                        .map(|b| WorkMatch {
                            kind: "bookmark",
                            id: String::new(),
                            title: b.title.chars().take(240).collect(),
                            url: b.url.clone(),
                            hint: b.folder.chars().take(120).collect(),
                        }),
                );
            }
            if let Some(index) = &self.win().search_index {
                list.extend(index.matches(&words, scope));
            }
            if scope.is_some() {
                return list;
            }
        }
        list.extend(
            self.history
                .page(query, 0, 20)
                .items
                .into_iter()
                .filter(|e| eligible(&e.url))
                .map(|e| WorkMatch {
                    kind: "history",
                    id: String::new(),
                    title: e.title.chars().take(240).collect(),
                    url: e.url.clone(),
                    hint: String::new(),
                }),
        );
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::projects::Rule;
    fn add(t: &mut TabStore, win: WinId) -> TabId {
        t.add(
            win,
            "https://news.example.org".into(),
            String::new(),
            false,
            None,
        )
    }

    #[test]
    fn automatic_groups_do_not_claim_private_pinned_split_or_manual_tabs() {
        let b = Board {
            by_site: true,
            ..Default::default()
        };
        let mut tabs = TabStore::default();
        let active = add(&mut tabs, 1);
        tabs.set_active(active);
        assert!(!arrange(&mut tabs, active, &b, false));
        let pinned = add(&mut tabs, 1);
        tabs.set_pinned(pinned, true);
        let manual = add(&mut tabs, 1);
        let g = tabs.new_group(1);
        tabs.set_group(manual, Some(g));
        let left = add(&mut tabs, 1);
        let right = add(&mut tabs, 1);
        assert!(tabs.split(left, right, 0.5));
        tabs.mark_private(2);
        let private = add(&mut tabs, 2);
        let sibling = add(&mut tabs, 1);
        assert!(arrange(&mut tabs, sibling, &b, false));
        assert!(tabs.group_of(active).is_some());
        assert_eq!(tabs.group_of(sibling), tabs.group_of(active));
        for id in [pinned, left, right, private] {
            assert_eq!(tabs.group_of(id), None);
            assert!(!arrange(&mut tabs, id, &b, true));
        }
        assert_eq!(tabs.group_of(manual), Some(g));
        assert!(!arrange(&mut tabs, manual, &b, true));
        assert_eq!(tabs.active(1), Some(active));
    }

    #[test]
    fn manual_ungroup_is_respected_until_navigation_or_explicit_arrangement() {
        let board = Board {
            by_site: true,
            ..Default::default()
        };
        let mut tabs = TabStore::default();
        let first = add(&mut tabs, 1);
        assert!(!arrange(&mut tabs, first, &board, false));
        if let Some(t) = tabs.get_mut(first) {
            t.group_exempt = true;
        }
        let other = add(&mut tabs, 1);
        assert!(!arrange(&mut tabs, other, &board, false));
        assert_eq!(tabs.group_of(first), None);
        assert!(arrange(&mut tabs, first, &board, true));
        assert!(tabs.group_of(first).is_some());
        assert_eq!(tabs.group_of(first), tabs.group_of(other));
    }

    #[test]
    fn index_matches_note_content_and_project_links_but_skips_archived()
    -> Result<(), crate::storage::notebook::Error> {
        let mut book = Notebook::default();
        book.note("", "", "Заметка".into(), "План встречи".into(), None)?;
        let old = book.note("", "", "Черновик".into(), "План".into(), None)?;
        book.flag(
            &old.id,
            &old.version,
            crate::storage::notebook::Flag::Archived,
            true,
        )?;
        let board = Board {
            projects: vec![Project {
                id: "id".into(),
                version: "v".into(),
                name: "Work".into(),
                icon: String::new(),
                color: "blue".into(),
                notes: vec![],
                saved: None,
                updated: 1,
                links: vec![projects::Link {
                    title: "План поездки".into(),
                    url: "https://travel.example".into(),
                }],
            }],
            ..Default::default()
        };
        let index = LocalIndex::new(book, Some(&board));
        assert_eq!(index.matches(&["план".into()], None).count(), 2);
        assert_eq!(
            index
                .matches(&["work".into(), "travel".into()], None)
                .next()
                .map(|m| m.kind),
            Some("project")
        );
        assert_eq!(index.matches(&["черновик".into()], None).count(), 0);
        Ok(())
    }

    #[test]
    fn reading_items_cannot_crowd_out_scoped_notes() -> anyhow::Result<()> {
        let mut book = Notebook::default();
        book.note("", "", "Research".into(), "Read later".into(), None)?;
        for i in 0..24 {
            book.read_later("Research", &format!("https://example.test/{i}"))?;
        }
        let index = LocalIndex::new(book, None);
        let q = ["research".to_string()];
        assert_eq!(index.matches(&q, None).count(), 16);
        let notes: Vec<_> = index.matches(&q, Some(WorkScope::Note)).collect();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].kind, "note");
        assert_eq!(index.matches(&q, Some(WorkScope::Project)).count(), 0);
        Ok(())
    }

    #[test]
    fn disabled_projects_keep_session_binding_without_loading_board() -> anyhow::Result<()> {
        let mut tabs = TabStore::default();
        let id = tabs.make_space(1, "Local".into(), String::new(), "blue");
        let s = tabs
            .space_mut(id)
            .ok_or_else(|| anyhow::anyhow!("unknown space"))?;
        restore_binding(s, Some("bad"), None);
        assert!(s.project.is_none());
        let project = "0123456789abcdef01234567";
        restore_binding(s, Some(project), Some(&Board::default()));
        assert!(s.project.is_none());
        restore_binding(s, Some(project), None);
        assert_eq!(s.project.as_deref(), Some(project));
        assert_eq!(s.name, "Local");
        assert!(!s.is_default());
        Ok(())
    }

    #[test]
    fn project_route_follows_active_page_but_background_route_keeps_focus() {
        let mut tabs = TabStore::default();
        tabs.set_spaces_enabled(true);
        let active = add(&mut tabs, 1);
        tabs.set_active(active);
        let next = add(&mut tabs, 1);
        let p = Project {
            id: "id".into(),
            version: "v".into(),
            name: "Travel".into(),
            color: "green".into(),
            icon: String::new(),
            notes: vec![],
            links: vec![],
            saved: None,
            updated: 1,
        };
        let b = Board {
            projects: vec![p],
            rules: vec![Rule {
                host: "example.org".into(),
                subdomains: true,
                project: "id".into(),
                group: "Research".into(),
            }],
            ..Default::default()
        };
        assert!(arrange(&mut tabs, next, &b, false));
        assert_eq!(tabs.active(1), Some(active));
        assert_ne!(tabs.space_of(active), tabs.space_of(next));
        assert!(arrange(&mut tabs, active, &b, false));
        assert_eq!(tabs.space_of(active), tabs.space_of(next));
        assert_eq!(tabs.current_space(1), tabs.space_of(active));
        assert_eq!(tabs.group_of(active), tabs.group_of(next));
        assert!(tabs.group_of(active).is_some());
    }
}
