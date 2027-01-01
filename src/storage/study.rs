//! Цитаты, теги и место чтения одного обычного профиля. В книге заметок и
//! закладках остаются прежние ключи, в том числе при обмене с Preview 25.
use super::{
    Paths,
    notebook::random_id,
    now_secs,
    profiles::read_checked,
    tab_library::{Error, eligible},
    write_bytes,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
const FILE: &str = "study.json";
const MAX: u64 = 8 << 20;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Study {
    pub revision: u64,
    pub quotes: Vec<Quote>,
    pub tags: Vec<Labels>,
    pub places: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub id: String,
    pub url: String,
    pub title: String,
    pub text: String,
    pub comment: String,
    pub color: Color,
    pub updated: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Gold,
    Jade,
    Sky,
    Rose,
    Lilac,
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Note,
    Bookmark,
    Article,
    Quote,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Labels {
    pub kind: Kind,
    pub key: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub url: String,
    pub project: Option<String>,
    pub edition: String,
    pub cursor: Cursor,
    pub updated: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    /// Номер блока, доля прочитанного в блоке и в документе, в десятитысячных.
    pub block: u16,
    pub offset: u16,
    pub progress: u16,
}

fn id(value: &str, size: usize) -> bool {
    value.len() == size
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
fn paragraph(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
impl Quote {
    fn valid(&self) -> bool {
        id(&self.id, 32)
            && eligible(&self.url)
            && self.title.len() <= 2048
            && !self.title.chars().any(char::is_control)
            && !self.text.trim().is_empty()
            && paragraph(&self.text, 8192)
            && paragraph(&self.comment, 8192)
            && self.updated <= 253402300799
    }
}
impl Labels {
    fn valid(&self) -> bool {
        let target = match self.kind {
            Kind::Note => self.key.strip_prefix('n').is_some_and(|s| id(s, 32)),
            Kind::Quote => id(&self.key, 32),
            Kind::Bookmark | Kind::Article => eligible(&self.key),
        };
        let mut seen = HashSet::new();
        target
            && self.tags.len() <= 16
            && self.tags.iter().all(|tag| {
                !tag.is_empty()
                    && tag.trim() == tag
                    && tag.chars().count() <= 40
                    && !tag
                        .chars()
                        .any(|c| c.is_control() || matches!(c, ',' | ';'))
                    && seen.insert(tag.to_lowercase())
            })
    }
}
impl Place {
    pub fn valid(&self) -> bool {
        eligible(&self.url)
            && self.project.as_ref().is_none_or(|s| id(s, 24))
            && id(&self.edition, 64)
            && self.cursor.block < 1400
            && self.cursor.progress <= 10000
            && self.cursor.offset <= 10000
            && self.updated <= 253402300799
    }
}
impl Study {
    pub fn load(paths: &Paths) -> Result<Self> {
        let s = read_checked::<Self>(&paths.root.join(FILE), MAX)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        s.valid().then_some(s).ok_or(Error::Storage)
    }
    pub fn count(&self) -> usize {
        self.quotes.len() + self.tags.len() + self.places.len()
    }
    pub fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut tags = HashSet::new();
        let mut urls = HashSet::new();
        self.revision < 1 << 53
            && self.quotes.len() <= 2000
            && self.tags.len() <= 8000
            && self.places.len() <= 1000
            && self.quotes.iter().all(|q| q.valid() && ids.insert(&q.id))
            && self.tags.iter().all(|l| {
                l.valid()
                    && tags.insert((l.kind, &l.key))
                    && (l.kind != Kind::Quote || ids.contains(&l.key))
            })
            && self.places.iter().all(|p| p.valid() && urls.insert(&p.url))
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        if !self.valid() {
            return Err(Error::Limit);
        }
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX {
            return Err(Error::Limit);
        }
        Ok(bytes)
    }
    pub fn save(&mut self, paths: &Paths) -> Result<()> {
        self.revision += 1;
        write_bytes(&paths.root.join(FILE), &self.encode()?).map_err(|_| Error::Storage)
    }
    pub fn add(
        &mut self,
        url: &str,
        title: &str,
        text: &str,
        color: Color,
        comment: &str,
    ) -> Result<String> {
        let quote = Quote {
            id: random_id().map_err(|_| Error::Storage)?,
            url: url.into(),
            title: title
                .chars()
                .filter(|c| !c.is_control())
                .take(350)
                .collect(),
            text: text.trim().into(),
            color,
            comment: comment.trim().into(),
            updated: now_secs(),
        };
        if !quote.valid() {
            return Err(Error::Name);
        }
        let id = quote.id.clone();
        self.quotes.insert(0, quote);
        Ok(id)
    }
    pub fn edit(&mut self, id: &str, color: Color, comment: &str) -> Result<()> {
        if !paragraph(comment, 8192) {
            return Err(Error::Limit);
        }
        let quote = self
            .quotes
            .iter_mut()
            .find(|q| q.id == id)
            .ok_or(Error::Changed)?;
        quote.color = color;
        quote.comment = comment.trim().into();
        quote.updated = now_secs();
        Ok(())
    }
    pub fn label(&mut self, item: Labels) -> Result<()> {
        if !item.valid() {
            return Err(Error::Name);
        }
        self.tags
            .retain(|l| l.kind != item.kind || l.key != item.key);
        if !item.tags.is_empty() {
            self.tags.push(item);
        }
        Ok(())
    }
    pub fn remember(&mut self, p: Place) -> Result<()> {
        if !p.valid() {
            return Err(Error::Changed);
        }
        self.places.retain(|old| old.url != p.url);
        self.places.insert(0, p);
        self.places.truncate(1000);
        Ok(())
    }
    pub fn merge(&mut self, other: Self) -> Result<usize> {
        if !other.valid() {
            return Err(Error::Backup);
        }
        let mut added = 0;
        for q in other.quotes.into_iter().rev() {
            if !self.quotes.iter().any(|old| old.id == q.id) {
                self.quotes.insert(0, q);
                added += 1;
            }
        }
        for item in other.tags {
            if let Some(tags) = self
                .tags
                .iter_mut()
                .find(|l| l.kind == item.kind && l.key == item.key)
            {
                let before = tags.tags.len();
                for tag in item.tags {
                    if !tags
                        .tags
                        .iter()
                        .any(|t| t.to_lowercase() == tag.to_lowercase())
                    {
                        tags.tags.push(tag);
                    }
                }
                added += usize::from(before != tags.tags.len());
            } else {
                self.tags.push(item);
                added += 1;
            }
        }
        for p in other.places {
            if !self.places.iter().any(|old| old.url == p.url) {
                self.places.push(p);
                added += 1;
            }
        }
        self.encode()?;
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_and_quotes_are_bounded_and_roundtrip_without_duplicates() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().to_owned(),
        };
        let mut s = Study::load(&p)?;
        let url = "https://example.test/a";
        for bad in [
            "javascript:x",
            "file:///private",
            "https://user:pass@example.test",
        ] {
            assert!(s.add(bad, "", "text", Color::Jade, "").is_err());
        }
        let id = s.add(url, "Article", "<em>plain</em>", Color::Sky, "memo")?;
        s.edit(&id, Color::Rose, "Пример")?;
        let mut tag = Labels {
            kind: Kind::Quote,
            key: id,
            tags: vec!["Case".into(), "CASE".into()],
        };
        assert!(s.label(tag.clone()).is_err());
        tag.tags.pop();
        s.label(tag)?;
        let mut place = Place {
            url: url.into(),
            project: None,
            edition: "a".repeat(64),
            cursor: Cursor {
                block: 3,
                offset: 10,
                progress: 4000,
            },
            updated: 1,
        };
        s.remember(place.clone())?;
        place.cursor.offset = 10001;
        assert!(s.remember(place).is_err());
        s.save(&p)?;
        assert_eq!(Study::load(&p)?, s);
        assert_eq!(s.merge(s.clone())?, 0);
        let mut more = Study::default();
        assert_eq!(more.merge(s.clone())?, 3);
        assert_eq!(more.quotes, s.quotes);
        Ok(())
    }
}
