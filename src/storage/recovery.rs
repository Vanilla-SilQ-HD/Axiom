//! История сессий одного профиля. У последней сессии запуска и у именованных
//! сессий свои файлы: отключение или ошибки истории их не затрагивают.

use std::{collections::HashSet, time::Duration};

use serde::{Deserialize, Serialize};

use super::{
    Paths, now_secs,
    profiles::read_checked,
    session::Session,
    tab_library::{Error, same_layout, snapshot, valid_session},
    write_bytes,
};

const FILE: &str = "session-history.json";
const MAX_BYTES: u64 = 16 << 20;
const MAX_POINTS: usize = 240;
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub enabled: bool,
    pub minutes: u16,
    pub days: u16,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: false,
            minutes: 15,
            days: 7,
        }
    }
}

impl Policy {
    pub fn valid(self) -> bool {
        matches!(self.minutes, 5 | 15 | 30 | 60) && matches!(self.days, 1 | 3 | 7 | 14 | 30)
    }

    pub fn interval(self) -> Duration {
        Duration::from_secs(u64::from(self.minutes) * 60)
    }
}

#[derive(Default, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub policy: Policy,
    sequence: u64,
    points: Vec<Point>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Point {
    id: u64,
    created: u64,
    exit: bool,
    session: Session,
}

#[derive(Debug, Serialize)]
pub struct Summary {
    id: u64,
    created: u64,
    exit: bool,
    tabs: usize,
    windows: usize,
}

impl Archive {
    pub fn load(paths: &Paths) -> Result<Self, Error> {
        let mut archive = read_checked::<Self>(&paths.root.join(FILE), MAX_BYTES)
            .map_err(|_| Error::Archive)?
            .unwrap_or_default();
        if !archive.policy.valid()
            || archive.points.len() > MAX_POINTS
            || archive.sequence >= 1 << 53
            || archive.points.windows(2).any(|p| p[0].id <= p[1].id)
            || archive
                .points
                .iter()
                .any(|p| p.id == 0 || p.id > archive.sequence || !valid_session(&p.session))
        {
            return Err(Error::Archive);
        }
        if archive.expire(now_secs()) {
            archive.save(paths)?;
        }
        Ok(archive)
    }

    pub fn list(&self) -> Vec<Summary> {
        self.points
            .iter()
            .map(|p| Summary {
                id: p.id,
                created: p.created,
                exit: p.exit,
                tabs: p.session.tabs.len(),
                windows: p.session.windows.len(),
            })
            .collect()
    }

    pub fn get(self, id: u64) -> Result<Session, Error> {
        self.points
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.session)
            .ok_or(Error::Changed)
    }

    fn expire(&mut self, now: u64) -> bool {
        let before = self.points.len();
        self.points
            .retain(|p| now.saturating_sub(p.created) < u64::from(self.policy.days) * DAY);
        self.points.len() != before
    }

    pub fn configure(&mut self, policy: Policy) -> Result<(), Error> {
        if !policy.valid() {
            return Err(Error::Changed);
        }
        self.policy = policy;
        self.expire(now_secs());
        Ok(())
    }

    pub fn record(&mut self, session: Session, exit: bool) -> Result<bool, Error> {
        if !self.policy.enabled {
            return Ok(false);
        }
        let session = match snapshot(session) {
            Err(Error::Empty) => return Ok(false),
            other => other?,
        };
        let now = now_secs();
        if let Some(last) = self.points.first_mut()
            && same_layout(&last.session, &session)
        {
            if !exit && now.saturating_sub(last.created) < DAY {
                return Ok(false);
            }
            last.session = session;
            last.created = now;
            last.exit = exit;
            return Ok(true);
        }
        if self.sequence >= (1 << 53) - 1 {
            return Err(Error::Limit);
        }
        self.sequence += 1;
        self.points.insert(
            0,
            Point {
                id: self.sequence,
                created: now,
                exit,
                session,
            },
        );
        self.points.truncate(MAX_POINTS);
        Ok(true)
    }

    pub fn save(&mut self, paths: &Paths) -> Result<(), Error> {
        let mut bytes = serde_json::to_vec(self).map_err(|_| Error::Archive)?;
        if bytes.len() as u64 > MAX_BYTES {
            let mut size = bytes.len();
            while size as u64 > MAX_BYTES && self.points.len() > 1 {
                if let Some(old) = self.points.pop() {
                    size -= serde_json::to_vec(&old).map_err(|_| Error::Archive)?.len() + 1;
                }
            }
            if size as u64 > MAX_BYTES {
                return Err(Error::Limit);
            }
            bytes = serde_json::to_vec(self).map_err(|_| Error::Archive)?;
        }
        write_bytes(&paths.root.join(FILE), &bytes).map_err(|_| Error::Archive)
    }
}

/// Индексы относятся к проверенной копии в Rust. Из интерфейса не принимаем
/// адреса для открытия, структуру окон или номера групп.
pub fn select(
    mut session: Session,
    indices: &[usize],
    open: &HashSet<&str>,
) -> Result<Session, Error> {
    let pick: HashSet<_> = indices.iter().copied().collect();
    if pick.is_empty()
        || pick.len() != indices.len()
        || pick.iter().any(|&i| i >= session.tabs.len())
    {
        return Err(Error::Changed);
    }
    for (i, t) in session.tabs.iter_mut().enumerate() {
        if !pick.contains(&i) || open.contains(t.url.as_str()) {
            t.url.clear();
        }
    }
    let mut kept = snapshot(session).map_err(|e| {
        if e == Error::Empty {
            Error::AlreadyOpen
        } else {
            e
        }
    })?;
    let mut start = 0;
    for w in &mut kept.windows {
        let tabs = &kept.tabs[start..start + w.tabs];
        let first = w.spaces.first().map(|s| s.id);
        w.spaces
            .retain(|s| tabs.iter().any(|t| t.space.or(first) == Some(s.id)));
        start += w.tabs;
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn sample() -> serde_json::Result<Session> {
        serde_json::from_value(json!({
            "tabs":[
                {"url":"https://a.test/","title":"A","pinned":true},
                {"url":"https://b.test/","title":"B","group":4,"space":2,"split":0.41},
                {"url":"https://c.test/","title":"C","group":4,"space":2},
                {"url":"https://d.test/","title":"D"}
            ],
            "windows":[{"active":2,"tabs":3,"spaces":[{"id":1,"active":0},{"id":2,"name":"Work","active":2}]},{"tabs":1}],
            "groups":[{"id":4,"name":"Books","color":"purple"}],"active":2
        }))
    }

    #[test]
    fn subset_keeps_layout_without_pairing_unrelated_pages() -> anyhow::Result<()> {
        let part = select(sample()?, &[2, 1], &HashSet::new())?;
        assert_eq!(
            (
                part.windows.len(),
                part.windows[0].active,
                part.windows[0].tabs
            ),
            (1, 1, 2)
        );
        assert_eq!(part.windows[0].spaces.len(), 1);
        assert_eq!(part.windows[0].spaces[0].active, Some(1));
        assert_eq!(part.groups[0].name, "Books");
        assert_eq!(part.tabs[0].split, Some(0.41));
        let part = select(
            sample()?,
            &[0, 1, 2, 3],
            &HashSet::from(["https://c.test/"]),
        )?;
        assert!(part.tabs[0].pinned);
        assert_eq!(part.tabs[1].split, None);
        assert_eq!(part.windows.len(), 2);
        let last = select(sample()?, &[3], &HashSet::new())?;
        assert!(last.groups.is_empty() && last.tabs.len() == 1 && last.tabs[0].title == "D");
        Ok(())
    }

    #[test]
    fn stale_or_empty_indices_do_not_fall_back_to_full_session() -> anyhow::Result<()> {
        for indices in [&[0, 0][..], &[4], &[]] {
            assert!(matches!(
                select(sample()?, indices, &HashSet::new()),
                Err(Error::Changed)
            ));
        }
        assert!(matches!(
            select(sample()?, &[0], &HashSet::from(["https://a.test/"])),
            Err(Error::AlreadyOpen)
        ));
        Ok(())
    }

    #[test]
    fn opt_in_rotation_deduplication_and_expiry() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().to_owned(),
        };
        let mut a = Archive::load(&p)?;
        assert!(!a.record(sample()?, false)? && !p.root.join(FILE).exists());
        assert!(
            a.configure(Policy {
                minutes: 0,
                ..Policy::default()
            })
            .is_err()
        );
        a.configure(Policy {
            enabled: true,
            days: 1,
            ..Policy::default()
        })?;
        assert!(a.record(sample()?, false)?);
        assert!(!a.record(sample()?, false)?);
        let mut active = sample()?;
        active.windows[0].active = 1;
        active.tabs[0].title = "A (1)".to_owned();
        assert!(!a.record(active.clone(), false)?);
        assert!(a.record(active, true)?);
        assert_eq!(a.points[0].session.windows[0].active, 1);
        assert!(a.points[0].exit && a.points.len() == 1);
        assert!(!a.record(Session::default(), true)?);
        for n in 1..=MAX_POINTS {
            let mut s = sample()?;
            s.tabs[1].url = format!("https://b.test/{n}");
            a.record(s, false)?;
        }
        a.save(&p)?;
        let mut b = Archive::load(&p)?;
        assert_eq!(b.points.len(), MAX_POINTS);
        assert!(matches!(a.get(1), Err(Error::Changed)));
        b.points[0].created = 1;
        b.save(&p)?;
        let c = Archive::load(&p)?;
        assert_eq!(c.points.len(), MAX_POINTS - 1);
        assert!(!fs::read_to_string(p.root.join(FILE))?.contains("\"created\":1,"));
        Ok(())
    }

    #[test]
    fn corrupted_history_is_not_rewritten() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let p = Paths {
            root: d.path().to_owned(),
        };
        fs::write(p.root.join(FILE), "{oops")?;
        assert!(matches!(Archive::load(&p), Err(Error::Archive)));
        assert_eq!(fs::read_to_string(p.root.join(FILE))?, "{oops");
        Ok(())
    }
}
