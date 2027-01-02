//! Регистрация в Windows по схеме «Registered Applications»:
//! <https://learn.microsoft.com/windows/win32/shell/default-programs>

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow};
use windows_registry::{CURRENT_USER, Key};

use super::{install_path, same_file};

use crate::ui::DISPLAY_NAME;

// Своя регистрация. Ранее установленные Axiom и Preview 5 остаются независимыми.
const APP_ID: &str = "Silqo";
const URL_PROGID: &str = "SilqoURL";
const HTML_PROGID: &str = "SilqoHTML";
const PDF_PROGID: &str = "SilqoPDF";
const PDF_OPEN_WITH: &str = r"Software\Classes\.pdf\OpenWithProgids";
const CLIENT_KEY: &str = r"Software\Clients\StartMenuInternet\Silqo";

/// Копирует себя в `%LOCALAPPDATA%\Programs\Silqo`, создаёт ярлык и регистрирует браузер.
pub fn install() -> Result<PathBuf> {
    let current = std::env::current_exe().context("не найден путь к silqo.exe")?;
    let target = install_path().ok_or_else(|| anyhow!("не найдена папка LOCALAPPDATA"))?;
    if !same_file(&current, &target) {
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).context("не удалось создать папку установки")?;
        }
        super::refresh::stage(&current, &target)?
            .persist(&target)
            .context(
                "не удалось скопировать silqo.exe — закройте установленную копию и повторите",
            )?;
    }
    // fs::copy (CopyFileExW) переносит и потоки NTFS, с ними — метку «скачано из
    // интернета» (Zone.Identifier) с файла из «Загрузок». С ней Windows на каждом
    // запуске установленной копии спрашивала «Не удаётся проверить издателя».
    // Снимаем и тогда, когда «Установить» нажали в уже установленной копии.
    strip_web_mark(&target);
    reregister(&target)?;
    Ok(target)
}

/// Снимает с файла метку «скачано из интернета» (поток `Zone.Identifier`, Mark of the
/// Web). Метки нет — ничего не делает. Только для файлов, которые Silqo сам положил
/// в свою папку: установленной копии и её обновления.
pub fn strip_web_mark(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    match fs::remove_file(&stream) {
        Ok(()) => eprintln!("снята метка «из интернета»: {}", path.display()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => eprintln!(
            "не удалось снять метку «из интернета» с {}: {err}",
            path.display()
        ),
    }
}

/// Регистрация и ярлык для установленного exe.
pub fn reregister(exe: &Path) -> Result<()> {
    register(CURRENT_USER, exe)?;
    associations_changed();
    shortcut(exe)
}

fn associations_changed() {
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

    // SAFETY: для SHCNE_ASSOCCHANGED оба указателя должны быть пустыми.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Ссылки открывает именно этот exe (после `--uninstall` регистрации нет).
pub fn is_registered(exe: &Path) -> bool {
    let quoted = format!("\"{}\"", exe.display()).to_lowercase();
    CURRENT_USER
        .open(format!(r"Software\Classes\{URL_PROGID}\shell\open\command"))
        .and_then(|key| key.get_string(""))
        .is_ok_and(|command| command.to_lowercase().starts_with(&quoted))
}

fn register_class(user: &Key, exe: &Path, progid: &str, name: &str) -> Result<()> {
    let exe = exe.display();
    let icon = format!("\"{exe}\",0");
    let key = user.create(format!(r"Software\Classes\{progid}"))?;
    key.set_string("", name)?;
    if progid == URL_PROGID {
        key.set_string("URL Protocol", "")?;
    }
    key.create("DefaultIcon")?.set_string("", &icon)?;
    key.create(r"shell\open\command")?
        .set_string("", format!("\"{exe}\" \"%1\""))?;
    let app = key.create("Application")?;
    app.set_string("ApplicationName", DISPLAY_NAME)?;
    app.set_string("ApplicationIcon", &icon)?;
    Ok(())
}

fn register_pdf(user: &Key, exe: &Path, files: &Key) -> Result<()> {
    register_class(user, exe, PDF_PROGID, "Silqo PDF Document")?;
    // «Открыть с помощью» предлагает Silqo, выбор программы остаётся за человеком.
    user.create(PDF_OPEN_WITH)?.set_string(PDF_PROGID, "")?;
    files.set_string(".pdf", PDF_PROGID)?;
    Ok(())
}

/// После обновления на месте дополняем регистрацию уже установленного Silqo.
pub(super) fn upgrade_file_types(exe: &Path) -> Result<()> {
    if is_registered(exe) && add_missing_pdf(CURRENT_USER, exe)? {
        associations_changed();
    }
    Ok(())
}

fn add_missing_pdf(user: &Key, exe: &Path) -> Result<bool> {
    let path = format!(r"{CLIENT_KEY}\Capabilities\FileAssociations");
    let Ok(files) = user.open(&path) else {
        return Ok(false);
    };
    if files.get_type(".pdf").is_ok() {
        return Ok(false);
    }
    let files = user.options().write().open(path)?;
    register_pdf(user, exe, &files)?;
    Ok(true)
}

fn register(user: &Key, exe: &Path) -> Result<()> {
    register_class(user, exe, URL_PROGID, "Silqo URL")?;
    register_class(user, exe, HTML_PROGID, "Silqo HTML Document")?;
    let icon = format!("\"{}\",0", exe.display());
    let client = user.create(CLIENT_KEY)?;
    client.set_string("", DISPLAY_NAME)?;
    client.create("DefaultIcon")?.set_string("", &icon)?;
    client
        .create(r"shell\open\command")?
        .set_string("", format!("\"{}\"", exe.display()))?;

    let caps = client.create("Capabilities")?;
    caps.set_string("ApplicationName", DISPLAY_NAME)?;
    caps.set_string("ApplicationIcon", &icon)?;
    caps.set_string(
        "ApplicationDescription",
        "Лёгкий браузер: минимум памяти, DuckDuckGo и Google AI Mode",
    )?;
    caps.create("StartMenu")?
        .set_string("StartMenuInternet", APP_ID)?;
    let urls = caps.create("URLAssociations")?;
    urls.set_string("http", URL_PROGID)?;
    urls.set_string("https", URL_PROGID)?;
    let files = caps.create("FileAssociations")?;
    for ext in [".htm", ".html", ".shtml", ".xht", ".xhtml"] {
        files.set_string(ext, HTML_PROGID)?;
    }
    user.create(r"Software\RegisteredApplications")?
        .set_string(APP_ID, format!(r"{CLIENT_KEY}\Capabilities"))?;
    register_pdf(user, exe, &files)
}

fn start_menu_link() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    Some(
        base.data_dir()
            .join(r"Microsoft\Windows\Start Menu\Programs")
            .join("Silqo.lnk"),
    )
}

/// Ярлык в меню «Пуск» — системным IShellLinkW прямо в процессе. Раньше его делал
/// скрытый PowerShell, а «неподписанная программа сразу после запуска тихо зовёт
/// PowerShell» — ровно то, за что поведенческие антивирусы (Kaspersky PDM) считают
/// программу трояном.
fn shortcut(exe: &std::path::Path) -> Result<()> {
    let link = start_menu_link().ok_or_else(|| anyhow!("не найдена папка меню «Пуск»"))?;
    write_link(exe, &link, "")
}

/// Ярлык `link` на `exe` со значком из него.
pub(super) fn write_link(exe: &Path, link: &Path, arguments: &str) -> Result<()> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile,
            },
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };

    if let Some(dir) = link.parent() {
        fs::create_dir_all(dir).context("не удалось создать папку меню «Пуск»")?;
    }
    // SAFETY: COM на этом потоке: инициализируем сами (S_OK/S_FALSE — потом
    // CoUninitialize); уже открыт в другом режиме — пользуемся им как есть.
    let inited = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    // SAFETY: обычные вызовы живых COM-объектов; строки живут до конца вызовов.
    let result = unsafe {
        (|| -> windows::core::Result<()> {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell.SetPath(&HSTRING::from(exe.as_os_str()))?;
            if !arguments.is_empty() {
                shell.SetArguments(&HSTRING::from(arguments))?;
            }
            shell.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
            shell.SetDescription(&HSTRING::from(DISPLAY_NAME))?;
            if let Some(dir) = exe.parent() {
                shell.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            shell
                .cast::<IPersistFile>()?
                .Save(&HSTRING::from(link.as_os_str()), true)
        })()
    };
    if inited {
        // SAFETY: парный вызов к успешному CoInitializeEx выше.
        unsafe { CoUninitialize() };
    }
    result.map_err(|err| anyhow!("не удалось создать ярлык в меню «Пуск»: {err}"))
}

/// Убирает регистрацию и ярлык (`silqo.exe --uninstall`). Профиль не трогает.
pub fn uninstall() -> Result<()> {
    unregister(CURRENT_USER);
    associations_changed();
    if let Some(link) = start_menu_link() {
        let _ = fs::remove_file(link);
    }
    Ok(())
}

fn unregister(user: &Key) {
    let _ = user.remove_tree(CLIENT_KEY);
    if let Ok(choices) = user.options().write().open(PDF_OPEN_WITH) {
        let _ = choices.remove_value(PDF_PROGID);
    }
    for progid in [URL_PROGID, HTML_PROGID, PDF_PROGID] {
        let _ = user.remove_tree(format!(r"Software\Classes\{progid}"));
    }
    if let Ok(apps) = user
        .options()
        .write()
        .open(r"Software\RegisteredApplications")
    {
        let _ = apps.remove_value(APP_ID);
    }
}

/// Кому Windows на самом деле отдаёт https-ссылки. Ключи реестра не читаем: выбор
/// лежит в `UserChoice`, а в новых сборках Windows 11 — в `UserChoiceLatest`, ключи
/// расходятся, и какой из них сейчас в силе, знает только сама Windows.
pub fn is_default_browser() -> bool {
    const ASSOCSTR_PROGID: u32 = 20;
    crate::tabs::external::assoc_query("https", ASSOCSTR_PROGID)
        .is_some_and(|id| id.eq_ignore_ascii_case(URL_PROGID))
}

/// Открывает «Приложения по умолчанию» (на Windows 11 — сразу страницу Silqo).
/// Адрес отдаём самой Windows через `ShellExecute`, а не `explorer.exe`: Проводник
/// в Windows 11 26H2 не принимает `ms-settings:` с `?…` и открывает «Документы».
/// Может ждать, пока запустятся «Параметры», — звать не из потока окна.
pub fn open_default_apps() -> Result<()> {
    let uri = default_apps_uri(windows_build());
    if crate::tabs::external::shell_open(&uri) {
        Ok(())
    } else {
        Err(anyhow!("не удалось открыть параметры Windows"))
    }
}

/// Страницу одного приложения (`registeredAppUser` — имя из `RegisteredApplications`)
/// знает только Windows 11 (сборка 22000 и новее); Windows 10 — общий список.
fn default_apps_uri(build: Option<u32>) -> String {
    if build.is_some_and(|b| b >= 22_000) {
        format!("ms-settings:defaultapps?registeredAppUser={APP_ID}")
    } else {
        "ms-settings:defaultapps".into()
    }
}

fn windows_build() -> Option<u32> {
    windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|key| key.get_string("CurrentBuild"))
        .ok()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::System::Registry::{HKEY, KEY_ALL_ACCESS, REG_PROCESS_APPKEY, RegLoadAppKeyW},
        core::HSTRING,
    };

    // Отдельный файл реестра. Все операции идут через его дескриптор.
    fn test_registry(dir: &Path) -> Result<Key> {
        let file = HSTRING::from(dir.join("test.dat").as_os_str());
        let mut key = HKEY::default();
        // SAFETY: имя и выходной дескриптор живут до возврата. После успеха
        // дескриптор переходит к Key, который закроет его при выходе из теста.
        unsafe {
            RegLoadAppKeyW(&file, &mut key, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None).ok()?;
            Ok(Key::from_raw(key.0))
        }
    }

    #[test]
    fn install_and_shortcut_paths_belong_to_silqo() -> Result<()> {
        let target = install_path().context("missing local app data path")?;
        assert!(target.ends_with(r"Programs\Silqo\silqo.exe"));
        let shortcut = start_menu_link().context("missing start menu path")?;
        assert!(shortcut.ends_with(r"Programs\Silqo.lnk"));
        Ok(())
    }

    #[test]
    fn registers_silqo_with_its_own_app_id() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let user = test_registry(dir.path())?;
        register(&user, Path::new(r"C:\Programs\Silqo\silqo.exe"))?;
        let apps = user.open(r"Software\RegisteredApplications")?;
        let capabilities = user.open(apps.get_string("Silqo")?)?;
        assert_eq!(capabilities.get_string("ApplicationName")?, "Silqo");
        assert_eq!(
            capabilities
                .open("StartMenu")?
                .get_string("StartMenuInternet")?,
            "Silqo"
        );
        for id in ["SilqoURL", "SilqoHTML", "SilqoPDF"] {
            let app = user.open(format!(r"Software\Classes\{id}\Application"))?;
            assert_eq!(app.get_string("ApplicationName")?, "Silqo");
        }
        Ok(())
    }

    #[test]
    fn register_and_unregister_leave_axiom_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let user = test_registry(dir.path())?;
        let apps = user.create(r"Software\RegisteredApplications")?;
        let legacy = r"Software\Clients\StartMenuInternet\Axiom\Capabilities";
        apps.set_string("Axiom", legacy)?;
        user.create(legacy)?
            .set_string("ApplicationName", "Axiom")?;
        for id in ["AxiomURL", "AxiomHTML", "AxiomPDF"] {
            user.create(format!(r"Software\Classes\{id}"))?
                .set_string("", "original")?;
        }
        user.create(PDF_OPEN_WITH)?.set_string("AxiomPDF", "")?;

        let exe = Path::new(r"C:\Programs\Silqo\silqo.exe");
        register(&user, exe)?;
        assert_eq!(
            apps.get_string("Silqo")?,
            format!(r"{CLIENT_KEY}\Capabilities")
        );
        let caps = user.open(apps.get_string("Silqo")?)?;
        for scheme in ["https", "http"] {
            assert_eq!(
                caps.open("URLAssociations")?.get_string(scheme)?,
                "SilqoURL"
            );
        }
        let urls = user.open(r"Software\Classes\SilqoURL\shell\open\command")?;
        assert_eq!(
            urls.get_string("")?,
            r#""C:\Programs\Silqo\silqo.exe" "%1""#
        );
        drop(urls);
        drop(caps);
        unregister(&user);
        assert!(apps.get_string("Silqo").is_err());
        assert_eq!(apps.get_string("Axiom")?, legacy);
        assert_eq!(user.open(legacy)?.get_string("ApplicationName")?, "Axiom");
        assert_eq!(user.open(PDF_OPEN_WITH)?.get_string("AxiomPDF")?, "");
        for id in ["AxiomURL", "AxiomHTML", "AxiomPDF"] {
            assert_eq!(
                user.open(format!(r"Software\Classes\{id}"))?
                    .get_string("")?,
                "original"
            );
        }
        Ok(())
    }

    #[test]
    fn pdf_open_with_uses_the_installed_exe() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let user = test_registry(dir.path())?;
        let exe = Path::new(r"C:\Мои приложения\Silqo\silqo.exe");
        user.create(r"Software\Classes\.pdf")?
            .set_string("", "Other.PDF")?;
        user.create(PDF_OPEN_WITH)?.set_string("Other.PDF", "")?;
        register(&user, exe)?;
        let files = user.open(format!(r"{CLIENT_KEY}\Capabilities\FileAssociations"))?;
        let pdf = files.get_string(".pdf")?;
        assert_eq!(pdf, PDF_PROGID);
        assert_eq!(files.get_string(".html")?, HTML_PROGID);
        let extension = user.open(r"Software\Classes\.pdf")?;
        assert_eq!(extension.get_string("")?, "Other.PDF");
        assert_eq!(extension.open("OpenWithProgids")?.get_string(&pdf)?, "");
        let command = user.open(format!(r"Software\Classes\{pdf}\shell\open\command"))?;
        assert_eq!(
            command.get_string("")?,
            r#""C:\Мои приложения\Silqo\silqo.exe" "%1""#
        );
        drop(command);
        drop(files);
        unregister(&user);
        assert!(user.open(format!(r"Software\Classes\{pdf}")).is_err());
        let choices = extension.open("OpenWithProgids")?;
        assert!(choices.get_string(&pdf).is_err());
        assert_eq!(choices.get_string("Other.PDF")?, "");
        assert_eq!(extension.get_string("")?, "Other.PDF");
        assert!(!add_missing_pdf(&user, exe)?);
        assert!(choices.get_string(&pdf).is_err());
        Ok(())
    }

    #[test]
    fn existing_installation_adds_pdf_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let user = test_registry(dir.path())?;
        let exe = Path::new(r"C:\Silqo\silqo.exe");
        let files = user.create(format!(r"{CLIENT_KEY}\Capabilities\FileAssociations"))?;
        files.set_string(".html", HTML_PROGID)?;
        assert!(add_missing_pdf(&user, exe)?);
        assert_eq!(files.get_string(".pdf")?, PDF_PROGID);
        assert_eq!(files.get_string(".html")?, HTML_PROGID);
        assert_eq!(user.open(PDF_OPEN_WITH)?.get_string(PDF_PROGID)?, "");
        assert!(!add_missing_pdf(&user, exe)?);
        Ok(())
    }

    #[test]
    fn start_menu_link_is_written_in_process() -> Result<()> {
        use windows::{
            Win32::{
                System::Com::{
                    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
                    CoInitializeEx, CoUninitialize, IPersistFile, STGM_READ,
                },
                UI::Shell::{IShellLinkW, ShellLink},
            },
            core::Interface,
        };
        let dir = tempfile::tempdir()?;
        let exe = std::env::current_exe()?;
        let link = dir.path().join("Programs").join("Silqo.lnk");
        write_link(&exe, &link, "")?;
        let bytes = fs::read(&link)?;
        // Заголовок .lnk: размер 0x4C и CLSID ShellLink.
        assert!(bytes.len() > 0x4C);
        assert_eq!(&bytes[..4], &[0x4C, 0, 0, 0]);
        let mut path = [0u16; 1024];
        let mut arguments = [0u16; 1024];
        // SAFETY: загружаем свой ярлык, не открывая его. COM-объект живёт
        // в потоке теста, буферы принадлежат этому вызову.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = (|| -> windows::core::Result<()> {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell
                    .cast::<IPersistFile>()?
                    .Load(&HSTRING::from(link.as_os_str()), STGM_READ)?;
                shell.GetPath(&mut path, std::ptr::null_mut(), 0)?;
                shell.GetArguments(&mut arguments)
            })();
            CoUninitialize();
            result?;
        }
        let target = String::from_utf16_lossy(&path);
        assert!(same_file(Path::new(target.trim_end_matches('\0')), &exe));
        assert_eq!(arguments[0], 0);
        Ok(())
    }

    #[test]
    fn web_mark_is_stripped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("silqo.exe");
        fs::write(&file, b"exe")?;
        let mut stream = file.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n")?;
        assert!(fs::metadata(&stream).is_ok());
        strip_web_mark(&file);
        assert!(fs::metadata(&stream).is_err());
        // Сам файл на месте, а снять метку ещё раз — не ошибка.
        assert_eq!(fs::read(&file)?, b"exe");
        strip_web_mark(&file);
        Ok(())
    }

    #[test]
    fn default_apps_page_by_build() {
        assert_eq!(
            default_apps_uri(Some(26_300)),
            "ms-settings:defaultapps?registeredAppUser=Silqo"
        );
        assert_eq!(
            default_apps_uri(Some(22_000)),
            "ms-settings:defaultapps?registeredAppUser=Silqo"
        );
        assert_eq!(default_apps_uri(Some(19_045)), "ms-settings:defaultapps");
        assert_eq!(default_apps_uri(None), "ms-settings:defaultapps");
    }
}
