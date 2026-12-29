//! Значок, выбранный самим WebView2 по разметке страницы. Интерфейс получает
//! только номер картинки и забирает PNG по своему внутреннему протоколу.

use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use tao::event_loop::EventLoopProxy;
use webview2_com::{
    FaviconChangedEventHandler, GetFaviconCompletedHandler,
    Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, ICoreWebView2_15},
};
use windows::Win32::System::Com::IStream;
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

use super::{Tab, TabId};
use crate::events::UserEvent;

const MAX_BYTES: u64 = 256 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);
static ICONS: Mutex<BTreeMap<u64, Vec<u8>>> = Mutex::new(BTreeMap::new());

#[derive(Debug)]
pub enum Event {
    Changed,
    Ready(u64, Option<Vec<u8>>),
}

#[derive(Default)]
pub struct Favicon {
    current: Option<u64>,
    pending: Option<u64>,
}

impl Favicon {
    // Ноль — ждём ответ WebView2, а отсутствие поля разрешает запасной /favicon.ico.
    pub fn for_ui(&self, loading: bool) -> Option<u64> {
        self.current
            .or_else(|| (loading || self.pending.is_some()).then_some(0))
    }

    fn begin(&mut self) -> u64 {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        self.pending = Some(seq);
        seq
    }

    fn finish(&mut self, seq: u64, png: Option<Vec<u8>>) -> bool {
        // Пока WebView2 готовил картинку, мог начаться другой переход или запрос.
        if self.pending != Some(seq) {
            return false;
        }
        self.pending = None;
        let Ok(mut icons) = ICONS.lock() else {
            return false;
        };
        if let Some(key) = self.current
            && icons.get(&key) == png.as_ref()
        {
            return false;
        }
        if let Some(key) = self.current.take() {
            icons.remove(&key);
        }
        if let Some(bytes) = png {
            icons.insert(seq, bytes);
            self.current = Some(seq);
        }
        true
    }

    pub fn clear(&mut self) {
        self.pending = None;
        if let Some(key) = self.current.take()
            && let Ok(mut icons) = ICONS.lock()
        {
            icons.remove(&key);
        }
    }
}

impl Drop for Favicon {
    fn drop(&mut self) {
        self.clear();
    }
}

pub fn serve(path: &str) -> Option<Vec<u8>> {
    let key = path
        .strip_prefix("/tab-icon/")?
        .strip_suffix(".png")?
        .parse::<u64>()
        .ok()?;
    ICONS.lock().ok()?.get(&key).cloned()
}

fn read_png(stream: &IStream) -> Option<Vec<u8>> {
    super::webview::read_stream(stream, MAX_BYTES)
        .filter(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
}

pub fn watch(webview: &WebView, id: TabId, events: EventLoopProxy<UserEvent>) {
    let Ok(core) = webview.webview().cast::<ICoreWebView2_15>() else {
        return;
    };
    let handler = FaviconChangedEventHandler::create(Box::new(move |_, _| {
        let _ = events.send_event(UserEvent::TabFavicon(id, Event::Changed));
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: живое ядро на потоке интерфейса, обработчик хранит сам WebView2.
    let _ = unsafe { core.add_FaviconChanged(&handler, &mut token) };
}

pub fn handle(tab: &mut Tab, event: Event, events: &EventLoopProxy<UserEvent>) -> bool {
    match event {
        Event::Changed => {
            request(tab, events);
            false
        }
        Event::Ready(seq, png) => tab.favicon.finish(seq, png),
    }
}

/// При том же адресе значка WebView2 может не прислать событие о смене,
/// поэтому запрашиваем его и по окончании загрузки.
pub fn request(tab: &mut Tab, events: &EventLoopProxy<UserEvent>) {
    if tab.private
        || tab.loading
        || !(tab.url.starts_with("http://") || tab.url.starts_with("https://"))
    {
        return;
    }
    let Some(webview) = &tab.webview else { return };
    let Ok(core) = webview.webview().cast::<ICoreWebView2_15>() else {
        return;
    };
    let id = tab.id;
    let seq = tab.favicon.begin();
    let events = events.clone();
    let handler = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
        let png = stream
            .filter(|_| result.is_ok())
            .as_ref()
            .and_then(read_png);
        let _ = events.send_event(UserEvent::TabFavicon(id, Event::Ready(seq, png)));
        Ok(())
    }));
    // SAFETY: ядро живой вкладки, вызов на потоке интерфейса.
    if unsafe { core.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler) }.is_err() {
        tab.favicon.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::HGLOBAL, System::Com::StructuredStorage::CreateStreamOnHGlobal,
    };

    const PNG: &[u8] = include_bytes!("../../assets/linux/axiom-16.png");

    #[test]
    fn reads_only_bounded_png_streams() -> windows_core::Result<()> {
        // SAFETY: поток владеет своей памятью, указатель и длина — одного среза.
        unsafe {
            let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            assert!(read_png(&stream).is_none());
            stream
                .Write(PNG.as_ptr().cast(), PNG.len() as u32, None)
                .ok()?;
            assert_eq!(read_png(&stream).as_deref(), Some(PNG));
            stream.SetSize(MAX_BYTES + 1)?;
            assert!(read_png(&stream).is_none());
            stream.SetSize(4)?;
            assert!(read_png(&stream).is_none());
        }
        Ok(())
    }

    #[test]
    fn ignores_late_results_after_navigation_or_icon_change() {
        let mut icon = Favicon::default();
        let old_page = icon.begin();
        icon.clear();
        assert!(!icon.finish(old_page, Some(PNG.to_vec())));
        let first = icon.begin();
        let last = icon.begin();
        assert!(icon.finish(last, Some(PNG.to_vec())));
        assert!(!icon.finish(first, None));
        let same = icon.begin();
        assert!(!icon.finish(same, Some(PNG.to_vec())));
        assert_eq!(icon.for_ui(false), Some(last));
        let empty = icon.begin();
        assert!(icon.finish(empty, None));
        assert_eq!(icon.for_ui(false), None);
        assert!(serve(&format!("/tab-icon/{last}.png")).is_none());
    }

    #[test]
    fn waits_for_webview_before_using_fallback() {
        let mut icon = Favicon::default();
        assert_eq!(icon.for_ui(true), Some(0));
        let seq = icon.begin();
        assert_eq!(icon.for_ui(false), Some(0));
        assert!(icon.finish(seq, None));
        assert_eq!(icon.for_ui(false), None);
    }

    #[test]
    fn ui_can_only_fetch_the_current_icon_of_a_live_tab() -> anyhow::Result<()> {
        use crate::ui;
        use wry::http::{Request, StatusCode};
        let mut icon = Favicon::default();
        let seq = icon.begin();
        assert!(icon.finish(seq, Some(PNG.to_vec())));
        let req = Request::builder()
            .uri(format!("{}tab-icon/{seq}.png", ui::ORIGIN))
            .body(Vec::new())?;
        let response = ui::serve(&req);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["Content-Type"], "image/png");
        assert_eq!(response.headers()["Cache-Control"], "no-store");
        assert_eq!(response.body().as_ref(), PNG);
        assert!(serve(&format!("/tab-icon/{seq}.svg")).is_none());
        drop(icon);
        assert_eq!(ui::serve(&req).status(), StatusCode::NOT_FOUND);
        Ok(())
    }
}
