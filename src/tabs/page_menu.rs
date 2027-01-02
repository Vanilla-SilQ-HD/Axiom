//! Свои пункты в меню правого щелчка по странице вкладки — в меню самого движка
//! (WebView2: `ContextMenuRequested`, WebKitGTK: сигнал `context-menu`).
//!
//! Пока это перевод: «Перевести страницу» или «Показать оригинал». Какой пункт
//! показать, решает `app::translation` и сообщает заранее ([`set`]): меню
//! открывается сразу и ничего не ждёт. Выбранный пункт приходит в главный цикл
//! событием [`UserEvent::PageMenu`]. Страница пунктов не видит и вызвать их не может.

use std::{cell::RefCell, collections::HashMap};

use tao::event_loop::EventLoopProxy;
use wry::WebView;

use super::TabId;
use crate::events::UserEvent;

/// Пункт меню страницы.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// Перевести страницу на язык из настроек перевода.
    Translate,
    /// Вернуть переведённой странице оригинал.
    Original,
    /// Добавить адрес страницы в проект.
    SaveToProject,
}

impl Item {
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    fn label(self) -> &'static str {
        use crate::ui::{Language, native_language};
        match (self, native_language()) {
            (Item::SaveToProject, Language::Ru) => "Сохранить в проект",
            (Item::SaveToProject, Language::En) => "Save to project",
            (Item::Translate, Language::Ru) => "Перевести страницу",
            (Item::Original, Language::Ru) => "Показать оригинал",
            (Item::Translate, Language::En) => "Translate page",
            (Item::Original, Language::En) => "Show original",
        }
    }
}

// Меню создаются в потоке интерфейса. Все окна процесса относятся к одному профилю.
pub fn allow_projects(allowed: bool) {
    PROJECTS.set(allowed);
}

thread_local! {
    static PROJECTS: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    /// Пункт перевода по вкладкам. Нет записи — пункта нет. Меню движка и главный
    /// цикл живут в одном потоке.
    static ITEMS: RefCell<HashMap<TabId, Item>> = RefCell::new(HashMap::new());
}

/// Какой пункт показать во вкладке; `None` — никакого (страница не переводится
/// или уже на языке перевода).
pub fn set(tab: TabId, item: Option<Item>) {
    ITEMS.with(|items| {
        let mut items = items.borrow_mut();
        match item {
            Some(item) => items.insert(tab, item),
            None => items.remove(&tab),
        };
    });
}

/// Забыть закрытые вкладки.
pub fn retain(mut keep: impl FnMut(TabId) -> bool) {
    ITEMS.with(|items| items.borrow_mut().retain(|tab, _| keep(*tab)));
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn item(tab: TabId) -> Option<Item> {
    ITEMS.with(|items| items.borrow().get(&tab).copied())
}

/// Что стоит в меню движка — для выбора места своему пункту.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "linux", test)), allow(dead_code))]
enum Slot {
    Separator,
    /// «Проверить» (инструменты разработчика).
    Inspect,
    Other,
}

/// Что вставить в меню: свой пункт или черту между группами.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "linux", test)), allow(dead_code))]
enum Insert {
    Item,
    Separator,
}

/// Куда встать пункту: как перевод в Chrome — последним в группе перед
/// «Проверить», а без «Проверить» — в конец меню своей группой. Вставки по
/// порядку: номер позиции и что вставить.
#[cfg_attr(not(any(windows, target_os = "linux", test)), allow(dead_code))]
fn place(slots: &[Slot]) -> Vec<(usize, Insert)> {
    match slots.iter().position(|s| *s == Slot::Inspect) {
        Some(at) if at > 0 && slots[at - 1] == Slot::Separator => vec![(at - 1, Insert::Item)],
        Some(at) => vec![(at, Insert::Item), (at + 1, Insert::Separator)],
        None => match slots.last() {
            None | Some(Slot::Separator) => vec![(slots.len(), Insert::Item)],
            Some(_) => vec![
                (slots.len(), Insert::Separator),
                (slots.len() + 1, Insert::Item),
            ],
        },
    }
}

/// Соседние команды образуют один блок, сохраняя порядок пунктов движка.
#[cfg(any(windows, target_os = "linux", test))]
fn commands(slots: &[Slot], translate: Option<Item>, save: bool) -> Vec<(usize, Option<Item>)> {
    let choices = [translate, save.then_some(Item::SaveToProject)];
    let mut result = Vec::new();
    if choices.iter().all(Option::is_none) {
        return result;
    }
    let mut extra = 0;
    for (at, kind) in place(slots) {
        match kind {
            Insert::Separator => result.push((at + extra, None)),
            Insert::Item => {
                for (offset, action) in choices.into_iter().flatten().enumerate() {
                    result.push((at + offset, Some(action)));
                    extra = offset;
                }
            }
        }
    }
    result
}

/// WebView2: пункт — только в меню самой страницы, как у Chrome: не на ссылке,
/// картинке, видео, поле ввода и не на выделенном тексте.
#[cfg(windows)]
pub fn install(webview: &WebView, tab: TabId, private: bool, events: EventLoopProxy<UserEvent>) {
    use webview2_com::{
        ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler,
        Microsoft::Web::WebView2::Win32::*, take_pwstr,
    };
    use windows::Win32::System::Com::IStream;
    use windows_core::{BOOL, HSTRING, Interface, PWSTR};
    use wry::WebViewExtWindows;

    let (Ok(core), Ok(env)) = (
        webview.webview().cast::<ICoreWebView2_11>(),
        webview.environment().cast::<ICoreWebView2Environment9>(),
    ) else {
        return;
    };
    let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut uri = PWSTR::null();
        let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND::default();
        let (mut editable, mut link, mut selection) = (BOOL(0), BOOL(0), BOOL(0));
        // SAFETY: args — живой COM-объект события, указатели на локальные переменные.
        unsafe {
            let target = args.ContextMenuTarget()?;
            target.Kind(&mut kind)?;
            target.IsEditable(&mut editable)?;
            target.HasLinkUri(&mut link)?;
            target.HasSelection(&mut selection)?;
            target.PageUri(&mut uri)?;
        }
        let uri = take_pwstr(uri);
        let save = PROJECTS.get() && !private && crate::storage::tab_library::eligible(&uri);
        if kind != COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE
            || editable.as_bool()
            || link.as_bool()
            || selection.as_bool()
        {
            return Ok(());
        }
        // SAFETY: то же; меню движка живо, пока идёт событие.
        unsafe {
            let menu = args.MenuItems()?;
            let mut count = 0u32;
            menu.Count(&mut count)?;
            let mut slots = Vec::with_capacity(count as usize);
            for i in 0..count {
                let entry = menu.GetValueAtIndex(i)?;
                let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default();
                entry.Kind(&mut kind)?;
                let mut name = PWSTR::null();
                entry.Name(&mut name)?;
                let name = take_pwstr(name);
                slots.push(if kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR {
                    Slot::Separator
                } else if name == "inspectElement" {
                    Slot::Inspect
                } else {
                    Slot::Other
                });
            }
            for (at, insert) in commands(&slots, item(tab), save) {
                let entry = match insert {
                    None => env.CreateContextMenuItem(
                        &HSTRING::new(),
                        None::<&IStream>,
                        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
                    )?,
                    Some(item) => {
                        let entry = env.CreateContextMenuItem(
                            &HSTRING::from(item.label()),
                            None::<&IStream>,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                        )?;
                        let events = events.clone();
                        let chosen =
                            CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                                let _ = events.send_event(UserEvent::PageMenu(tab, item));
                                Ok(())
                            }));
                        let mut token = 0i64;
                        entry.add_CustomItemSelected(&chosen, &mut token)?;
                        entry
                    }
                };
                menu.InsertValueAtIndex(at as u32, &entry)?;
            }
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: ядро webview живёт столько же, сколько сам webview.
    if let Err(err) = unsafe { core.add_ContextMenuRequested(&handler, &mut token) } {
        eprintln!("меню страницы: {err}");
    }
}

/// WebKitGTK: то же — только меню самой страницы, без ссылок, картинок, видео,
/// полей ввода и выделения.
#[cfg(target_os = "linux")]
pub fn install(webview: &WebView, tab: TabId, private: bool, events: EventLoopProxy<UserEvent>) {
    use gtk::gio;
    use webkit2gtk::{
        ContextMenuAction, ContextMenuExt, ContextMenuItem, ContextMenuItemExt, HitTestResultExt,
        WebViewExt,
    };
    use wry::WebViewExtUnix;

    webview
        .webview()
        .connect_context_menu(move |view, menu, _, hit| {
            let save = PROJECTS.get()
                && !private
                && view
                    .uri()
                    .is_some_and(|url| crate::storage::tab_library::eligible(&url));
            if hit.context_is_link()
                || hit.context_is_image()
                || hit.context_is_media()
                || hit.context_is_editable()
                || hit.context_is_selection()
                || hit.context_is_scrollbar()
            {
                return false;
            }
            let slots: Vec<Slot> = menu
                .items()
                .iter()
                .map(|entry| {
                    if entry.is_separator() {
                        Slot::Separator
                    } else if entry.stock_action() == ContextMenuAction::InspectElement {
                        Slot::Inspect
                    } else {
                        Slot::Other
                    }
                })
                .collect();
            for (at, insert) in commands(&slots, item(tab), save) {
                let entry = match insert {
                    None => ContextMenuItem::new_separator(),
                    Some(item) => {
                        let action = gio::SimpleAction::new(
                            if item == Item::SaveToProject {
                                "silqo-page-save"
                            } else {
                                "silqo-page-menu"
                            },
                            None,
                        );
                        let events = events.clone();
                        action.connect_activate(move |_, _| {
                            let _ = events.send_event(UserEvent::PageMenu(tab, item));
                        });
                        ContextMenuItem::from_gaction(&action, item.label(), None)
                    }
                };
                menu.insert(&entry, i32::try_from(at).unwrap_or(-1));
            }
            false
        });
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn install(
    _webview: &WebView,
    _tab: TabId,
    _private: bool,
    _events: EventLoopProxy<UserEvent>,
) {
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_language_without_recreating_tabs() {
        use crate::ui::{Language, set_native_language};
        set(77, Some(Item::Translate));
        set_native_language(Language::En);
        assert_eq!(item(77).map(Item::label), Some("Translate page"));
        assert_eq!(Item::Original.label(), "Show original");
        set_native_language(Language::Ru);
        assert_eq!(item(77).map(Item::label), Some("Перевести страницу"));
        set(77, None);
    }

    const LINE: Slot = Slot::Separator;
    const INSPECT: Slot = Slot::Inspect;
    const OTHER: Slot = Slot::Other;

    #[test]
    fn item_goes_before_inspect_like_chrome() {
        // WebView2: «Назад, Вперёд, Обновить | Сохранить, Печать | Проверить».
        let menu = [OTHER, OTHER, OTHER, LINE, OTHER, OTHER, LINE, INSPECT];
        assert_eq!(place(&menu), vec![(6, Insert::Item)]);
        // Перед «Проверить» нет черты — своя черта после пункта.
        assert_eq!(
            place(&[OTHER, INSPECT]),
            vec![(1, Insert::Item), (2, Insert::Separator)]
        );
        assert_eq!(
            place(&[INSPECT]),
            vec![(0, Insert::Item), (1, Insert::Separator)]
        );
    }

    #[test]
    fn without_inspect_item_ends_the_menu() {
        assert_eq!(
            place(&[OTHER, OTHER, OTHER]),
            vec![(3, Insert::Separator), (4, Insert::Item)]
        );
        assert_eq!(place(&[OTHER, LINE]), vec![(2, Insert::Item)]);
        assert_eq!(place(&[]), vec![(0, Insert::Item)]);
    }

    #[test]
    fn save_and_translate_share_a_group_without_leaving_stray_separators() {
        let save = Some(Item::SaveToProject);
        let tr = Some(Item::Translate);
        assert!(commands(&[OTHER], None, false).is_empty());
        assert_eq!(commands(&[OTHER], None, true), vec![(1, None), (2, save)]);
        assert_eq!(
            commands(&[OTHER, INSPECT], tr, true),
            vec![(1, tr), (2, save), (3, None)]
        );
        assert_eq!(commands(&[OTHER, LINE, INSPECT], tr, false), vec![(1, tr)]);
    }

    #[test]
    fn state_per_tab() {
        set(1, Some(Item::Translate));
        set(2, Some(Item::Original));
        assert_eq!(item(1), Some(Item::Translate));
        assert_eq!(item(2), Some(Item::Original));
        set(1, None);
        assert_eq!(item(1), None);
        retain(|tab| tab != 2);
        assert_eq!(item(2), None);
    }
}
