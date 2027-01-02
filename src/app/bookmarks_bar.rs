//! Панель закладок под адресной строкой. Рисует её интерфейс (`ui/bookmarks.js`)
//! из полного списка закладок; здесь — открыть закладку, удалить и перетащить.
//! Открывается только адрес, который есть в закладках: интерфейс не может
//! открыть через панель что-то другое, а перетаскивание лишь переставляет
//! существующие закладки и папки.

use anyhow::Result;

use super::App;
use crate::ipc::{OpenHow, ToUi};
use crate::storage::bookmarks::ItemRef;

impl App {
    /// Список закладок интерфейсу: при запуске и после каждого изменения.
    pub(super) fn push_bookmarks(&self) {
        self.send(&ToUi::Bookmarks {
            items: self.bookmarks.items(),
        });
    }

    /// Клик — в этой вкладке, средняя кнопка и Ctrl+клик — в новой фоновой,
    /// «Открыть в новой вкладке» из меню — в новой, сразу на неё.
    pub(super) fn bookmark_open(&mut self, url: String, how: OpenHow) -> Result<()> {
        if !self.bookmarks.contains(&url) || !is_web(&url) {
            return Ok(());
        }
        let url = self.untracked(url);
        let from = self.active();
        match (how, from) {
            (OpenHow::Here, Some(id)) => self.load_in_tab(id, url)?,
            (OpenHow::Background, _) => self.add_page_tab(url, false, from, true),
            _ => self.add_page_tab(url, false, from, false),
        }
        Ok(())
    }

    pub(super) fn bookmark_remove(&mut self, url: &str) {
        let Some(item) = self.bookmarks.items().iter().find(|b| b.url == url) else {
            return;
        };
        let mut next = self.bookmarks.clone();
        if crate::storage::trash::Trash::bookmark(&self.paths, item).is_err()
            || !next.remove(url)
            || next.save(&self.paths).is_err()
        {
            self.send(&ToUi::Toast {
                text: "Не удалось переместить в корзину",
            });
            return;
        }
        self.bookmarks = next;
        self.send(&ToUi::Toast {
            text: "Закладка удалена",
        });
        self.push_bookmarks();
        // Звёздочка у вкладки с этим адресом гаснет.
        self.push_state();
    }

    /// Перетаскивание на панели закладок и в её папках. Список уходит интерфейсу
    /// и при отказе: если он устарел, панель нарисуется заново по настоящему.
    pub(super) fn bookmark_move(
        &mut self,
        what: &ItemRef,
        to: &[String],
        before: Option<&ItemRef>,
    ) {
        if let Err(err) = self.bookmarks.move_and_save(&self.paths, what, to, before) {
            eprintln!("закладки не сохранены: {err:#}");
            self.send(&ToUi::Toast {
                text: "Не удалось сохранить закладки",
            });
        }
        self.push_bookmarks();
    }
}

/// Закладки бывают только http(s): звёздочка у служебных страниц не работает,
/// импорт берёт только веб-адреса.
fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && url::Url::parse(url).is_ok()
}
