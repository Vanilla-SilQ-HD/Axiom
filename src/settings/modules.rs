//! При выборе набора меняются только эти локальные флажки профиля.
//! В течение запуска набор един для всех окон, включая созданные позже.

use crate::{
    ipc::{BatchAction, LibraryAction, UiCmd, WorkAction},
    ui::hotkeys::Hotkey,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modules {
    pub assistant: bool,
    pub sync: bool,
    pub tabs: bool,
    pub projects: bool,
    pub map: bool,
    pub tools: bool,
}

impl Modules {
    pub(super) fn pro() -> Self {
        Self {
            assistant: true,
            sync: true,
            tabs: true,
            projects: true,
            map: true,
            tools: true,
        }
    }

    pub fn accepts(self, cmd: &UiCmd) -> bool {
        match cmd {
            UiCmd::Ai { .. }
            | UiCmd::AiAsk { .. }
            | UiCmd::AiImage { .. }
            | UiCmd::AiNew
            | UiCmd::AiPopOut
            | UiCmd::AgentAsk { .. }
            | UiCmd::AgentConfigure { .. } => self.assistant,
            UiCmd::Sync { .. } | UiCmd::Devices { .. } => self.sync,
            // Переход к результату поиска по открытым вкладкам работает без библиотеки.
            UiCmd::Library {
                action: LibraryAction::Focus { .. },
            } => true,
            UiCmd::Library { .. } => self.tabs,
            UiCmd::PageTool { .. } => self.tools,
            UiCmd::TabBatch { action, .. } => match action {
                BatchAction::Branch { project, .. } => {
                    self.map
                        && if project.is_some() {
                            self.projects
                        } else {
                            self.tabs
                        }
                }
                BatchAction::Group { .. } => self.tabs || self.map,
                _ => self.tabs,
            },
            UiCmd::Work { action } => match action {
                WorkAction::Find { .. } | WorkAction::Dismiss {} => true,
                WorkAction::Alarm { task, .. } => {
                    if *task {
                        self.projects
                    } else {
                        self.tabs
                    }
                }
                WorkAction::Branches {} => self.map && self.tabs,
                WorkAction::OpenBranch { .. } => self.map && self.projects,
                WorkAction::Markdown { project, .. } if project.is_none() => self.tools,
                _ => self.projects,
            },
            _ => true,
        }
    }

    pub fn hotkey(self, action: Hotkey) -> bool {
        match action {
            Hotkey::TabLibrary => self.tabs,
            Hotkey::ToggleAi => self.assistant,
            Hotkey::Projects | Hotkey::Calendar => self.projects,
            Hotkey::Materials => self.tools,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use serde_json::json;

    #[test]
    fn new_profiles_start_light_previous_profiles_keep_existing_features() -> anyhow::Result<()> {
        assert_eq!(Settings::default().modules, Modules::default());
        let old: Settings = serde_json::from_value(json!({"onboarded":true, "sleep_minutes":17}))?;
        assert_eq!(old.modules, Modules::pro());
        let mut next = old;
        for mask in 0..64 {
            let modules = Modules {
                assistant: mask & 1 != 0,
                sync: mask & 2 != 0,
                tabs: mask & 4 != 0,
                projects: mask & 8 != 0,
                map: mask & 16 != 0,
                tools: mask & 32 != 0,
            };
            next.modules = modules;
            let restored: Settings = serde_json::from_value(serde_json::to_value(&next)?)?;
            assert_eq!(restored.modules, modules);
            assert_eq!(restored.sleep_minutes, 17);
        }
        let broken: Settings =
            serde_json::from_value(json!({"modules":{"unknown":true},"sleep_minutes":17}))?;
        assert_eq!(broken.modules, Modules::default());
        assert_eq!(broken.sleep_minutes, 17);
        Ok(())
    }

    #[test]
    fn inactive_features_are_guarded_at_the_ipc_boundary() -> anyhow::Result<()> {
        let lite = Modules::default();
        for input in [
            json!({"cmd":"ai","open":true}),
            json!({"cmd":"sync","action":{"op":"status"}}),
            json!({"cmd":"devices","action":{"op":"show"}}),
            json!({"cmd":"page_tool","action":{"op":"watches"}}),
            json!({"cmd":"work","action":{"op":"show"}}),
            json!({"cmd":"library","action":{"op":"watch","open":true}}),
        ] {
            let command: UiCmd = serde_json::from_value(input)?;
            assert!(!lite.accepts(&command));
            assert!(Modules::pro().accepts(&command));
        }
        assert!(lite.accepts(&serde_json::from_value(
            json!({"cmd":"library","action":{"op":"focus","id":3}})
        )?));
        assert!(lite.hotkey(Hotkey::Palette));
        assert!(!lite.hotkey(Hotkey::Materials));
        assert!(!lite.hotkey(Hotkey::ToggleAi));
        Ok(())
    }
}
