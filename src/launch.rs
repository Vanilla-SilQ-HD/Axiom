//! Выбор профиля до чтения сессии, открытия движка и захвата instance.lock.
use std::process::{Child, Command};

use anyhow::Result;

use crate::storage::{
    Paths,
    profiles::{ASK, DEFAULT, Preferences, Profiles, valid_id},
};

pub const SAFE: &str = "--safe-mode";
pub const NORMAL: &str = "--resume-normal";

/// Новый каталог на каждый диагностический запуск. Из исходного профиля
/// берём только язык. В том числе cookies и хранилища движка остаются отдельно.
pub fn diagnostic(
    language: crate::ui::Language,
) -> Result<(
    tempfile::TempDir,
    Profiles,
    Paths,
    crate::settings::Settings,
)> {
    let temp = tempfile::Builder::new().prefix("silqo-safe-").tempdir()?;
    crate::storage::private_dir(temp.path())?;
    let (profiles, paths) = Profiles::select(
        Paths {
            root: temp.path().to_owned(),
        },
        DEFAULT,
    )?;
    let settings = crate::settings::Settings::diagnostic(language);
    Ok((temp, profiles, paths, settings))
}

/// В том числе для основного профиля. Пустая команда снова показала бы
/// выбор при запуске или применила бы к переданной вкладке чужое правило.
pub fn spawn(id: &str, urls: &[String]) -> std::io::Result<Child> {
    if !valid_id(id) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Command::new(std::env::current_exe()?)
        .arg(format!("--profile={id}"))
        .args(urls)
        .spawn()
}

fn automatic(args: &[String]) -> bool {
    args.first()
        .is_none_or(|s| !s.starts_with("--") || s == "--")
}

/// В пределах профиля сохраняем порядок аргументов и передаём их одним запуском.
fn groups<'a>(prefs: &'a Preferences, urls: &[String]) -> Vec<(&'a str, Vec<String>)> {
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    for url in urls {
        let id = prefs.destination(url);
        if let Some((_, batch)) = groups.iter_mut().find(|(target, _)| *target == id) {
            batch.push(url.clone());
        } else {
            groups.push((id, vec![url.clone()]));
        }
    }
    groups
}

pub fn select(args: &[String], urls: &[String]) -> Result<Option<(Profiles, Paths)>> {
    // Перезапуск, передача новой версии, ярлык и ручной выбор всегда важнее правил.
    if !automatic(args) {
        return crate::selected(args).map(Some);
    }
    let base = Paths::resolve()?;
    let (main, _) = Profiles::select(base.clone(), DEFAULT)?;
    let prefs = match main.preferences() {
        Ok(prefs) => prefs,
        // Даже при повреждении настроек надо оставить доступ к основному профилю.
        // Внешние ссылки при этом не открываем под другим аккаунтом.
        Err(_) if urls.is_empty() => Preferences::default(),
        Err(e) => return Err(e.into()),
    };
    if urls.is_empty() {
        if prefs.startup != ASK
            && let Ok(selected) = Profiles::select(base.clone(), &prefs.startup)
        {
            return Ok(Some(selected));
        }
        // Если папка недоступна, пусть человек выберет профиль сам.
        // Для внешних ссылок и явного --profile замены не допускаем.
        crate::app::profile_picker::show(main, &base, prefs)?;
        return Ok(None);
    }
    let batches = groups(&prefs, urls);
    if batches.len() > 1 {
        for (id, _) in &batches {
            main.lookup(id)?;
        }
        // Короткий процесс-диспетчер сразу завершится, reaper унаследует детей.
        for (id, batch) in batches {
            drop(spawn(id, &batch)?);
        }
        return Ok(None);
    }
    let id = batches.first().map_or(DEFAULT, |(id, _)| *id);
    Ok(Some(Profiles::select(base, id)?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn diagnostic_directory_never_reuses_data() -> anyhow::Result<()> {
        use crate::ui::Language;
        let (_a, _, first, prefs) = super::diagnostic(Language::En)?;
        let (_b, _, second, _) = super::diagnostic(Language::Ru)?;
        assert_ne!(first.root, second.root);
        assert!(first.root.is_dir() && !first.webview_data().exists());
        assert_eq!(prefs.ui_language, Language::En);
        assert!(
            prefs.onboarded
                && !prefs.check_updates
                && !prefs.password_manager
                && !prefs.proxy_on
                && !prefs.restore_tabs
        );
        assert_eq!(
            crate::profile_id(&[super::SAFE.into(), "--profile=default".into()])?,
            super::DEFAULT
        );
        Ok(())
    }

    use super::*;

    #[test]
    fn only_plain_launch_and_links_use_preferences() {
        assert!(automatic(&[]));
        assert!(automatic(&[
            "https://example.test/".into(),
            "--profile=default".into()
        ]));
        for flag in [
            "--profile=default",
            "--profile=0123456789abcdef",
            crate::RELAUNCH_FLAG,
            crate::system::handoff::FLAG,
            crate::update::UPDATED_FLAG,
        ] {
            assert!(!automatic(&[flag.into(), "https://example.test/".into()]));
        }
    }

    #[test]
    fn independent_batches_keep_order_and_do_not_route_files() {
        let work = "0123456789abcdef";
        let home = "abcdef0123456789";
        let prefs = Preferences {
            startup: ASK.into(),
            external: home.into(),
            sites: [("example.org".into(), work.into())].into(),
            ..Default::default()
        };
        let args = [
            "https://example.org/a",
            "https://other.example/",
            "https://example.org/b",
            "file:///test",
            "http://example.org:8080/a",
        ]
        .map(String::from);
        assert_eq!(
            groups(&prefs, &args),
            vec![
                (
                    work,
                    vec![args[0].clone(), args[2].clone(), args[4].clone()]
                ),
                (home, vec![args[1].clone()]),
                (DEFAULT, vec![args[3].clone()]),
            ]
        );
    }
}
