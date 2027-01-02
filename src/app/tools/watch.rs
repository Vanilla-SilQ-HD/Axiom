//! Наблюдение не открывает вкладки, не будит их и не перезагружает сайт.
//! Читаем те же видимые абзацы, что и в режиме чтения.
use super::{Answer, App, Error, Event, Result, TabId, ToUi, UserEvent, script, web};
use crate::{
    ipc::WatchEdit,
    storage::{Paths, now_secs, offline::Article, watches::Watches},
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Save,
    Start(u8),
    Poll,
}

pub(crate) struct Monitor {
    list: Option<Watches>,
    pending: Option<(TabId, Instant, Mode)>,
    next: Instant,
    timer: Option<(u64, std::sync::mpsc::Sender<()>)>,
}

impl Monitor {
    pub(crate) fn new(paths: &Paths, enabled: bool) -> Self {
        Self {
            list: if enabled {
                Watches::load(paths).ok()
            } else {
                None
            },
            pending: None,
            next: Instant::now(),
            timer: None,
        }
    }
    // В фоне достаточно общего таймера приложения. Для видимых окон будим
    // поток один раз в ближайший срок, только если он раньше общего тика.
    fn schedule(
        &mut self,
        events: &tao::event_loop::EventLoopProxy<UserEvent>,
        now: u64,
        delay: Option<u64>,
    ) {
        let Some(delay) = delay.filter(|&d| d <= crate::events::TICK.as_secs()) else {
            self.timer = None;
            return;
        };
        let when = now.saturating_add(delay);
        if self
            .timer
            .as_ref()
            .is_some_and(|(target, _)| *target == when)
        {
            return;
        }
        self.timer = None;
        let (sender, stop) = std::sync::mpsc::channel::<()>();
        let events = events.clone();
        let timer = std::thread::Builder::new()
            .name("page-watch".into())
            .spawn(move || {
                if matches!(
                    stop.recv_timeout(Duration::from_secs(delay.max(3))),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    let _ = events.send_event(UserEvent::WatchTick);
                }
            });
        if timer.is_ok() {
            self.timer = Some((when, sender));
        }
    }

    pub(super) fn cancel(&mut self, tab: TabId) {
        if self.pending.is_some_and(|(id, _, _)| id == tab) {
            self.pending = None;
        }
    }
    fn commit(&mut self, paths: &Paths, next: Watches) -> Result<()> {
        if self.list.as_ref() != Some(&Watches::load(paths)?) {
            return Err(Error::Changed);
        }
        next.save(paths)?;
        self.list = Some(next);
        Ok(())
    }
}

impl App {
    pub(super) fn push_watches(&self) -> Result<()> {
        let watches = self.monitor.list.as_ref().ok_or(Error::Storage)?;
        for w in self.wins.iter().filter(|w| !w.private) {
            self.send_to(
                w.id,
                &ToUi::PageWatches {
                    watches,
                    safe: self.safe,
                },
            );
        }
        Ok(())
    }

    pub(super) fn edit_watch(&mut self, action: WatchEdit) -> Result<()> {
        if self.safe {
            return Err(Error::Changed);
        }
        let mut next = self.monitor.list.clone().ok_or(Error::Storage)?;
        match action {
            WatchEdit::PauseAll { paused } => next.paused = paused,
            WatchEdit::Pause { url, paused } => {
                next.sites.get_mut(&url).ok_or(Error::Changed)?.paused = paused
            }
            WatchEdit::Stop { url } => {
                next.sites.remove(&url).ok_or(Error::Changed)?;
            }
            WatchEdit::Read { url } => {
                next.sites.get_mut(&url).ok_or(Error::Changed)?.unread = false
            }
        }
        self.monitor.commit(&self.paths, next)?;
        self.monitor.pending = None;
        self.monitor.timer = None;
        self.monitor.next = Instant::now();
        self.tick_watches();
        self.push_watches()
    }

    pub(crate) fn tick_watches(&mut self) {
        if self.safe || !self.modules.tools || self.monitor.next > Instant::now() {
            return;
        }
        self.monitor.next = Instant::now() + Duration::from_secs(3);
        if self
            .monitor
            .pending
            .is_some_and(|(_, start, _)| start.elapsed() < Duration::from_secs(25))
        {
            return;
        }
        let Some(list) = self
            .monitor
            .list
            .as_ref()
            .filter(|l| !l.paused && !l.sites.is_empty())
        else {
            self.monitor.timer = None;
            return;
        };
        let now = now_secs();
        let mut nearest = None;
        let due = self
            .tabs
            .iter()
            .filter(|t| t.webview.is_some() && !t.loading && !t.is_waking() && !t.private && !t.ai)
            .filter_map(|t| match list.remaining(&t.url, now)? {
                0 => Some((list.sites.get(&t.url)?.checked, t.id)),
                wait => {
                    nearest = Some(nearest.unwrap_or(u64::MAX).min(wait));
                    None
                }
            })
            .min_by_key(|(checked, _)| *checked)
            .map(|(_, id)| id);
        let background = self.power.budget(&self.settings).energy
            || self.wins.iter().filter(|w| !w.private).all(|w| w.minimized);
        self.monitor.schedule(
            &self.events,
            now,
            if background || due.is_some() {
                None
            } else {
                nearest
            },
        );
        if let Some(id) = due
            && self.check_article(id, Mode::Poll).is_err()
        {
            self.monitor.next = Instant::now() + Duration::from_secs(30);
        }
    }

    pub(super) fn check_article(&mut self, id: TabId, mode: Mode) -> Result<()> {
        if let Mode::Start(minutes) = mode {
            let list = self.monitor.list.as_ref().ok_or(Error::Storage)?;
            if self.safe || !matches!(minutes, 1 | 5 | 15 | 60) {
                return Err(Error::Changed);
            }
            if list.sites.len() >= 64
                && self
                    .tabs
                    .get(id)
                    .is_none_or(|t| !list.sites.contains_key(&t.url))
            {
                return Err(Error::Limit);
            }
        }
        let t = self
            .tabs
            .get(id)
            .filter(|t| web(t) && !t.loading)
            .ok_or(Error::Changed)?;
        let view = t.webview.as_ref().ok_or(Error::Empty)?;
        let (win, start, url, events) = (t.win, Instant::now(), t.url.clone(), self.events.clone());
        if !script::ask(view, include_str!("../../tabs/reader.js"), move |text| {
            let _ = events.send_event(UserEvent::PageTool(Event {
                win,
                id,
                url: url.clone(),
                start,
                answer: Answer::Track(mode, text),
            }));
        }) {
            return Err(Error::Empty);
        }
        self.monitor.pending = Some((id, start, mode));
        Ok(())
    }

    pub(super) fn checked_article(
        &mut self,
        id: TabId,
        url: &str,
        start: Instant,
        mode: Mode,
        text: &str,
    ) -> Result<()> {
        if self.monitor.pending != Some((id, start, mode)) {
            return Ok(());
        }
        self.monitor.pending = None;
        let poll = mode == Mode::Poll;
        if !poll && self.active() != Some(id) {
            return Err(Error::Changed);
        }
        let Some(t) = self
            .tabs
            .get(id)
            .filter(|t| web(t) && t.win == self.cur && t.url == url && !t.loading)
        else {
            return if poll { Ok(()) } else { Err(Error::Changed) };
        };
        let mut list = self.monitor.list.clone().unwrap_or_default();
        let now = now_secs();
        if poll && (self.safe || !list.due(url, now)) {
            return Ok(());
        }
        let result = Article::from_page(&t.title, url, text).and_then(|a| a.record(&self.paths));
        let changed = matches!(result, Ok(true));
        if changed {
            self.invalidate_search();
        }
        if let Mode::Start(minutes) = mode
            && result.is_ok()
        {
            let entry = list.sites.entry(url.to_owned()).or_default();
            entry.minutes = minutes;
            entry.paused = false;
        }
        if let Some(site) = list.sites.get_mut(url)
            && !self.safe
        {
            let previous = site.checked;
            site.checked = now;
            site.failed = result.is_err();
            if changed && previous > 0 && !matches!(mode, Mode::Start(_)) {
                site.changed = Some(now);
                site.unread = poll;
            }
            if self.monitor.commit(&self.paths, list).is_err() {
                self.monitor.next = Instant::now() + Duration::from_secs(60);
                return Err(Error::Storage);
            }
            self.push_watches()?;
        }
        if poll {
            if result.is_err() {
                self.notify_event(crate::storage::notices::Kind::WatchError);
            }
            if changed
                && self
                    .monitor
                    .list
                    .as_ref()
                    .and_then(|list| list.sites.get(url))
                    .is_some_and(|s| s.unread)
            {
                self.notify_event(crate::storage::notices::Kind::Watch);
                self.send(&ToUi::Toast {
                    text: "Страница изменилась. Сравните версии в инструментах",
                });
            }
            // Следующая просроченная подписка может быть в другом окне.
            self.monitor.next = Instant::now();
            self.tick_watches();
        } else {
            result?;
            self.tool_result(if matches!(mode, Mode::Start(_)) {
                "watching"
            } else if changed {
                "version"
            } else {
                "unchanged"
            });
        }
        Ok(())
    }
}
