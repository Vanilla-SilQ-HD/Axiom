//! Команды и поиск выполняются в обычном окне. Индекс заметок живёт только
//! пока открыта палитра, запросы не уходят в поисковую систему.
use super::{App, windows::send_ui};
use crate::{
    ipc::{ToUi, WorkAction, WorkMatch},
    storage::{
        notebook::Notebook,
        projects::{self, Board, Edit, Project},
        tab_library::{Error, eligible},
    },
    tabs::{self, SpaceId, TabId, TabStore, WinId},
};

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
    notes: Vec<(String, WorkMatch)>,
    projects: Vec<(String, WorkMatch)>,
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
            .flat_map(|b| &b.projects)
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
        Self { notes, projects }
    }

    fn matches<'a>(&'a self, words: &'a [String]) -> impl Iterator<Item = WorkMatch> + 'a {
        [&self.notes, &self.projects]
            .into_iter()
            .flat_map(move |entries| {
                entries
                    .iter()
                    .filter(move |(text, _)| words.iter().all(|w| text.contains(w)))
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

fn ready(board: &Board) -> ToUi<'_> {
    ToUi::WorkReady {
        revision: board.revision,
        previews: board.previews,
        gestures: board.gestures,
        pins: &board.pins,
    }
}

impl App {
    pub(super) fn work_ready(&self) {
        if !self.win().private
            && let Some(b) = &self.board
        {
            self.send(&ready(b));
        }
    }

    pub(super) fn board_changed(&mut self) {
        self.invalidate_search();
        let Some(board) = &self.board else { return };
        for w in self.wins.iter().filter(|w| !w.private) {
            apply_style(&mut self.tabs, w.id, board);
            send_ui(&w.ui, &ready(board));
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
            WorkAction::Find { request, query } => {
                let results = self.find_local(&query);
                self.send(&ToUi::WorkMatches { request, results });
                return Ok(());
            }
            WorkAction::Dismiss {} => {
                self.win_mut().search_index = None;
                return Ok(());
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
                    .and_then(|b| b.get(&id))
                    .ok_or(Error::Changed)?;
                let dest = project_space(&mut self.tabs, self.cur, p);
                self.tabs.move_to_space(tab.id, dest);
                self.activate(tab.id);
                self.focus_switched();
                self.session_dirty = true;
                return Ok(());
            }
            WorkAction::Switch { id } => {
                if !self.tabs.spaces_enabled() {
                    return Err(Error::Changed);
                }
                let p = self
                    .board
                    .as_ref()
                    .and_then(|b| b.get(&id))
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
                    .and_then(|b| b.get(&id))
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
                let snap = if let Edit::Capture { id } = &edit {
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
                let had_gestures = board.gestures;
                created = board.change(&self.paths, revision, edit, snap)?;
                if board.gestures != had_gestures {
                    for tab in self.tabs.iter() {
                        gestures(tab, board.gestures);
                    }
                }
                changed = true;
                self.board_changed();
            }
        }
        let board = self.board.as_ref().ok_or(Error::Storage)?;
        self.send(&ToUi::WorkState {
            board,
            created,
            changed,
        });
        Ok(())
    }

    fn find_local(&mut self, query: &str) -> Vec<WorkMatch> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut list = Vec::new();
        if words.is_empty() || self.win().private {
            return list;
        }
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
            if query_match(&words, &[&t.title, &t.url, space]) {
                list.push(WorkMatch {
                    kind: "tab",
                    id: t.id.to_string(),
                    title: t.title.chars().take(240).collect(),
                    url: t.url.clone(),
                    hint: space.to_owned(),
                });
                if list.len() >= 24 {
                    break;
                }
            }
        }
        list.extend(
            self.bookmarks
                .items()
                .iter()
                .filter(|b| eligible(&b.url) && query_match(&words, &[&b.title, &b.url, &b.folder]))
                .take(16)
                .map(|b| WorkMatch {
                    kind: "bookmark",
                    id: String::new(),
                    title: b.title.chars().take(240).collect(),
                    url: b.url.clone(),
                    hint: b.folder.chars().take(120).collect(),
                }),
        );
        if self.win().search_index.is_none() {
            let notes = Notebook::load(&self.paths).unwrap_or_default();
            self.win_mut().search_index = Some(LocalIndex::new(notes, self.board.as_ref()));
        }
        if let Some(index) = &self.win().search_index {
            list.extend(index.matches(&words));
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
        assert_eq!(index.matches(&["план".into()]).count(), 2);
        assert_eq!(
            index
                .matches(&["work".into(), "travel".into()])
                .next()
                .map(|m| m.kind),
            Some("project")
        );
        assert_eq!(index.matches(&["черновик".into()]).count(), 0);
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
