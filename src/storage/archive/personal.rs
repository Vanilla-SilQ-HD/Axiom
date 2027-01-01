//! Дополнительные настройки сохраняются только в защищённой копии Silqo.
//! Публичный JSON, импорт из Axiom и протокол Sync остаются прежними.
use crate::{settings::Settings, storage::import::axiom::allowed, system::power::Energy};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Personal {
    memory_saver: bool,
    energy_saver: Energy,
    appearance: Map<String, Value>,
}

pub(in crate::storage) fn palette(key: &str, value: &Value) -> bool {
    let s = value.as_str().unwrap_or_default();
    let number = |max| value.as_f64().is_some_and(|n| (0.0..=max).contains(&n));
    match key {
        "mode" | "hue" | "tint" | "accent" | "oled" | "radius" | "fontSize" => allowed(key, value),
        "font" => matches!(s, "system" | "rounded" | "mono"),
        "gap" => number(14.0),
        "bgKind" => matches!(s, "theme" | "color" | "gradient" | "image"),
        "bgColor" | "bgFrom" | "bgTo" => crate::ipc::parse_hex(s).is_some(),
        "bgVia" | "colTab" | "colOmni" | "colText" | "colIcons" => {
            value.is_string() && (s.is_empty() || crate::ipc::parse_hex(s).is_some())
        }
        "bgAngle" => number(360.0),
        "bgDim" => number(0.8),
        "bgNewtab" => value.is_boolean(),
        "glassBlur" => number(40.0),
        "glass" | "depth" => number(1.0),
        "wallFit" => matches!(s, "cover" | "contain"),
        "wallX" | "wallY" => number(100.0),
        _ => false,
    }
}

fn order(value: &Value, options: &[&str]) -> bool {
    value.as_array().is_some_and(|a| {
        !a.is_empty()
            && a.len() <= options.len()
            && a.iter().enumerate().all(|(i, v)| {
                v.as_str().is_some_and(|s| options.contains(&s)) && !a[..i].contains(v)
            })
    })
}

fn theme(value: &Value) -> bool {
    value.as_object().is_some_and(|p| {
        p.len() == 2
            && p.get("name").and_then(Value::as_str).is_some_and(|s| {
                !s.trim().is_empty()
                    && s.encode_utf16().count() <= 40
                    && !s.chars().any(char::is_control)
            })
            && p.get("values")
                .and_then(Value::as_object)
                .is_some_and(|v| !v.is_empty() && v.iter().all(|(k, v)| palette(k, v)))
    })
}

pub(in crate::storage) fn portable(key: &str, value: &Value) -> bool {
    match key {
        "myThemes" => value
            .as_array()
            .is_some_and(|v| v.len() <= 12 && v.iter().all(theme)),
        "actsOrder" => order(
            value,
            &[
                "dl", "ext", "net", "ai", "tasks", "history", "sync", "palette", "desk", "library",
                "profiles", "set",
            ],
        ),
        "barOrder" => order(value, &["nav", "tabs", "omni", "acts"]),
        "widgetOrder" => order(
            value,
            &[
                "today", "project", "article", "later", "tasks", "reading", "notes", "zone",
            ],
        ),
        "controlSize" => value
            .as_u64()
            .is_some_and(|v| (85..=125).contains(&v) && v % 5 == 0),
        "homeToday" | "compactChrome" | "homeProject" | "homeArticle" | "homeLater"
        | "homeClock" | "homeDate" | "homeSearch" | "homeTiles" | "homeLinks" | "homeResources"
        | "homeReading" | "homeNotes" | "showNav" | "showAiBtn" | "showTasks" | "showHistory"
        | "showSync" | "showLibrary" => value.is_boolean(),
        "shortcuts" => value
            .as_str()
            .is_some_and(crate::ui::hotkeys::valid_mapping),
        "homeZone" => value.as_str().is_some_and(|s| {
            s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'_'))
        }),
        _ => !allowed(key, value) && palette(key, value),
    }
}

impl Personal {
    pub(super) fn collect(settings: &Settings) -> Self {
        Self {
            memory_saver: settings.memory_saver,
            energy_saver: settings.energy_saver,
            appearance: settings
                .appearance
                .iter()
                .filter(|(k, v)| portable(k, v))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    pub(super) fn valid(&self) -> bool {
        self.appearance.iter().all(|(k, v)| portable(k, v))
    }

    pub(super) fn apply(mut self, settings: &mut Settings) {
        // Файл обоев привязан к устройству. Не включаем пустой фон в другом профиле.
        if self.appearance.get("bgKind").and_then(Value::as_str) == Some("image") {
            self.appearance.remove("bgKind");
        }
        settings.appearance.extend(self.appearance);
        settings.memory_saver = self.memory_saver;
        settings.energy_saver = self.energy_saver;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_known_appearance_keys_are_portable() -> anyhow::Result<()> {
        let settings: Settings = serde_json::from_value(json!({
            "memory_saver": true, "energy_saver": "battery",
            "appearance": {
            "shortcuts":"AYGFB", "myThemes":[{"name":"Sky","values":{"accent":"#decade","mode":"dark"}}],
            "actsOrder":["sync","desk","set"], "homeZone":"America/New_York", "homeNotes":true,
            "customCss":"not portable", "bgImage":999, "bgKind":"image", "wallY":80, "proxy":"sensitive"
            }
        }))?;
        let data = Personal::collect(&settings);
        assert!(data.valid());
        assert!(!data.appearance.contains_key("customCss"));
        assert!(!data.appearance.contains_key("proxy"));
        assert!(!data.appearance.contains_key("bgImage"));
        let mut target = Settings::default();
        data.apply(&mut target);
        assert_eq!(target.appearance["myThemes"][0]["name"], "Sky");
        assert_eq!(target.appearance["wallY"], 80);
        assert_eq!(target.appearance["shortcuts"], "AYGFB");
        assert!(!target.appearance.contains_key("bgKind"));
        assert!(target.memory_saver);
        assert_eq!(target.energy_saver, Energy::Battery);
        assert!(!portable("actsOrder", &json!(["set", "set"])));
        assert!(!portable(
            "myThemes",
            &json!([{"name":"x","values":{"customCss":"hidden"}}])
        ));
        assert!(!portable("shortcuts", &json!("ABCDE")));
        Ok(())
    }
}
