//! Помощник Silqo. У подключения нет адреса по умолчанию. Настройки и
//! ключи отделены от общих настроек Axiom и от данных менеджера паролей.
mod api;
mod protocol;

use std::{path::Path, sync::Arc, thread};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tao::event_loop::EventLoopProxy;
use zeroize::Zeroizing;

use crate::{
    events::UserEvent,
    storage::{
        self,
        passwords::{AssistantKey, Secret},
    },
    tabs::WinId,
};

pub const MAX_BODY: usize = 24 * 1024;
const FILE: &str = "silqo-assistant.json";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Deserialize)]
pub struct Edit {
    pub url: String,
    pub model: String,
    pub key: Secret,
    reuse: bool,
    remember: bool,
    commands: bool,
    share_tabs: bool,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Config {
    url: String,
    model: String,
    commands: bool,
    share_tabs: bool,
    needs_key: bool,
    protected: Option<AssistantKey>,
    #[serde(skip)]
    session: Option<Secret>,
}

/// В интерфейс возвращаем только описание подключения. Даже зашифрованный
/// ключ никогда не включаем в сообщения об изменении настроек.
#[derive(Debug, Serialize)]
pub struct View<'a> {
    url: &'a str,
    model: &'a str,
    commands: bool,
    share_tabs: bool,
    key_state: &'static str,
    revision: u32,
}

impl Config {
    fn key(&self) -> Result<Zeroizing<String>> {
        let value = if let Some(key) = &self.session {
            Zeroizing::new(key.expose().to_owned())
        } else if let Some(saved) = &self.protected {
            saved.reveal(&self.url).map_err(|_| "storage")?
        } else if self.needs_key {
            return Err("missing");
        } else {
            Zeroizing::new(String::new())
        };
        api::validate_key(&value)?;
        Ok(value)
    }

    fn edit(&self, edit: Edit, models: bool) -> Result<Output> {
        let url = api::normalize(&edit.url)?;
        let model = edit.model.trim();
        if !models && !api::valid_model(model) {
            return Err("model");
        }
        let mut key = if edit.reuse {
            if self.url != url || !edit.key.expose().is_empty() {
                return Err("changed");
            }
            self.key()?
        } else {
            Zeroizing::new(edit.key.take())
        };
        api::validate_key(&key)?;
        if models {
            let list = api::request(&url, &key, None)?;
            return Ok(Output::Data(protocol::models(list)?));
        }
        let needs_key = !key.is_empty();
        let protected = if needs_key && edit.remember {
            Some(
                AssistantKey::protect(&url, &key, self.protected.as_ref())
                    .map_err(|_| "storage")?,
            )
        } else {
            None
        };
        Ok(Output::Saved(Config {
            url,
            model: model.to_owned(),
            commands: edit.commands,
            share_tabs: edit.commands && edit.share_tabs,
            needs_key,
            protected,
            session: (needs_key && !edit.remember)
                .then(|| Secret::from_string(std::mem::take(&mut *key))),
        }))
    }

    fn ask(&self, body: &str) -> Result<Output> {
        if self.url.is_empty() || !api::valid_model(&self.model) {
            return Err("off");
        }
        let url = api::normalize(&self.url)?;
        if url != self.url {
            return Err("url");
        }
        let (payload, chat) = protocol::messages(body, &self.model, self.share_tabs)?;
        if !chat && !self.commands {
            return Err("commands");
        }
        let key = self.key()?;
        let reply = api::request(&url, &key, Some(&payload))?;
        Ok(Output::Data(protocol::answer(&reply, chat)?))
    }
}

pub enum Job {
    Ask(String),
    Configure { edit: Edit, models: bool },
}

pub enum Output {
    Saved(Config),
    Data(Value),
}

pub struct Reply {
    pub win: WinId,
    pub id: u32,
    pub revision: u32,
    pub result: Result<Output>,
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentReply")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
pub struct Client {
    config: Arc<Config>,
    pub revision: u32,
}

impl Client {
    pub fn load(root: &Path) -> Self {
        let config = storage::read_json::<Config>(&root.join(FILE)).unwrap_or_default();
        Self {
            config: Arc::new(config),
            revision: 1,
        }
    }

    pub fn view(&self) -> View<'_> {
        let c = &self.config;
        View {
            url: &c.url,
            model: &c.model,
            commands: c.commands,
            share_tabs: c.commands && c.share_tabs,
            key_state: if c.protected.is_some() {
                "saved"
            } else if c.session.is_some() {
                "session"
            } else if c.needs_key {
                "missing"
            } else {
                "none"
            },
            revision: self.revision,
        }
    }

    pub fn save(&mut self, root: &Path, config: Config) -> Result<()> {
        storage::write_json(&root.join(FILE), &config).map_err(|_| "write")?;
        self.config = Arc::new(config);
        self.invalidate();
        Ok(())
    }

    // Не применять действия от прежней модели после смены настроек.
    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn start(
        &self,
        win: WinId,
        id: u32,
        job: Job,
        events: &EventLoopProxy<UserEvent>,
    ) -> Result<()> {
        let events = events.clone();
        let config = Arc::clone(&self.config);
        let revision = self.revision;
        thread::Builder::new()
            .name("silqo-assistant".into())
            .spawn(move || {
                let result = match job {
                    Job::Ask(body) => config.ask(&body),
                    Job::Configure { edit, models } => config.edit(edit, models),
                };
                let _ = events.send_event(UserEvent::Agent(Reply {
                    win,
                    id,
                    revision,
                    result,
                }));
            })
            .map_err(|_| "net")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(key: &str) -> Edit {
        Edit {
            url: "https://one.example/v1".into(),
            model: "my-model".into(),
            key: key.into(),
            remember: false,
            reuse: false,
            commands: false,
            share_tabs: false,
        }
    }

    #[test]
    fn session_key_never_reaches_disk_or_ui() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut client = Client::load(dir.path());
        let draft = edit("demo-key");
        assert!(!format!("{draft:?}").contains("demo-key"));
        let Ok(Output::Saved(next)) = client.config.edit(draft, false) else {
            panic!()
        };
        assert!(client.save(dir.path(), next).is_ok());
        assert_eq!(client.view().key_state, "session");
        assert!(!serde_json::to_string(&client.view())?.contains("demo-key"));
        assert!(!std::fs::read_to_string(dir.path().join(FILE))?.contains("demo-key"));
        let reloaded = Client::load(dir.path());
        assert_eq!(reloaded.view().key_state, "missing");
        assert!(matches!(reloaded.config.key(), Err("missing")));
        Ok(())
    }

    #[test]
    fn text_only_blocks_commands_and_tab_sharing() {
        let mut draft = edit("");
        draft.share_tabs = true;
        let Ok(Output::Saved(config)) = Config::default().edit(draft, false) else {
            panic!()
        };
        assert!(!config.share_tabs);
        let body = r#"{"v":1,"q":"open","chat":false,"turns":[],"more":[]}"#;
        assert!(matches!(config.ask(body), Err("commands")));
    }

    #[test]
    fn never_reuse_key_for_other_url_even_for_discovery() {
        let mut change = edit("");
        change.reuse = true;
        change.url = "https://two.example/v1".into();
        let config = Config {
            url: "https://one.example/v1".into(),
            ..Config::default()
        };
        assert!(matches!(config.edit(change, true), Err("changed")));
        assert!(matches!(Config::default().ask("{}"), Err("off")));
    }
}
