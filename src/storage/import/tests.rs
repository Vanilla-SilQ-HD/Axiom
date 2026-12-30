use super::*;
use crate::{
    settings::Settings,
    storage::{bookmarks::Bookmarks, history::History},
    tabs::omnibox::Engine,
};
use serde_json::json;

fn profiles() -> Result<(tempfile::TempDir, PathBuf, Paths)> {
    let dir = tempfile::tempdir()?;
    let old = dir.path().join("Axiom");
    fs::create_dir(&old)?;
    let paths = Paths::open(dir.path().join("Silqo"))?;
    Ok((dir, old, paths))
}

#[test]
fn axiom_import_is_selective_read_only_and_repeatable() -> Result<()> {
    let (_temp, old, paths) = profiles()?;
    assert!(axiom::profile(old.clone()).is_none());
    let source = json!([
        {"title":"Original", "url":"https://existing.example/"},
        {"title":"Docs", "url":"https://docs.example/", "folder":"Панель закладок / Работа", "added":7},
        {"title":"Duplicate", "url":"https://docs.example/"},
        {"title":"Internal", "url":"axiom://settings"},
        {"title":"Local", "url":"file:///local"},
        {"title":"Invalid", "url":"https://"},
        {"title":"Credentials", "url":"https://user:pass@example.org/"}
    ]).to_string();
    fs::write(old.join("bookmarks.json"), format!("\u{feff}{source}"))?;
    fs::write(old.join("history.json"), "corrupt")?;
    fs::write(old.join("settings.json"), "{")?;
    let items = Selection {
        history: false,
        ..Selection::default()
    };
    assert!(axiom::profile(old.clone()).is_some());
    assert!(axiom::read(&old, &paths, Selection::default()).is_err());
    assert_eq!(fs::read_to_string(old.join("history.json"))?, "corrupt");
    assert!(!old.join("history.json.bad").exists());
    let mut bookmarks = Bookmarks::default();
    bookmarks.toggle("https://existing.example/", "Keep");
    let mut history = History::default();
    let mut settings = Settings::default();
    for added in [1, 0] {
        let data = axiom::read(&old, &paths, items)?;
        assert!(data.history.is_empty() && data.settings.is_none());
        let mut report = Report::default();
        data.save(
            &paths,
            &mut bookmarks,
            &mut history,
            &mut settings,
            &mut report,
        )?;
        assert_eq!(report.bookmarks, added);
        assert_eq!(bookmarks.items().len(), 2);
    }
    let reloaded = Bookmarks::load(&paths);
    assert_eq!(reloaded.items()[0].title, "Keep");
    assert_eq!(reloaded.items()[1].title, "Docs");
    assert_eq!(reloaded.items()[1].added, 7);
    assert_eq!(reloaded.items()[1].folder, "Панель закладок / Работа");
    assert!(!paths.root.join("history.json").exists());
    assert!(!paths.root.join("settings.json").exists());
    assert_eq!(
        fs::read_to_string(old.join("bookmarks.json"))?,
        format!("\u{feff}{source}")
    );
    assert!(axiom::read(&paths.root, &paths, items).is_err());
    Ok(())
}

#[test]
fn axiom_preferences_use_an_allowlist_and_leave_silqo_controls_alone() -> Result<()> {
    let (_temp, old, paths) = profiles()?;
    fs::write(
        old.join("settings.json"),
        json!({
            "appearance":{"mode":"light", "accent":"#ff6633", "layout":"side", "oled":true,
                "customCss":"ignored", "fontSize":3000, "bgImage":999, "windowIcon":"polar"},
            "search_engine":"google", "search_custom":"https://untrusted.example/%s",
            "restore_tabs":false, "start_maximized":true, "newtab_single":false,
            "usage_stats":true, "crash_reports":true, "helper_ai":true, "proxy_on":true,
            "home_page":"https://untrusted.example", "onboarded":true, "ui_language":"en",
            "download_dir":"untrusted", "check_updates":false, "beta":false
        })
        .to_string(),
    )?;
    let items = Selection {
        bookmarks: false,
        history: false,
        settings: true,
    };
    assert_eq!(axiom::available(&old), items);
    let mut settings = Settings::default();
    let mut expected = settings.clone();
    expected.appearance = serde_json::from_value(json!({
        "mode":"light", "accent":"#ff6633","layout":"side","oled":true
    }))?;
    expected.search_engine = Engine::Google;
    expected.restore_tabs = false;
    expected.start_maximized = true;
    expected.newtab_single = false;
    let mut report = Report::default();
    axiom::read(&old, &paths, items)?.save(
        &paths,
        &mut Bookmarks::default(),
        &mut History::default(),
        &mut settings,
        &mut report,
    )?;
    assert!(report.settings);
    assert_eq!(settings, expected);
    assert_eq!(Settings::load(&paths), expected);
    assert!(!paths.root.join("history.json").exists());
    assert!(!paths.root.join("bookmarks.json").exists());
    fs::write(
        old.join("settings.json"),
        r#"{"search_engine":"custom","appearance":{"mode":"bad","layout":"invalid","accent":"bad"}}"#,
    )?;
    let mut repeat = Report::default();
    axiom::read(&old, &paths, items)?.save(
        &paths,
        &mut Bookmarks::default(),
        &mut History::default(),
        &mut settings,
        &mut repeat,
    )?;
    assert!(!repeat.settings);
    assert_eq!(settings, expected);
    Ok(())
}

#[test]
fn imports_only_newest_that_fit_without_displacing_local_history() -> Result<()> {
    let (_temp, old, paths) = profiles()?;
    let mut history = History::default();
    let existing = (0..MAX_HISTORY - 1)
        .map(|i| Entry {
            url: format!("https://example.org/{i}"),
            title: "Keep".into(),
            visits: 1,
            last: 1,
        })
        .collect();
    assert_eq!(history.merge(existing), (MAX_HISTORY - 1, 0));
    fs::write(
        old.join("history.json"),
        json!([
            {"url":"https://old.example/", "title":"Older", "visits":1, "last":3},
            {"url":"javascript:alert(1)", "title":"Bad", "visits":12, "last":10},
            {"url":"https://example.org/0", "title":"Replace", "visits":3, "last":8},
            {"url":"https://new.example/", "title":"New", "visits":5, "last":7},
            {"url":"https://new.example/", "title":"Earlier", "visits":1, "last":2}
        ])
        .to_string(),
    )?;
    let items = Selection {
        bookmarks: false,
        ..Default::default()
    };
    for added in [1, 0] {
        let mut report = Report::default();
        axiom::read(&old, &paths, items)?.save(
            &paths,
            &mut Bookmarks::default(),
            &mut history,
            &mut Settings::default(),
            &mut report,
        )?;
        assert_eq!((report.history, report.skipped), (added, 1));
    }
    let reloaded = History::load(&paths);
    assert_eq!(reloaded.len(), MAX_HISTORY);
    assert_eq!(
        reloaded
            .get("https://example.org/0")
            .map(|e| e.title.as_str()),
        Some("Keep")
    );
    assert_eq!(
        reloaded
            .get("https://new.example/")
            .map(|e| (e.visits, e.last)),
        Some((5, 7))
    );
    assert!(reloaded.get("https://old.example/").is_none());
    Ok(())
}

#[test]
fn failed_save_reports_only_durable_imports() -> Result<()> {
    let (_temp, old, paths) = profiles()?;
    fs::write(
        old.join("history.json"),
        r#"[{"url":"https://b.example/","title":"B","visits":1,"last":3}]"#,
    )?;
    fs::write(
        old.join("bookmarks.json"),
        r#"[{"url":"https://a.example/","title":"A"}]"#,
    )?;
    fs::create_dir(paths.root.join("history.json"))?;
    let mut history = History::default();
    let mut report = Report::default();
    let data = axiom::read(&old, &paths, Selection::default())?;
    assert!(
        data.save(
            &paths,
            &mut Bookmarks::default(),
            &mut history,
            &mut Settings::default(),
            &mut report
        )
        .is_err()
    );
    assert_eq!((report.bookmarks, report.history), (1, 0));
    assert!(Bookmarks::load(&paths).contains("https://a.example/"));
    assert_eq!(history.len(), 0);
    Ok(())
}

#[test]
fn chromium_reads_only_requested_categories_and_uses_discovered_profile() -> Result<()> {
    let (_temp, root, paths) = profiles()?;
    let dir = root.join("Profile 3");
    fs::create_dir(&dir)?;
    fs::write(
        dir.join("Bookmarks"),
        json!({"roots":{"bookmark_bar":{"type":"folder",
        "children":[{"type":"url","name":"Example","url":"https://example.org/"}]}}})
        .to_string(),
    )?;
    fs::write(dir.join("History"), b"not a database")?;
    assert_eq!(chromium::profile(&root).map(|p| p.dir), Some(dir.clone()));
    let (bookmarks, history) = chromium::read(
        &dir,
        &paths,
        Selection {
            history: false,
            ..Default::default()
        },
    )?;
    assert_eq!(bookmarks.len(), 1);
    assert!(history.is_empty());
    assert_eq!(fs::read(dir.join("History"))?, b"not a database");
    let edge = root.join("Default");
    fs::create_dir(&edge)?;
    fs::write(edge.join("Bookmarks"), "[")?;
    let db = rusqlite::Connection::open(edge.join("History"))?;
    db.execute_batch("CREATE TABLE urls(url TEXT,title TEXT,visit_count INTEGER,last_visit_time INTEGER,hidden INTEGER);
        INSERT INTO urls VALUES ('https://edge.example/', 'Example', 3, 13300000000000000, 0);")?;
    drop(db);
    let (bookmarks, history) = chromium::read(
        &edge,
        &paths,
        Selection {
            bookmarks: false,
            ..Default::default()
        },
    )?;
    assert!(bookmarks.is_empty());
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].visits, 3);
    assert!(chromium::read(&edge, &paths, Selection::default()).is_err());
    Ok(())
}
