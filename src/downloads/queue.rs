//! Download rules and the scheduler belong to the profile. A queued entry
//! owns a native engine request, never a URL to be fetched a second time.
use super::{Download, DownloadId, Downloads, Paths, Status, has_type};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use url::Url;

const FILE: &str = "download-rules.json";
const MAX_RULES: usize = 48;
const MAX_PENDING: usize = 96;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Documents,
    Images,
    Media,
    Archives,
    Apps,
    Code,
    Other,
}
pub fn category(path: &Path) -> Category {
    use Category::*;
    for (kind, types) in [
        (
            Documents,
            "pdf doc docx xls xlsx ppt pptx odt ods odp rtf txt csv epub mobi fb2 djvu pages numbers",
        ),
        (
            Images,
            "png jpg jpeg avif webp heic heif gif ico bmp tif tiff svg jxl psd raw dng",
        ),
        (
            Media,
            "mp3 wav ogg flac aac m4a opus mp4 avi mov mkv webm mpeg m4v wmv ts flv",
        ),
        (Archives, "zip 7z tar gz bz2 zst rar xz tgz tbz2 cab lz lz4"),
        (
            Apps,
            "exe msi msix appimage apk dmg deb rpm flatpak pkg iso appinstaller msp",
        ),
        (
            Code,
            "rs c cc h cpp go sh ps1 bat js tsx jsx py java yaml yml json md css html xml sql toml swift kt php",
        ),
    ] {
        if has_type(path, types) {
            return kind;
        }
    }
    Other
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum When {
    Site(String),
    Project(String),
    Type(Category),
}
impl When {
    pub fn clean(self) -> Option<Self> {
        match self {
            Self::Site(host) => {
                let host = host.trim().trim_end_matches('.');
                if host.is_empty()
                    || host.len() > 255
                    || host
                        .chars()
                        .any(|c| c.is_control() || c.is_whitespace() || "/\\@:?#%".contains(c))
                {
                    return None;
                }
                let name = Url::parse(&format!("https://{host}/"))
                    .ok()?
                    .host_str()?
                    .to_owned();
                Some(Self::Site(name))
            }
            Self::Project(ref id)
                if id.len() != 24 || !id.bytes().all(|c| c.is_ascii_hexdigit()) =>
            {
                None
            }
            good => Some(good),
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub when: When,
    pub folder: PathBuf,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub revision: u64,
    pub limit: usize,
    pub warn: bool,
    pub rules: Vec<Rule>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            revision: 0,
            limit: 3,
            warn: true,
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Options { limit: usize, warn: bool },
    Pick { when: When },
    Enable { position: usize, enabled: bool },
    First { position: usize },
    Tag { id: u64, project: Option<String> },
}

impl Preferences {
    fn valid(&self) -> bool {
        self.revision < 1 << 53
            && (1..=8).contains(&self.limit)
            && self.rules.len() <= MAX_RULES
            && self.rules.iter().enumerate().all(|(i, r)| {
                r.folder.is_absolute()
                    && r.folder
                        .to_str()
                        .is_some_and(|p| p.len() <= 4096 && !p.chars().any(char::is_control))
                    && r.when.clone().clean().as_ref() == Some(&r.when)
                    && !self.rules[..i].iter().any(|old| old.when == r.when)
            })
    }
    pub(super) fn load(paths: &Paths) -> Option<Self> {
        crate::storage::profiles::read_checked(&paths.root.join(FILE), 512 << 10)
            .ok()
            .map(Option::unwrap_or_default)
            .filter(Self::valid)
    }
    pub fn save(&mut self, mut next: Self, paths: &Paths) -> bool {
        next.revision += 1;
        if !next.valid()
            || crate::storage::write_json_compact(&paths.root.join(FILE), &next).is_err()
        {
            return false;
        }
        *self = next;
        true
    }
    pub fn pick(&mut self, when: When, folder: PathBuf) {
        self.rules.retain(|r| r.when != when);
        self.rules.insert(
            0,
            Rule {
                when,
                folder,
                enabled: true,
            },
        );
    }
    fn destination(&self, url: &str, project: Option<&str>, name: &Path) -> Option<PathBuf> {
        let u = Url::parse(url).ok();
        let host = u
            .as_ref()
            .and_then(|u| u.host_str())
            .map(|s| s.trim_end_matches('.'));
        let kind = category(name);
        self.rules
            .iter()
            .find(|r| {
                r.enabled
                    && match &r.when {
                        When::Site(site) => host == Some(site),
                        When::Project(p) => project == Some(p),
                        When::Type(k) => *k == kind,
                    }
            })
            .map(|r| r.folder.clone())
    }
}
pub struct Plan {
    pub path: PathBuf,
    pub duplicate: bool,
    pub project: Option<String>,
}

fn occupied(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok() || super::partial_exists(path)
}

fn reserved(item: &Download, path: &Path) -> bool {
    #[cfg(windows)]
    {
        super::webview2::same_file(&item.path, path)
    }
    #[cfg(not(windows))]
    {
        item.path == path || super::confirmed(&item.path).as_deref() == Some(path)
    }
}

fn identity(raw: &str) -> Option<Url> {
    if raw.len() > 2048 {
        return None;
    }
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_fragment(None);
    Some(url)
}

impl Downloads {
    pub fn plan(
        &self,
        url: &str,
        suggested: &Path,
        project: Option<String>,
        private: bool,
    ) -> Option<Plan> {
        if self
            .items
            .iter()
            .filter(|d| d.queued && d.private == private)
            .count()
            >= MAX_PENDING
        {
            return None;
        }
        let name = super::clean_name(suggested);
        let folder = if private {
            None
        } else {
            self.preferences
                .destination(url, project.as_deref(), Path::new(&name))
        };
        let dir = if let Some(dir) = folder {
            // A missing removable drive should not silently redirect a project.
            if !dir.is_dir() {
                return None;
            }
            dir
        } else {
            let dir = super::folder()?;
            std::fs::create_dir_all(&dir).ok()?;
            dir
        };
        let base = dir.join(name);
        let taken = |p: &Path| {
            occupied(p)
                || self
                    .items
                    .iter()
                    .any(|d| d.status == Status::Active && reserved(d, p))
        };
        let duplicate = !private
            && self.preferences.warn
            && (occupied(&base)
                || self
                    .items
                    .iter()
                    .any(|d| !d.private && d.status == Status::Active && reserved(d, &base))
                || identity(url).is_some_and(|u| {
                    self.items.iter().any(|d| {
                        !d.private
                            && matches!(d.status, Status::Done | Status::Active)
                            && identity(&d.url).is_some_and(|prev| prev == u)
                            && (d.status == Status::Active || d.path.is_file())
                    })
                }));
        let path = super::unique_by(&base, taken);
        if taken(&path) {
            return None;
        }
        Some(Plan {
            path: super::pending_path(path),
            duplicate,
            project: if private { None } else { project },
        })
    }

    pub fn enqueue(&mut self, id: DownloadId, plan: Plan) {
        if let Some(item) = self.active_mut(id) {
            item.path = plan.path;
            item.duplicate = plan.duplicate;
            item.queued = true;
            item.project = plan.project;
        }
    }

    pub fn confirm(&mut self, id: DownloadId) -> bool {
        let Some(d) = self
            .active_mut(id)
            .filter(|d| d.queued && d.duplicate && !d.private)
        else {
            return false;
        };
        d.duplicate = false;
        true
    }

    pub fn tag(&mut self, id: DownloadId, project: Option<String>) -> bool {
        if let Some(d) = self
            .items
            .iter_mut()
            .find(|d| d.id == id && !d.private && d.status == Status::Done)
        {
            d.project = project;
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn take_ready(&mut self) -> Option<(DownloadId, PathBuf)> {
        let mut active = [0usize, 0];
        for d in &self.items {
            if d.status == Status::Active && !d.queued && !d.disguised {
                active[usize::from(d.private)] += 1;
            }
        }
        let d = self.items.iter_mut().rev().find(|d| {
            d.status == Status::Active
                && d.queued
                && !d.duplicate
                && active[usize::from(d.private)] < self.preferences.limit
        })?;
        d.queued = false;
        Some((d.id, d.path.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::{DownloadEvent, Outcome, next_id};
    fn request(s: &mut Downloads, url: &str, private: bool, duplicate: bool) -> u64 {
        let id = next_id();
        let path = PathBuf::from(format!("file-{id}.zip"));
        s.apply(DownloadEvent::Started {
            id,
            url: url.to_owned(),
            path: path.clone(),
            total: None,
            private,
            tab: None,
            deferred: true,
        });
        s.enqueue(
            id,
            Plan {
                path,
                duplicate,
                project: None,
            },
        );
        id
    }
    #[test]
    fn fifo_ignores_duplicate_prompts_and_separates_private_slots() {
        let mut s = Downloads::default();
        s.preferences.limit = 1;
        let a = request(&mut s, "https://a.test/", false, false);
        let b = request(&mut s, "https://a.test/", false, true);
        let c = request(&mut s, "https://b.test/", false, false);
        let d = request(&mut s, "https://b.test/", true, false);
        assert_eq!(s.take_ready().map(|p| p.0), Some(a));
        assert_eq!(s.take_ready().map(|p| p.0), Some(d));
        assert!(s.take_ready().is_none());
        s.apply(DownloadEvent::Pause {
            id: a,
            paused: true,
            received: None,
        });
        assert!(s.take_ready().is_none());
        s.apply(DownloadEvent::Finished {
            id: a,
            outcome: Outcome::Done,
            path: None,
            received: None,
        });
        assert_eq!(s.take_ready().map(|p| p.0), Some(c));
        assert!(!s.confirm(a));
        assert!(s.confirm(b));
        assert!(s.take_ready().is_none());
        s.preferences.limit = 2;
        assert_eq!(s.take_ready().map(|p| p.0), Some(b));
        assert!(!s.confirm(b));
        assert!(!s.tag(d, None));
        assert!(!s.tag(b, None));
        assert!(s.tag(a, Some("4".repeat(24))));
        assert!(s.get(a).is_some_and(|job| job.project.is_some()));
    }
    #[test]
    fn folder_priority_categories_and_duplicate_names() -> anyhow::Result<()> {
        let mut s = Downloads::default();
        let base =
            std::env::temp_dir().join(format!("silqo-queue-{}-{}", std::process::id(), next_id()));
        let folder = base.join("work");
        std::fs::create_dir_all(&folder)?;
        let pid = "a".repeat(24);
        s.preferences.pick(When::Project(pid.clone()), base.clone());
        s.preferences
            .pick(When::Type(Category::Documents), folder.clone());
        s.preferences
            .pick(When::Site("test.example".into()), base.clone());
        assert!(s.preferences.valid());
        assert_eq!(category(Path::new("x.PdF")), Category::Documents);
        assert_eq!(category(Path::new("A.tar.GZ")), Category::Archives);
        assert_eq!(category(Path::new("photo.Avif")), Category::Images);
        assert_eq!(
            When::Site(" Test.Example. ".into()).clean(),
            Some(When::Site("test.example".into()))
        );
        assert!(When::Site("bad@example.org".into()).clean().is_none());
        let name = Path::new("../Report.pdf");
        let project = Some(pid.clone());
        assert_eq!(
            s.preferences
                .destination("https://test.example/file", Some(&pid), name),
            Some(base.clone())
        );
        let url = "https://sub.test.example/file?lang=en";
        let normal = s
            .plan(url, name, project.clone(), false)
            .ok_or_else(|| anyhow::anyhow!("first plan"))?;
        assert_eq!(normal.path, folder.join("Report.pdf"));
        assert!(!normal.duplicate);
        let id = request(&mut s, url, false, false);
        s.enqueue(id, normal);
        let second = s
            .plan(&format!("{url}#top"), name, project.clone(), false)
            .ok_or_else(|| anyhow::anyhow!("second plan"))?;
        assert!(second.duplicate);
        assert_eq!(second.path, folder.join("Report (1).pdf"));
        s.preferences.warn = false;
        let copy = s
            .plan(url, name, project, false)
            .ok_or_else(|| anyhow::anyhow!("third plan"))?;
        assert!(!copy.duplicate);
        assert_eq!(copy.path, second.path);
        assert!(identity("blob:http://test.example/one").is_none());
        assert_ne!(
            identity(url),
            identity("https://sub.test.example/file?lang=fr")
        );
        Ok(())
    }
}
