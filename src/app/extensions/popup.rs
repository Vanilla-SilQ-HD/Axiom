use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event_loop::EventLoopProxy,
    window::Window,
};
use url::Url;
use webview2_com::{FocusChangedEventHandler, WindowCloseRequestedEventHandler};
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use crate::{
    events::UserEvent,
    ipc,
    tabs::{
        local_net, popups,
        webview::{self, Look},
    },
};

use super::{Event, history::Target};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Request {
    pub(super) anchor: ipc::Rect,
    pub(super) token: u64,
}

#[derive(Debug)]
pub(crate) enum Change {
    Resize(f64, f64),
    Close,
    /// Открыть ссылку в том же окне Axiom, пока в нём ещё это окошко расширения.
    Open {
        url: Url,
        active: bool,
    },
    /// Окно потеряло фокус — щелчок мимо него, в том числе по его же значку на панели.
    Blur,
    /// Системный диалог окна закрылся: клавиатура — снова окну.
    DialogClosed,
}

/// Через сколько после потери фокуса решать, закрывать ли окно.
const BLUR_SETTLE: Duration = Duration::from_millis(80);

/// Окно расширения открыло системный диалог (выбор файла, «Сохранить как»):
/// фокус ушёл в него, но щелчка мимо окна не было, и закрывать его нельзя —
/// иначе диалог пропадает вместе с ним, и выбранный файл расширение не получит.
/// WebView2 показывает такие диалоги модальными к главному окну: оно выключено,
/// а у диалога на переднем плане оно владелец.
pub(crate) fn dialog_open(main: isize) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindowEnabled(hwnd: isize) -> i32;
        fn GetForegroundWindow() -> isize;
        fn GetWindow(hwnd: isize, cmd: u32) -> isize;
    }
    const GW_OWNER: u32 = 4;
    // SAFETY: только чтение состояния окон; main — живое окно tao.
    unsafe {
        if IsWindowEnabled(main) == 0 {
            return true;
        }
        let front = GetForegroundWindow();
        front != 0 && front != main && GetWindow(front, GW_OWNER) == main
    }
}

pub(crate) struct Popup {
    pub(super) id: String,
    pub(super) request: Request,
    webview: WebView,
    ready_at: Rc<Cell<Option<Instant>>>,
}

// Popup documents normally size their body for an extension action, not an entire tab.
// Measure their content in CSS pixels and keep the result within our native bounds.
// Ширину, как Chrome, задаёт только содержимое в потоке: слои с `position: absolute/fixed`
// (свечение, снег, всплывающие подсказки) окно не расширяют. Их `scrollWidth` считает и то,
// что они сами обрезают (`overflow: hidden`), и окно вырастало вдвое шире своего `body`.
const SIZING: &str = r#"
addEventListener('keydown', (event) => {
  if (event.key === 'Escape') window.ipc.postMessage('close');
}, true);
addEventListener('DOMContentLoaded', () => {
  let timer = 0;
  let previous = '';
  const update = () => {
    timer = 0;
    const body = document.body;
    if (!body) return;
    const box = body.getBoundingClientRect();
    let left = Math.min(0, box.left);
    let right = box.right;
    let bottom = 0;
    let inFlow = false;
    for (const child of body.children) {
      const bounds = child.getBoundingClientRect();
      if (bounds.width && bounds.height) bottom = Math.max(bottom, bounds.bottom);
    }
    // Вторая колонка бывает внутри нескольких обёрток с overflow: hidden.
    // Измеряем сами колонки, пропуская декоративные слои вместе с их потомками.
    const flow = document.createTreeWalker(body, NodeFilter.SHOW_ELEMENT, (el) => {
      const { position, display } = getComputedStyle(el);
      return position === 'absolute' || position === 'fixed' || display === 'none'
        ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT;
    });
    for (let el = flow.nextNode(); el && right - left < 800; el = flow.nextNode()) {
      const bounds = el.getBoundingClientRect();
      if (!bounds.width || !bounds.height) continue;
      inFlow = true;
      left = Math.min(left, bounds.left);
      right = Math.max(right, bounds.right);
      if (!el.firstElementChild && getComputedStyle(el).overflowX === 'visible') {
        right = Math.max(right, bounds.left + el.scrollWidth);
      }
    }
    // Текст прямо в body без обёрток мерить больше нечем; в остальных случаях
    // body.scrollWidth добавил бы те же выступающие слои.
    if (!inFlow) right = Math.max(right, body.scrollWidth + box.left);
    const content = Math.ceil(right - left + Math.max(0, box.left));
    const scrollbar = Math.max(0, window.innerWidth - document.documentElement.clientWidth);
    const width = content === window.innerWidth ? content : content + scrollbar;
    // scrollHeight не включает рамку body: без неё окно ниже на её толщину и
    // появляются полосы прокрутки (у Dark Reader рамка 2 px).
    const style = getComputedStyle(body);
    const frame = (parseFloat(style.borderTopWidth) || 0) + (parseFloat(style.borderBottomWidth) || 0);
    const height = Math.ceil(Math.max(bottom, box.top + body.scrollHeight + frame) + Math.max(0, box.top));
    const message = JSON.stringify([width, height]);
    if (previous !== message) {
      previous = message;
      window.ipc.postMessage(message);
    }
  };
  const schedule = () => { if (!timer) timer = setTimeout(update, 75); };
  const observer = new ResizeObserver(schedule);
  observer.observe(document.body);
  new MutationObserver(schedule).observe(document.body, {subtree: true, childList: true, attributes: true});
  addEventListener('load', schedule);
  document.fonts?.ready.then(schedule);
  schedule();
});
"#;

impl Popup {
    /// `page` — адрес вкладки, над которой открывается окно.
    pub(super) fn build(
        window: &Window,
        context: &mut WebContext,
        events: &EventLoopProxy<UserEvent>,
        look: Look,
        request: Request,
        url: &str,
        page: &str,
    ) -> Result<Self> {
        let origin = Url::parse(url)?;
        let id = origin
            .host_str()
            .context("У расширения нет идентификатора")?
            .to_owned();
        let token = request.token;
        let nav_id = id.clone();
        let link_id = id.clone();
        let ipc_id = id.clone();
        let nav_events = events.clone();
        let link_events = events.clone();
        let ipc_events = events.clone();
        let builder = WebViewBuilder::new_with_web_context(context)
            .with_browser_extensions_enabled(true)
            .with_bounds(bounds(window, request.anchor, 380.0, 360.0))
            .with_visible(true)
            .with_focused(false)
            .with_hotkeys_zoom(false)
            .with_initialization_script(SIZING)
            .with_initialization_script_for_main_only(include_str!("popup_links.js"), true)
            // Окно видит открытую вкладку, а не само себя, и подсказывает её фону расширения.
            .with_initialization_script(super::background::current_tab_script(Some(page)))
            // `chrome.history` — история Axiom (см. `history`).
            .with_initialization_script_for_main_only(super::history::SHIM, true)
            .with_navigation_handler(move |url| {
                if same_extension(&url, &nav_id) {
                    return true;
                }
                if let Some(change) = link(&url, &nav_id, true) {
                    let _ =
                        nav_events.send_event(UserEvent::Extensions(Event::Popup(token, change)));
                }
                false
            })
            .with_new_window_req_handler(move |url, _| {
                let (clicked, frame) = popups::request(&url);
                if let Some(change) = new_window(&url, &link_id, clicked, frame.as_deref()) {
                    let _ =
                        link_events.send_event(UserEvent::Extensions(Event::Popup(token, change)));
                }
                NewWindowResponse::Deny
            })
            .with_ipc_handler(move |request| {
                let source = request.uri().to_string();
                if let Some(event) = message(&source, request.body(), &ipc_id, token) {
                    let _ = ipc_events.send_event(UserEvent::Extensions(event));
                }
            });
        let webview = webview::build_child(webview::styled(builder, look), window)?;
        // Свой размер окошко меряет в CSS-пикселях, а ставится в пикселях окна (#166).
        webview::pin_scale(&webview, window.scale_factor());
        local_net::install(&webview);
        popups::install(&webview);

        let ready_at = Rc::new(Cell::new(None::<Instant>));
        let focus_ready = Rc::clone(&ready_at);
        let focus_events = events.clone();
        let lost = FocusChangedEventHandler::create(Box::new(move |_, _| {
            // Moving focus to a newly shown WebView2 can emit LostFocus during startup.
            if focus_ready
                .get()
                .is_some_and(|ready| ready.elapsed() >= Duration::from_millis(200))
            {
                // Чуть позже: к тому времени системный диалог выбора файла, из-за
                // которого окно могло потерять фокус, уже на экране (см. `dialog_open`).
                let events = focus_events.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(BLUR_SETTLE);
                    let _ =
                        events.send_event(UserEvent::Extensions(Event::Popup(token, Change::Blur)));
                });
            }
            Ok(())
        }));
        // `window.close()` в окне расширения (так закрываются многие окна после действия):
        // wry уничтожает своё окно-контейнер, а мы забываем окно и отжимаем значок.
        let close_events = events.clone();
        let closed = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            let _ =
                close_events.send_event(UserEvent::Extensions(Event::Popup(token, Change::Close)));
            Ok(())
        }));
        let mut handler_token = 0;
        // SAFETY: this controller belongs to this webview on the UI thread.
        unsafe {
            webview
                .controller()
                .add_LostFocus(&lost, &mut handler_token)?;
            webview
                .webview()
                .add_WindowCloseRequested(&closed, &mut handler_token)?;
        };
        webview.load_url(url)?;
        webview::raise(&webview);
        Ok(Self {
            id,
            request,
            webview,
            ready_at,
        })
    }

    pub(super) fn webview(&self) -> &WebView {
        &self.webview
    }

    pub(super) fn focus(&self) {
        if !webview::test_mode() {
            let _ = self.webview.focus();
        }
    }

    pub(super) fn resize(&self, window: &Window, width: f64, height: f64) {
        webview::set_bounds(
            &self.webview,
            bounds(window, self.request.anchor, width, height),
        );
        webview::raise(&self.webview);
        if self.ready_at.get().is_none() {
            self.ready_at.set(Some(Instant::now()));
            if !webview::test_mode() {
                let _ = self.webview.focus();
            }
        }
    }
}

fn same_extension(raw: &str, id: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "chrome-extension"
            && url.host_str() == Some(id)
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn link(raw: &str, id: &str, active: bool) -> Option<Change> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") && !same_extension(raw, id) {
        return None;
    }
    Some(Change::Open { url, active })
}

fn new_window(raw: &str, id: &str, clicked: bool, frame: Option<&str>) -> Option<Change> {
    if !clicked || (same_extension(raw, id) && frame.is_some_and(|url| !same_extension(url, id))) {
        return None;
    }
    link(raw, id, true)
}

fn message(source: &str, body: &str, id: &str, token: u64) -> Option<Event> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct OpenTab {
        #[serde(rename = "silqoOpenTab")]
        url: String,
        active: bool,
    }

    if body.len() > 64 * 1024 || !same_extension(source, id) {
        return None;
    }
    if let Some(call) = super::history::parse(source, body, Target::Popup(token)) {
        return Some(Event::History(call));
    }
    if body == "close" {
        return Some(Event::Popup(token, Change::Close));
    }
    if body.len() <= 80
        && let Ok([w, h]) = serde_json::from_str::<[f64; 2]>(body)
        && w.is_finite()
        && h.is_finite()
    {
        return Some(Event::Popup(token, Change::Resize(w, h)));
    }
    if !body.starts_with('{') {
        return None;
    }
    let open: OpenTab = serde_json::from_str(body).ok()?;
    Some(Event::Popup(token, link(&open.url, id, open.active)?))
}

fn bounds(window: &Window, anchor: ipc::Rect, width: f64, height: f64) -> Rect {
    let area = window.inner_size().to_logical::<f64>(window.scale_factor());
    let top = anchor.y + anchor.h + 6.0;
    let below = (area.height - top - 8.0).max(1.0);
    let above = (anchor.y - 14.0).max(1.0);
    let open_up = below < height && above > below;
    let available_height = if open_up { above } else { below };
    let width = width.clamp(220.0, 800.0).min((area.width - 16.0).max(1.0));
    let height = height.clamp(96.0, 700.0).min(available_height);
    let left = (anchor.x + anchor.w - width).clamp(8.0, (area.width - width - 8.0).max(8.0));
    let y = if open_up {
        (anchor.y - height - 6.0).max(8.0)
    } else {
        top
    };
    Rect {
        position: LogicalPosition::new(left, y).into(),
        size: LogicalSize::new(width, height).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "abcdefghijklmnopabcdefghijklmnop";
    const SOURCE: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/action/popup.html";
    const OPTIONS: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html#all";
    const FOREIGN: &str = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/options.html";
    const SITE: &str = "https://example.test/account?mode=all";

    fn open(url: &str, active: bool) -> String {
        serde_json::json!({"silqoOpenTab": url, "active": active}).to_string()
    }

    #[test]
    fn extension_can_open_its_options_or_a_site_in_the_originating_window() {
        for (target, active) in [
            (OPTIONS, true),
            (SITE, true),
            ("http://example.test/", false),
        ] {
            assert!(matches!(
                message(SOURCE, &open(target, active), ID, 17),
                Some(Event::Popup(17, Change::Open {url, active: shown}))
                    if url.as_str() == target && shown == active
            ));
        }
    }

    #[test]
    fn rejects_other_extensions_web_pages_and_unsafe_targets() {
        for source in [
            SITE,
            FOREIGN,
            "chrome-extension://user@abcdefghijklmnopabcdefghijklmnop/x",
        ] {
            assert!(message(source, &open(SITE, true), ID, 1).is_none());
            assert!(message(source, "close", ID, 1).is_none());
        }
        for target in [
            FOREIGN,
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop:99/x",
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop.example.test/x",
            "file:///C:/test.pdf",
            "javascript:void(0)",
            "data:text/html,test",
            "ms-settings:",
            "silqo://settings",
            "blob:https://example.test/1",
            "relative/path",
        ] {
            assert!(message(SOURCE, &open(target, true), ID, 1).is_none());
            assert!(new_window(target, ID, true, Some(SOURCE)).is_none());
        }
        assert!(
            message(
                SOURCE,
                &open(&format!("{SITE}{}", "x".repeat(65536)), true),
                ID,
                1
            )
            .is_none()
        );
        assert!(
            message(
                SOURCE,
                r#"{"silqoOpenTab":"https://example.test","active":"false"}"#,
                ID,
                1
            )
            .is_none()
        );
    }

    #[test]
    fn window_open_requires_a_click_and_keeps_extension_pages_private() {
        assert!(new_window(SITE, ID, false, Some(SOURCE)).is_none());
        assert!(new_window(OPTIONS, ID, true, Some(SITE)).is_none());
        assert!(new_window(OPTIONS, ID, true, Some(FOREIGN)).is_none());
        for target in [SITE, OPTIONS] {
            assert!(matches!(
                new_window(target, ID, true, Some(SOURCE)),
                Some(Change::Open { url, active: true }) if url.as_str() == target
            ));
        }
    }

    #[test]
    fn still_handles_resize_and_close_for_the_same_popup() {
        assert!(matches!(
            message(SOURCE, "[620,300]", ID, 7),
            Some(Event::Popup(7, Change::Resize(620.0, 300.0)))
        ));
        assert!(matches!(
            message(SOURCE, "close", ID, 7),
            Some(Event::Popup(7, Change::Close))
        ));
        assert!(message(SOURCE, "[null, 999]", ID, 7).is_none());
    }
}
