use super::*;
use crate::{
    ipc::{self, UiCmd},
    storage::{bookmarks::Bookmarks, history::History, session::Session},
};

#[test]
fn containers_use_fresh_storage_and_keep_their_role_on_rename() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let base = Paths::open(home.path().join("portable"))?;
    let (main, original) = Profiles::select(base.clone(), DEFAULT)?;
    let normal = main.create("Normal", Language::En, None)?;
    let id = main.create_container("Work", Language::En, None)?;
    let (work, target) = Profiles::select(base.clone(), &id)?;
    assert!(main.is_container(&id));
    assert!(!main.is_container(&normal));
    assert!(!main.is_container(DEFAULT));
    assert!(!main.is_container("../"));
    assert_ne!(original.webview_data(), target.webview_data());
    assert_ne!(original.ai_webview_data(), target.ai_webview_data());
    let settings = Settings::load(&target);
    assert!(settings.adblock_strict);
    assert!(!settings.search_suggest);
    assert!(!settings.restore_tabs);
    assert_eq!(settings.ui_language, Language::En);
    work.rename("Accounts", None)?;
    assert!(main.is_container(&id));
    assert!(
        main.list()?
            .iter()
            .any(|e| e.id == id && e.name == "Accounts")
    );
    assert_eq!(
        main.create("Accounts", Language::En, None),
        Err(Error::Duplicate)
    );
    Ok(())
}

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
    let id = main.create("  Работа  ", old.ui_language, None)?;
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
    assert_eq!(main.create("Race", Language::En, None), Err(Error::Busy));
    drop(reserved);
    assert!(Bookmarks::load(&paths).items().is_empty());
    assert!(Session::load(&paths, &mut Default::default()).is_none());
    let settings = Settings::load(&paths);
    assert_eq!(settings.ui_language, Language::En);
    assert!(!settings.onboarded);
    assert!(settings.home_page.is_empty());

    let mut history = History::load(&paths);
    history.record("https://work.example/", "Team");
    history.save_all(&paths)?;
    assert_eq!(main.list()?[1].name, "Работа");
    work.rename("Office", None)?;
    let (_, reopened) = Profiles::select(base.clone(), &id)?;
    assert_eq!(reopened.root, paths.root);
    assert_eq!(History::load(&reopened).search("work", 10).len(), 1);
    assert!(History::load(&original).search("work", 10).is_empty());
    assert!(Session::load(&original, &mut Default::default()).is_some());
    assert!(Bookmarks::load(&original).contains(&old.home_page));
    assert_eq!(fs::read(original.root.join(crate::settings::FILE))?, saved);
    let other = work.create("Travel", Language::Ru, None)?;
    assert_eq!(main.lookup(&other)?, base.root.join(DIR).join(other));
    assert_eq!(work.lookup(DEFAULT)?, base.root);
    assert_eq!(main.list()?[1].name, "Office");
    // Устаревшее окно не создаёт новый список поверх пропавшего.
    fs::rename(base.root.join(INDEX), base.root.join("backup.json"))?;
    assert_eq!(work.create("Lost", Language::En, None), Err(Error::Missing));
    assert!(!base.root.join(INDEX).exists());
    Ok(())
}

#[test]
fn name_is_not_a_path_and_writes_are_serialized() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let (main, paths) = Profiles::select(Paths::open(home.path().into())?, DEFAULT)?;
    let lock = open_private(&paths.root.join("profiles.lock"))?;
    lock.try_lock()?;
    assert_eq!(main.create("Busy", Language::Ru, None), Err(Error::Busy));
    drop(lock);
    for invalid in [" ", "a\nb", "\u{202e}Spoof", &"ю".repeat(41)] {
        assert_eq!(main.create(invalid, Language::Ru, None), Err(Error::Name));
    }
    for taken in ["ОСНОВНОЙ", "Default"] {
        assert_eq!(
            main.create(taken, Language::En, None),
            Err(Error::Duplicate)
        );
    }
    let id = main.create("../Файлы", Language::Ru, None)?;
    assert!(valid_id(&id));
    assert!(!paths.root.join("Файлы").exists());
    assert_eq!(main.rename(" ../файлы ", None), Err(Error::Duplicate));
    main.rename("Дом", None)?;
    assert_eq!(
        main.create("дом", Language::En, None),
        Err(Error::Duplicate)
    );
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
    assert_eq!(main.startup_choices(), vec![Entry::primary()]);
    assert_eq!(main.list()?, entries);
    assert!(!paths.root.join(DIR).join(id).exists());
    for corrupt in [
        "{",
        "[]",
        r#"[{"id":"default","name":""},{"id":"..","name":"Bad"}]"#,
    ] {
        fs::write(&file, corrupt)?;
        assert!(Profiles::select(paths.clone(), DEFAULT).is_ok());
        assert_eq!(main.startup_choices(), vec![Entry::primary()]);
        assert_eq!(main.create("New", Language::En, None), Err(Error::Storage));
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
    let id = main.create("Work", Language::En, None)?;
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

#[test]
fn preferences_keep_the_preview_9_index_and_follow_the_profile_id() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let paths = Paths::open(home.path().into())?;
    let (main, _) = Profiles::select(paths.clone(), DEFAULT)?;
    let plain = Preferences::default();
    assert_eq!(main.preferences()?, plain);
    assert_eq!(plain.destination("https://example.org"), DEFAULT);
    let first = Look {
        color: "#621af0".into(),
        avatar: "work".into(),
    };
    main.rename("", Some(&first))?;
    assert!(main.list()?[0].name.is_empty());
    assert!(!paths.root.join(INDEX).exists());
    assert_eq!(main.preferences()?.looks[DEFAULT], first);
    let id = main.create("Работа", Language::En, Some(&first))?;
    let index = || fs::read(paths.root.join(INDEX));
    let before = index()?;
    let legacy: Vec<Entry> = serde_json::from_slice(&before)?;
    assert_eq!(legacy[1].id, id);
    let (work, _) = Profiles::select(paths.clone(), &id)?;
    assert_eq!(main.startup_choices(), legacy);
    main.set_target(Target::Startup, ASK)?;
    work.set_target(Target::External, &id)?;
    main.set_site("HTTPS://ExAmple.Org.:443/a?secret=123#part", Some(DEFAULT))?;
    assert_eq!(index()?, before);
    let prefs = work.preferences()?;
    assert_eq!(prefs.looks[&id], first);
    assert_eq!(prefs.startup, ASK);
    assert_eq!(prefs.external, id);
    assert_eq!(prefs.sites, [("example.org".into(), DEFAULT.into())].into());
    assert_eq!(prefs.destination("https://example.org.:8443"), DEFAULT);
    for url in [
        "https://sub.example.org",
        "https://example.org.evil.test",
        "http://myexample.org",
    ] {
        assert_eq!(prefs.destination(url), id);
    }
    let changed = Look {
        color: "#00aabb".into(),
        avatar: "code".into(),
    };
    work.rename("Code", Some(&changed))?;
    main.set_target(Target::Startup, &id)?;
    main.set_site("example.org", Some(&id))?;
    let updated = work.preferences()?;
    assert_eq!(updated.looks[&id], changed);
    assert_eq!(updated.startup, id);
    assert_eq!(updated.external, id);
    assert_eq!(updated.destination("http://example.org/"), id);
    assert_eq!(updated.sites.len(), 1);
    work.set_site("EXAMPLE.ORG", None)?;
    assert!(main.preferences()?.sites.is_empty());
    assert_eq!(main.lookup(&id)?, paths.root.join(DIR).join(&id));
    Ok(())
}

#[test]
fn exact_sites_support_idn_loopback_and_reject_invalid_addresses() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let (main, _) = Profiles::select(Paths::open(home.path().into())?, DEFAULT)?;
    let work = main.create("Work", Language::Ru, None)?;
    for site in ["пример.рф", "127.0.0.1:8080", "[::1]", "localhost"] {
        main.set_site(site, Some(&work))?;
    }
    let prefs = main.preferences()?;
    for url in [
        "https://ПРИМЕР.РФ/",
        "http://xn--e1afmkfd.xn--p1ai/",
        "https://127.0.0.1/",
        "https://[::1]:8000/",
        "http://localhost:9000",
    ] {
        assert_eq!(prefs.destination(url), work, "{url}");
    }
    for invalid in [
        "",
        "*.example.org",
        "bad..name",
        ".example",
        "example.org/path",
        "not a domain",
        "file:///tmp",
        "ftp://example.org",
        "user@example.org",
        "https://user:pass@example.org",
        "example.org:bad",
        "https://example.org\\bad",
        "example.org?x",
        "#fragment",
    ] {
        assert_eq!(
            main.set_site(invalid, Some(&work)),
            Err(Error::Site),
            "{invalid}"
        );
    }
    for invalid in [
        "file:///tmp",
        "silqo://settings",
        "javascript:void(0)",
        "data:text/html,test",
        "http://user:pass@example.org",
        "--install",
        "/tmp/file",
    ] {
        assert!(web_url(invalid).is_none());
        assert_eq!(prefs.destination(invalid), DEFAULT);
    }
    assert_eq!(main.preferences()?, prefs);
    Ok(())
}

#[test]
fn a_full_rule_list_still_allows_changing_the_destination() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let (main, _) = Profiles::select(Paths::open(home.path().into())?, DEFAULT)?;
    let work = main.create("Work", Language::En, None)?;
    let mut prefs = main.preferences()?;
    for i in 0..256 {
        prefs.sites.insert(format!("{i}.example"), DEFAULT.into());
    }
    prefs.save(&main)?;
    assert_eq!(
        main.set_site("extra.example", Some(&work)),
        Err(Error::Limit)
    );
    assert_eq!(main.preferences()?, prefs);
    main.set_site("0.example", Some(&work))?;
    let saved = main.preferences()?;
    assert_eq!(saved.destination("https://0.example"), work);
    assert_eq!(saved.sites.len(), 256);
    Ok(())
}

#[test]
fn invalid_settings_never_overwrite_another_profile_or_its_preferences() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let (main, paths) = Profiles::select(Paths::open(home.path().into())?, DEFAULT)?;
    let id = main.create("A", Language::Ru, None)?;
    let lock = main.lock()?;
    assert_eq!(main.set_target(Target::Startup, ASK), Err(Error::Busy));
    assert_eq!(main.set_site("example.com", Some(&id)), Err(Error::Busy));
    drop(lock);
    for bad in [ASK, "../bad", "0123456789abcdef"] {
        assert_eq!(main.set_target(Target::External, bad), Err(Error::Missing));
        assert_eq!(main.set_site("example.org", Some(bad)), Err(Error::Missing));
    }
    let bad = Look {
        color: "red;url(https://example.org)".into(),
        avatar: "work".into(),
    };
    assert_eq!(main.rename("B", Some(&bad)), Err(Error::Appearance));
    assert_eq!(
        main.create("B", Language::En, Some(&bad)),
        Err(Error::Appearance)
    );
    assert_eq!(main.list()?.len(), 2);
    assert!(main.list()?[0].name.is_empty());
    let file = paths.root.join("profile-preferences.json");
    for corrupt in [
        "{",
        r#"{"startup":"../X"}"#,
        r#"{"external":"ask"}"#,
        r#"{"sites":{"*.example.com":"default"}}"#,
        r#"{"looks":{"default":{"avatar":"file:///x"}}}"#,
    ] {
        fs::write(&file, corrupt)?;
        assert_eq!(main.preferences(), Err(Error::Storage));
        assert_eq!(
            main.set_site("example.org", Some(DEFAULT)),
            Err(Error::Storage)
        );
        assert_eq!(fs::read_to_string(&file)?, corrupt);
        assert!(main.lookup(&id).is_ok());
    }
    Ok(())
}

#[test]
fn profile_commands_accept_only_valid_targets_and_bounded_avatars() {
    for good in [
        r##"{"cmd":"profile_create","name":"Dev","look":{"avatar":"code","color":"#abcdEF"}}"##,
        r#"{"cmd":"profile_open","id":"default","tab":{"id":17,"url":"https://example.org"}}"#,
        r#"{"cmd":"profile_shortcut","id":"0123456789abcdef"}"#,
        r#"{"cmd":"profile_target","target":"startup","id":"ask"}"#,
        r#"{"cmd":"profile_site","site":"example.org","id":null}"#,
    ] {
        assert!(ipc::parse(good).is_ok(), "{good}");
    }
    for bad in [
        r#"{"cmd":"profile_open","id":"default","tab":{"id":17}}"#,
        r#"{"cmd":"profile_shortcut","id":"../x"}"#,
        r#"{"cmd":"profile_target","target":"external","id":"ask"}"#,
        r#"{"cmd":"profile_site","site":"example.org","id":"new"}"#,
        r#"{"cmd":"profile_create","name":"X","look":{"avatar":"https://example.org/"}}"#,
        r#"{"cmd":"profile_rename","name":"X","look":{"color":"red"}}"#,
    ] {
        assert!(ipc::parse(bad).is_err(), "{bad}");
    }
    let photo = |size| Look {
        avatar: format!("data:image/jpeg;base64,/9j/{}", "A".repeat(size)),
        ..Default::default()
    };
    assert!(photo(1024).valid());
    assert!(!photo(24 * 1024).valid());
}
