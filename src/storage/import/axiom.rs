//! У Axiom и Silqo до Preview 6 одна папка. Не открываем её как профиль
//! Silqo: это изменило бы права, а повреждённые файлы были бы переименованы.
use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Imported, Profile, Selection, foreign_json, is_web};
use crate::{settings::Settings, storage::Paths, tabs::omnibox::Engine};

pub(super) fn roots() -> Vec<PathBuf> {
    directories::ProjectDirs::from("", "", "Axiom")
        .map(|dirs| dirs.data_local_dir().to_owned())
        .into_iter()
        .collect()
}

pub(super) fn available(dir: &Path) -> Selection {
    let present = |name| fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.is_file());
    Selection {
        bookmarks: present("bookmarks.json"),
        history: present("history.json"),
        settings: present(crate::settings::FILE),
    }
}

pub(super) fn profile(dir: PathBuf) -> Option<Profile> {
    let files = available(&dir);
    (files.bookmarks || files.history || files.settings).then(|| Profile {
        dir,
        name: String::new(),
    })
}

pub(super) fn read(dir: &Path, paths: &Paths, items: Selection) -> Result<Imported> {
    ensure!(
        dir.canonicalize().context(super::PROFILE_ERROR)?
            != paths.root.canonicalize().context(super::PROFILE_ERROR)?,
        "Это текущий профиль Silqo"
    );
    let files = available(dir);
    let mut result = Imported::default();
    if items.bookmarks && files.bookmarks {
        result.bookmarks =
            foreign_json(&dir.join("bookmarks.json")).context("Не удалось прочитать закладки")?;
        result.bookmarks.retain(|b| {
            is_web(&b.url) && b.folder.len() <= 4096 && b.folder.split(" / ").count() <= 256
        });
    }
    if items.history && files.history {
        result.history =
            foreign_json(&dir.join("history.json")).context("Не удалось прочитать историю")?;
        result.history.retain(|entry| is_web(&entry.url));
    }
    if items.settings && files.settings {
        let mut prefs: Preferences = foreign_json(&dir.join(crate::settings::FILE))
            .context("Не удалось прочитать настройки")?;
        prefs.appearance.retain(|k, v| allowed(k, v));
        result.settings = Some(prefs);
    }
    Ok(result)
}

/// Только известные поля. Не переносим ключи, сетевые разрешения, адреса
/// сервисов, произвольный CSS, локальные пути и состояние первого запуска.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Preferences {
    appearance: Map<String, Value>,
    search_engine: Option<Engine>,
    restore_tabs: Option<bool>,
    start_maximized: Option<bool>,
    newtab_single: Option<bool>,
}

pub(in crate::storage) fn allowed(key: &str, value: &Value) -> bool {
    let number = |max| value.as_f64().is_some_and(|n| (0.0..=max).contains(&n));
    let s = value.as_str().unwrap_or_default();
    match key {
        "mode" => matches!(s, "dark" | "light" | "system"),
        "preset" => matches!(s, "graphite" | "paper" | "moss" | "sand" | "void" | "dusk"),
        "layout" => matches!(s, "one" | "two" | "side"),
        "barPos" => matches!(s, "top" | "bottom"),
        "sidePosition" => matches!(s, "left" | "right"),
        "sideDensity" => matches!(s, "compact" | "normal" | "roomy"),
        "sideWidth" => value.as_f64().is_some_and(|n| (228.0..=420.0).contains(&n)),
        "sideFold" => matches!(s, "icons" | "hide"),
        "deskStart" => matches!(s, "bookmarks" | "notes" | "reading"),
        "showDesk" | "sideFilter" | "sideFree" => value.is_boolean(),
        "accent" => crate::ipc::parse_hex(s).is_some(),
        "oled" | "tabTitles" | "bookmarksBar" => value.is_boolean(),
        "hue" => number(360.0),
        "tint" => number(0.06),
        "radius" => number(18.0),
        "fontSize" => value.as_f64().is_some_and(|n| (11.0..=15.0).contains(&n)),
        _ => false,
    }
}

impl Preferences {
    pub fn apply(self, target: &mut Settings) {
        target.appearance.extend(self.appearance);
        if let Some(engine) = self.search_engine.filter(|v| *v != Engine::Custom) {
            target.search_engine = engine;
        }
        if let Some(v) = self.restore_tabs {
            target.restore_tabs = v;
        }
        if let Some(v) = self.start_maximized {
            target.start_maximized = v;
        }
        if let Some(v) = self.newtab_single {
            target.newtab_single = v;
        }
    }
}
