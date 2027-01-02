//! Плитки новой вкладки: закреплённые сайты (`storage::pinned`) и самые
//! посещаемые из истории — если их не выключили в настройках. Рисует плитки
//! `ui/newtab.js`: крестик убирает плитку, меню по правому щелчку закрепляет
//! и открепляет, плитка «+» добавляет сайт.

use super::App;
use crate::ipc::{Site, ToUi};
use crate::storage::pinned::{self, Pinned, TILES};

impl App {
    /// Что показать на новой вкладке.
    pub(super) fn newtab_tiles(&self) -> Vec<Site> {
        // «Часто посещаемые сайты» выключены: только свои плитки.
        if !self.settings.newtab_frequent {
            return self.pinned.tiles(Vec::new());
        }
        // С запасом: часть частых сайтов может уже стоять среди закреплённых.
        self.pinned.tiles(self.history.top_sites(TILES * 2))
    }

    /// Крестик на плитке из истории и «Вернуть».
    pub(super) fn hide_site(&mut self, url: &str, hidden: bool) {
        match self.history.update_hidden(&self.paths, url, hidden) {
            Ok(true) => self.push_state(),
            Ok(false) => {}
            Err(err) => self.tile_error(err),
        }
    }

    /// «Закрепить», «Добавить сайт», «Изменить…» и «Вернуть» после «Открепить».
    pub(super) fn pin_site(
        &mut self,
        url: &str,
        title: &str,
        at: Option<usize>,
        replace: Option<&str>,
    ) {
        let Some(url) = pinned::normalize(url) else {
            self.send(&ToUi::Toast {
                text: "Это не похоже на адрес сайта",
            });
            return;
        };
        let mut next = self.pinned.clone();
        let changed = next.pin(url.clone(), title, at, replace);
        if !changed && !self.pinned.contains(&url) {
            self.send(&ToUi::Toast {
                text: "Закреплены все плитки: открепите одну, чтобы добавить сайт",
            });
            return;
        }
        if changed && !self.save_pins(next) {
            return;
        }
        match self.history.update_hidden(&self.paths, &url, false) {
            Ok(unhidden) if changed || unhidden => self.push_state(),
            Ok(_) => {}
            Err(err) => self.tile_error(err),
        }
    }

    /// «Открепить» и крестик на закреплённой плитке.
    pub(super) fn unpin_site(&mut self, url: &str) {
        let mut next = self.pinned.clone();
        if next.unpin(url) && self.save_pins(next) {
            self.push_state();
        }
    }

    fn save_pins(&mut self, next: Pinned) -> bool {
        if let Err(err) = next.save(&self.paths) {
            self.tile_error(err);
            return false;
        }
        self.pinned = next;
        true
    }

    fn tile_error(&self, err: anyhow::Error) {
        eprintln!("плитки не сохранены: {err:#}");
        self.send(&ToUi::TilesError);
        self.push_state();
    }
}
