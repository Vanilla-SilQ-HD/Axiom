//! Команды работают с проверенной вкладкой этого окна. При смене документа
//! запоздалый кадр или ответ страницы игнорируется, в том числе при перезагрузке.
mod photo;
pub(super) mod watch;

use super::App;
use crate::{
    events::UserEvent,
    ipc::{TabRef, ToUi, ToolAction},
    storage::{
        offline::{self, Article},
        tab_library::{Error, eligible},
    },
    system::dialog,
    tabs::{Tab, TabId, WinId, script, snapshot},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::time::{Duration, Instant};
type Result<T> = std::result::Result<T, Error>;

#[derive(Default)]
pub(super) struct State {
    reveals: Vec<Reveal>,
    thumb: Option<(TabId, Instant)>,
    photo_number: u32,
    upload: Option<photo::Upload>,
    pending: Option<(TabId, Instant)>,
    pub(super) article: Option<Article>,
    pub(super) article_project: Option<String>,
    pub(super) clip: Option<(TabId, String, String)>,
}
struct Reveal {
    id: TabId,
    url: String,
    quote: String,
    created: Instant,
}
#[derive(Debug)]
pub(crate) struct Event {
    pub win: WinId,
    id: TabId,
    url: String,
    start: Instant,
    answer: Answer,
}
#[derive(Debug)]
enum Answer {
    Text(String),
    Selection(String),
    Track(watch::Mode, String),
    Measure(String),
    Edit { bytes: Option<Vec<u8>>, full: bool },
    Image { bytes: Option<Vec<u8>>, thumb: bool },
}

fn web(tab: &Tab) -> bool {
    !tab.private && !tab.ai && eligible(&tab.url)
}

fn qr(url: &str) -> Result<Vec<String>> {
    use qrcodegen::{QrCode, QrCodeEcc};
    if !eligible(url) {
        return Err(Error::Empty);
    }
    if url.len() > 1550 {
        return Err(Error::Limit);
    }
    let code = QrCode::encode_text(url, QrCodeEcc::Medium).map_err(|_| Error::Limit)?;
    Ok((0..code.size())
        .map(|y| {
            (0..code.size())
                .map(|x| if code.get_module(x, y) { '1' } else { '0' })
                .collect()
        })
        .collect())
}

fn write_png(mut path: std::path::PathBuf, bytes: &[u8]) -> Result<()> {
    use std::{fs::OpenOptions, io::Write};
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Error::Empty);
    }
    if path.extension().is_none() {
        path.set_extension("png");
    }
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err(Error::SaveCopy);
    }
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| Error::SaveCopy)?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| Error::Storage)
}

fn status(error: Error) -> &'static str {
    match error {
        Error::Empty => "empty",
        Error::Changed => "changed",
        Error::SaveCopy => "exists",
        Error::Limit => "limit",
        _ => "storage",
    }
}

impl App {
    pub(super) fn page_navigated(&mut self, id: TabId) {
        self.monitor.cancel(id);
        let s = &mut self.win_mut().page_tools;
        if s.clip.as_ref().is_some_and(|(t, _, _)| *t == id) {
            s.clip = None;
        }
        if s.thumb.is_some_and(|(t, _)| t == id) {
            s.thumb = None;
        }
        if s.pending.is_some_and(|(t, _)| t == id) {
            s.pending = None;
            self.tool_result("changed");
        }
    }

    pub(super) fn capture_thumbnail(&mut self, id: TabId) {
        if self.win().private
            || self.win().overlay
            || !self.board.as_ref().is_some_and(|b| b.previews)
            || self
                .win()
                .page_tools
                .thumb
                .is_some_and(|(_, time)| time.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        let _ = self.take_photo(id, true, false);
    }
    fn take_photo(&mut self, id: TabId, thumb: bool, edit: bool) -> Result<()> {
        let t = self
            .tabs
            .get(id)
            .filter(|t| t.win == self.cur && web(t) && !t.loading)
            .ok_or(Error::Changed)?;
        let view = t.webview.as_ref().ok_or(Error::Empty)?;
        let events = self.events.clone();
        let start = Instant::now();
        let win = self.cur;
        let url = t.url.clone();
        if !snapshot::page(view, thumb, move |bytes| {
            let _ = events.send_event(UserEvent::PageTool(Event {
                win,
                id,
                url,
                start,
                answer: if edit {
                    Answer::Edit { bytes, full: false }
                } else {
                    Answer::Image { thumb, bytes }
                },
            }));
        }) {
            return Err(Error::Empty);
        }
        let s = &mut self.win_mut().page_tools;
        if thumb {
            s.thumb = Some((id, start));
        } else {
            s.pending = Some((id, start));
        }
        Ok(())
    }

    fn tool_result(&self, status: &'static str) {
        self.send(&ToUi::ToolResult { status });
    }

    pub(super) fn on_page_result(&mut self, event: Event) {
        let Event {
            win,
            id,
            url,
            start,
            answer,
        } = event;
        if win != self.cur || self.win().private {
            return;
        }
        if let Answer::Track(mode, text) = answer {
            if let Err(e) = self.checked_article(id, &url, start, mode, &text) {
                self.tool_result(status(e));
            }
            return;
        }
        let same = self
            .tabs
            .get(id)
            .is_some_and(|t| web(t) && t.win == win && t.url == url && !t.loading);
        if let Answer::Image { thumb: true, bytes } = answer {
            if self.win().page_tools.thumb != Some((id, start)) {
                return;
            }
            self.win_mut().page_tools.thumb = None;
            if same
                && self.board.as_ref().is_some_and(|b| b.previews)
                && let Some(bytes) = bytes.filter(|b| b.len() <= 3 << 20)
            {
                self.send(&ToUi::PreviewImage {
                    id,
                    url: &url,
                    jpeg: STANDARD.encode(bytes),
                });
            }
            return;
        }
        if self.win().page_tools.pending != Some((id, start)) {
            return;
        }
        self.win_mut().page_tools.pending = None;
        if !same || self.active() != Some(id) {
            return self.tool_result("changed");
        }
        let result = match answer {
            Answer::Measure(raw) => self.full_photo(id, url, &raw),
            Answer::Edit {
                bytes: Some(bytes),
                full,
            } => self.show_photo(&bytes, full),
            Answer::Selection(data) => {
                let text = serde_json::from_str::<String>(&data).unwrap_or_default();
                if text.trim().is_empty() {
                    return self.tool_result("selection");
                }
                if text.chars().count() > 8192 {
                    return self.tool_result("limit");
                }
                let title = self.active_tab().map_or("", |t| t.label());
                self.send(&ToUi::QuoteDraft {
                    text: &text,
                    title,
                    url: &url,
                });
                self.win_mut().page_tools.clip = Some((id, url, text));
                Ok(())
            }
            Answer::Text(data) => {
                let title = self.active_tab().map_or("", |t| &t.title);
                Article::from_page(title, &url, &data).map(|article| {
                    self.show_reader(article, false);
                })
            }
            Answer::Image {
                bytes: Some(bytes), ..
            } => self.save_screenshot(&bytes, false),
            _ => Err(Error::Empty),
        };
        if let Err(e) = result {
            self.tool_result(status(e));
        }
    }

    fn save_screenshot(&self, bytes: &[u8], editing: bool) -> Result<()> {
        let lang = self.settings.ui_language;
        let name = format!("Silqo-{}.png", crate::storage::now_secs());
        let Some(path) = dialog::pick(
            &self.win().window,
            dialog::Pick::Image(lang),
            if lang == crate::ui::Language::En {
                "Save screenshot as a new PNG file"
            } else {
                "Сохранить снимок в новый файл PNG"
            },
            crate::downloads::folder().as_deref(),
            Some(&name),
        ) else {
            if editing {
                self.tool_result("cancel");
            }
            return Ok(());
        };
        write_png(path, bytes)?;
        self.tool_result("image");
        Ok(())
    }

    pub(super) fn page_tool(&mut self, action: ToolAction) {
        if self.win().private {
            return;
        }
        if let Err(e) = self.do_tool(action) {
            self.tool_result(status(e));
        }
    }

    fn target_page(&self, r: &TabRef) -> Result<&Tab> {
        self.active_tab()
            .filter(|t| web(t) && t.win == self.cur && t.id == r.id && t.url == r.url)
            .ok_or(Error::Changed)
    }

    fn locate(&mut self, quote: Option<String>, material: Option<String>) -> Result<()> {
        if self.safe || self.win().private {
            return Err(Error::Changed);
        }
        let (url, text) = match (quote, material) {
            (Some(id), None) => crate::storage::study::Study::load(&self.paths)?
                .quotes
                .into_iter()
                .find(|q| q.id == id)
                .map(|q| (q.url, q.text)),
            (None, Some(id)) => self
                .board
                .as_ref()
                .and_then(|b| {
                    b.extras
                        .materials
                        .iter()
                        .find(|m| m.id == id && !m.quote.is_empty())
                })
                .map(|m| (m.source.url.clone(), m.quote.clone())),
            _ => None,
        }
        .filter(|(u, t)| eligible(u) && !t.trim().is_empty())
        .ok_or(Error::Changed)?;
        let prev = self.active();
        self.new_tab(Some(&url));
        let id = self
            .active()
            .filter(|i| Some(*i) != prev)
            .ok_or(Error::Changed)?;
        let list = &mut self.win_mut().page_tools.reveals;
        list.retain(|r| r.created.elapsed() < Duration::from_secs(60));
        if list.len() >= 8 {
            list.remove(0);
        }
        list.push(Reveal {
            id,
            url,
            quote: text,
            created: Instant::now(),
        });
        Ok(())
    }

    pub(super) fn reveal_fragment(&mut self, id: TabId) {
        let Some(win) = self.tabs.get(id).map(|tab| tab.win) else {
            return;
        };
        let Some(w) = self.wins.iter_mut().find(|w| w.id == win && !w.private) else {
            return;
        };
        let list = &mut w.page_tools.reveals;
        let Some(index) = list.iter().position(|r| r.id == id) else {
            return;
        };
        let r = list.swap_remove(index);
        if r.created.elapsed() >= Duration::from_secs(60) {
            return;
        }
        let Some(view) = self
            .tabs
            .get(id)
            .filter(|tab| web(tab) && tab.url == r.url)
            .and_then(|tab| tab.webview.as_ref())
        else {
            return;
        };
        if let (Ok(url), Ok(quote)) = (
            serde_json::to_string(&r.url),
            serde_json::to_string(&r.quote),
        ) {
            script::run(
                view,
                &format!("{}({url},{quote});", include_str!("../tabs/locate.js")),
            );
        }
    }

    fn do_tool(&mut self, action: ToolAction) -> Result<()> {
        match action {
            ToolAction::Reader { ref tab } | ToolAction::SelectQuote { ref tab } => {
                let quote = matches!(action, ToolAction::SelectQuote { .. });
                let t = self.target_page(tab)?;
                let view = t.webview.as_ref().ok_or(Error::Empty)?;
                let events = self.events.clone();
                let (win, id, url, start) = (self.cur, tab.id, tab.url.clone(), Instant::now());
                let js = if quote {
                    include_str!("../tabs/quote.js")
                } else {
                    include_str!("../tabs/reader.js")
                };
                if !script::ask(view, js, move |text| {
                    let _ = events.send_event(UserEvent::PageTool(Event {
                        win,
                        id,
                        url: url.clone(),
                        start,
                        answer: if quote {
                            Answer::Selection(text)
                        } else {
                            Answer::Text(text)
                        },
                    }));
                }) {
                    return Err(Error::Empty);
                }
                self.win_mut().page_tools.pending = Some((id, start));
            }
            ToolAction::Version { tab } => {
                self.target_page(&tab)?;
                self.check_article(tab.id, watch::Mode::Save)?;
            }
            ToolAction::Watch { tab, minutes } => {
                self.target_page(&tab)?;
                self.check_article(tab.id, watch::Mode::Start(minutes))?;
            }
            ToolAction::Watches {} => self.push_watches()?,
            ToolAction::EditWatch { change } => self.edit_watch(change)?,
            ToolAction::Compare { url, first, second } => {
                let (before, after) = offline::compare(&self.paths, &url, first, second)?;
                self.send(&ToUi::ArticlePair {
                    before: &before,
                    after: &after,
                });
            }
            ToolAction::Qr { tab } => {
                let t = self.target_page(&tab)?;
                self.send(&ToUi::QrCode {
                    url: &t.url,
                    rows: qr(&t.url)?,
                });
            }
            ToolAction::Capture { tab } => {
                self.target_page(&tab)?;
                self.take_photo(tab.id, false, false)?;
            }
            ToolAction::EditCapture { tab, full } => {
                self.target_page(&tab)?;
                if full {
                    self.measure_photo(tab.id)?;
                } else {
                    self.take_photo(tab.id, false, true)?;
                }
            }
            ToolAction::MaterialImage { id } => self.material_image(&id)?,
            ToolAction::Locate { quote, material } => self.locate(quote, material)?,
            ToolAction::ImageChunk {
                inbox,
                token,
                offset,
                data,
                done,
            } => {
                self.image_chunk(token, offset, &data, done, inbox)?;
            }
            ToolAction::List {} => self.send(&ToUi::OfflineList {
                items: offline::list(&self.paths)?,
            }),
            ToolAction::Save {} => {
                self.win()
                    .page_tools
                    .article
                    .as_ref()
                    .ok_or(Error::Changed)?
                    .save(&self.paths)?;
                self.invalidate_search();
                self.tool_result("saved");
            }
            ToolAction::Forget { saved, url } => {
                offline::forget(&self.paths, saved, &url)?;
                self.invalidate_search();
                self.send(&ToUi::OfflineList {
                    items: offline::list(&self.paths)?,
                });
            }
            ToolAction::Open { saved } => {
                let article = offline::open(&self.paths, saved)?;
                self.show_reader(article, true);
            }
            ToolAction::Dismiss {} => {
                let s = &mut self.win_mut().page_tools;
                s.upload = None;
                s.article = None;
                s.article_project = None;
                s.clip = None;
                s.pending = None;
            }
            other => return self.study_action(other),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_encodes_web_links_and_keeps_quiet_zone_outside_the_matrix() -> Result<()> {
        let rows = qr("https://silqo.test/reader?q=%23")?;
        assert!(rows.len() >= 21 && rows.iter().all(|s| s.len() == rows.len()));
        assert!(rows[0].starts_with("11111110") && rows[0].ends_with("01111111"));
        assert!(qr("file:///private").is_err());
        assert!(qr("https://u:pw@example.com/").is_err());
        assert!(qr(&format!("https://example.com/{}", "a".repeat(2200))).is_err());
        Ok(())
    }
    #[test]
    fn screenshot_never_overwrites_or_uses_foreign_extension() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("page");
        let sample = b"\x89PNG\r\n\x1a\nmock";
        write_png(path.clone(), sample)?;
        assert!(write_png(path.clone(), b"\x89PNG\r\n\x1a\nother").is_err());
        assert_eq!(std::fs::read(path.with_extension("png"))?, sample);
        assert!(write_png(path.with_extension("exe"), sample).is_err());
        Ok(())
    }
}
