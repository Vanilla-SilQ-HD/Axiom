//! Разделённый вид: две вкладки окна рядом (см. `tabs::split`). Пары и их порядок
//! держит `TabStore`, здесь — то, что задевает окно: какие webview на экране и где,
//! какая половина активна, сессия и интерфейс.

use std::time::{Duration, Instant};

use tao::dpi::{LogicalPosition, LogicalSize};
use wry::Rect;

use super::{App, Win};
use crate::{
    ipc::ToUi,
    tabs::{TabId, split::DEFAULT_RATIO, zoom::Area},
};

/// Столько после того, как вторая половина встала на экран, её фокус — не щелчок:
/// WebView2 сам возвращает фокус странице, у которой он был, когда её спрятали.
const SIDE_FOCUS_SETTLE: Duration = Duration::from_millis(400);

impl App {
    /// Где на экране страницы окна `win` в области `rect` (логические px): страница
    /// активной вкладки — на всю область, в разделённом виде — обе половины пары.
    /// `framed` — с промежутком и рамками (обычный вид), без них — во весь экран.
    pub(super) fn page_places(&self, win: &Win, rect: Rect, framed: bool) -> Vec<(TabId, Rect)> {
        let Some(active) = self.tabs.active(win.id) else {
            return Vec::new();
        };
        let Some(pair) = self.tabs.shown_split(win.id) else {
            return vec![(active, rect)];
        };
        let scale = win.window.scale_factor();
        let at = rect.position.to_logical::<f64>(scale);
        let size = rect.size.to_logical::<f64>(scale);
        let area = Area {
            x: at.x,
            y: at.y,
            w: size.width,
            h: size.height,
        };
        pair.places(area, framed)
            .into_iter()
            .map(|(id, area)| (id, to_rect(area, scale, framed)))
            .collect()
    }

    /// «Открыть рядом с текущей вкладкой»: активная вкладка окна остаётся слева
    /// и активной, эта встаёт справа.
    pub(super) fn place_beside(&mut self, from: TabId, new: TabId) {
        if !self.tabs.is_shown(from)
            || self.tabs.get(from).is_none_or(|t| t.ai || !t.splittable())
            || self
                .tabs
                .get(new)
                .is_none_or(|t| t.ai || !crate::tabs::omnibox::is_page(&t.url))
        {
            return;
        }
        self.tabs.beside(from, new);
    }

    pub(super) fn split_with_active(&mut self, id: TabId) {
        let Some(win) = self.tabs.win_of(id) else {
            return;
        };
        let Some(active) = self.tabs.active(win).filter(|&a| a != id) else {
            return;
        };
        self.enter(win);
        if !self.tabs.split(active, id, DEFAULT_RATIO) {
            self.send(&ToUi::Toast {
                text: "Эти вкладки нельзя открыть рядом",
            });
            return;
        }
        self.split_shown();
    }

    /// «Новая вкладка рядом»: новая вкладка справа от этой, сразу активная — адресная
    /// строка ждёт адрес.
    pub(super) fn split_new(&mut self, id: TabId) {
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        // Две новые вкладки рядом интерфейс не нарисует, служебные страницы — тоже.
        if !tab.splittable() || tab.is_newtab() {
            self.send(&ToUi::Toast {
                text: "Рядом с этой вкладкой новую не открыть",
            });
            return;
        }
        let (win, group) = (tab.win, tab.group);
        let at = self.tabs.index_of(id).map(|i| i + 1);
        self.enter(win);
        let new = self.tabs.add_in_group(
            win,
            self.settings.home_url(self.win().private),
            String::new(),
            false,
            at,
            group,
        );
        if !self.tabs.split(id, new, DEFAULT_RATIO) {
            self.close_tab_with(new, false);
            return;
        }
        self.activate(new);
    }

    /// «Разъединить вкладки»: обе остаются в полосе, на экране — активная.
    pub(super) fn unsplit(&mut self, id: TabId) {
        let Some(win) = self.tabs.win_of(id) else {
            return;
        };
        if !self.tabs.unsplit(id) {
            return;
        }
        self.enter(win);
        self.split_changed();
    }

    /// «Поменять местами»: левая половина уходит направо, правая — налево.
    pub(super) fn split_swap(&mut self, id: TabId) {
        let Some(win) = self.tabs.win_of(id) else {
            return;
        };
        if !self.tabs.swap_split(id) {
            return;
        }
        self.enter(win);
        self.split_changed();
    }

    /// Разделитель потянули: доля левой половины пары на экране. Пока его тянут,
    /// двигаются только страницы; отпустили (`done`) — запомнить и сказать интерфейсу.
    pub(super) fn pane_action(&mut self, tab: TabId, action: crate::ipc::PaneAction) {
        use crate::ipc::PaneAction::*;
        use crate::tabs::split::{MAX_PRESETS, Preset};
        if self.active() != Some(tab) {
            return;
        }
        let Some(p) = self.tabs.split_of(tab).copied() else {
            return;
        };
        let count = p.ids().count() as u8;
        let saving = matches!(action, Save { .. });
        match action {
            Save { name } | Forget { name } => {
                if self.win().private {
                    return;
                }
                let mut next = self.settings.pane_presets.clone();
                if saving {
                    if next.len() >= MAX_PRESETS || next.iter().any(|v| v.name == name) {
                        self.send(&ToUi::Toast {
                            text: "Выберите другое имя или освободите место для шаблона",
                        });
                        return;
                    }
                    next.push(Preset {
                        name,
                        count,
                        ratio: p.ratio,
                        layout: p.layout,
                    });
                } else {
                    next.retain(|v| v.name != name);
                }
                let old = std::mem::replace(&mut self.settings.pane_presets, next);
                if self.settings.save(&self.paths).is_err() {
                    self.settings.pane_presets = old;
                    self.send(&ToUi::Toast {
                        text: "Не удалось сохранить шаблоны панелей",
                    });
                    return;
                }
                self.send(&ToUi::Settings {
                    settings: &self.settings,
                });
                self.settings_to_other_windows();
                return;
            }
            Exchange { first, second } => {
                if !self.tabs.exchange(tab, first, second) {
                    return;
                }
            }
            _ => {
                let Some(grid) = self.tabs.split_mut(tab) else {
                    return;
                };
                match action {
                    Focus => grid.focus = !grid.focus,
                    Rotate => grid.layout.stacked = !grid.layout.stacked,
                    Reset => {
                        grid.layout = Default::default();
                        grid.ratio = DEFAULT_RATIO;
                    }
                    Use { name } => {
                        let Some(template) = self
                            .settings
                            .pane_presets
                            .iter()
                            .find(|t| t.name == name && t.count == count)
                        else {
                            return;
                        };
                        grid.layout = template.layout;
                        grid.ratio = template.ratio;
                        grid.focus = false;
                    }
                    _ => return,
                }
            }
        }
        self.split_shown();
    }

    pub(super) fn split_ratio(&mut self, tab: Option<TabId>, axis: u8, ratio: f64, done: bool) {
        let Some(active) = self.active().filter(|&id| tab.is_none_or(|t| t == id)) else {
            return;
        };
        let Some(p) = self.tabs.shown_split(self.cur) else {
            return;
        };
        match axis {
            0 => {
                self.tabs.set_split_ratio(active, ratio);
            }
            1 if p.more[1].is_none() => return,
            1 | 2 if p.more[0].is_some() => {
                if let Some(grid) = self.tabs.split_mut(active) {
                    grid.layout.cross[usize::from(axis) - 1] =
                        crate::tabs::split::clamp_ratio(ratio);
                }
            }
            _ => return,
        }
        self.apply_layout();
        self.sync_holes();
        if done {
            self.session_dirty |= !self.win().private;
            self.push_state();
        }
    }

    /// Страница получила фокус: щёлкнули во вторую половину разделённого вида — она
    /// становится активной (её адрес — в адресной строке). Фокус спрятанных страниц
    /// и активной ничего не меняет, как и фокус, который WebView2 вернул только что
    /// показанной половине (см. [`SIDE_FOCUS_SETTLE`]).
    pub(super) fn on_page_focused(&mut self, id: TabId) {
        if self.tabs.is_active(id) || !self.tabs.is_shown(id) || self.covered() {
            return;
        }
        if self
            .win()
            .side_since
            .get()
            .is_some_and(|at| at.elapsed() < SIDE_FOCUS_SETTLE)
        {
            return;
        }
        self.last_win = self.cur;
        self.activate(id);
    }

    /// Пара только что встала на экран: вторая половина могла спать или ждать
    /// усыпления — теперь она на виду.
    pub(super) fn split_shown(&mut self) {
        for side in self
            .active()
            .map(|id| self.tabs.companions(id))
            .unwrap_or_default()
        {
            if self.mini.as_ref().is_some_and(|s| s.id == side) {
                self.mini_finish(side);
            }
            if let Some(tab) = self.tabs.get_mut(side) {
                tab.last_active = Instant::now();
                tab.sleep_requested = None;
                tab.keep_alive = false;
            }
            if self.tabs.get(side).is_some_and(|t| t.is_sleeping())
                && let Err(err) = self.wake(side)
            {
                eprintln!("не удалось разбудить вторую половину: {err:#}");
            }
        }
        self.split_changed();
        self.limit_live_tabs();
    }

    /// Пара на экране поменялась: страницы — на новые места, вырезы под меню — по ним.
    fn split_changed(&mut self) {
        self.apply_layout();
        self.sync_holes();
        self.session_dirty |= !self.win().private;
        self.push_state();
    }
}

fn to_rect(area: Area, scale: f64, framed: bool) -> Rect {
    if cfg!(windows) && !framed {
        // У панелей F11 общий край. Округление позиций и размеров независимо
        // оставляет щель или лишний пиксель при дробном масштабе.
        let edge = |v: f64| (v * scale).round() as i32;
        let (x, y) = (edge(area.x), edge(area.y));
        return Rect {
            position: tao::dpi::PhysicalPosition::new(x, y).into(),
            size: tao::dpi::PhysicalSize::new(
                (edge(area.x + area.w) - x).max(1) as u32,
                (edge(area.y + area.h) - y).max(1) as u32,
            )
            .into(),
        };
    }
    Rect {
        position: LogicalPosition::new(area.x, area.y).into(),
        size: LogicalSize::new(area.w, area.h).into(),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::tabs::split::Split;
    #[test]
    fn fullscreen_panes_cover_monitor_at_fractional_scales() {
        for (width, height) in [
            (1365, 767),
            (1366, 768),
            (1920, 1080),
            (3840, 2160),
            (5120, 1440),
        ] {
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25] {
                for ratio in [0.1, 0.314, 0.5, 0.65, 0.9] {
                    for more in [[None, None], [Some(3), None], [Some(3), Some(4)]] {
                        let split = Split {
                            left: 1,
                            right: 2,
                            more,
                            ratio,
                            layout: Default::default(),
                            focus: false,
                        };
                        let area = Area {
                            x: 0.,
                            y: 0.,
                            w: f64::from(width) / scale,
                            h: f64::from(height) / scale,
                        };
                        let mut rects = Vec::new();
                        let mut covered = 0;
                        for (_, place) in split.places(area, false) {
                            let r = to_rect(place, scale, false);
                            // Дочернее окно WebView2 ещё может видеть предыдущий DPI.
                            let (x, y): (i32, i32) = r.position.to_physical::<i32>(1.0).into();
                            let (w, h): (i32, i32) = r.size.to_physical::<i32>(1.0).into();
                            assert!(x >= 0 && y >= 0 && x + w <= width && y + h <= height);
                            for &(l, t, right, bottom) in &rects {
                                assert!(x >= right || y >= bottom || x + w <= l || y + h <= t);
                            }
                            rects.push((x, y, x + w, y + h));
                            covered += w * h;
                        }
                        assert_eq!(covered, width * height);
                    }
                }
            }
        }
    }
}
