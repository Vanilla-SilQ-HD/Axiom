//! Только адреса и состояние проверки. Текст остаётся в локальной истории статей.
use super::{
    Paths,
    profiles::read_checked,
    tab_library::{Error, eligible},
    write_bytes,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FILE: &str = "page-watches.json";
const MAX: u64 = 512 << 10;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watch {
    pub minutes: u8,
    pub paused: bool,
    pub checked: u64,
    pub changed: Option<u64>,
    pub unread: bool,
    pub failed: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watches {
    pub paused: bool,
    pub sites: BTreeMap<String, Watch>,
}

impl Watches {
    fn valid(&self) -> bool {
        self.sites.len() <= 64
            && self.sites.iter().all(|(url, v)| {
                eligible(url)
                    && matches!(v.minutes, 1 | 5 | 15 | 60)
                    && v.checked < 1 << 53
                    && v.changed.is_none_or(|t| t < 1 << 53)
            })
    }
    pub fn load(paths: &Paths) -> Result<Self> {
        let data = read_checked::<Self>(&paths.root.join(FILE), MAX)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        if data.valid() {
            Ok(data)
        } else {
            Err(Error::Storage)
        }
    }
    pub fn save(&self, paths: &Paths) -> Result<()> {
        if !self.valid() {
            return Err(Error::Limit);
        }
        let data = serde_json::to_vec(self).map_err(|_| Error::Storage)?;
        if data.len() as u64 > MAX {
            return Err(Error::Limit);
        }
        write_bytes(&paths.root.join(FILE), &data).map_err(|_| Error::Storage)
    }
    pub fn remaining(&self, url: &str, now: u64) -> Option<u64> {
        let site = self.sites.get(url)?;
        if self.paused || site.paused {
            return None;
        }
        let elapsed = now.checked_sub(site.checked).unwrap_or(u64::MAX);
        Some((u64::from(site.minutes) * 60).saturating_sub(elapsed))
    }
    pub fn due(&self, url: &str, now: u64) -> bool {
        self.remaining(url, now) == Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watch_only_exact_opted_in_urls_at_the_chosen_interval() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        let mut w = Watches::load(&paths)?;
        let url = "https://example.test/guide";
        assert!(!w.due(url, 2000));
        w.sites.insert(
            url.into(),
            Watch {
                minutes: 5,
                checked: 1000,
                ..Default::default()
            },
        );
        assert_eq!(w.remaining(url, 1299), Some(1));
        assert_eq!(w.remaining(url, 999), Some(0));
        assert!(!w.due(url, 1299));
        assert!(w.due(url, 1300));
        assert!(!w.due("https://example.test/guide?draft", 1300));
        w.save(&paths)?;
        assert_eq!(w, Watches::load(&paths)?);
        w.paused = true;
        assert_eq!(w.remaining(url, 1500), None);
        assert!(!w.due(url, 2000));
        w.paused = false;
        if let Some(v) = w.sites.get_mut(url) {
            v.paused = true;
        }
        assert!(!w.due(url, 2000));
        w.sites.insert(
            "https://name:password@example.test".into(),
            Watch {
                minutes: 1,
                ..Default::default()
            },
        );
        assert!(w.save(&paths).is_err());
        Ok(())
    }
}
