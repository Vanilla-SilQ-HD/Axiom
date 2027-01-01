//! Редактор получает один PNG текущего окна. Обратно принимает только его
//! обработанную копию небольшими порциями. До диалога сохранения файлов нет.
use super::{Answer, App, Event, Result};
use crate::{
    events::UserEvent,
    ipc::ToUi,
    storage::{projects::Link, tab_library::Error},
    tabs::{TabId, script, snapshot},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::time::Instant;

const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 24_000_000;
const MAX_PNG: usize = 24 << 20;
const MEASURE: &str = r"(() => {
    if(innerWidth<2 || innerHeight<2 || document.hidden)return null;
    const root=document.documentElement;
    const body=document.body;
    return [Math.max(innerWidth, root.scrollWidth, body?.scrollWidth||0),
        Math.max(innerHeight, root.scrollHeight, body?.scrollHeight||0), window.devicePixelRatio || 1];
})()";

fn fits(w: u32, h: u32) -> bool {
    (1..=MAX_SIDE).contains(&w)
        && (1..=MAX_SIDE).contains(&h)
        && u64::from(w) * u64::from(h) <= MAX_PIXELS
}

fn size(raw: &str) -> Result<(u32, u32)> {
    let (w, h, dpr): (u32, u32, f64) = serde_json::from_str(raw).map_err(|_| Error::Empty)?;
    if !dpr.is_finite()
        || !(0.1..=16.).contains(&dpr)
        || !fits(w, h)
        || !fits(
            (f64::from(w) * dpr).ceil() as u32,
            (f64::from(h) * dpr).ceil() as u32,
        )
    {
        return Err(Error::Limit);
    }
    Ok((w, h))
}

fn png_size(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() > MAX_PNG {
        return Err(Error::Limit);
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || !bytes.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82")
        || bytes.len() < 57
    {
        return Err(Error::Empty);
    }
    let int = |at| {
        bytes
            .get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_be_bytes)
            .ok_or(Error::Empty)
    };
    let (w, h) = (int(16)?, int(20)?);
    if !fits(w, h) {
        return Err(Error::Limit);
    }
    // Размеры блоков считаются от начала. Никаких дописанных данных после IEND.
    let mut at = 8;
    let mut data = false;
    while let Some(header) = bytes.get(at..at + 8) {
        let n = int(at)? as usize;
        if n > MAX_PNG || at + 12 + n > bytes.len() {
            return Err(Error::Empty);
        }
        let kind = &header[4..];
        if kind == b"IHDR" && at != 8 {
            return Err(Error::Empty);
        }
        if kind == b"IDAT" && n > 0 {
            data = true;
        }
        if kind == b"IEND" {
            return if data && n == 0 && at + 12 == bytes.len() {
                Ok((w, h))
            } else {
                Err(Error::Empty)
            };
        }
        at += 12 + n;
    }
    Err(Error::Empty)
}

pub(super) struct Upload {
    source: Link,
    token: u32,
    bytes: Vec<u8>,
    original: (u32, u32),
}
impl Upload {
    fn append(&mut self, offset: usize, data: &str) -> Result<()> {
        if offset == 0 {
            self.bytes.clear();
        }
        if offset != self.bytes.len() || data.is_empty() || data.len() > 160 * 1024 {
            return Err(Error::Changed);
        }
        let raw = STANDARD.decode(data).map_err(|_| Error::Empty)?;
        if self.bytes.len() + raw.len() > MAX_PNG {
            return Err(Error::Limit);
        }
        self.bytes.extend_from_slice(&raw);
        Ok(())
    }
}

impl App {
    pub(super) fn measure_photo(&mut self, id: TabId) -> Result<()> {
        let t = self
            .tabs
            .get(id)
            .filter(|t| !t.loading)
            .ok_or(Error::Changed)?;
        let view = t.webview.as_ref().ok_or(Error::Empty)?;
        let (start, win, url, events) =
            (Instant::now(), self.cur, t.url.clone(), self.events.clone());
        if !script::ask(view, MEASURE, move |raw| {
            let _ = events.send_event(UserEvent::PageTool(Event {
                win,
                id,
                url: url.clone(),
                start,
                answer: Answer::Measure(raw),
            }));
        }) {
            return Err(Error::Empty);
        }
        self.win_mut().page_tools.pending = Some((id, start));
        Ok(())
    }

    pub(super) fn full_photo(&mut self, id: TabId, url: String, raw: &str) -> Result<()> {
        let (w, h) = size(raw)?;
        let view = self
            .tabs
            .get(id)
            .and_then(|t| t.webview.as_ref())
            .ok_or(Error::Changed)?;
        let (start, win, events) = (Instant::now(), self.cur, self.events.clone());
        if !snapshot::document(view, w, h, move |bytes| {
            let _ = events.send_event(UserEvent::PageTool(Event {
                win,
                id,
                url,
                start,
                answer: Answer::Edit { bytes, full: true },
            }));
        }) {
            return Err(Error::Empty);
        }
        self.win_mut().page_tools.pending = Some((id, start));
        Ok(())
    }
    pub(super) fn show_photo(&mut self, bytes: &[u8], full: bool) -> Result<()> {
        let original = png_size(bytes)?;
        let tab = self
            .active_tab()
            .filter(|t| super::web(t))
            .ok_or(Error::Changed)?;
        let source = Link {
            title: tab
                .label()
                .chars()
                .filter(|c| !c.is_control())
                .take(400)
                .collect(),
            url: tab.url.clone(),
        };
        let state = &mut self.win_mut().page_tools;
        let token = state.photo_number.wrapping_add(1);
        state.photo_number = token;
        state.upload = Some(Upload {
            source,
            token,
            bytes: Vec::new(),
            original,
        });
        self.send(&ToUi::ImageEditor {
            token,
            full,
            png: STANDARD.encode(bytes),
        });
        Ok(())
    }

    pub(super) fn image_chunk(
        &mut self,
        token: u32,
        offset: usize,
        data: &str,
        done: bool,
        inbox: bool,
    ) -> Result<()> {
        let upload = self
            .win_mut()
            .page_tools
            .upload
            .as_mut()
            .filter(|u| u.token == token)
            .ok_or(Error::Changed)?;
        upload.append(offset, data)?;
        if !done {
            let offset = upload.bytes.len();
            self.send(&ToUi::ImageContinue { token, offset });
            return Ok(());
        }
        let bytes = std::mem::take(&mut upload.bytes);
        let (w, h) = png_size(&bytes)?;
        if w > upload.original.0 || h > upload.original.1 {
            return Err(Error::Limit);
        }
        if !inbox {
            return self.save_screenshot(&bytes, true);
        }
        let source = upload.source.clone();
        if self.safe || self.win().private {
            return Err(Error::Changed);
        }
        self.board
            .as_mut()
            .ok_or(Error::Storage)?
            .keep_image(&self.paths, source, |path| super::write_png(path, &bytes))?;
        self.board_changed();
        self.notify_event(crate::storage::notices::Kind::Material);
        self.tool_result("inbox");
        Ok(())
    }

    pub(super) fn material_image(&self, id: &str) -> Result<()> {
        if self.safe || self.win().private {
            return Err(Error::Changed);
        }
        let path = self
            .board
            .as_ref()
            .ok_or(Error::Storage)?
            .image_path(&self.paths, id)?;
        let meta = std::fs::symlink_metadata(&path).map_err(|_| Error::Storage)?;
        if !meta.is_file() || meta.len() > MAX_PNG as u64 {
            return Err(Error::Storage);
        }
        use std::io::Read;
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        std::fs::File::open(&path)
            .and_then(|f| f.take((MAX_PNG + 1) as u64).read_to_end(&mut bytes))
            .map_err(|_| Error::Storage)?;
        png_size(&bytes)?;
        self.send(&ToUi::MaterialImage {
            png: STANDARD.encode(bytes),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn png_chunks_are_ordered_and_bounded() -> anyhow::Result<()> {
        let pixel=STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")?;
        assert_eq!(png_size(&pixel).ok(), Some((1, 1)));
        for len in 0..pixel.len() {
            assert!(png_size(&pixel[..len]).is_err());
        }
        let mut u = Upload {
            source: Link {
                title: String::new(),
                url: "https://example.test/".into(),
            },
            bytes: vec![],
            token: 1,
            original: (1, 1),
        };
        assert!(u.append(8, "YQ==").is_err());
        assert!(u.append(0, "").is_err());
        assert!(u.append(0, &STANDARD.encode(&pixel[..16])).is_ok());
        assert!(u.append(16, &STANDARD.encode(&pixel[16..])).is_ok());
        assert_eq!(u.bytes, pixel);
        u.bytes.extend_from_slice(&pixel);
        assert!(png_size(&u.bytes).is_err());
        let mut big = pixel.clone();
        big[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(png_size(&big).is_err());
        Ok(())
    }

    #[test]
    fn limits_include_display_density_and_canvas_edges() {
        assert_eq!(size("[1200,8100,1.25]").ok(), Some((1200, 8100)));
        for bad in [
            "null",
            "[-2,1,1]",
            "[0,2,1]",
            "[2000,11000,2]",
            "[10,16385,1]",
            "[1,2,0]",
            "[2048,12800,1]",
        ] {
            assert!(size(bad).is_err());
        }
    }
}
