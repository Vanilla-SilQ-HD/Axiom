//! Silqo проверяет выпуски Vanilla-SilQ-HD/Silqo. Обычный канал использует
//! releases/latest, канал Preview — список выпусков GitHub, включая предварительные.
//! Windows скачивает exe и SHA256SUMS.txt из одного тега, проверяет файл,
//! сохраняет резервную копию и перезапускает браузер. Linux открывает выпуск
//! с пакетами форка. Проверка и скачивание выполняются в фоновых потоках.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::LazyLock,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use tao::event_loop::EventLoopProxy;

use crate::{events::UserEvent, storage::profiles::Profiles, ui::Language};

mod notes;
#[cfg(windows)]
mod recovery;
#[cfg(windows)]
pub use recovery::{Watch, interface_ready};
#[cfg(not(windows))]
pub enum Watch {}
#[cfg(not(windows))]
impl Watch {
    pub fn wait(self) -> Result<()> {
        match self {}
    }
}
#[cfg(windows)]
mod winhttp;
pub use notes::{Range as NotesRange, Section as NotesSection, Which as NotesWhich};

const REPO: &str = "https://github.com/Vanilla-SilQ-HD/Silqo";
const RELEASES_API: &str = "https://api.github.com/repos/Vanilla-SilQ-HD/Silqo/releases";
#[cfg_attr(not(windows), allow(dead_code))]
const ASSET: &str = "Silqo-windows-x64.exe";
#[cfg_attr(not(windows), allow(dead_code))]
const SUMS: &str = "SHA256SUMS.txt";
/// Аргумент запуска новой версии сразу после обновления.
pub const UPDATED_FLAG: &str = "--updated";

fn reserve(profiles: &Profiles, language: Language) -> Result<Vec<std::fs::File>, String> {
    use crate::storage::profiles::Error;
    profiles.reserve_update().map_err(|err| {
        match (err, language) {
            (Error::Busy, Language::Ru) => {
                "Закройте окна других профилей Silqo и повторите обновление."
            }
            (Error::Busy, Language::En) => "Close the other Silqo profiles and try updating again.",
            (_, Language::Ru) => "Не удалось проверить список профилей Silqo.",
            (_, Language::En) => "Could not check the list of Silqo profiles.",
        }
        .to_owned()
    })
}

/// Как часто проверять, пока Silqo открыт.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Для предварительных сборок сохранён более частый интервал.
const EVERY_BETA: Duration = Duration::from_secs(30 * 60);
/// Повтор после неудачной проверки (например, не было сети).
const RETRY: Duration = Duration::from_secs(30 * 60);
/// Release задаёт номер предварительной сборки.
const BETA_BUILD: Option<&str> = option_env!("SILQO_BETA_BUILD");

/// Линейка 0.x выпускала беты после стабильной версии с тем же номером.
/// У Silqo с 1.0.0 предварительная сборка предшествует стабильной.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(u32, u32, u32, Option<u32>);

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let key = |v: &Self| (v.0, v.1, v.2, v.0 > 0 && !v.is_beta(), v.3);
        key(self).cmp(&key(other))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Число без знака и ведущего `+`, не длиннее 9 цифр.
fn number(p: &str) -> Option<u32> {
    (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
        .then(|| p.parse().ok())
        .flatten()
}

impl Version {
    /// `v1.2.3`, `1.2.3` или `1.2.3-beta.N` (N ≥ 1). Другие предварительные
    /// версии (`1.2.3-rc1`) не принимаем.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix('v').unwrap_or(s);
        let (main, beta) = match s.split_once("-beta.") {
            Some((main, beta)) => (main, Some(number(beta).filter(|&n| n > 0)?)),
            None => (s, None),
        };
        let mut parts = main.split('.').map(number);
        let version = Self(parts.next()??, parts.next()??, parts.next()??, beta);
        parts.next().is_none().then_some(version)
    }

    pub fn current() -> Self {
        let Self(major, minor, patch, _) =
            Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self(0, 0, 0, None));
        let beta = BETA_BUILD.and_then(number).filter(|&n| n > 0);
        Self(major, minor, patch, beta)
    }

    pub const fn new(major: u32, minor: u32, patch: u32, beta: Option<u32>) -> Self {
        Self(major, minor, patch, beta)
    }

    /// Бета-версия, а не выпуск.
    pub fn is_beta(&self) -> bool {
        self.3.is_some()
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)?;
        match self.3 {
            Some(n) => write!(f, "-beta.{n}"),
            None => Ok(()),
        }
    }
}

/// Конкретный выпуск Silqo. У Preview номер версии не определяет тег целиком:
/// в конце тега есть ещё и короткий SHA. Сохраняем его до скачивания файлов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    binary_sha: Option<String>,
    version: Version,
    tag: String,
}

impl Release {
    fn stable(tag: &str) -> Option<Self> {
        let version = Version::parse(tag)?;
        (!version.is_beta() && tag == format!("v{version}")).then(|| Self {
            version,
            tag: tag.to_owned(),
            binary_sha: None,
        })
    }

    fn preview(tag: &str) -> Option<Self> {
        let mut parts = tag.strip_prefix("preview-")?.split('-');
        let base = parts.next()?;
        let version = Version::parse(base)?;
        let build = parts.next()?;
        let n = build.parse::<u16>().ok()?;
        let sha = parts.next()?;
        if parts.next().is_some()
            || version.is_beta()
            || base != version.to_string()
            || n == 0
            || build != n.to_string()
            || sha.len() != 7
            || !sha.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return None;
        }
        Some(Self {
            version: Version::new(version.0, version.1, version.2, Some(n.into())),
            tag: tag.to_owned(),
            binary_sha: None,
        })
    }
}

/// Версия этой сборки строкой: `1.0.0` или `1.0.0-beta.8`.
pub fn current_string() -> &'static str {
    static TEXT: LazyLock<String> = LazyLock::new(|| Version::current().to_string());
    &TEXT
}

/// В Linux форк выпускает самостоятельные пакеты. Команды для системных
/// репозиториев Axiom обновляли бы только исходный браузер.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    InPlace,
    Manual,
}

impl How {
    fn detect() -> Self {
        #[cfg(debug_assertions)]
        if std::env::var("SILQO_UPDATE_HOW").as_deref() == Ok("manual") {
            return Self::Manual;
        }
        if cfg!(windows) {
            Self::InPlace
        } else {
            Self::Manual
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Restarting,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Checked {
    #[default]
    Never,
    Ok,
    Empty,
    Failed,
}

/// Результаты фоновых потоков.
#[derive(Debug)]
pub enum UpdateEvent {
    /// Итог проверки и следила ли она за бета-версиями.
    Checked(Result<Option<Release>, String>, bool),
    /// Сколько байт скачано (только Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    Progress(u64),
    Downloaded(Result<Downloaded, String>),
    /// Список изменений для «Что нового».
    Notes(NotesWhich, NotesRange, Result<Vec<NotesSection>, String>),
}

/// Скачанный и проверенный exe новой версии (сам скачивает только Windows).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug)]
pub struct Downloaded {
    part: tempfile::TempPath,
    /// SHA256 из `SHA256SUMS.txt`: перед запуском сверяем ещё раз.
    #[cfg_attr(not(windows), allow(dead_code))]
    sha256: String,
    previous: String,
}

/// Что видит интерфейс: кнопка «Обновить», её панель и строка в настройках.
#[derive(Debug, Serialize)]
pub struct View {
    pub current: String,
    /// Более новая версия, если она есть.
    pub latest: Option<String>,
    pub phase: Phase,
    /// Сколько байт нового exe уже скачано.
    pub received: u64,
    /// Почему не удалось обновиться.
    pub error: String,
    pub checked: Checked,
    pub check_error: String,
    pub how: How,
    /// Страница релиза с описанием изменений.
    pub page: String,
    /// Ответ на «Проверить» в настройках: интерфейс покажет итог.
    pub manual: bool,
    /// Идут загрузки файлов: перезапуск их прервёт.
    pub busy: bool,
    /// Следим и за бета-версиями.
    pub beta: bool,
    /// Эта копия — бета-версия.
    pub beta_build: bool,
    /// Бета-версии для этой системы есть: показываем переключатель.
    pub beta_available: bool,
    /// Silqo только что обновился с этой версии: интерфейс предложит «Что нового».
    pub updated_from: Option<String>,
}

pub struct Updater {
    pub watch: Option<Watch>,
    phase: Phase,
    latest: Option<Release>,
    received: u64,
    error: String,
    checked: Checked,
    check_error: String,
    next_check: Instant,
    /// Идущую проверку запросил пользователь — итог нужно показать.
    manual: bool,
    how: How,
    /// Следить и за бета-версиями (если они есть для этой системы).
    beta: bool,
    /// С какой версии Silqo обновился перед этим запуском.
    updated_from: Option<Version>,
}

impl Updater {
    pub fn new() -> Self {
        Self {
            watch: None,
            phase: Phase::Idle,
            latest: None,
            received: 0,
            error: String::new(),
            checked: Checked::Never,
            check_error: String::new(),
            next_check: Instant::now(),
            manual: false,
            how: How::detect(),
            beta: false,
            updated_from: None,
        }
    }

    /// Профиль до этого запуска открывала более старая версия.
    pub fn set_updated_from(&mut self, from: Option<Version>) {
        self.updated_from = from.filter(|&v| v < Version::current());
    }

    fn tag_for(&self, version: Version) -> Option<String> {
        if let Some(release) = self.latest.as_ref().filter(|r| r.version == version) {
            return Some(release.tag.clone());
        }
        if let Some(n) = version.3 {
            let sha = option_env!("SILQO_PREVIEW_SHA")?.get(..7)?;
            let tag = format!(
                "preview-{}.{}.{}-{n}-{sha}",
                version.0, version.1, version.2
            );
            return Release::preview(&tag)
                .filter(|r| r.version == Version::current())
                .map(|r| r.tag);
        }
        Some(format!("v{version}"))
    }

    pub fn release_page(&self, version: Version) -> String {
        match self.tag_for(version) {
            Some(tag) => format!("{REPO}/releases/tag/{tag}"),
            None => format!("{REPO}/releases"),
        }
    }

    /// «Что нового»: скачать список изменений в фоне.
    pub fn notes(
        &self,
        which: NotesWhich,
        language: crate::ui::Language,
        events: &EventLoopProxy<UserEvent>,
    ) {
        let current = Version::current();
        let range = match (which, self.latest.as_ref()) {
            (NotesWhich::Next, Some(latest)) => NotesRange {
                from: Some(current),
                to: latest.version,
            },
            _ => NotesRange {
                from: self.updated_from,
                to: current,
            },
        };
        let tag = self.tag_for(range.to);
        let events = events.clone();
        thread::spawn(move || {
            let result =
                notes::fetch(range, tag.as_deref(), language).map_err(|e| format!("{e:#}"));
            let _ = events.send_event(UserEvent::Update(UpdateEvent::Notes(which, range, result)));
        });
    }

    /// Включает или выключает бета-версии. Канал сменился — прежний ответ
    /// не годится: проверим заново при ближайшем тике. `true` — канал сменился.
    pub fn set_beta(&mut self, beta: bool) -> bool {
        if beta == self.beta || self.installing() {
            return false;
        }
        self.beta = beta;
        if self.phase == Phase::Failed {
            self.phase = Phase::Idle;
            self.error.clear();
            self.received = 0;
        }
        self.latest = None;
        self.checked = Checked::Never;
        self.check_error.clear();
        self.next_check = Instant::now();
        true
    }

    /// Следит ли за бета-версиями (переключатель включён и они есть для этой системы).
    pub fn beta(&self) -> bool {
        self.beta
    }

    pub fn installing(&self) -> bool {
        matches!(self.phase, Phase::Downloading | Phase::Restarting)
    }

    /// Плановая проверка из служебного таймера.
    pub fn tick(&mut self, enabled: bool, events: &EventLoopProxy<UserEvent>) {
        if enabled && self.phase == Phase::Idle && Instant::now() >= self.next_check {
            self.check(events, false);
        }
    }

    pub fn check(&mut self, events: &EventLoopProxy<UserEvent>, manual: bool) -> bool {
        if self.phase == Phase::Checking {
            // Фоновая проверка уже идёт — её итог и покажем.
            self.manual |= manual;
            return manual;
        }
        if self.installing() {
            return false;
        }
        self.phase = Phase::Checking;
        self.manual = manual;
        let events = events.clone();
        let beta = self.beta;
        thread::spawn(move || {
            let latest = fetch_latest(beta).map_err(|e| format!("{e:#}"));
            let _ = events.send_event(UserEvent::Update(UpdateEvent::Checked(latest, beta)));
        });
        true
    }

    /// Итог проверки. `true` — её запросил пользователь.
    pub fn on_checked(&mut self, latest: Result<Option<Release>, String>, beta: bool) -> bool {
        if self.phase == Phase::Checking {
            self.phase = Phase::Idle;
        }
        if beta != self.beta {
            // Пока шла проверка, бета-версии включили или выключили:
            // ответ про другой канал. `set_beta` уже назначил новую проверку.
            self.manual = false;
            return false;
        }
        match latest {
            Ok(release) => {
                self.next_check = Instant::now() + if self.beta { EVERY_BETA } else { EVERY };
                let release = release.filter(|r| self.beta || !r.version.is_beta());
                self.checked = if release.is_some() {
                    Checked::Ok
                } else {
                    Checked::Empty
                };
                self.check_error.clear();
                self.latest = release.filter(|r| r.version > Version::current());
            }
            Err(error) => {
                self.next_check = Instant::now() + RETRY;
                self.checked = Checked::Failed;
                self.check_error = error;
            }
        }
        std::mem::take(&mut self.manual)
    }

    /// «Обновить»: скачать новую версию в фоне (только там, где умеем сами).
    pub fn install(
        &mut self,
        events: &EventLoopProxy<UserEvent>,
        profiles: &Profiles,
        language: Language,
    ) -> bool {
        let Some(release) = self.latest.clone() else {
            return false;
        };
        if self.how != How::InPlace || !matches!(self.phase, Phase::Idle | Phase::Failed) {
            return false;
        }
        if let Err(message) = reserve(profiles, language) {
            self.phase = Phase::Failed;
            self.error = message;
            return true;
        }
        self.phase = Phase::Downloading;
        self.received = 0;
        self.error.clear();
        let events = events.clone();
        thread::spawn(move || {
            let result = download(&release, &events).map_err(|e| format!("{e:#}"));
            let _ = events.send_event(UserEvent::Update(UpdateEvent::Downloaded(result)));
        });
        true
    }

    pub fn on_progress(&mut self, received: u64) {
        if self.phase == Phase::Downloading {
            self.received = received;
        }
    }

    /// Новый exe скачан и проверен: ставим его на место и запускаем.
    /// `true` — новая версия запущена, этому процессу пора выйти.
    pub fn on_downloaded(
        &mut self,
        result: Result<Downloaded, String>,
        profiles: &Profiles,
        language: Language,
    ) -> bool {
        let installed = result.and_then(|new| {
            let _locks = reserve(profiles, language)?;
            install_and_launch(
                &new.part,
                &new.sha256,
                &new.previous,
                Profiles::argument(&profiles.current),
            )
            .map_err(|e| format!("{e:#}"))
        });
        match installed {
            Ok(watch) => {
                self.watch = Some(watch);
                self.phase = Phase::Restarting;
                true
            }
            Err(error) => {
                self.phase = Phase::Failed;
                self.error = error;
                false
            }
        }
    }

    pub fn view(&self, manual: bool, busy: bool) -> View {
        let page = match &self.latest {
            Some(r) => self.release_page(r.version),
            None => format!("{REPO}/releases"),
        };
        View {
            current: current_string().to_string(),
            latest: self.latest.as_ref().map(|r| r.version.to_string()),
            phase: self.phase,
            received: self.received,
            error: self.error.clone(),
            checked: self.checked,
            check_error: self.check_error.clone(),
            how: self.how,
            page,
            manual,
            busy,
            beta: self.beta,
            beta_build: Version::current().is_beta(),
            beta_available: true,
            updated_from: self.updated_from.map(|v| v.to_string()),
        }
    }
}

// ---------- сеть ----------

/// Адрес репозитория. В debug-сборке его можно подменить локальным сервером
/// (`SILQO_UPDATE_URL=http://127.0.0.1:8765`), чтобы проверить обновление целиком.
fn base_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("SILQO_UPDATE_URL")
        && url.starts_with("http://127.0.0.1:")
    {
        return url.trim_end_matches('/').to_string();
    }
    REPO.to_string()
}

#[cfg(windows)]
const NULL_DEVICE: &str = "NUL";
#[cfg(not(windows))]
const NULL_DEVICE: &str = "/dev/null";

/// Системный curl.exe (Windows 10 1803 и новее). Полный путь: чужой curl.exe из
/// текущей папки или PATH не подставится.
#[cfg(windows)]
fn curl_exe() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join(r"System32\curl.exe"))
        .unwrap_or_else(|| PathBuf::from("curl.exe"))
}

/// Есть ли curl.exe — запасной путь, если WinHTTP не достучался (системный прокси
/// WinHTTP, защитная программа, которая режет WinHTTP, но не curl).
#[cfg(windows)]
pub(super) fn has_curl() -> bool {
    curl_exe().is_file()
}

pub(crate) fn curl() -> Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(curl_exe());
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: без мигающей консоли
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("curl");
    // `-q` первым: не читать пользовательский .curlrc.
    cmd.args(["-q", "--silent", "--show-error", "--connect-timeout", "15"])
        .arg("--user-agent")
        .arg(format!("Silqo/{}", Version::current()))
        .stdin(Stdio::null());
    if base_url().starts_with("https://") {
        // Только HTTPS, в том числе после перенаправлений на хранилище файлов.
        cmd.args(["--proto", "=https", "--proto-redir", "=https"]);
    }
    cmd
}

fn curl_error(out: &std::process::Output) -> anyhow::Error {
    match out.status.code() {
        // Нет DNS, соединения или ответа вовремя.
        Some(5 | 6 | 7 | 28 | 35) => anyhow!("нет связи с GitHub"),
        Some(22) => anyhow!("файл не найден на GitHub"),
        _ => {
            let text = String::from_utf8_lossy(&out.stderr);
            let text = text.trim();
            let text = text
                .strip_prefix("curl: ")
                .and_then(|t| t.split_once(") ").map(|(_, rest)| rest))
                .unwrap_or(text);
            if text.is_empty() {
                anyhow!("curl завершился с ошибкой")
            } else {
                anyhow!("{text}")
            }
        }
    }
}

/// У канала Preview свои неизменяемые теги. GitHub не возвращает их через
/// releases/latest. В списке учитываются и более новые обычные выпуски.
fn fetch_latest(beta: bool) -> Result<Option<Release>> {
    let base = base_url();
    let api = if base == REPO {
        RELEASES_API.to_owned()
    } else {
        format!("{base}/releases")
    };
    if beta {
        return select_release(&get_text(&format!("{api}?per_page=20"), 30)?);
    }
    // Последний стабильный выпуск может быть старше двадцати Preview.
    let Some(stable) = fetch_stable()? else {
        return Ok(None);
    };
    let text = get_text(&format!("{api}/tags/{}", stable.tag), 30)?;
    validate_stable(&text, &stable)
}

fn validate_stable(text: &str, expected: &Release) -> Result<Option<Release>> {
    let candidate = select_release(&format!("[{text}]"))?;
    if candidate
        .as_ref()
        .is_none_or(|r| r.tag != expected.tag || r.version != expected.version)
        || expected.version.is_beta()
    {
        bail!("Неполный стабильный выпуск Silqo");
    }
    Ok(candidate)
}

fn select_release(text: &str) -> Result<Option<Release>> {
    #[derive(serde::Deserialize)]
    struct Published {
        tag_name: String,
        draft: bool,
        prerelease: bool,
        assets: Vec<Asset>,
    }
    #[derive(serde::Deserialize)]
    struct Asset {
        name: String,
        state: String,
        digest: Option<String>,
        size: u64,
    }

    let releases: Vec<Published> =
        serde_json::from_str(text).context("не удалось прочитать список выпусков Silqo")?;
    Ok(releases
        .into_iter()
        .filter_map(|item| {
            let uploaded = |name| {
                item.assets.iter().filter(|a| a.name == name).count() == 1
                    && item.assets.iter().any(|a| {
                        a.name == name && a.state == "uploaded" && a.size > 0 && a.size <= 512 << 20
                    })
            };
            let binary = if cfg!(windows) {
                ASSET
            } else {
                "silqo-linux-x86_64.tar.gz"
            };
            if item.draft || !uploaded(binary) || !uploaded(SUMS) {
                return None;
            }
            let mut release = if item.prerelease {
                // До перехода на Silqo в Preview не было NOTES.txt. Эти сборки
                // обновлялись из исходного Axiom и не должны возвращаться в канал.
                if !uploaded(notes::BETA_NOTES) {
                    return None;
                }
                Release::preview(&item.tag_name)
            } else {
                Release::stable(&item.tag_name)
            }?;
            if let Some(digest) = item
                .assets
                .iter()
                .find(|a| a.name == binary)?
                .digest
                .as_deref()
            {
                let hex = digest.strip_prefix("sha256:")?;
                if !valid_digest(hex) {
                    return None;
                }
                release.binary_sha = Some(hex.to_ascii_lowercase());
            }
            Some(release)
        })
        .max_by_key(|r| r.version))
}

/// Небольшие текстовые файлы обоих каналов. Если WinHTTP недоступен, попробуем curl.
fn get_text(url: &str, seconds: u32) -> Result<String> {
    #[cfg(windows)]
    match winhttp::Response::get(url, true, seconds) {
        Ok(response) => {
            response.require_success()?;
            return Ok(String::from_utf8_lossy(&response.body(1024 * 1024)?).into_owned());
        }
        Err(err) if !has_curl() => return Err(err),
        Err(_) => {}
    }
    let out = curl()
        .args([
            "--fail",
            "--location",
            "--max-time",
            &seconds.to_string(),
            "--max-filesize",
            "1048576",
        ])
        .arg(url)
        .output()
        .context("не удалось запустить curl")?;
    if !out.status.success() {
        return Err(curl_error(&out));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Номер последнего релиза из адреса, куда GitHub перенаправляет `releases/latest`.
#[cfg(windows)]
fn fetch_stable() -> Result<Option<Release>> {
    let url = format!("{}/releases/latest", base_url());
    let target = match winhttp::Response::get(&url, false, 30) {
        Ok(response) => response.location()?,
        Err(err) if has_curl() => {
            return fetch_stable_curl().map_err(|e| e.context(format!("WinHTTP: {err:#}")));
        }
        Err(err) => return Err(err),
    };
    release_from_redirect(&target)
}

#[cfg(not(windows))]
fn fetch_stable() -> Result<Option<Release>> {
    fetch_stable_curl()
}

fn fetch_stable_curl() -> Result<Option<Release>> {
    let out = curl()
        .args(["--max-time", "30", "--output", NULL_DEVICE])
        .args(["--write-out", "%{redirect_url}"])
        .arg(format!("{}/releases/latest", base_url()))
        .output()
        .context("не удалось запустить curl")?;
    if !out.status.success() {
        return Err(curl_error(&out));
    }
    let target = String::from_utf8_lossy(&out.stdout);
    release_from_redirect(target.trim())
}

fn release_from_redirect(url: &str) -> Result<Option<Release>> {
    // Если опубликованы только Preview, GitHub ведёт на общий список.
    let releases = format!("{}/releases", base_url());
    if url.trim_end_matches('/') == releases {
        return Ok(None);
    }
    let release = url
        .strip_prefix(&format!("{releases}/tag/"))
        .and_then(Release::stable)
        .ok_or_else(|| anyhow!("GitHub не назвал последнюю версию Silqo"))?;
    Ok(Some(release))
}

// ---------- установка (Windows) ----------

#[cfg(windows)]
fn download(release: &Release, events: &EventLoopProxy<UserEvent>) -> Result<Downloaded> {
    let version = release.version;
    use std::fs;

    let exe = std::env::current_exe().context("не найден путь к silqo.exe")?;
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow!("не найдена папка Silqo"))?;
    let part = dir.join(format!("silqo-{version}.download"));
    let base = format!("{}/releases/download/{}", base_url(), release.tag);
    let sums = get_text(&format!("{base}/{SUMS}"), 60).context("контрольные суммы")?;
    let expected =
        checksum_for(&sums, ASSET).ok_or_else(|| anyhow!("в {SUMS} нет строки для {ASSET}"))?;

    if release
        .binary_sha
        .as_ref()
        .is_some_and(|sha| sha != &expected)
    {
        bail!("SHA256SUMS.txt и контрольная сумма GitHub не совпали");
    }
    // Сразу видно, можно ли писать в папку (например, Silqo лежит в Program Files).
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
        .with_context(|| {
            format!(
                "нет доступа к папке {} — скачайте новую версию вручную",
                dir.display()
            )
        })?;
    let part = tempfile::TempPath::try_from_path(part)?;
    let url = format!("{base}/{ASSET}");
    match winhttp::Response::get(&url, true, 900) {
        Ok(mut response) => {
            use std::io::{Read, Write};

            response.require_success()?;
            let mut buffer = [0; 64 * 1024];
            let mut received = 0;
            let mut last_report = Instant::now();
            loop {
                let count = response.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                if received + count as u64 > 512 << 20 {
                    bail!("слишком большой файл обновления");
                }
                file.write_all(&buffer[..count])?;
                received += count as u64;
                if last_report.elapsed() >= Duration::from_millis(250) {
                    let _ = events.send_event(UserEvent::Update(UpdateEvent::Progress(received)));
                    last_report = Instant::now();
                }
            }
            file.sync_all()?;
            drop(file);
        }
        Err(err) if has_curl() => {
            drop(file);
            download_curl(&url, &part, events)
                .map_err(|e| e.context(format!("WinHTTP: {err:#}")))?;
            fs::OpenOptions::new().write(true).open(&part)?.sync_all()?;
        }
        Err(err) => return Err(err),
    }
    verify(&part, &expected)?;
    let previous = exe_digest(&mut fs::File::open(&exe)?)?;
    Ok(Downloaded {
        previous,
        part,
        sha256: expected,
    })
}

/// Запасной путь загрузки exe — системный curl.exe (как до 0.7.3).
#[cfg(windows)]
fn download_curl(url: &str, part: &Path, events: &EventLoopProxy<UserEvent>) -> Result<()> {
    let mut child = curl()
        .args(["--fail", "--location", "--retry", "2", "--max-time", "900"])
        .args(["--max-filesize", "536870912"])
        .arg("--output")
        .arg(part)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("не удалось запустить curl")?;
    let mut reported = 0;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let size = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        if size != reported {
            reported = size;
            let _ = events.send_event(UserEvent::Update(UpdateEvent::Progress(size)));
        }
        thread::sleep(Duration::from_millis(250));
    };
    if status.success() {
        Ok(())
    } else {
        Err(curl_error(&child.wait_with_output()?))
    }
}

#[cfg(not(windows))]
fn download(_release: &Release, _events: &EventLoopProxy<UserEvent>) -> Result<Downloaded> {
    bail!("скачайте подходящий пакет Silqo со страницы выпуска")
}

/// Строка `sha256  имя` из вывода `sha256sum`.
#[cfg_attr(not(windows), allow(dead_code))]
fn checksum_for(sums: &str, name: &str) -> Option<String> {
    let mut matched = sums.lines().filter_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        (file
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(file.trim_start())
            == name)
            .then_some(hash)
    });
    let hash = matched.next()?;
    (matched.next().is_none() && valid_digest(hash)).then(|| hash.to_ascii_lowercase())
}

fn valid_digest(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(windows)]
fn verify(path: &Path, expected: &str) -> Result<()> {
    let mut file = std::fs::File::open(path).context("скачанный файл пропал")?;
    check(&mut file, expected)
}

/// Сумма файла совпадает с `SHA256SUMS.txt`, и это программа Windows.
#[cfg(windows)]
fn exe_digest(file: &mut std::fs::File) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let mut hasher = Sha256::new();
    let mut head = [0u8; 2];
    let mut buf = vec![0u8; 64 * 1024];
    let mut first = true;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if first && n >= 2 {
            head.copy_from_slice(&buf[..2]);
        }
        first = false;
        hasher.update(&buf[..n]);
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if &head != b"MZ" {
        bail!("скачанный файл — не программа Windows");
    }
    Ok(actual)
}

#[cfg(windows)]
fn check(file: &mut std::fs::File, expected: &str) -> Result<()> {
    if exe_digest(file)? != expected {
        bail!("контрольная сумма не совпала, файл повреждён при скачивании");
    }
    Ok(())
}

/// Старый exe на время, пока он ещё работает.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn old_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    exe.with_file_name(name)
}

/// Антивирус может ненадолго держать свежий файл — пробуем несколько раз.
#[cfg(windows)]
pub(crate) fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() != std::io::ErrorKind::NotFound && tries < 20 => {
                tries += 1;
                thread::sleep(Duration::from_millis(150));
            }
            Err(err) => return Err(err),
        }
    }
}

/// Ставит новый exe на место текущего и запускает его. При ошибке всё возвращается как было.
#[cfg(windows)]
fn install_and_launch(
    part: &Path,
    sha256: &str,
    previous: &str,
    profile: Option<String>,
) -> Result<Watch> {
    let gates = recovery::Gates::create()?;
    let exe = std::env::current_exe().context("не найден путь к silqo.exe")?;
    replace_checked(&exe, part, sha256, previous, || {
        gates.launch(exe.clone(), profile, previous, sha256)
    })
}

#[cfg(windows)]
fn replace_checked<T>(
    exe: &Path,
    part: &Path,
    sha256: &str,
    previous: &str,
    launch: impl FnOnce() -> Result<T>,
) -> Result<T> {
    // Не сдвигаем рабочий файл и запасную копию, если загрузку прервали
    // или со времени скачивания один из файлов уже поменялся.
    verify(part, sha256)?;
    verify(exe, previous)?;
    let old = old_path(exe);
    rename_retry(exe, &old).context("не удалось освободить место для новой версии")?;
    if let Err(err) = rename_retry(part, exe) {
        rename_retry(&old, exe).context("не удалось вернуть предыдущую версию")?;
        return Err(err).context("не удалось поставить новую версию");
    }
    // Скачанное WinHTTP или curl метки «из интернета» не несёт, но если её поставил
    // кто-то по дороге (антивирус, политика), новая версия спрашивала бы «Не удаётся
    // проверить издателя» на каждом запуске.
    crate::system::strip_web_mark(exe);
    // Подмену между проверкой и перемещением исключаем повторной проверкой
    // под блокировкой. Отпускаем её до возможного возврата старой версии.
    let spawned = open_locked(exe)
        .context("не удалось открыть новую версию")
        .and_then(|mut file| {
            check(&mut file, sha256)?;
            launch()
        });
    if spawned.is_err() {
        rename_retry(&old, exe).context("не удалось вернуть предыдущую версию")?;
    }
    spawned
}

/// Открывает файл на чтение, разрешая другим только читать его. Антивирус
/// может ненадолго держать свежий файл — пробуем несколько раз.
#[cfg(windows)]
fn open_locked(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    let mut tries = 0;
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
        {
            Ok(file) => return Ok(file),
            Err(_) if tries < 20 => {
                tries += 1;
                thread::sleep(Duration::from_millis(150));
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(not(windows))]
fn install_and_launch(
    _part: &Path,
    _sha256: &str,
    _previous: &str,
    _profile: Option<String>,
) -> Result<Watch> {
    bail!("скачайте подходящий пакет Silqo со страницы выпуска")
}

/// Exe ещё запущен: Windows не даёт открыть его на запись (а переименовать даёт).
#[cfg(windows)]
fn running(exe: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(exe).is_err()
}

/// Новая версия только что запущена старой: ждём, пока старая закроется.
/// Её exe (`silqo.exe.old`) остаётся на месте до [`cleanup`]: если новая версия
/// не заработает, к старой можно вернуться. Вызывается до захвата единственного экземпляра.
#[cfg(windows)]
pub fn finish() {
    if recovery::await_profile() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old = old_path(&exe);
    let deadline = Instant::now() + Duration::from_secs(20);
    while old.exists() && running(&old) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(not(windows))]
pub fn finish() {}

/// WebView2 прежнего процесса — закрытого, обновлённого или вылетевшего — уходит
/// чуть позже него самого. Если создать окружение раньше, новые webview прицепятся
/// к уходящему процессу браузера, а то и не создадутся вовсе («Требуемый ресурс
/// занят»). Вызывается главным экземпляром, когда профиль уже его: живого Silqo
/// с этими папками нет, и в обычный запуск ждать нечего.
#[cfg(windows)]
pub fn wait_webview(paths: &crate::storage::Paths) {
    let locks = webview_locks(&paths.root);
    let busy = || {
        locks
            .iter()
            .any(|l| l.exists() && std::fs::remove_file(l).is_err())
    };
    let free_within = |time: Duration| {
        let deadline = Instant::now() + time;
        while busy() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
        }
        !busy()
    };
    // Движок закрытого Silqo обычно уходит за секунду-две.
    if free_within(Duration::from_secs(5)) {
        return;
    }
    // Не ушёл — он ничей (профиль наш, см. `instance`): с другими аргументами движка
    // окно к нему не подключится (0x8007139F, #67), а сам он, бывало, жил минутами.
    crate::system::leftover::kill(&paths.root);
    free_within(Duration::from_secs(5));
}

#[cfg(not(windows))]
pub fn wait_webview(_paths: &crate::storage::Paths) {}

/// `lockfile` Chromium в папках данных WebView2: вкладки, интерфейс и панели ИИ.
#[cfg(windows)]
fn webview_locks(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("webview")];
    if let Ok(entries) = std::fs::read_dir(root) {
        dirs.extend(
            entries
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("ai-"))
                .map(|e| e.path()),
        );
    }
    dirs.into_iter()
        .map(|d| d.join("EBWebView").join("lockfile"))
        .collect()
}

/// Сколько новая версия должна проработать, прежде чем удалить прежний exe:
/// если она не запускается или сразу падает, `silqo.exe.old` можно вернуть на место.
#[cfg_attr(not(windows), allow(dead_code))]
const KEEP_OLD: Duration = Duration::from_secs(10 * 60);

/// Остатки прошлых обновлений: недокачанные файлы сразу, а прежний exe —
/// когда эта версия проработает [`KEEP_OLD`].
pub fn cleanup() {
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let old = old_path(&exe);
        if old.exists() {
            thread::spawn(move || {
                thread::sleep(KEEP_OLD);
                let _ = std::fs::remove_file(old);
            });
        }
        let Some(dir) = exe.parent() else {
            return;
        };
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if is_partial_update(&name) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

#[cfg(any(windows, test))]
fn is_partial_update(name: &str) -> bool {
    name.strip_suffix(".download")
        .and_then(|name| name.strip_prefix("silqo-"))
        .and_then(|part| Version::parse(part.strip_prefix("copy-").unwrap_or(part)))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u32, minor: u32, patch: u32) -> Version {
        Version(major, minor, patch, None)
    }

    fn beta(major: u32, minor: u32, patch: u32, n: u32) -> Version {
        Version(major, minor, patch, Some(n))
    }

    #[test]
    fn parses_versions() {
        assert_eq!(Version::parse("v0.3.0"), Some(v(0, 3, 0)));
        assert_eq!(Version::parse("1.10.2"), Some(v(1, 10, 2)));
        assert_eq!(Version::parse("v1.2"), None);
        assert_eq!(Version::parse("v1.2.3.4"), None);
        assert_eq!(Version::parse("v1.2.3-rc1"), None);
        assert_eq!(Version::parse("v+1.2.3"), None);
        assert!(v(0, 10, 0) > v(0, 9, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        if BETA_BUILD.is_none() {
            assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
            assert!(!Version::current().is_beta());
            assert_eq!(current_string(), env!("CARGO_PKG_VERSION"));
        }
    }

    #[test]
    fn silqo_preview_precedes_its_stable_version() {
        assert!(beta(0, 8, 5, 7) < beta(1, 0, 0, 8));
        assert!(beta(1, 0, 0, 8) < beta(1, 0, 0, 9));
        assert!(beta(1, 0, 0, 65535) < v(1, 0, 0));
        assert!(v(1, 0, 0) < beta(1, 0, 1, 10));
    }

    #[test]
    fn beta_builds_sit_between_releases() {
        assert_eq!(Version::parse("0.5.4-beta.312"), Some(beta(0, 5, 4, 312)));
        assert_eq!(Version::parse("v0.5.4-beta.7\n"), Some(beta(0, 5, 4, 7)));
        assert_eq!(Version::parse("0.5.4-beta.0"), None);
        assert_eq!(Version::parse("0.5.4-beta."), None);
        assert_eq!(Version::parse("0.5.4-beta.3a"), None);
        assert_eq!(Version::parse("0.5-beta.3"), None);
        assert_eq!(beta(0, 5, 4, 312).to_string(), "0.5.4-beta.312");
        assert!(v(0, 5, 4) < beta(0, 5, 4, 1));
        assert!(beta(0, 5, 4, 9) < beta(0, 5, 4, 312));
        assert!(beta(0, 5, 4, 312) < v(0, 5, 5));
        assert!(v(0, 5, 5) < beta(0, 5, 5, 313));
    }

    fn published(tag: &str, prerelease: bool) -> serde_json::Value {
        let assets: Vec<_> = [ASSET, "silqo-linux-x86_64.tar.gz", SUMS, notes::BETA_NOTES]
            .iter()
            .map(|name| serde_json::json!({"name": name, "state": "uploaded", "size": 20}))
            .collect();
        serde_json::json!({"tag_name": tag, "prerelease": prerelease, "draft": false, "assets": assets})
    }

    #[test]
    fn update_cleanup_is_limited_to_silqo_files() {
        assert!(is_partial_update("silqo-0.8.5-beta.6.download"));
        assert!(is_partial_update("silqo-copy-0.8.5.download"));
        assert!(!is_partial_update("axiom-0.8.5.download"));
        assert!(!is_partial_update("silqo-notes.download"));
    }

    #[test]
    fn legacy_shared_profile_build_is_never_an_update() -> Result<()> {
        let mut old = published("preview-0.8.5-5-07cf4d8", true);
        old["assets"][0]["name"] = "Axiom-windows-x64.exe".into();
        old["assets"][1]["name"] = "axiom-linux-x86_64.tar.gz".into();
        assert_eq!(select_release(&serde_json::to_string(&[old])?)?, None);
        Ok(())
    }

    #[test]
    fn preview_pins_the_tag_and_skips_incomplete_uploads() -> Result<()> {
        let tag = "preview-9.9.9-10-abcdef0";
        let mut releases = vec![
            published("preview-9.9.9-9-111aaaa", true),
            published(tag, true),
            published("preview-9.9.9-11-222bbbb", true),
            published("preview-9.9.9-12-333cccc", true),
            published("preview-9.9.9-13-444dddd", true),
            published("preview-9.9.9-14-555eeee", true),
            published("preview-9.9.9-15-666ffff", false),
            published("windows-0.8.5-2845b31", true),
        ];
        releases[2]["draft"] = true.into();
        releases[3]["assets"][2]["state"] = "new".into();
        releases[4]["assets"][2]["size"] = 0.into();
        // В старых Preview с обновлением из Axiom нет NOTES.txt.
        releases[5]["assets"][3]["name"] = "LICENSE.txt".into();
        let latest = select_release(&serde_json::to_string(&releases)?)?;
        assert_eq!(latest, Release::preview(tag));
        let mut up = Updater::new();
        up.set_beta(true);
        up.on_checked(Ok(latest), true);
        let view = up.view(false, false);
        assert_eq!(view.latest.as_deref(), Some("9.9.9-beta.10"));
        assert_eq!(view.page, format!("{REPO}/releases/tag/{tag}"));
        assert_eq!(up.tag_for(beta(9, 9, 9, 10)).as_deref(), Some(tag));
        releases.push(published("v9.9.10", false));
        assert_eq!(
            select_release(&serde_json::to_string(&releases)?)?,
            Release::stable("v9.9.10")
        );
        assert_eq!(select_release("[]")?, None);
        assert!(select_release("not JSON").is_err());
        Ok(())
    }

    #[test]
    fn preview_seven_updates_to_silqo_then_to_stable() -> Result<()> {
        let old = published("preview-0.8.5-7-59ce6a8", true);
        let new = published("preview-1.0.0-8-1234abc", true);
        let mut feed = vec![new, old];
        assert_eq!(
            select_release(&serde_json::to_string(&feed)?)?,
            Release::preview("preview-1.0.0-8-1234abc")
        );
        feed.push(published("v1.0.0", false));
        assert_eq!(
            select_release(&serde_json::to_string(&feed)?)?,
            Release::stable("v1.0.0")
        );
        Ok(())
    }

    #[test]
    fn preview_35_accepts_stable_and_then_a_newer_base_version() -> Result<()> {
        let preview = "preview-1.0.0-35-abc1234";
        let next = "preview-1.0.1-36-abc5678";
        let mut feed = vec![published(preview, true), published("v1.0.0", false)];
        feed[1]["assets"][2]["state"] = "new".into();
        assert_eq!(
            select_release(&serde_json::to_string(&feed)?)?,
            Release::preview(preview)
        );
        feed[1]["assets"][2]["state"] = "uploaded".into();
        assert_eq!(
            select_release(&serde_json::to_string(&feed)?)?,
            Release::stable("v1.0.0")
        );
        feed.push(published(next, true));
        assert_eq!(
            select_release(&serde_json::to_string(&feed)?)?,
            Release::preview(next)
        );
        Ok(())
    }

    #[test]
    fn invalid_or_noncanonical_tags_are_not_download_paths() {
        for tag in [
            "beta",
            "preview-1.2.3-0-aaaaaaa",
            "preview-1.2.3-65536-aaaaaaa",
            "preview-1.2.3-01-aaaaaaa",
            "preview-v1.2.3-9-aaaaaaa",
            "preview-1.2.3-5-../evil",
            "preview-1.2.3-5-aaaaaaa/path",
            "preview-1.2.3-5-zzzzzzz",
            "preview-1.2.3-5-aaaaaaa-ignored",
        ] {
            assert!(Release::preview(tag).is_none(), "{tag}");
        }
        assert!(Release::stable("1.2.3").is_none());
        assert!(Release::stable("v1.2.3-beta.1").is_none());
    }

    #[test]
    fn same_build_does_not_offer_itself() {
        let mut up = Updater::new();
        let current = Version::current();
        up.on_checked(
            Ok(Some(Release {
                version: current,
                tag: String::new(),
                binary_sha: None,
            })),
            false,
        );
        assert!(up.view(false, false).latest.is_none());
        if let Some(sha) = option_env!("SILQO_PREVIEW_SHA") {
            assert!(up.release_page(current).ends_with(&sha[..7]));
        }
    }

    #[test]
    fn switching_channel_drops_stale_answer() {
        let mut up = Updater::new();
        up.latest = Release::stable("v0.5.5");
        up.checked = Checked::Ok;
        up.set_beta(true);
        assert!(up.beta && up.latest.is_none() && up.checked == Checked::Never);
        up.phase = Phase::Checking;
        up.on_checked(Ok(Release::stable("v9.9.9")), false);
        assert_eq!(up.latest, None);
        assert_eq!(up.phase, Phase::Idle);
        let preview = Release::preview("preview-9.9.9-1-123abcd");
        up.on_checked(Ok(preview.clone()), true);
        assert_eq!(up.latest, preview);
        up.set_beta(false);
        assert!(up.latest.is_none());
    }

    #[test]
    fn channels_ignore_stale_results_and_downgrades() -> Result<()> {
        let mut up = Updater::new();
        up.set_beta(false);
        up.on_checked(Ok(None), false);
        assert_eq!(up.checked, Checked::Empty);
        up.on_checked(Ok(Release::preview("preview-9.9.9-20-0ab12cd")), false);
        assert!(up.latest.is_none());
        up.on_checked(Ok(Release::stable("v0.0.1")), false);
        assert!(up.latest.is_none());
        up.phase = Phase::Failed;
        assert!(up.set_beta(true));
        assert_eq!(up.phase, Phase::Idle);
        up.manual = true;
        assert!(!up.on_checked(Ok(Release::stable("v9.9.9")), false));
        up.on_checked(Ok(Release::preview("preview-9.9.9-20-0ab12cd")), true);
        up.phase = Phase::Downloading;
        assert!(!up.set_beta(false));
        assert!(up.beta && up.latest.is_some());
        let target = Release::stable("v1.0.1").ok_or_else(|| anyhow!("valid tag"))?;
        let mut item = published("v1.0.1", false);
        assert_eq!(
            validate_stable(&item.to_string(), &target)?,
            Some(target.clone())
        );
        item["assets"][2]["size"] = 0.into();
        assert!(validate_stable(&item.to_string(), &target).is_err());
        assert!(validate_stable(&published("v1.0.2", false).to_string(), &target).is_err());
        assert!(validate_stable(&published("v1.0.1", true).to_string(), &target).is_err());
        Ok(())
    }

    #[test]
    fn open_beta_respects_an_explicit_opt_out() {
        let mut settings = crate::settings::Settings::default();
        assert!(!settings.beta_channel(false));
        assert!(settings.beta_channel(true));
        settings.beta = Some(false);
        assert!(!settings.beta_channel(true));
        assert!(!settings.beta_channel(false));
    }

    /// Пустое устройство для `curl --output` есть на самом деле (однажды путь
    /// сломала автозамена, и проверка обновлений на Linux молча падала).
    #[cfg(unix)]
    #[test]
    #[cfg(not(windows))]
    fn null_device_exists() {
        assert!(Path::new(NULL_DEVICE).exists());
    }

    #[test]
    fn reads_tag_from_redirect() -> Result<()> {
        let releases = format!("{}/releases", base_url());
        assert_eq!(
            release_from_redirect(&format!("{releases}/tag/v0.3.1"))?,
            Release::stable("v0.3.1")
        );
        assert_eq!(release_from_redirect(&releases)?, None);
        assert!(release_from_redirect("https://example.org/releases/tag/v9.0.0").is_err());
        assert!(release_from_redirect("").is_err());
        Ok(())
    }

    #[test]
    fn finds_checksum() {
        let hash = "a".repeat(64);
        let sums = format!(
            "{}  silqo_amd64.deb\n{hash}  Silqo-windows-x64.exe\n{}  Silqo-windows-x64.zip\n",
            "b".repeat(64),
            "c".repeat(64)
        );
        assert_eq!(checksum_for(&sums, ASSET), Some(hash.clone()));
        assert_eq!(checksum_for(&format!("{hash} *{ASSET}"), ASSET), Some(hash));
        assert_eq!(checksum_for("zzz  Silqo-windows-x64.exe", ASSET), None);
        assert_eq!(checksum_for("", ASSET), None);
        assert!(checksum_for(&format!("{sums}{sums}"), ASSET).is_none());
    }

    #[test]
    fn github_digest_is_bound_to_the_corresponding_file() -> Result<()> {
        let mut release = published("preview-9.9.9-10-abcdef0", true);
        let i = if cfg!(windows) { 0 } else { 1 };
        let sha = "d".repeat(64);
        release["assets"][i]["digest"] = format!("sha256:{sha}").into();
        let select = |data: &serde_json::Value| select_release(&format!("[{data}]"));
        assert_eq!(select(&release)?.and_then(|r| r.binary_sha), Some(sha));
        release["assets"][i]["digest"] = "sha256:short".into();
        assert!(select(&release)?.is_none());
        release["assets"][i]["digest"] = serde_json::Value::Null;
        release["assets"][i]["size"] = 536870913.into();
        assert!(select(&release)?.is_none());
        Ok(())
    }

    #[test]
    fn old_file_sits_next_to_exe() {
        let exe = Path::new(r"C:\Programs\Silqo\silqo.exe");
        assert_eq!(old_path(exe), Path::new(r"C:\Programs\Silqo\silqo.exe.old"));
    }

    #[cfg(windows)]
    #[test]
    fn missing_partial_or_failed_update_does_not_displace_the_working_build() -> Result<()> {
        use sha2::{Digest, Sha256};
        use std::{fs, path::Path};

        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("silqo.exe");
        let old = old_path(&exe);
        let part = dir.path().join("next.download");
        let a = b"MZ original";
        let b = b"MZ complete download";
        let previous = format!("{:x}", Sha256::digest(a));
        let next = format!("{:x}", Sha256::digest(b));
        fs::write(&exe, a)?;
        fs::write(&old, b"earlier backup")?;
        let blocked = |file: &Path, digest: &str| {
            replace_checked(&exe, file, &next, digest, || -> Result<()> {
                panic!("incomplete update must not launch")
            })
        };
        assert!(blocked(&part, &previous).is_err());
        fs::write(&part, b"MZ partial")?;
        assert!(blocked(&part, &previous).is_err());
        fs::write(&part, b)?;
        assert!(blocked(&part, &next).is_err());
        assert_eq!(fs::read(&old)?, b"earlier backup");
        assert_eq!(fs::read(&exe)?, a);
        let mut attempted = false;
        let result: Result<()> = replace_checked(&exe, &part, &next, &previous, || {
            attempted = true;
            assert_eq!(fs::read(&old)?, a);
            assert_eq!(fs::read(&exe)?, b);
            assert!(fs::OpenOptions::new().write(true).open(&exe).is_err());
            bail!("искусственный отказ запуска");
        });
        assert!(attempted && result.is_err());
        assert_eq!(fs::read(&exe)?, a);
        fs::write(&part, b)?;
        replace_checked(&exe, &part, &next, &previous, || Ok(()))?;
        assert_eq!(fs::read(&exe)?, b);
        assert_eq!(fs::read(&old)?, a);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn checked_file_cannot_be_swapped() {
        use sha2::{Digest, Sha256};
        use std::fs;

        let dir = std::env::temp_dir().join(format!("axiom-update-lock-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let exe = dir.join("silqo.exe");
        let body = b"MZ not really a program".to_vec();
        let _ = fs::write(&exe, &body);
        let sum: String = Sha256::digest(&body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let mut locked = open_locked(&exe);
        let checked = locked.as_mut().ok().map(|f| check(f, &sum).is_ok());
        // Пока файл открыт для проверки и запуска, подменить его нельзя.
        let renamed = fs::rename(&exe, dir.join("other.exe")).is_ok();
        let written = fs::OpenOptions::new().write(true).open(&exe).is_ok();
        drop(locked);
        let wrong = fs::File::open(&exe).map(|mut f| check(&mut f, &"0".repeat(64)).is_err());
        let renamed_after = fs::rename(&exe, dir.join("other.exe")).is_ok();
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(checked, Some(true));
        assert!(!renamed && !written);
        assert!(wrong.is_ok_and(|e| e));
        assert!(renamed_after);
    }

    #[cfg(windows)]
    #[test]
    fn running_exe_is_detected() {
        let me = std::env::current_exe().unwrap_or_default();
        assert!(running(&me));
        let file = std::env::temp_dir().join(format!("axiom-not-running-{}", std::process::id()));
        let _ = std::fs::write(&file, b"MZ");
        let idle = running(&file);
        let _ = std::fs::remove_file(&file);
        assert!(!idle);
    }
}
