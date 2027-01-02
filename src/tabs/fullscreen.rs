//! Полный экран: видео по кнопке сайта (Fullscreen API) и F11.
//!
//! Сам движок разворачивает элемент только на размер своего webview, а окно
//! остаётся прежним — видео просто заполняет область вкладки. Поэтому ловим
//! событие движка, а окно и раскладку меняет `App` (app.rs): окно без рамки на
//! весь монитор, webview страницы на всё окно, остальные webview спрятаны.
//!
//! WebView2: `ContainsFullScreenElementChanged`; Esc из полного экрана выводит сам
//! движок. Сайту он разрешает полный экран только при включённом `msWebOOUI`
//! (см. `webview::browser_args`). WebKitGTK: сигналы `enter-fullscreen` /
//! `leave-fullscreen`, окно он разворачивает сам, мы дополнительно растягиваем webview.

use tao::event_loop::EventLoopProxy;
use wry::WebView;

use super::TabId;
use crate::{events::UserEvent, ui::hotkeys::Hotkey};

/// Чья страница развернула элемент на весь экран.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Tab(TabId),
    /// Панель ИИ.
    Ai,
}

/// Что сейчас на весь экран.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// Страница развернула элемент (видео) сама.
    pub page: Option<Owner>,
    /// F11: страница на весь экран без интерфейса браузера.
    pub browser: bool,
}

impl State {
    pub fn is_on(self) -> bool {
        self.page.is_some() || self.browser
    }

    /// Выйти ли из полного экрана перед этим сочетанием клавиш.
    ///
    /// Видео сворачивается от любого сочетания (как в Chrome: Ctrl+T, Ctrl+Tab),
    /// кроме звука и масштаба. В режиме F11 вкладки переключаются как обычно, а выходим,
    /// только когда нужен сам интерфейс: адресная строка, панели, новая вкладка.
    pub fn leaves_on(self, hotkey: Hotkey) -> bool {
        match hotkey {
            _ if hotkey.keeps_fullscreen() => false,
            _ if self.page.is_some() => true,
            _ => self.browser && (hotkey.is_ui() || hotkey == Hotkey::NewTab),
        }
    }

    /// Esc выводит из режима F11. Из полного экрана самой страницы выводит движок:
    /// он знает, не перехватила ли страница Esc (игры, удалённый рабочий стол).
    pub fn leaves_on_escape(self) -> bool {
        self.browser && self.page.is_none()
    }
}

/// Скрипт выхода из полного экрана: наш выход (переключили вкладку, F11)
/// должен свернуть и сам элемент, иначе страница считала бы, что всё ещё на весь экран.
const EXIT: &str = "(()=>{const d=document;\
if(d.fullscreenElement)d.exitFullscreen().catch(()=>{});\
else if(d.webkitFullscreenElement)d.webkitExitFullscreen()})()";

pub fn exit_page(webview: &WebView) {
    super::script::run(webview, EXIT);
}

/// После разворота Windows может ещё раз изменить размер того же окна.
/// Растянуть один WebView недостаточно: за правым и нижним краями окна
/// останется рабочий стол. Сохраняем исходную позицию для выхода из F11.
#[cfg(windows)]
pub fn fit_monitor(window: &tao::window::Window) {
    use tao::{platform::windows::WindowExtWindows, window::Fullscreen};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos},
    };

    let (Some(Fullscreen::Borderless(_)), Some(monitor), Ok(origin)) = (
        window.fullscreen(),
        window.current_monitor(),
        window.outer_position(),
    ) else {
        return;
    };
    let position = monitor.position();
    let size = monitor.size();
    if size.width == 0 || size.height == 0 || (origin == position && window.outer_size() == size) {
        return;
    }
    // SAFETY: HWND жив до выхода из обработчика, координаты текущего
    // монитора уже физические. Фокус и порядок окон не меняем.
    if let Err(err) = unsafe {
        SetWindowPos(
            HWND(window.hwnd() as _),
            None,
            position.x,
            position.y,
            size.width as i32,
            size.height as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    } {
        eprintln!("полноэкранное окно не заняло весь монитор: {err}");
    }
}

/// Сообщает в главный цикл, когда страница входит в полный экран и выходит из него.
#[cfg(windows)]
pub fn install(webview: &WebView, owner: Owner, events: EventLoopProxy<UserEvent>) {
    use webview2_com::ContainsFullScreenElementChangedEventHandler;
    use windows_core::BOOL;
    use wry::WebViewExtWindows;

    let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |core, _| {
        let Some(core) = core else { return Ok(()) };
        let mut on = BOOL::default();
        // SAFETY: core — живое ядро webview, указатель на локальную переменную.
        unsafe { core.ContainsFullScreenElement(&mut on)? };
        let _ = events.send_event(UserEvent::Fullscreen {
            owner,
            on: on.as_bool(),
        });
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: ядро webview живёт столько же, сколько сам webview.
    let result = unsafe {
        webview
            .webview()
            .add_ContainsFullScreenElementChanged(&handler, &mut token)
    };
    if let Err(err) = result {
        eprintln!("полный экран для страниц недоступен: {err}");
    }
}

// В пакете Jammy 2.50.4 разворачивание даже пустого документа завершает
// процесс в WebFullScreenManagerProxy. Учитываем и версию ОС, и движка.
#[cfg(target_os = "linux")]
fn affected(version: (u32, u32, u32), release: &str) -> bool {
    version == (2, 50, 4)
        && release.lines().any(|line| {
            matches!(
                line.trim(),
                "UBUNTU_CODENAME=jammy" | "VERSION_CODENAME=jammy"
            )
        })
}

#[cfg(target_os = "linux")]
pub fn inline_video() -> bool {
    static ACTIVE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        // SAFETY: функции чтения версии WebKitGTK без аргументов и побочных эффектов.
        let version = unsafe {
            (
                webkit2gtk::ffi::webkit_get_major_version(),
                webkit2gtk::ffi::webkit_get_minor_version(),
                webkit2gtk::ffi::webkit_get_micro_version(),
            )
        };
        affected(
            version,
            &std::fs::read_to_string("/etc/os-release").unwrap_or_default(),
        )
    });
    *ACTIVE
}

#[cfg(target_os = "linux")]
pub fn video_browser_mode(webview: &WebView, on: bool) {
    if inline_video() {
        let cmd = if on {
            "window.__silqoInlineVideo?.(true)"
        } else {
            "window.__silqoInlineVideo?.(false)"
        };
        super::script::run(webview, cmd);
    }
}

/// WebKitGTK сообщает о разворачивании страниц сигналами GTK.
#[cfg(target_os = "linux")]
pub fn install(webview: &WebView, owner: Owner, events: EventLoopProxy<UserEvent>) {
    use gtk::glib::prelude::*;
    use wry::WebViewExtUnix;

    let view = webview.webview();
    if inline_video() {
        use webkit2gtk::{SettingsExt, WebViewExt};
        if let Some(settings) = view.settings() {
            settings.set_enable_fullscreen(false);
        }
        return;
    }
    for (signal, on) in [("enter-fullscreen", true), ("leave-fullscreen", false)] {
        let events = events.clone();
        view.connect_local(signal, false, move |_| {
            let _ = events.send_event(UserEvent::Fullscreen { owner, on });
            // false: дальше сработает обработчик WebKitGTK — он сам разворачивает окно.
            Some(false.to_value())
        });
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn install(_webview: &WebView, _owner: Owner, _events: EventLoopProxy<UserEvent>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn video_fallback_is_limited_to_the_affected_engine() {
        assert!(affected((2, 50, 4), "ID=ubuntu\nVERSION_CODENAME=jammy\n"));
        assert!(!affected((2, 50, 4), "VERSION_CODENAME=noble"));
        assert!(!affected((2, 52, 1), "UBUNTU_CODENAME=jammy"));
    }

    #[test]
    fn video_leaves_on_any_hotkey() {
        let video = State {
            page: Some(Owner::Tab(1)),
            browser: false,
        };
        assert!(video.leaves_on(Hotkey::NextTab));
        assert!(video.leaves_on(Hotkey::NewTab));
        assert!(video.leaves_on(Hotkey::FocusOmnibox));
        // F11 и Esc обрабатываются отдельно.
        assert!(!video.leaves_on(Hotkey::Fullscreen));
        assert!(!video.leaves_on(Hotkey::Escape));
        assert!(!video.leaves_on_escape());
        // Звук и масштаб меняют, не выходя из просмотра.
        assert!(!video.leaves_on(Hotkey::Mute));
        assert!(!video.leaves_on(Hotkey::ZoomOut));
    }

    #[test]
    fn f11_keeps_tab_switching() {
        let f11 = State {
            page: None,
            browser: true,
        };
        assert!(!f11.leaves_on(Hotkey::NextTab));
        assert!(!f11.leaves_on(Hotkey::Reload));
        assert!(f11.leaves_on(Hotkey::NewTab));
        assert!(f11.leaves_on(Hotkey::Settings));
        assert!(f11.leaves_on_escape());
        let off = State::default();
        assert!(!off.is_on());
        assert!(!off.leaves_on(Hotkey::NewTab));
        assert!(!off.leaves_on_escape());
    }
}
