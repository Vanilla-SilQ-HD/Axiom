//! Папка профиля и простые JSON-файлы: настройки, сессия, история.

pub mod app_links;
pub mod archive;
pub mod backup;
pub mod bookmarks;
pub mod history;
pub mod import;
pub mod notebook;
pub mod notices;
pub mod offline;
pub mod passwords;
pub mod permissions;
pub mod pinned;
pub mod profiles;
pub mod projects;
pub mod recovery;
pub mod reminders;
pub mod session;
pub mod study;
pub mod sync;
pub mod tab_library;
pub mod trash;
pub mod watches;
pub mod zoom;

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow};
use directories::ProjectDirs;
use serde::{Serialize, de::DeserializeOwned};

#[derive(Debug, Clone)]
pub struct Paths {
    /// Корень профиля: `%LOCALAPPDATA%\Silqo\data` на Windows.
    pub root: PathBuf,
}

impl Paths {
    /// `SILQO_PROFILE=<папка>` — отдельный профиль (портативный режим, тесты).
    pub fn resolve() -> Result<Self> {
        Self::open(Self::profile_root(std::env::var_os("SILQO_PROFILE"))?)
    }

    // Не используем AXIOM_PROFILE и не переносим данные старых установок при запуске.
    fn profile_root(portable: Option<std::ffi::OsString>) -> Result<PathBuf> {
        if let Some(dir) = portable.filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(dir));
        }
        Ok(ProjectDirs::from("", "", "Silqo")
            .ok_or_else(|| anyhow!("не найдена домашняя папка пользователя"))?
            .data_local_dir()
            .to_path_buf())
    }

    /// Создаёт папку профиля или закрывает от чужих уже существующую.
    fn open(root: PathBuf) -> Result<Self> {
        private_dir(&root)
            .with_context(|| format!("не удалось создать папку профиля {}", root.display()))?;
        owner::close_root(&root);
        Ok(Self { root })
    }

    /// Данные WebView вкладок (куки, кэш), на Linux также интерфейса.
    pub fn webview_data(&self) -> PathBuf {
        self.root.join("webview")
    }

    /// Linux: свои куки, хранилище и кэш панели ИИ — отдельно от вкладок
    /// (на Windows это профиль [`crate::ai_panel::PROFILE`] в общей папке WebView2).
    /// Не `ai-*`: такие папки остались от прежнего прокси для ИИ, и их удаляет
    /// [`drop_ai_data`].
    pub fn ai_webview_data(&self) -> PathBuf {
        self.root.join("webview-ai")
    }
}

/// Убрать ненужную больше папку профиля (данные движка прежних версий) в фоне:
/// в ней бывают тысячи файлов, а запуск ждать не должен.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn drop_dir(dir: PathBuf) {
    if !dir.is_dir() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("silqo-old-data".into())
        .spawn(move || {
            if let Err(err) = fs::remove_dir_all(&dir) {
                eprintln!("не удалось убрать {}: {err}", dir.display());
            }
        });
}

/// Убирает в фоне папки `ai-*`: там жила панель ИИ со своим прокси, пока он был
/// отдельным. Теперь панель в общей папке `webview`, а эти — по сотне мегабайт.
/// Не вышло (папку ещё держит уходящий WebView2) — попробуем при следующем запуске.
pub fn drop_ai_data(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let old: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("ai-"))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    if old.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("silqo-ai-data".into())
        .spawn(move || {
            for dir in old {
                if let Err(err) = fs::remove_dir_all(&dir) {
                    eprintln!("не удалось убрать {}: {err}", dir.display());
                }
            }
        });
}

/// Больше этого JSON из профиля не читаем. Настоящие файлы — килобайты,
/// история на 5000 адресов — около мегабайта; подложенный файл в гигабайт
/// (или ссылка на `/dev/zero`) забрал бы всю память ещё до запуска окна.
const MAX_JSON: u64 = 32 << 20;

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    ReadGuard::default().load(path)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadGuard {
    blocked: bool,
}

impl ReadGuard {
    pub fn load<T: DeserializeOwned>(&mut self, path: &Path) -> Option<T> {
        self.load_limited(path, MAX_JSON)
    }

    fn load_limited<T: DeserializeOwned>(&mut self, path: &Path, limit: u64) -> Option<T> {
        match read_profile_json(path, limit) {
            Ok(data) => data,
            Err(err) => {
                self.blocked = true;
                eprintln!("Не удалось прочитать {}: {err}", path.display());
                None
            }
        }
    }

    pub fn check(self) -> Result<()> {
        anyhow::ensure!(
            !self.blocked,
            "При запуске файл профиля не удалось прочитать"
        );
        Ok(())
    }
}

/// Отсутствующий файл можно создать, а временно недоступный нельзя затирать
/// значениями по умолчанию, даже если к моменту записи блокировка уже снята.
fn read_profile_json<T: DeserializeOwned>(path: &Path, limit: u64) -> io::Result<Option<T>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Ожидался файл профиля"));
    }
    let mut bytes = Vec::new();
    if metadata.len() <= limit {
        // Один буфер с запасом на проверку конца файла. Он может вырасти после metadata().
        bytes.reserve_exact(metadata.len() as usize + 1);
        file.take(limit + 1).read_to_end(&mut bytes)?;
    }
    let parsed = if metadata.len() > limit || bytes.len() as u64 > limit {
        eprintln!("{}: больше {} КиБ, не читаем", path.display(), limit >> 10);
        None
    } else {
        // Блокнот сохраняет UTF-8 с BOM — serde_json такое не принимает.
        let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        serde_json::from_slice(json).ok()
    };
    if parsed.is_none() {
        // Битый или огромный файл (сбой питания, опечатка при ручной правке) иначе
        // молча заменился бы пустым при следующем сохранении. Откладываем его в сторону.
        preserve_invalid(path)?;
    }
    Ok(parsed)
}

fn preserve_invalid(path: &Path) -> io::Result<()> {
    // Резервируем имя без замены прежнего файла. Одновременно читать профиль
    // могут и другие процессы. При любом сбое оставляем исходный файл на месте.
    for index in 0..100 {
        let target = if index == 0 {
            path.with_extension("json.bad")
        } else {
            path.with_extension(format!("json.bad.{index}"))
        };
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        owner::file_mode(&mut options);
        match options.open(&target) {
            Ok(slot) => {
                drop(slot);
                return fs::rename(path, target);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::other(
        "Нет свободного имени для повреждённого файла",
    ))
}

/// Атомарная запись: сначала во временный файл, затем переименование.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_bytes(path, &serde_json::to_vec_pretty(value)?)
}

/// То же без отступов: для больших файлов, которые руками не правят (история).
pub fn write_json_compact<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_bytes(path, &serde_json::to_vec(value)?)
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    write_limited(path, bytes, MAX_JSON)
}

fn write_limited(path: &Path, bytes: &[u8], limit: u64) -> Result<()> {
    // В том числе после импорта: такой файл загрузчик отбросил бы при перезапуске.
    anyhow::ensure!(
        bytes.len() as u64 <= limit,
        "Данные превышают предел размера JSON"
    );
    // Старый .tmp после сбоя (в том числе ссылка) и незавершённую запись
    // другого потока не трогаем. create_new резервирует имя атомарно.
    let mut tmp = path.with_extension("json.tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    owner::file_mode(&mut options);
    let mut file = match options.open(&tmp) {
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let suffix = getrandom::u64().map_err(|_| anyhow!("Нет имени для временного файла"))?;
            tmp = path.with_extension(format!("json.{suffix:016x}.tmp"));
            options.open(&tmp)
        }
        other => other,
    }
    .with_context(|| format!("запись {}", tmp.display()))?;
    // При ошибке записи или замены освобождаем только свою временную копию.
    let mut tmp = tempfile::TempPath::try_from_path(tmp)?;
    file.write_all(bytes)
        .with_context(|| format!("запись {}", tmp.display()))?;
    // Без этого после сбоя питания переименование может пережить данные,
    // и на месте файла окажется пустой или обнулённый.
    file.sync_all()
        .with_context(|| format!("запись {}", tmp.display()))?;
    drop(file);
    #[cfg(windows)]
    let replaced = retry_replace(|| fs::rename(&tmp, path));
    #[cfg(not(windows))]
    let replaced = fs::rename(&tmp, path);
    replaced.with_context(|| format!("замена {}", path.display()))?;
    tmp.disable_cleanup(true);
    Ok(())
}

#[cfg(windows)]
fn retry_replace(mut replace: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    // Короткое чтение без FILE_SHARE_DELETE даёт 32 для временного файла
    // и 5 для целевого. Повторяем только замену, сохраняя исходный файл.
    let mut result = replace();
    for ms in [2, 8] {
        match &result {
            Err(err) if matches!(err.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                result = replace();
            }
            _ => break,
        }
    }
    result
}

/// Папка в профиле, которую видит только владелец: на Unix `0700`.
/// Недостающие родительские папки создаются как обычно — их права не наше дело.
/// Уже существующую папку не трогаем (корень профиля закрывает [`Paths::resolve`]).
pub fn private_dir(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut builder = fs::DirBuilder::new();
    owner::dir_mode(&mut builder);
    match builder.create(path) {
        // Папку только что создал кто-то ещё (второй экземпляр браузера).
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        result => result,
    }
}

/// Файл в профиле, который читает только владелец: на Unix `0600`.
/// Существующий файл обрезается, как у [`fs::File::create`]. Символьную ссылку
/// на Linux не открываем (`O_NOFOLLOW`): запись не уйдёт в чужой файл.
pub fn create_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    owner::file_mode(&mut options);
    let file = options.open(path)?;
    // Режим при открытии действует только на новый файл, а этот мог остаться
    // с прежними правами.
    owner::fix_file(&file);
    Ok(file)
}

/// То же без обрезки: файл, который держит другой процесс (замок профиля).
pub fn open_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    owner::file_mode(&mut options);
    let file = options.open(path)?;
    owner::fix_file(&file);
    Ok(file)
}

/// Права «только владелец». На Windows профиль лежит в `%LOCALAPPDATA%`, и его
/// и так закрывают права папки пользователя: там ничего не меняем.
///
/// На Linux куки WebKitGTK лежат в профиле открытым текстом, а домашняя папка
/// бывает открыта другим пользователям (`0755`), и профиль можно вынести
/// на общий диск (`SILQO_PROFILE`). Поэтому папки профиля — `0700`,
/// наши файлы — `0600`. Ошибки смены прав молча пропускаем: на флешке с FAT
/// права не меняются вовсе, а профиль должен работать и там.
#[cfg(unix)]
mod owner {
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        path::Path,
    };

    const DIR: u32 = 0o700;
    const FILE: u32 = 0o600;
    /// Права группы и остальных.
    const OTHERS: u32 = 0o077;
    /// Sticky-бит: папка общая по замыслу, как `/tmp`.
    const STICKY: u32 = 0o1000;

    pub fn dir_mode(builder: &mut fs::DirBuilder) {
        builder.mode(DIR);
    }

    pub fn file_mode(options: &mut fs::OpenOptions) {
        options.mode(FILE);
        #[cfg(target_os = "linux")]
        options.custom_flags(libc::O_NOFOLLOW);
    }

    pub fn fix_file(file: &fs::File) {
        if file
            .metadata()
            .is_ok_and(|meta| meta.permissions().mode() & OTHERS != 0)
        {
            let _ = file.set_permissions(fs::Permissions::from_mode(FILE));
        }
    }

    /// Профиль, созданный прежними версиями (`0755`), закрываем при запуске.
    /// Только сам корень, не родителей. Общую папку со sticky-битом не трогаем,
    /// даже если `SILQO_PROFILE` указывает прямо на неё.
    pub fn close_root(root: &Path) {
        let Ok(meta) = fs::metadata(root) else {
            return;
        };
        let mode = meta.permissions().mode();
        if meta.is_dir() && mode & OTHERS != 0 && mode & STICKY == 0 {
            let _ = fs::set_permissions(root, fs::Permissions::from_mode(DIR));
        }
    }
}

#[cfg(not(unix))]
mod owner {
    use std::{fs, path::Path};

    pub fn dir_mode(_builder: &mut fs::DirBuilder) {}

    pub fn file_mode(_options: &mut fs::OpenOptions) {}

    pub fn fix_file(_file: &fs::File) {}

    pub fn close_root(_root: &Path) {}
}

/// Текущее время в секундах Unix.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn silqo_profile_is_separate_from_axiom() -> anyhow::Result<()> {
        let Some(old) = ProjectDirs::from("", "", "Axiom") else {
            return Ok(());
        };
        let root = Paths::profile_root(None)?;
        assert_ne!(root, old.data_local_dir());
        #[cfg(windows)]
        assert!(root.ends_with(r"Silqo\data"));
        #[cfg(target_os = "linux")]
        assert!(root.ends_with("silqo"));
        assert_eq!(Paths::profile_root(Some("".into()))?, root);
        let portable = root.join("test-portable");
        assert_eq!(
            Paths::profile_root(Some(portable.clone().into_os_string()))?,
            portable
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn replace_survives_short_windows_file_locks() -> anyhow::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("journal.json");
        let tmp = path.with_extension("json.tmp");
        for lock in [&tmp, &path] {
            fs::write(&path, "old")?;
            fs::write(&tmp, "new")?;
            let mut reader = Some(fs::OpenOptions::new().read(true).share_mode(1).open(lock)?);
            let mut attempts = 0;
            retry_replace(|| {
                attempts += 1;
                let result = fs::rename(&tmp, &path);
                if let Some(handle) = reader.take() {
                    assert!(result.is_err());
                    drop(handle);
                    assert_eq!(fs::read(&path)?, b"old");
                }
                result
            })?;
            assert!((2..=3).contains(&attempts));
            assert_eq!(fs::read(&path)?, b"new");
        }
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)?;
        assert!(write_json(&path, &42).is_err());
        drop(reader);
        assert_eq!(fs::read(&path)?, b"new");
        let mut attempts = 0;
        let missing = retry_replace(|| {
            attempts += 1;
            Err(io::Error::from(io::ErrorKind::NotFound))
        });
        assert!(missing.is_err());
        assert_eq!(attempts, 1);
        Ok(())
    }

    #[test]
    fn repeated_damage_preserves_each_copy_and_restores_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("settings.json");
        let mut guard = ReadGuard::default();
        for bad in [b"first".as_slice(), b"second", b"third"] {
            fs::write(&file, bad)?;
            assert!(guard.load::<Vec<String>>(&file).is_none());
            guard.check()?;
            assert!(!file.exists());
        }
        assert_eq!(fs::read(file.with_extension("json.bad"))?, b"first");
        assert_eq!(fs::read(file.with_extension("json.bad.1"))?, b"second");
        assert_eq!(fs::read(file.with_extension("json.bad.2"))?, b"third");
        write_json(&file, &vec![7])?;
        assert_eq!(guard.load::<Vec<u8>>(&file), Some(vec![7]));
        Ok(())
    }

    #[test]
    fn a_failed_read_never_authorizes_replacing_the_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::open(dir.path().join("profile"))?;
        let file = paths.root.join("settings.json");
        fs::create_dir(&file)?;
        let blocked = crate::settings::Settings::load(&paths);
        fs::rename(&file, paths.root.join("busy"))?;
        fs::write(&file, br#"{"ui_language":"en","onboarded":true}"#)?;
        assert!(blocked.save(&paths).is_err());
        let next = crate::settings::Settings::load(&paths);
        assert!(next.onboarded);
        next.save(&paths)?;
        assert!(!file.with_extension("json.bad").exists());
        Ok(())
    }

    #[test]
    fn unavailable_profile_lists_are_not_overwritten_after_unlock() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::open(dir.path().join("profile"))?;
        let names = [
            "pinned_sites.json",
            "hidden_sites.json",
            zoom::FILE,
            permissions::FILE,
            app_links::FILE,
        ];
        for name in names {
            fs::create_dir(paths.root.join(name))?;
        }
        let mut pinned = pinned::Pinned::load(&paths);
        let mut history = history::History::load(&paths);
        let zoom = zoom::SiteZoom::load(&paths);
        let permissions = permissions::Permissions::load(&paths);
        let links = app_links::AppLinks::load(&paths);
        for name in names {
            fs::rename(
                paths.root.join(name),
                paths.root.join(format!("{name}.busy")),
            )?;
            fs::write(paths.root.join(name), b"original")?;
        }
        pinned.merge_pins(Vec::new());
        assert!(pinned.save(&paths).is_err());
        assert!(
            history
                .update_hidden(&paths, "https://example.test/", true)
                .is_err()
        );
        assert!(zoom.save(&paths).is_err());
        assert!(permissions.save(&paths).is_err());
        assert!(links.save(&paths).is_err());
        for name in names {
            assert_eq!(fs::read(paths.root.join(name))?, b"original");
        }
        Ok(())
    }

    #[test]
    fn busy_tmp_and_failed_commit_do_not_truncate_other_writers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("session.json");
        let busy = path.with_extension("json.tmp");
        fs::write(&busy, b"still writing")?;
        write_json(&path, &123)?;
        assert_eq!(fs::read(&busy)?, b"still writing");
        assert!(write_limited(&path, b"too large", 3).is_err());
        assert_eq!(fs::read(&path)?, b"123");
        let locked = dir.path().join("bookmarks.json");
        fs::create_dir(&locked)?;
        assert!(write_json(&locked, &789).is_err());
        assert!(locked.is_dir());
        assert!(!locked.with_extension("json.tmp").exists());
        Ok(())
    }

    #[test]
    fn interrupted_session_read_blocks_the_default_until_a_clean_load() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::open(dir.path().join("profile"))?;
        let file = paths.root.join("session.json");
        let mut guard = ReadGuard::default();
        assert!(session::Session::load(&paths, &mut guard).is_none());
        guard.check()?;
        fs::create_dir(&file)?;
        assert!(session::Session::load(&paths, &mut guard).is_none());
        fs::rename(&file, paths.root.join("busy"))?;
        fs::write(
            &file,
            br#"{"tabs":[{"url":"https://example.test/","title":"Keep"}],"active":0}"#,
        )?;
        assert!(guard.check().is_err());
        let mut restart = ReadGuard::default();
        assert!(
            session::Session::load(&paths, &mut restart).is_some_and(|s| s.tabs[0].title == "Keep")
        );
        restart.check()
    }

    #[test]
    fn huge_file_is_set_aside() {
        let root = std::env::temp_dir().join(format!("axiom-json-huge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let file = root.join("history.json");
        let mut big = vec![b' '; (MAX_JSON + 1) as usize];
        big[0] = b'[';
        big[MAX_JSON as usize] = b']';
        fs::write(&file, &big).unwrap();
        drop(big);
        let read: Option<Vec<u8>> = read_json(&file);
        let aside = root.join("history.json.bad").exists();
        let _ = fs::remove_dir_all(&root);
        assert!(read.is_none());
        assert!(
            aside,
            "огромный файл должен уйти в .json.bad, а не пропасть"
        );
    }

    #[test]
    fn stale_tmp_is_replaced() {
        let root = std::env::temp_dir().join(format!("axiom-json-tmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let file = root.join("settings.json");
        fs::write(root.join("settings.json.tmp"), b"old").unwrap();
        #[cfg(unix)]
        let victim = {
            // Ссылка на месте временного файла: запись не должна уйти в чужой файл.
            let victim = root.join("victim");
            fs::write(&victim, b"keep").unwrap();
            let _ = fs::remove_file(root.join("settings.json.tmp"));
            std::os::unix::fs::symlink(&victim, root.join("settings.json.tmp")).unwrap();
            victim
        };
        write_json(&file, &vec![1, 2, 3]).unwrap();
        let back: Option<Vec<u8>> = read_json(&file);
        #[cfg(unix)]
        let untouched = fs::read(&victim).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(back, Some(vec![1, 2, 3]));
        #[cfg(unix)]
        assert_eq!(untouched, b"keep");
    }

    #[test]
    fn broken_file_is_set_aside() {
        let root = std::env::temp_dir().join(format!("axiom-json-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let file = root.join("settings.json");
        let _ = fs::write(&file, b"{\"onboarded\": tru");
        let read: Option<serde_json::Value> = read_json(&file);
        let bad = fs::read(root.join("settings.json.bad")).unwrap_or_default();
        let gone = !file.exists();
        assert!(write_json(&file, &serde_json::json!({ "a": 1 })).is_ok());
        let back: Option<serde_json::Value> = read_json(&file);
        let _ = fs::remove_dir_all(&root);
        assert!(read.is_none());
        assert!(gone);
        assert_eq!(bad, b"{\"onboarded\": tru");
        assert_eq!(back, Some(serde_json::json!({ "a": 1 })));
    }

    #[test]
    fn profile_is_created_with_parents() {
        let base = std::env::temp_dir().join(format!("axiom-private-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("nested").join("profile");
        let paths = Paths::open(root.clone());
        let engine = root.join("webview");
        let engine_ok = private_dir(&engine).is_ok() && private_dir(&engine).is_ok();
        let file = root.join("settings.json");
        let written = write_json(&file, &serde_json::json!({ "a": 1 })).is_ok()
            && write_json(&file, &serde_json::json!({ "a": 2 })).is_ok();
        let back: Option<serde_json::Value> = read_json(&file);
        let tmp_left = root.join("settings.json.tmp").exists();
        // На месте папки — файл: это ошибка, а не «папка уже есть».
        let blocked = root.join("blocked");
        let _ = fs::write(&blocked, b"x");
        let blocked_err = private_dir(&blocked).is_err();
        let _ = fs::remove_dir_all(&base);
        assert!(paths.is_ok_and(|p| p.root == root));
        assert!(engine_ok);
        assert!(written);
        assert_eq!(back, Some(serde_json::json!({ "a": 2 })));
        assert!(!tmp_left);
        assert!(blocked_err);
    }

    #[cfg(unix)]
    #[test]
    fn profile_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        fn mode(path: &Path) -> u32 {
            fs::metadata(path)
                .map(|m| m.permissions().mode() & 0o7777)
                .unwrap_or(0)
        }
        let base = std::env::temp_dir().join(format!("axiom-owner-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(&base);

        // Новый профиль и всё, что пишем в него сами.
        let fresh = base.join("fresh");
        let opened = Paths::open(fresh.clone()).is_ok();
        let engine = fresh.join("webview");
        let _ = private_dir(&engine);
        let file = fresh.join("instance.json");
        let _ = write_json(&file, &serde_json::json!({ "port": 1 }));
        // `.tmp`, оставшийся от сбоя с открытыми правами, тоже закрывается.
        let stale = fresh.join("history.json.tmp");
        let _ = fs::write(&stale, b"old");
        let _ = fs::set_permissions(&stale, fs::Permissions::from_mode(0o644));
        let _ = write_json(&fresh.join("history.json"), &serde_json::json!([]));
        let fresh_modes = (
            mode(&fresh),
            mode(&engine),
            mode(&file),
            mode(&fresh.join("history.json")),
        );

        // Профиль прежних версий: корень закрывается, родитель — нет.
        let parent = base.join("shared");
        let old = parent.join("axiom");
        let _ = fs::create_dir_all(&old);
        let _ = fs::set_permissions(&parent, fs::Permissions::from_mode(0o755));
        let _ = fs::set_permissions(&old, fs::Permissions::from_mode(0o755));
        let reopened = Paths::open(old.clone()).is_ok();
        let old_modes = (mode(&parent), mode(&old));

        // Общую папку со sticky-битом (как `/tmp`) не трогаем.
        let common = base.join("common");
        let _ = fs::create_dir_all(&common);
        let _ = fs::set_permissions(&common, fs::Permissions::from_mode(0o1777));
        let common_ok = Paths::open(common.clone()).is_ok();
        let common_mode = mode(&common);

        let _ = fs::set_permissions(&common, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&base);
        assert!(opened && reopened && common_ok);
        assert_eq!(fresh_modes, (0o700, 0o700, 0o600, 0o600));
        assert_eq!(old_modes, (0o755, 0o700));
        assert_eq!(common_mode, 0o1777);
    }
}
