//! Silqo — лёгкий браузер на системном WebView.
//!
//! Архитектура: окна `tao`, в каждом служебный webview с интерфейсом (`ui/`)
//! и дочерние webview для вкладок и панели ИИ поверх области контента.
//! Интерфейс общается с Rust через IPC `wry`, сайты доступа к IPC не имеют.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// `eprintln!`, который не паникует. stderr направлен в журнал (`reports::journal`),
/// а стандартный `eprintln!` паникует, если запись не прошла: на полном диске
/// строка журнала роняла весь браузер, а отчёт о вылете уже не мог записаться.
/// Объявлен до модулей — и заменяет стандартный во всём крейте.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stderr(), $($arg)*);
    }};
}

mod adblock;
mod agent;
mod ai_panel;
mod app;
mod downloads;
mod events;
mod instance;
mod ipc;
mod launch;
mod net;
mod reports;
mod settings;
mod stats;
mod storage;
mod suggest;
mod system;
mod tabs;
mod taskman;
mod translate;
mod ui;
mod update;

use anyhow::Result;
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
};

use crate::{app::App, events::UserEvent};

/// Дошли до окна, а не до служебной команды (`--install` и др.): о неудаче надо
/// сказать окном — консоли у release-сборки на Windows нет.
#[cfg_attr(not(windows), allow(dead_code))]
static OPENING_WINDOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn main() {
    // `args_os`: `args()` паникует на имени файла не в UTF-8 (бывает на Linux).
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if let Err(err) = run(&args) {
        report_fatal(&err, &args);
        std::process::exit(1);
    }
}

// Ключ профиля только в начале или за внутренним ключом перезапуска.
// Аргументы после ссылки из другой программы профиль выбрать не могут.
fn profile_id(args: &[String]) -> Result<&str> {
    let first = args.first().map(String::as_str);
    let flag = match first {
        Some(
            RELAUNCH_FLAG
            | launch::SAFE
            | launch::NORMAL
            | update::UPDATED_FLAG
            | system::handoff::FLAG,
        ) => args.get(1).map(String::as_str),
        _ => first,
    };
    if flag == Some("--profile") {
        anyhow::bail!("нужен идентификатор профиля");
    }
    let id = flag
        .and_then(|s| s.strip_prefix("--profile="))
        .unwrap_or(storage::profiles::DEFAULT);
    anyhow::ensure!(
        storage::profiles::valid_id(id),
        "неверный идентификатор профиля"
    );
    Ok(id)
}

fn selected(args: &[String]) -> Result<(storage::profiles::Profiles, storage::Paths)> {
    let id = profile_id(args)?;
    Ok(storage::profiles::Profiles::select(
        storage::Paths::resolve()?,
        id,
    )?)
}

fn run(args: &[String]) -> Result<()> {
    // Служебные команды без окна — только первым аргументом. Windows подставляет
    // адрес ссылки в `"silqo.exe" "%1"` как есть, и ссылка с кавычкой внутри
    // (`https://x/" --uninstall "`) иначе добавила бы свои ключи.
    let command = args.first().map(String::as_str);
    if command == Some("--uninstall") {
        return system::uninstall();
    }
    if command == Some("--install") {
        let path = system::install()?;
        println!("Silqo установлен: {}", path.display());
        return Ok(());
    }
    if command == Some("--check-import") {
        return check_import();
    }
    OPENING_WINDOW.store(true, std::sync::atomic::Ordering::Relaxed);
    let updated = command == Some(update::UPDATED_FLAG);
    let relaunched = matches!(command, Some(RELAUNCH_FLAG | launch::NORMAL));
    let handed_off = command == Some(system::handoff::FLAG);
    let urls: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .map(absolute_file)
        .collect();

    let Some((profiles, paths)) = launch::select(args, &urls)? else {
        return Ok(());
    };
    let profile_arg = storage::profiles::Profiles::argument(&profiles.current);
    let requested = command == Some(launch::SAFE);
    // Оставленная открытым экземпляром метка не является сбоем.
    let recovery = !requested
        && !updated
        && !relaunched
        && !handed_off
        && urls.is_empty()
        && reports::crash_loop(&paths.root)
        && instance::reserve(&paths.root).is_some();
    let safe = requested || recovery;
    let settings = settings::Settings::load(&paths);
    let (mut temp, profiles, paths, settings) = if safe {
        let (temp, profiles, paths, settings) = launch::diagnostic(settings.ui_language)?;
        (Some(temp), profiles, paths, settings)
    } else {
        (None, profiles, paths, settings)
    };
    // До GTK и до первых потоков: переменные читают драйвер и процессы WebKit.
    // Тяжёлый режим, с которым Silqo раз за разом падает, уступает «Авто».
    #[cfg(target_os = "linux")]
    let gpu = system::gpu::apply(settings.gpu, reports::heavy_crashes(&paths.root));
    // Профиль уже открывала более новая версия: адреса — ей, а профиль не трогаем.
    // `SILQO_NO_HANDOFF` — для сборки из исходников на профиле, который уже открывала
    // установленная бета: проверить свою сборку, а не отдать запуск бете.
    if !safe
        && !updated
        && !handed_off
        && std::env::var_os(system::handoff::NO_HANDOFF).is_none()
        && system::handoff::to_newer(&paths, &urls, profile_arg.as_deref())
    {
        return Ok(());
    }
    // Новую версию запустила старая: ждём, пока та закроется, иначе адреса ушли бы ей.
    if updated {
        update::finish();
    }
    // Если Silqo уже открыт — передаём ему адреса и выходим (открытый, но ещё
    // не готовый — ждём, а не открываем второе окно в том же профиле).
    let Some(claimed) = instance::claim(&paths, &urls) else {
        return Ok(());
    };
    // Профиль наш. WebView2 только что закрытого или вылетевшего Silqo может ещё
    // держать его папку — тогда окно не создалось бы («Требуемый ресурс занят»).
    update::wait_webview(&paths);
    // Локальный журнал и метка для восстановления вкладок после сбоя.
    #[cfg(target_os = "linux")]
    let heavy = gpu.mode.heavy();
    #[cfg(not(target_os = "linux"))]
    let heavy = false;
    reports::start(&paths.root, heavy);
    ui::wallpaper::start(&paths.root);
    #[cfg(target_os = "linux")]
    gpu.announce(&paths);
    // Без WebView2 окна не будет: спросить, установить ли его, а не закрыться молча.
    #[cfg(windows)]
    system::webview2::ensure(settings.ui_language)?;
    stats::start(&paths.root);
    // Установленную копию и запись о версии меняем только после запуска нового окна.
    let updated_from = if safe || (cfg!(windows) && updated) {
        None
    } else {
        system::started(&paths, &profiles)
    };

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(windows)]
    system::session_end::install();
    let app = App::new(
        &event_loop,
        paths,
        profiles,
        &urls,
        app::Startup {
            settings,
            just_updated: updated,
            updated_from,
            relaunched,
            safe,
            recovery,
        },
    )?;
    events::spawn_ticker(event_loop.create_proxy());
    #[cfg(target_os = "linux")]
    quit_on_signals(event_loop.create_proxy());
    let registration = claimed.spawn(event_loop.create_proxy());
    let mut active = Some((app, registration));

    event_loop.run(move |event, target, control_flow| {
        #[cfg(windows)]
        let _dispatch = system::session_end::enter();
        let Some((app, registration)) = active.as_mut() else {
            *control_flow = ControlFlow::Exit;
            return;
        };
        *control_flow = ControlFlow::Wait;
        let flow = match event {
            _ if system::session_ending() => app::Flow::Exit,
            Event::WindowEvent {
                window_id, event, ..
            } => app.on_window_event(window_id, &event),
            Event::UserEvent(user_event) => app.handle(user_event),
            // Выход из системы, перезагрузка, Restart Manager: tao присылает только
            // это событие и сразу завершает процесс — CloseRequested не будет.
            Event::LoopDestroyed => app::Flow::Exit,
            _ => app::Flow::Continue,
        };
        // Новые окна (вкладку вытянули из полосы, Ctrl+N) создаются только здесь.
        if flow == app::Flow::Continue && !system::session_ending() {
            app.open_windows(target);
        }
        // Запрос завершения сеанса мог прийти и внутри создания окна или WebView2.
        if flow == app::Flow::Exit || system::session_ending() {
            // Процессы движка, что умрут дальше, — часть закрытия, а не сбой.
            reports::closing();
            let restart = app.wants_restart();
            // Порт и токен на диске больше ни к чему, а адреса закрывающемуся окну
            // не отдаём: следующий запуск дождётся выхода и откроет окно сам.
            registration.release();
            app.shutdown();
            // Закрылись сами: следующий запуск не примет это за вылет.
            reports::finish();
            if restart && !system::session_ending() {
                relaunch(profile_arg.as_deref(), safe);
            }
            let watch = app.take_update_watch();
            if watch.is_some() || temp.is_some() {
                // До первого окна новой версии освобождаем WebView и замок профиля.
                drop(active.take());
            }
            drop(temp.take());
            if let Some(watch) = watch
                && let Err(err) = watch.wait()
            {
                eprintln!("Не удалось завершить восстановление обновления: {err:#}");
            }
            *control_flow = ControlFlow::Exit;
        }
    });
}

/// Ключ перезапуска самим Silqo ([`relaunch`]): вкладки возвращаются, даже если
/// «Восстанавливать вкладки» выключено — перезапуск не должен их терять.
const RELAUNCH_FLAG: &str = "--relaunch";

/// Запускает Silqo заново (поставили WARP: прокси движку дают только при запуске).
/// Новый процесс ждёт, пока этот отпустит замок профиля, и восстанавливает вкладки.
fn relaunch(profile: Option<&str>, normal: bool) {
    let spawned = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg(if normal {
                launch::NORMAL
            } else {
                RELAUNCH_FLAG
            })
            .args(profile)
            .spawn()
    });
    if let Err(err) = spawned {
        eprintln!("не удалось запустить Silqo заново: {err}");
    }
}

/// Linux: SIGTERM (выключение компьютера, выход из сеанса, `kill`), SIGINT (Ctrl+C
/// в терминале) и SIGHUP (терминал закрыли) раньше убивали процесс на месте: вкладки
/// не сохранялись, а следующий запуск принимал это за вылет и слал отчёт. Теперь
/// Silqo закрывается как по крестику. Второй такой сигнал завершает процесс сразу:
/// источник снят, и GLib возвращает сигналу действие по умолчанию.
#[cfg(target_os = "linux")]
fn quit_on_signals(proxy: tao::event_loop::EventLoopProxy<UserEvent>) {
    let signals = [
        (libc::SIGTERM, "SIGTERM"),
        (libc::SIGINT, "SIGINT"),
        (libc::SIGHUP, "SIGHUP"),
    ];
    for (signal, name) in signals {
        let proxy = proxy.clone();
        gtk::glib::unix_signal_add(signal, move || {
            eprintln!("получен {name}: Silqo закрывается");
            // Закрыть попросила система: даже если она оборвёт процесс раньше, чем он
            // закроется сам (выход из сеанса), это не вылет.
            reports::closing_on_request();
            let _ = proxy.send_event(UserEvent::Quit);
            gtk::glib::ControlFlow::Break
        });
    }
}

/// `--check-import`: что будет перенесено из каждого найденного браузера, без записи.
fn check_import() -> Result<()> {
    let paths = storage::Paths::resolve()?;
    let found = storage::import::detect();
    if found.is_empty() {
        println!("Других браузеров не найдено");
    }
    for browser in found {
        let profile = if browser.profile.is_empty() {
            String::new()
        } else {
            format!(", профиль «{}»", browser.profile)
        };
        match storage::import::import(browser.id, &paths, browser.available.unwrap_or_default()) {
            Ok(data) => println!(
                "{}{profile}: закладок {}, записей истории {}{}",
                browser.name,
                data.bookmarks.len(),
                data.history.len(),
                if data.settings.is_some() {
                    ", доступны настройки"
                } else {
                    ""
                }
            ),
            Err(err) => println!("{}{profile}: ошибка: {err:#}", browser.name),
        }
    }
    Ok(())
}

/// `axiom page.html` из консоли: относительный путь превращаем в полный,
/// иначе уже запущенное окно (у него другая рабочая папка) приняло бы его за адрес сайта.
fn absolute_file(arg: String) -> String {
    let path = std::path::Path::new(&arg);
    if path.is_relative()
        && path.is_file()
        && let Ok(full) = std::path::absolute(path)
    {
        return full.display().to_string();
    }
    arg
}

/// Пишет фатальную ошибку в stderr и в файл рядом с профилем,
/// потому что в release-сборке на Windows консоли нет.
fn report_fatal(err: &anyhow::Error, args: &[String]) {
    let text = format!("Silqo не смог запуститься: {err:#}");
    eprintln!("{text}");
    let selected = selected(args);
    if let Ok((_, paths)) = &selected {
        use std::io::Write;
        let _ = storage::create_private(&paths.root.join("last-error.log"))
            .and_then(|mut file| file.write_all(text.as_bytes()));
        reports::finish();
    }
    #[cfg(windows)]
    if OPENING_WINDOW.load(std::sync::atomic::Ordering::Relaxed) && !system::webview2::shown(err) {
        let language = selected
            .map(|(_, p)| settings::Settings::load(&p).ui_language)
            .unwrap_or_default();
        system::webview2::tell_start_failed(err, language);
    }
}
