//! Служебный webview интерфейса: раздача файлов `ui/` по протоколу `silqo://`
//! и проверка, что IPC пришёл именно отсюда.

pub mod hotkeys;
pub mod wallpaper;

use std::borrow::Cow;

use wry::http::{Request, Response, StatusCode, header::CONTENT_TYPE};

/// На Windows wry отдаёт свой протокол как `https://silqo.localhost/`.
#[cfg(windows)]
pub const ORIGIN: &str = "https://silqo.localhost/";
#[cfg(not(windows))]
pub const ORIGIN: &str = "silqo://localhost/";

/// Профиль WebView2 интерфейса (папка `webview/EBWebView/WV2Profile_ui`). Окружение у интерфейса
/// общее со вкладками — свой набор служебных процессов движка стоил бы ~60 МБ, — а
/// профиль свой: расширения ставятся только в профиль вкладок, и в интерфейс с
/// командами браузера им хода нет.
#[cfg(windows)]
pub const PROFILE: &str = "ui";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ru,
    En,
}

thread_local! {
    // Меню движка и страницы ошибок создаются в потоке интерфейса без доступа к App.
    // Язык общий для всех окон профиля, включая уже открытые вкладки.
    static NATIVE_LANGUAGE: std::cell::Cell<Language> = const { std::cell::Cell::new(Language::Ru) };
}

pub fn set_native_language(language: Language) {
    NATIVE_LANGUAGE.set(language);
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn native_language() -> Language {
    NATIVE_LANGUAGE.get()
}

pub const DISPLAY_NAME: &str = "Silqo";

pub fn window_title(private: bool, language: Language) -> &'static str {
    match (private, language) {
        (false, _) => DISPLAY_NAME,
        (true, Language::Ru) => "Silqo — инкогнито",
        (true, Language::En) => "Silqo — Incognito",
    }
}

pub fn url() -> String {
    // Только для разработки: открыть нужный экран сразу (`SILQO_UI_HASH=settings:look`).
    #[cfg(debug_assertions)]
    if let Ok(hash) = std::env::var("SILQO_UI_HASH")
        && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':')
    {
        return format!("{ORIGIN}index.html#{hash}");
    }
    format!("{ORIGIN}index.html")
}

/// Интерфейс окна: у окна инкогнито — с пометкой, чтобы он с первого кадра выглядел
/// как окно инкогнито (см. `ui/app.js`).
pub fn url_for(private: bool, language: Language) -> String {
    let url = url();
    let query = match (private, language) {
        (false, Language::Ru) => return url,
        (true, Language::Ru) => "incognito",
        (false, Language::En) => "lang=en",
        (true, Language::En) => "incognito&lang=en",
    };
    match url.split_once('#') {
        Some((page, hash)) => format!("{page}?{query}#{hash}"),
        None => format!("{url}?{query}"),
    }
}

/// Источник сообщения — страница интерфейса, а не сайт.
pub fn is_ui_origin(url: &str) -> bool {
    url.starts_with(ORIGIN)
}

/// Картинки извне — только фавиконки сайтов (`<origin>/favicon.ico`): интерфейс
/// других картинок из сети не грузит, а свой CSS человека (тоже часть интерфейса)
/// не сможет ничего унести на чужой сервер под видом картинки по другому адресу.
/// Свой CSS ещё и чистится перед применением (`applyUserCss` в `ui/app.js`).
/// `blob:` — превью файлов, выбранных в «Сообщить о проблеме»: адреса `blob:`
/// создаёт только сама страница интерфейса.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                   img-src 'self' data: blob: https://*:*/favicon.ico http://*:*/favicon.ico; \
                   media-src blob:; \
                   font-src 'self'; connect-src 'none'; \
                   base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

struct Asset {
    path: &'static str,
    mime: &'static str,
    #[cfg_attr(debug_assertions, allow(dead_code))]
    bytes: &'static [u8],
}

const ASSETS: &[Asset] = &[
    Asset {
        path: "/logo.svg",
        mime: "image/svg+xml",
        bytes: include_bytes!("../../assets/logo.svg"),
    },
    Asset {
        path: "/window-icons.png",
        mime: "image/png",
        bytes: include_bytes!("../../ui/window-icons.png"),
    },
    Asset {
        path: "/index.html",
        mime: "text/html; charset=utf-8",
        bytes: include_bytes!("../../ui/index.html"),
    },
    Asset {
        path: "/styles.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/styles.css"),
    },
    Asset {
        path: "/profile-start.html",
        mime: "text/html; charset=utf-8",
        bytes: include_bytes!("../../ui/profile-start.html"),
    },
    Asset {
        path: "/tab-library.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/tab-library.css"),
    },
    Asset {
        path: "/hub.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/hub.js"),
    },
    Asset {
        path: "/hub.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/hub.css"),
    },
    Asset {
        path: "/page-tools.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/page-tools.js"),
    },
    Asset {
        path: "/page-tools.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/page-tools.css"),
    },
    Asset {
        path: "/devices.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/devices.js"),
    },
    Asset {
        path: "/photo.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/photo.css"),
    },
    Asset {
        path: "/planner.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/planner.css"),
    },
    Asset {
        path: "/tour.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/tour.css"),
    },
    Asset {
        path: "/tab-map.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/tab-map.css"),
    },
    Asset {
        path: "/workbench.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/workbench.css"),
    },
    Asset {
        path: "/download-filters.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/download-filters.css"),
    },
    Asset {
        path: "/features.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/features.css"),
    },
    Asset {
        path: "/batch.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/batch.css"),
    },
    Asset {
        path: "/panes.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/panes.js"),
    },
    Asset {
        path: "/photo.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/photo.js"),
    },
    Asset {
        path: "/versions.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/versions.js"),
    },
    Asset {
        path: "/planner.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/planner.js"),
    },
    Asset {
        path: "/workspace.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/workspace.js"),
    },
    Asset {
        path: "/tour.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/tour.js"),
    },
    Asset {
        path: "/address.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/address.js"),
    },
    Asset {
        path: "/tab-map.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/tab-map.js"),
    },
    Asset {
        path: "/workbench.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/workbench.js"),
    },
    Asset {
        path: "/download-filters.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/download-filters.js"),
    },
    Asset {
        path: "/features.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/features.js"),
    },
    Asset {
        path: "/search.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/search.js"),
    },
    Asset {
        path: "/tab-memory.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/tab-memory.js"),
    },
    Asset {
        path: "/batch.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/batch.js"),
    },
    Asset {
        path: "/study.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/study.css"),
    },
    Asset {
        path: "/study.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/study.js"),
    },
    Asset {
        path: "/studio.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/studio.css"),
    },
    Asset {
        path: "/studio.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/studio.js"),
    },
    Asset {
        path: "/center.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/center.css"),
    },
    Asset {
        path: "/personal.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/personal.css"),
    },
    Asset {
        path: "/sync.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/sync.css"),
    },
    Asset {
        path: "/center.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/center.js"),
    },
    Asset {
        path: "/personal.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/personal.js"),
    },
    Asset {
        path: "/sync.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/sync.js"),
    },
    Asset {
        path: "/desk.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/desk.css"),
    },
    Asset {
        path: "/vertical-tabs.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/vertical-tabs.js"),
    },
    Asset {
        path: "/desk.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/desk.js"),
    },
    Asset {
        path: "/recovery.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/recovery.js"),
    },
    Asset {
        path: "/tab-library.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/tab-library.js"),
    },
    Asset {
        path: "/profiles.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/profiles.js"),
    },
    Asset {
        path: "/app.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/app.js"),
    },
    Asset {
        path: "/i18n.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/i18n.js"),
    },
    Asset {
        path: "/icons.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/icons.js"),
    },
    Asset {
        path: "/motion.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/motion.js"),
    },
    Asset {
        path: "/settings.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/settings.js"),
    },
    Asset {
        path: "/assistant-settings.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/assistant-settings.js"),
    },
    Asset {
        path: "/agent.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/agent.js"),
    },
    Asset {
        path: "/helper.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/helper.js"),
    },
    Asset {
        path: "/downloads.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/downloads.js"),
    },
    Asset {
        path: "/update.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/update.js"),
    },
    Asset {
        path: "/translate.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/translate.js"),
    },
    Asset {
        path: "/zoom.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/zoom.js"),
    },
    Asset {
        path: "/snapshot.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/snapshot.js"),
    },
    Asset {
        path: "/newtab.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/newtab.js"),
    },
    Asset {
        path: "/tabmenu.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/tabmenu.js"),
    },
    Asset {
        path: "/bookmarks.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/bookmarks.js"),
    },
    Asset {
        path: "/applink.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/applink.js"),
    },
    Asset {
        path: "/passwords.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/passwords.js"),
    },
    Asset {
        path: "/passwords.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/passwords.css"),
    },
    Asset {
        path: "/permissions.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/permissions.js"),
    },
    Asset {
        path: "/adblock.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/adblock.js"),
    },
    Asset {
        path: "/warp.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/warp.js"),
    },
    Asset {
        path: "/barfit.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/barfit.js"),
    },
    Asset {
        path: "/island.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/island.js"),
    },
    Asset {
        path: "/history.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/history.js"),
    },
    Asset {
        path: "/history.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/history.css"),
    },
    Asset {
        path: "/tasks.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/tasks.js"),
    },
    Asset {
        path: "/tasks.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/tasks.css"),
    },
    Asset {
        path: "/dlpage.js",
        mime: "text/javascript; charset=utf-8",
        bytes: include_bytes!("../../ui/dlpage.js"),
    },
    Asset {
        path: "/dlpage.css",
        mime: "text/css; charset=utf-8",
        bytes: include_bytes!("../../ui/dlpage.css"),
    },
];

pub fn serve(request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = match request.uri().path() {
        "/" | "" => "/index.html",
        p => p,
    };
    // Снимок страницы под окном. Этот протокол есть только у webview интерфейса,
    // поэтому сайты во вкладках снимок не запросят.
    if let Some((mime, bytes)) = crate::tabs::snapshot::serve(path) {
        return respond(StatusCode::OK, mime, Cow::Owned(bytes));
    }
    #[cfg(windows)]
    if let Some(bytes) = crate::tabs::favicon::serve(path) {
        return respond(StatusCode::OK, "image/png", Cow::Owned(bytes));
    }
    // Своя картинка фона окна из профиля — тоже только интерфейсу.
    if let Some((mime, bytes)) = wallpaper::serve(path) {
        return respond(StatusCode::OK, mime, Cow::Owned(bytes));
    }
    if path == "/liquid.css" && crate::update::Version::current().is_beta() {
        let glass = Asset {
            path: "/liquid.css",
            mime: "text/css; charset=utf-8",
            bytes: include_bytes!("../../ui/liquid.css"),
        };
        return respond(StatusCode::OK, glass.mime, load(&glass));
    }
    let Some(asset) = ASSETS.iter().find(|a| a.path == path) else {
        return respond(
            StatusCode::NOT_FOUND,
            "text/plain",
            Cow::Borrowed(b"not found"),
        );
    };
    respond(StatusCode::OK, asset.mime, load(asset))
}

/// В debug-сборке файлы читаются с диска: правки интерфейса видны без пересборки.
#[cfg(debug_assertions)]
fn load(asset: &Asset) -> Cow<'static, [u8]> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/ui");
    std::fs::read(format!("{file}{}", asset.path))
        .map(Cow::Owned)
        .unwrap_or(Cow::Borrowed(asset.bytes))
}

#[cfg(not(debug_assertions))]
fn load(asset: &Asset) -> Cow<'static, [u8]> {
    Cow::Borrowed(asset.bytes)
}

fn respond(
    status: StatusCode,
    mime: &str,
    body: Cow<'static, [u8]>,
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, mime)
        .header("Content-Security-Policy", CSP)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .body(body)
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_logo_use_the_display_name() {
        for language in [Language::Ru, Language::En] {
            assert_eq!(window_title(false, language), "Silqo");
        }
        assert_eq!(window_title(true, Language::Ru), "Silqo — инкогнито");
        assert_eq!(window_title(true, Language::En), "Silqo — Incognito");
        assert!(ASSETS.iter().any(|a| {
            a.path == "/logo.svg"
                && a.mime == "image/svg+xml"
                && String::from_utf8_lossy(a.bytes).contains("<title>Silqo</title>")
        }));
    }

    #[test]
    fn origin_check() {
        assert!(is_ui_origin(&url()));
        assert!(is_ui_origin(&url_for(true, Language::En)));
        assert!(url_for(true, Language::Ru).contains("index.html?incognito"));
        assert!(url_for(true, Language::En).contains("index.html?incognito&lang=en"));
        assert!(url_for(false, Language::En).contains("index.html?lang=en"));
        assert!(!url_for(false, Language::Ru).contains("incognito"));
        assert!(!is_ui_origin("https://axiom.localhost/index.html"));
        assert!(!is_ui_origin("axiom://localhost/index.html"));
        assert!(!is_ui_origin("https://evil.example/silqo.localhost/"));
        assert!(!is_ui_origin("https://silqo.localhost.evil.example/"));
    }

    #[test]
    fn images_only_favicons() {
        let img = CSP
            .split(';')
            .map(str::trim)
            .find(|d| d.starts_with("img-src"))
            .unwrap_or_default();
        // Ни `https:` целиком, ни `*`: из сети — только /favicon.ico. `blob:` — не сеть,
        // а файлы, которые сама страница выбрала для «Сообщить о проблеме».
        for source in img.split_whitespace().skip(1) {
            assert!(
                matches!(source, "'self'" | "data:" | "blob:") || source.ends_with("/favicon.ico"),
                "{source}"
            );
        }
        let media = CSP
            .split(';')
            .map(str::trim)
            .find(|d| d.starts_with("media-src"));
        assert_eq!(media, Some("media-src blob:"));
    }

    #[test]
    fn serves_known_files_only() {
        let req = |p: &str| {
            Request::builder()
                .uri(format!("{ORIGIN}{p}"))
                .body(Vec::new())
        };
        let ok = req("app.js").map(|r| serve(&r).status());
        assert_eq!(ok.ok(), Some(StatusCode::OK));
        let glass = req("liquid.css").map(|r| serve(&r).status());
        let expected = if option_env!("SILQO_BETA_BUILD").is_some() {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        };
        assert_eq!(glass.ok(), Some(expected));
        let missing = req("../Cargo.toml").map(|r| serve(&r).status());
        assert_eq!(missing.ok(), Some(StatusCode::NOT_FOUND));
    }

    /// Каждый скрипт и стиль из обоих окон есть в ASSETS: забытый файл в выпуске
    /// (где читается не с диска, а из ASSETS) молча не загрузился бы.
    #[test]
    fn index_files_are_served() {
        check_assets("/index.html", 11);
        check_assets("/profile-start.html", 5);
    }

    fn check_assets(page: &str, minimum: usize) {
        let bytes = ASSETS
            .iter()
            .find(|a| a.path == page)
            .map(|a| a.bytes)
            .unwrap_or_default();
        let index = String::from_utf8_lossy(bytes);
        let mut files = 0;
        for attr in ["src=\"", "href=\""] {
            for part in index.split(attr).skip(1) {
                let name = part.split('"').next().unwrap_or_default();
                if !(name.ends_with(".js") || name.ends_with(".css") || name.ends_with(".svg")) {
                    continue;
                }
                files += 1;
                let path = format!("/{name}");
                assert!(ASSETS.iter().any(|a| a.path == path), "{name} нет в ASSETS");
            }
        }
        assert!(files >= minimum, "в {page} не нашлись скрипты и стили");
    }
}
