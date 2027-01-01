//! Отложенная вкладка хранит ссылку. До явного открытия запросов к сайту нет.
use super::{
    Paths, now_secs,
    profiles::read_checked,
    tab_library::{Error, eligible},
    write_bytes,
};
use serde::{Deserialize, Serialize};

const FILE: &str = "reminders.json";
const MAX: u64 = 4 << 20;
const YEAR: u64 = 366 * 86400;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reminder {
    pub id: u64,
    pub when: u64,
    pub title: String,
    pub url: String,
}

fn valid(rows: &[Reminder]) -> bool {
    rows.len() <= 500
        && rows.iter().all(|r| {
            r.id > 0
                && r.id < 1 << 53
                && r.when > 0
                && r.when < 253402300800
                && eligible(&r.url)
                && r.title.len() <= 2048
                && !r.title.chars().any(char::is_control)
        })
        && rows.windows(2).all(|p| p[0].id < p[1].id)
}
pub fn list(paths: &Paths) -> Result<Vec<Reminder>> {
    let rows = read_checked::<Vec<Reminder>>(&paths.root.join(FILE), MAX)
        .map_err(|_| Error::Storage)?
        .unwrap_or_default();
    valid(&rows).then_some(rows).ok_or(Error::Storage)
}
fn persist(paths: &Paths, rows: &[Reminder]) -> Result<()> {
    if !valid(rows) {
        return Err(Error::Limit);
    }
    let bytes = serde_json::to_vec(rows).map_err(|_| Error::Storage)?;
    if bytes.len() as u64 > MAX {
        return Err(Error::Limit);
    }
    write_bytes(&paths.root.join(FILE), &bytes).map_err(|_| Error::Storage)
}

pub fn schedule<'a>(
    paths: &Paths,
    when: u64,
    links: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<()> {
    let now = now_secs();
    if when <= now || when > now + 5 * YEAR {
        return Err(Error::Changed);
    }
    let mut rows = list(paths)?;
    let start = rows.last().map_or(0, |r| r.id).max(now * 1000);
    for (i, (title, url)) in links.enumerate() {
        if !eligible(url) {
            return Err(Error::Changed);
        }
        rows.push(Reminder {
            id: start + i as u64 + 1,
            when,
            title: title
                .chars()
                .filter(|c| !c.is_control())
                .take(350)
                .collect(),
            url: url.into(),
        });
    }
    persist(paths, &rows)
}

pub fn take(paths: &Paths, id: u64, url: &str) -> Result<Reminder> {
    let mut rows = list(paths)?;
    let index = rows
        .iter()
        .position(|r| r.id == id && r.url == url)
        .ok_or(Error::Changed)?;
    let item = rows.remove(index);
    persist(paths, &rows)?;
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reminders_survive_restart_and_validate_all_before_snoozing() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let p = Paths {
            root: dir.path().to_owned(),
        };
        let link = ("Example", "https://example.test/one");
        let later = now_secs() + 86400;
        assert!(schedule(&p, 1, std::iter::once(link)).is_err());
        assert!(schedule(&p, later, [link, ("", "file:///test")].into_iter()).is_err());
        assert!(list(&p)?.is_empty());
        schedule(
            &p,
            later,
            [link, ("Two", "https://example.test/two")].into_iter(),
        )?;
        let saved = list(&p)?;
        assert_eq!(saved.len(), 2);
        assert!(take(&p, saved[1].id, link.1).is_err());
        assert_eq!(take(&p, saved[0].id, link.1)?.when, later);
        assert_eq!(list(&p)?.len(), 1);
        std::fs::write(p.root.join(FILE), b"broken")?;
        assert!(schedule(&p, later, std::iter::once(link)).is_err());
        assert_eq!(std::fs::read(p.root.join(FILE))?, b"broken");
        Ok(())
    }
}
