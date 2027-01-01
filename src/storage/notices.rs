//! A short local log, separate from both Sync and portable project exports.
//! No URLs, filenames, identifiers for tabs, or arbitrary messages.
use super::{Paths, now_secs, profiles::read_checked, tab_library::Error, write_json_compact};
use serde::{Deserialize, Serialize};

const FILE: &str = "notifications.json";
const MAX: u64 = (1 << 53) - 1;
const COUNT: usize = 100;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Download,
    DownloadError,
    Update,
    UpdateError,
    Sync,
    SyncError,
    Task,
    Reminder,
    Watch,
    WatchError,
    Material,
    Workspace,
    Import,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: u64,
    pub kind: Kind,
    pub time: u64,
}
#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub items: Vec<Item>,
    pub seen: u64,
    task: u64,
    reminder: u64,
}
impl History {
    pub fn load(paths: &Paths) -> Result<Self, Error> {
        let h: Self = read_checked(&paths.root.join(FILE), 64 << 10)
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        if h.items.len() > COUNT
            || h.items
                .iter()
                .any(|e| e.id == 0 || e.id >= MAX || e.time > MAX)
            || h.items.windows(2).any(|p| p[0].id <= p[1].id)
            || h.seen > h.latest()
            || h.task > MAX
            || h.reminder > MAX
        {
            return Err(Error::Storage);
        }
        Ok(h)
    }
    fn latest(&self) -> u64 {
        self.items.first().map_or(0, |m| m.id)
    }
    pub fn save(&self, paths: &Paths) -> Result<(), Error> {
        write_json_compact(&paths.root.join(FILE), self).map_err(|_| Error::Storage)
    }
    pub fn read(&mut self, through: u64) -> Result<(), Error> {
        if through > self.latest() {
            return Err(Error::Changed);
        }
        self.seen = self.seen.max(through);
        Ok(())
    }
    pub fn forget_downloads(&mut self) -> bool {
        let before = self.items.len();
        self.items
            .retain(|d| !matches!(d.kind, Kind::Download | Kind::DownloadError));
        self.seen = self.seen.min(self.latest());
        before != self.items.len()
    }
    pub fn add(&mut self, kind: Kind, alarm: Option<u64>) -> bool {
        let now = now_secs();
        if self.latest() + 1 >= MAX {
            return false;
        }
        if let Some(at) = alarm {
            let last = match kind {
                Kind::Task => &mut self.task,
                Kind::Reminder => &mut self.reminder,
                _ => return false,
            };
            if at <= *last || at > now {
                return false;
            }
            *last = at;
        }
        let interval = match kind {
            Kind::Update => 12 * 3600,
            Kind::Sync | Kind::SyncError | Kind::UpdateError | Kind::WatchError => 600,
            _ => 0,
        };
        if interval > 0
            && self
                .items
                .iter()
                .find(|m| m.kind == kind)
                .is_some_and(|m| now >= m.time && now - m.time < interval)
        {
            return false;
        }
        self.items.insert(
            0,
            Item {
                id: self.latest() + 1,
                kind,
                time: now,
            },
        );
        self.items.truncate(COUNT);
        true
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn clean_exit_respects_download_history_preference() {
        let mut h = History::default();
        h.add(Kind::Task, None);
        h.add(Kind::Download, None);
        h.add(Kind::DownloadError, None);
        assert!(h.read(3).is_ok());
        assert!(h.forget_downloads());
        assert_eq!(h.seen, 1);
        assert_eq!(h.items.len(), 1);
        assert_eq!(h.items[0].kind, Kind::Task);
        assert!(!h.forget_downloads());
        assert!(h.add(Kind::Workspace, None));
        assert!(h.latest() > h.seen);
    }
    use super::*;
    #[test]
    fn bounded_ordered_and_monotonic_even_across_windows() -> anyhow::Result<()> {
        let mut h = History::default();
        for _ in 0..120 {
            assert!(h.add(Kind::Download, None));
        }
        assert_eq!((h.items.len(), h.items[99].id), (100, 21));
        h.read(119)?;
        h.read(1)?;
        assert_eq!(h.seen, 119);
        assert!(h.read(121).is_err());
        assert!(h.add(Kind::Task, Some(300)));
        assert!(!h.add(Kind::Task, Some(300)));
        assert!(!h.add(Kind::Task, Some(now_secs() + 60)));
        assert!(h.add(Kind::Reminder, Some(300)));
        assert!(h.add(Kind::Sync, None));
        assert!(!h.add(Kind::Sync, None));
        let v = serde_json::to_value(&h)?;
        assert_eq!(v["items"][0].as_object().map(|m| m.len()), Some(3));
        Ok(())
    }
}
