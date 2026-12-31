//! Общие настройки хранятся отдельно. Preview 9 читает profiles.json строго,
//! а именам, в отличие от идентификаторов, разрешено меняться.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use url::Url;

use super::{DEFAULT, Error, Profiles, Result, read_checked, valid_id, write_bytes};

const FILE: &str = "profile-preferences.json";
const MAX_BYTES: u64 = 4 << 20;
const MAX_RULES: usize = 256;
pub const ASK: &str = "ask";

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    pub color: String,
    /// Инициалы, встроенный значок или уменьшенная фотография без пути к оригиналу.
    pub avatar: String,
}

impl Look {
    pub fn valid(&self) -> bool {
        let color = self.color.is_empty()
            || self
                .color
                .strip_prefix('#')
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        let avatar = matches!(
            self.avatar.as_str(),
            "" | "initial" | "profile" | "home" | "work" | "globe" | "star" | "code" | "heart"
        ) || self
            .avatar
            .strip_prefix("data:image/jpeg;base64,")
            .is_some_and(|data| {
                data.len() <= 24 * 1024
                    && data.starts_with("/9j/")
                    && data.len().is_multiple_of(4)
                    && data
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            });
        color && avatar
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Startup,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub startup: String,
    pub external: String,
    pub sites: BTreeMap<String, String>,
    pub looks: BTreeMap<String, Look>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            startup: DEFAULT.into(),
            external: DEFAULT.into(),
            sites: BTreeMap::new(),
            looks: BTreeMap::new(),
        }
    }
}

pub fn web_url(input: &str) -> Option<Url> {
    let url = Url::parse(input).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

// Сопоставляем только узел, без пути и порта. Url приводит IDN к ASCII.
// Никаких сравнений по подстроке или неявных правил на все поддомены.
fn site(input: &str) -> Result<String> {
    let text = input.trim();
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err(Error::Site);
    }
    let url = if text.contains("://") {
        web_url(text)
    } else {
        if text.contains(['/', '?', '#', '@']) {
            return Err(Error::Site);
        }
        web_url(&format!("https://{text}"))
    }
    .ok_or(Error::Site)?;
    let host = url.host_str().ok_or(Error::Site)?;
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.len() > 253
        || (!host.starts_with('[')
            && host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
    {
        return Err(Error::Site);
    }
    Ok(host.into())
}

impl Preferences {
    fn valid(&self) -> bool {
        (self.startup == ASK || valid_id(&self.startup))
            && valid_id(&self.external)
            && self.sites.len() <= MAX_RULES
            && self
                .sites
                .iter()
                .all(|(host, id)| valid_id(id) && site(host).as_ref() == Ok(host))
            && self
                .looks
                .iter()
                .all(|(id, look)| valid_id(id) && look.valid())
    }

    pub fn destination(&self, input: &str) -> &str {
        let Some(url) = web_url(input) else {
            return DEFAULT;
        };
        let host = url.host_str().unwrap_or_default();
        let host = host.strip_suffix('.').unwrap_or(host);
        self.sites.get(host).unwrap_or(&self.external)
    }

    pub(super) fn save(&self, profiles: &Profiles) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Storage);
        }
        write_bytes(&profiles.base.root.join(FILE), &bytes).map_err(|_| Error::Storage)
    }
}

impl Profiles {
    pub fn preferences(&self) -> Result<Preferences> {
        let prefs =
            read_checked::<Preferences>(&self.base.root.join(FILE), MAX_BYTES)?.unwrap_or_default();
        if !prefs.valid() {
            return Err(Error::Storage);
        }
        Ok(prefs)
    }

    pub fn set_target(&self, target: Target, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        if !matches!(target, Target::Startup) || id != ASK {
            self.lookup(id)?;
        }
        let mut prefs = self.preferences()?;
        match target {
            Target::Startup => prefs.startup = id.into(),
            Target::External => prefs.external = id.into(),
        }
        prefs.save(self)
    }

    pub fn set_site(&self, input: &str, id: Option<&str>) -> Result<()> {
        let host = site(input)?;
        let _lock = self.lock()?;
        let mut prefs = self.preferences()?;
        if let Some(id) = id {
            self.lookup(id)?;
            prefs.sites.insert(host, id.into());
            if prefs.sites.len() > MAX_RULES {
                return Err(Error::Limit);
            }
        } else {
            prefs.sites.remove(&host);
        }
        prefs.save(self)
    }
}
