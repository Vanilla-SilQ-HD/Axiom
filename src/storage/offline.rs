//! Текстовые копии остаются в профиле. У сохранённого документа нет HTML,
//! обработчиков, внешних ресурсов или доступа к вкладке.
use super::{
    Paths, now_secs,
    profiles::read_checked,
    tab_library::{Error, eligible},
    write_bytes,
};
use serde::{Deserialize, Serialize};
const FILE: &str = "offline.json";
const MAX_FILE: u64 = 12 << 20;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Caption {
    pub title: String,
    pub url: String,
    pub saved: u64,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Article {
    pub caption: Caption,
    text: Content,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Content {
    blocks: Vec<(Element, String)>,
    clipped: bool,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(rename_all = "lowercase")]
enum Element {
    P,
    H1,
    H2,
    H3,
    Li,
    Blockquote,
    Pre,
}

impl Content {
    fn valid(&self) -> bool {
        let mut bytes = 0;
        (1..=1400).contains(&self.blocks.len())
            && self.blocks.iter().all(|(_, text)| {
                bytes += text.len();
                bytes <= 768 * 1024
                    && text.len() <= 65_536
                    && !text.trim().is_empty()
                    && !text.chars().any(|c| c.is_control() && !c.is_whitespace())
            })
    }
}

impl Article {
    pub fn valid(&self) -> bool {
        eligible(&self.caption.url)
            && self.caption.title.len() <= 2048
            && self.caption.saved < 1 << 53
            && self.text.valid()
    }
    pub fn edition(&self) -> String {
        super::sync::digest(&serde_json::to_vec(&self.text).unwrap_or_default())
    }
    pub fn search_text(&self) -> String {
        self.text
            .blocks
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn contains(&self, quote: &str) -> bool {
        let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        plain(&self.search_text()).contains(&plain(quote))
    }
    pub fn from_page(title: &str, url: &str, data: &str) -> Result<Self> {
        if data.len() > 1 << 20 || !eligible(url) {
            return Err(Error::Limit);
        }
        let text: Content = serde_json::from_str(data).map_err(|_| Error::Empty)?;
        if !text.valid() {
            return Err(Error::Empty);
        }
        let title = title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .filter(|c| !c.is_control())
            .take(350)
            .collect::<String>();
        Ok(Self {
            caption: Caption {
                title,
                url: url.to_owned(),
                saved: now_secs(),
            },
            text,
        })
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        self.record(paths).map(|_| ())
    }

    /// Сравниваем с последней версией. Если сайт вернул старый текст
    /// после изменения, это отдельное событие в хронологии.
    pub fn record(&self, paths: &Paths) -> Result<bool> {
        let mut articles = load(paths)?;
        if articles
            .iter()
            .find(|a| a.caption.url == self.caption.url)
            .is_some_and(|a| a.text == self.text)
        {
            return Ok(false);
        }
        if articles.len() >= 256 {
            return Err(Error::Limit);
        }
        let mut copy = self.clone();
        let latest = articles.first().map_or(0, |a| a.caption.saved);
        copy.caption.saved = now_secs().max(latest + 1);
        articles.insert(0, copy);
        persist(paths, &articles)?;
        Ok(true)
    }
}
pub fn load(paths: &Paths) -> Result<Vec<Article>> {
    let data = read_checked::<Vec<Article>>(&paths.root.join(FILE), MAX_FILE)
        .map_err(|_| Error::Storage)?
        .unwrap_or_default();
    if !valid(&data) {
        return Err(Error::Storage);
    }
    Ok(data)
}
pub fn valid(data: &[Article]) -> bool {
    data.len() <= 256
        && data.iter().all(Article::valid)
        && data
            .windows(2)
            .all(|p| p[0].caption.saved > p[1].caption.saved)
}
pub(super) fn encode(data: &[Article]) -> Result<Vec<u8>> {
    if !valid(data) {
        return Err(Error::Limit);
    }
    let bytes = serde_json::to_vec(data).map_err(|_| Error::Storage)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::Limit);
    }
    Ok(bytes)
}
pub fn persist(paths: &Paths, data: &[Article]) -> Result<()> {
    write_bytes(&paths.root.join(FILE), &encode(data)?).map_err(|_| Error::Storage)
}
pub fn merge(data: &mut Vec<Article>, articles: Vec<Article>) -> Result<usize> {
    let before = data.len();
    for mut item in articles.into_iter().rev() {
        if !item.valid() {
            return Err(Error::Backup);
        }
        if data
            .iter()
            .any(|a| a.caption.url == item.caption.url && a.text == item.text)
        {
            continue;
        }
        if data.iter().any(|a| a.caption.saved == item.caption.saved) {
            item.caption.saved = data.first().map_or_else(now_secs, |a| a.caption.saved + 1);
        }
        let i = data.partition_point(|a| a.caption.saved > item.caption.saved);
        data.insert(i, item);
    }
    encode(data)?;
    Ok(data.len() - before)
}
pub fn list(paths: &Paths) -> Result<Vec<Caption>> {
    Ok(load(paths)?.into_iter().map(|a| a.caption).collect())
}
pub fn open(paths: &Paths, saved: u64) -> Result<Article> {
    load(paths)?
        .into_iter()
        .find(|a| a.caption.saved == saved)
        .ok_or(Error::Changed)
}
pub fn compare(paths: &Paths, url: &str, first: u64, second: u64) -> Result<(Article, Article)> {
    if first >= second || !eligible(url) {
        return Err(Error::Changed);
    }
    let mut articles = load(paths)?
        .into_iter()
        .filter(|a| a.caption.url == url && [first, second].contains(&a.caption.saved));
    let after = articles.next().ok_or(Error::Changed)?;
    let before = articles.next().ok_or(Error::Changed)?;
    Ok((before, after))
}

pub fn forget(paths: &Paths, saved: u64, url: &str) -> Result<()> {
    let mut articles = load(paths)?;
    let index = articles
        .iter()
        .position(|a| a.caption.saved == saved && a.caption.url == url)
        .ok_or(Error::Changed)?;
    articles.remove(index);
    persist(paths, &articles)
}

#[cfg(test)]
mod tests {
    use super::*;
    const URL: &str = "https://example.test/a";
    const SAMPLE: &str = r#"{"blocks":[["h1","Введение"],["p","<code> is text"]],"clipped":false}"#;
    #[test]
    fn text_rejects_unknown_elements_bad_urls_and_controls() {
        for bad in [
            SAMPLE.replace("h1", "script"),
            SAMPLE.replace("h1", "img"),
            SAMPLE.replace("<code>", r"\u0000"),
            SAMPLE.replace("Введение", &"x".repeat(70_000)),
        ] {
            assert!(Article::from_page("", URL, &bad).is_err());
        }
        assert!(Article::from_page("Title", "file:///local", SAMPLE).is_err());
        assert!(Article::from_page("Title", "https://user:pass@example.com/", SAMPLE).is_err());
    }
    #[test]
    fn compare_matching_urls_and_track_reversions() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let p = Paths {
            root: dir.path().to_owned(),
        };
        let a = Article::from_page("First", URL, SAMPLE)?;
        let b = Article::from_page("Second", URL, &SAMPLE.replace("text", "revised"))?;
        assert!(a.record(&p)?);
        assert!(!a.record(&p)?);
        assert!(b.record(&p)?);
        assert!(a.record(&p)?);
        let captions = list(&p)?;
        assert_eq!(captions.len(), 3);
        let (start, end) = (captions[1].saved, captions[0].saved);
        let (before, after) = compare(&p, URL, start, end)?;
        assert_eq!(before.text, b.text);
        assert_eq!(after.text, a.text);
        assert!(compare(&p, URL, end, start).is_err());
        assert!(compare(&p, URL, start, start).is_err());
        assert!(compare(&p, "https://other.example/", start, end).is_err());
        Ok(())
    }

    #[test]
    fn offline_is_versioned_idempotent_and_checks_the_file_before_writing() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let p = Paths {
            root: dir.path().to_owned(),
        };
        let a = Article::from_page("First", URL, SAMPLE)?;
        a.save(&p)?;
        a.save(&p)?;
        let first = list(&p)?;
        assert_eq!(first.len(), 1);
        let id = first[0].saved;
        Article::from_page("Second", URL, &SAMPLE.replace("text", "new text"))?.save(&p)?;
        assert_eq!(list(&p)?.len(), 2);
        assert_eq!(open(&p, id)?.text, a.text);
        assert!(forget(&p, id, "https://other.example/").is_err());
        forget(&p, id, URL)?;
        assert_eq!(list(&p)?[0].title, "Second");
        let path = p.root.join(FILE);
        std::fs::write(&path, "{")?;
        assert!(a.save(&p).is_err());
        assert_eq!(std::fs::read_to_string(path)?, "{");
        Ok(())
    }
}
