use super::*;
use crate::{
    ipc::{self, UiCmd},
    storage::{bookmarks::Bookmarks, history::History, session::Session},
};

#[test]
fn existing_data_stays_put_and_new_profile_inherits_only_language() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let base = Paths::open(home.path().join("portable"))?;
    let (main, original) = Profiles::select(base.clone(), DEFAULT)?;
    assert_eq!(original.root, base.root);
    assert!(!base.root.join(INDEX).exists());
    let mut old = Settings::load(&original);
    old.ui_language = Language::En;
    old.home_page = "https://home.example/".into();
    old.onboarded = true;
    old.save(&original)?;
    let saved = fs::read(original.root.join(crate::settings::FILE))?;
    let mut bookmarks = Bookmarks::load(&original);
    bookmarks.toggle(&old.home_page, "Home");
    bookmarks.save(&original)?;
    let session: Session = serde_json::from_str(
        r#"{"tabs":[{"url":"https://home.example/","title":"Home"}],"active":0,"windows":[{"tabs":1}]}"#,
    )?;
    session.save(&original)?;
    let id = main.create("  Работа  ", old.ui_language)?;
    let (work, paths) = Profiles::select(base.clone(), &id)?;
    assert_eq!(paths.root, base.root.join(DIR).join(&id));
    assert_ne!(paths.webview_data(), original.webview_data());
    assert_ne!(paths.ai_webview_data(), original.ai_webview_data());
    let first = crate::instance::claim(&original, &[]);
    let second = crate::instance::claim(&paths, &[]);
    assert!(first.is_some() && second.is_some());
    assert!(original.root.join("instance.json").is_file());
    assert!(paths.root.join("instance.json").is_file());
    assert!(matches!(main.reserve_update(), Err(Error::Busy)));
    assert!(matches!(work.reserve_update(), Err(Error::Busy)));
    drop(second);
    let reserved = main.reserve_update()?;
    assert_eq!(main.create("Race", Language::En), Err(Error::Busy));
    drop(reserved);
    assert!(Bookmarks::load(&paths).items().is_empty());
    assert!(Session::load(&paths).is_none());
    let settings = Settings::load(&paths);
    assert_eq!(settings.ui_language, Language::En);
    assert!(!settings.onboarded);
    assert!(settings.home_page.is_empty());

    let mut history = History::load(&paths);
    history.record("https://work.example/", "Team");
    history.save_all(&paths)?;
    assert_eq!(main.list()?[1].name, "Работа");
    work.rename("Office")?;
    let (_, reopened) = Profiles::select(base.clone(), &id)?;
    assert_eq!(reopened.root, paths.root);
    assert_eq!(History::load(&reopened).search("work", 10).len(), 1);
    assert!(History::load(&original).search("work", 10).is_empty());
    assert!(Session::load(&original).is_some());
    assert!(Bookmarks::load(&original).contains(&old.home_page));
    assert_eq!(fs::read(original.root.join(crate::settings::FILE))?, saved);
    let other = work.create("Travel", Language::Ru)?;
    assert_eq!(main.lookup(&other)?, base.root.join(DIR).join(other));
    assert_eq!(work.lookup(DEFAULT)?, base.root);
    assert_eq!(main.list()?[1].name, "Office");
    // Устаревшее окно не создаёт новый список поверх пропавшего.
    fs::rename(base.root.join(INDEX), base.root.join("backup.json"))?;
    assert_eq!(work.create("Lost", Language::En), Err(Error::Missing));
    assert!(!base.root.join(INDEX).exists());
    Ok(())
}

#[test]
fn name_is_not_a_path_and_writes_are_serialized() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let (main, paths) = Profiles::select(Paths::open(home.path().into())?, DEFAULT)?;
    let lock = open_private(&paths.root.join("profiles.lock"))?;
    lock.try_lock()?;
    assert_eq!(main.create("Busy", Language::Ru), Err(Error::Busy));
    drop(lock);
    for invalid in [" ", "a\nb", "\u{202e}Spoof", &"ю".repeat(41)] {
        assert_eq!(main.create(invalid, Language::Ru), Err(Error::Name));
    }
    for taken in ["ОСНОВНОЙ", "Default"] {
        assert_eq!(main.create(taken, Language::En), Err(Error::Duplicate));
    }
    let id = main.create("../Файлы", Language::Ru)?;
    assert!(valid_id(&id));
    assert!(!paths.root.join("Файлы").exists());
    assert_eq!(main.rename(" ../файлы "), Err(Error::Duplicate));
    main.rename("Дом")?;
    assert_eq!(main.create("дом", Language::En), Err(Error::Duplicate));
    assert_eq!(main.lookup(DEFAULT)?, paths.root);
    assert_eq!(main.list()?.len(), 2);
    Ok(())
}

#[test]
fn missing_directory_or_bad_index_never_switches_to_default() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let paths = Paths::open(home.path().into())?;
    let (main, _) = Profiles::select(paths.clone(), DEFAULT)?;
    let id = "0123456789abcdef";
    assert!(Profiles::select(paths.clone(), id).is_err());
    let file = paths.root.join(INDEX);
    let mut entries = main.list()?;
    entries.push(Entry {
        id: id.into(),
        name: "Missing".into(),
    });
    crate::storage::write_json(&file, &entries)?;
    assert_eq!(main.lookup(id), Err(Error::Missing));
    assert!(!paths.root.join(DIR).join(id).exists());
    for corrupt in [
        "{",
        "[]",
        r#"[{"id":"default","name":""},{"id":"..","name":"Bad"}]"#,
    ] {
        fs::write(&file, corrupt)?;
        assert!(Profiles::select(paths.clone(), DEFAULT).is_ok());
        assert_eq!(main.create("New", Language::En), Err(Error::Storage));
        assert_eq!(fs::read_to_string(&file)?, corrupt);
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn profiles_cannot_be_redirected_and_files_are_private() -> anyhow::Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = tempfile::tempdir()?;
    let (main, paths) = Profiles::select(Paths::open(home.path().into())?, DEFAULT)?;
    let id = main.create("Work", Language::En)?;
    let root = main.lookup(&id)?;
    for item in [&root, &paths.root.join(INDEX), &paths.root.join(DIR)] {
        assert_eq!(item.metadata()?.permissions().mode() & 0o077, 0);
    }
    let target = paths.root.join("other");
    fs::rename(&root, &target)?;
    symlink(target, root)?;
    assert_eq!(main.lookup(&id), Err(Error::Missing));
    Ok(())
}

#[test]
fn profile_argument_survives_internal_restarts_but_not_url_arguments() -> anyhow::Result<()> {
    let id = "0123456789abcdef";
    let arg = Profiles::argument(id).ok_or_else(|| anyhow::anyhow!("no argument"))?;
    assert_eq!(Profiles::argument(DEFAULT), None);
    assert_eq!(crate::profile_id(std::slice::from_ref(&arg))?, id);
    for flag in [
        crate::RELAUNCH_FLAG,
        crate::system::handoff::FLAG,
        crate::update::UPDATED_FLAG,
    ] {
        assert_eq!(crate::profile_id(&[flag.into(), arg.clone()])?, id);
    }
    assert_eq!(
        crate::profile_id(&["https://example.org/".into(), arg])?,
        DEFAULT
    );
    for bad in [
        "--profile",
        "--profile=",
        "--profile=..",
        "--profile=C:/",
        "--profile=absent",
    ] {
        assert!(crate::profile_id(&[bad.into()]).is_err());
    }
    assert!(matches!(
        ipc::parse(r#"{"cmd":"profile_list"}"#),
        Ok(UiCmd::ProfileList)
    ));
    assert!(matches!(
        ipc::parse(r#"{"cmd":"profile_open","id":"0123456789abcdef"}"#),
        Ok(UiCmd::ProfileOpen { .. })
    ));
    assert!(ipc::parse(r#"{"cmd":"profile_open","id":"../other"}"#).is_err());
    assert!(ipc::parse(r#"{"cmd":"profile_delete","id":"default"}"#).is_err());
    Ok(())
}
