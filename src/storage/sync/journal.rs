//! Журнал хранит только время, счётчики, результат и идентификаторы решений.
//! Адреса сайтов, текст заметок и реквизиты подключения здесь не нужны.
use super::{Error, Paths, Report, Result, read_checked, write_json_compact};
use crate::storage::now_secs;
use serde::{Deserialize, Serialize};

const FILE: &str = "sync-journal.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub time: u64,
    pub result: Outcome,
    pub peers: usize,
    pub changed: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Exchanged,
    Failed,
    Sent,
    Kept,
    Applied,
    Copied,
    Resolved,
    Merged,
    Restored,
    Withdrawn,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Journal {
    pub startup: bool,
    pub history: Vec<Record>,
    pub conflicts: Vec<(String, String)>,
    handled: Vec<String>,
    #[serde(skip)]
    damaged: bool,
}
impl Journal {
    pub fn load(paths: &Paths) -> Self {
        match read_checked::<Self>(&paths.root.join(FILE), 256 << 10) {
            Ok(None) => Self::default(),
            Ok(Some(value))
                if value.history.len() <= 50
                    && value.handled.len() <= 1024
                    && value.conflicts.len() <= 128 =>
            {
                value
            }
            _ => Self {
                damaged: true,
                ..Self::default()
            },
        }
    }
    pub fn save(&self, paths: &Paths) -> Result<()> {
        if self.damaged {
            return Err(Error::Storage);
        }
        write_json_compact(&paths.root.join(FILE), self).map_err(|_| Error::Storage)
    }

    pub fn done(&self, token: &str) -> bool {
        self.handled.iter().any(|id| id == token)
    }
    pub fn mark(&mut self, token: String) {
        if token.len() > 64 || self.done(&token) {
            return;
        }
        self.handled.insert(0, token);
        self.handled.truncate(1024);
    }
    pub fn append(
        &mut self,
        paths: &Paths,
        result: Outcome,
        report: Option<&Report>,
    ) -> Result<()> {
        let mut row = Record {
            time: now_secs(),
            result,
            peers: 0,
            changed: 0,
        };
        if let Some(report) = report {
            row.peers = report.devices;
            let n = &report.added;
            row.changed = report.entries + n.sessions + n.collections + n.bookmarks + n.links;
            for pair in &report.conflicts {
                if !self.conflicts.contains(pair) {
                    self.conflicts.insert(0, pair.clone());
                }
            }
            self.conflicts.truncate(128);
        }
        self.history.insert(0, row);
        self.history.truncate(50);
        self.save(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_and_receipts_bounded_and_independent_of_credentials() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let paths = Paths {
            root: d.path().into(),
        };
        let mut log = Journal::load(&paths);
        assert!(!log.startup);
        for i in 0..53 {
            log.append(&paths, Outcome::Exchanged, None)?;
            log.mark(format!("id{i}"));
        }
        log.save(&paths)?;
        let stored = Journal::load(&paths);
        assert_eq!(stored.history.len(), 50);
        assert!(stored.done("id51"));
        let data = std::fs::read_to_string(paths.root.join(FILE))?;
        for key in ["url", "token", "key", "folder", "password", "title", "body"] {
            assert!(!data.contains(key));
        }
        Ok(())
    }
}
