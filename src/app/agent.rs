//! Настройки подключения и ответы модели принадлежат интерфейсу Silqo.
//! Приватные окна не получают конфигурацию и не инициируют запросы.

use super::{App, windows};
use crate::{
    agent::{Job, Output, Reply},
    ipc::ToUi,
};

impl App {
    pub(super) fn push_agent_config(&self) {
        if !self.modules.assistant {
            return;
        }
        let config = self.assistant.view();
        for win in &self.wins {
            if !win.private && self.only.is_none_or(|id| id == win.id) {
                windows::send_ui(&win.ui, &ToUi::AgentConfig { config: &config });
            }
        }
    }

    pub(super) fn agent_request(&self, id: u32, revision: u32, job: Job) {
        let win = self.win();
        let result = if win.private || !self.settings.helper_ai {
            Err("off")
        } else if revision != self.assistant.revision {
            Err("changed")
        } else {
            self.assistant.start(win.id, id, job, &self.events)
        };
        if let Err(error) = result {
            self.send(&ToUi::AgentReply {
                id,
                reply: None,
                error: Some(error),
            });
        }
    }

    pub(super) fn on_agent(&mut self, reply: Reply) {
        if self.win_by(reply.win).is_none_or(|w| w.private) {
            return;
        }
        let result = if !self.settings.helper_ai || reply.revision != self.assistant.revision {
            Err("changed")
        } else {
            match reply.result {
                Ok(Output::Saved(config)) => {
                    self.assistant.save(&self.paths.root, config).map(|()| {
                        self.push_agent_config();
                        serde_json::Value::Bool(true)
                    })
                }
                Ok(Output::Data(data)) => Ok(data),
                Err(error) => Err(error),
            }
        };
        if let Some(win) = self.win_by(reply.win) {
            windows::send_ui(
                &win.ui,
                &ToUi::AgentReply {
                    id: reply.id,
                    reply: result.as_ref().ok(),
                    error: result.as_ref().err().copied(),
                },
            );
        }
    }
}
