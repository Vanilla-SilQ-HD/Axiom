//! Окно до запуска браузера. Не открывает сессию, историю или движок вкладок
//! основного профиля. Выбранный профиль запускается обычным путём через instance.
use anyhow::Result;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

use crate::{
    settings::Settings,
    storage::{
        Paths,
        profiles::{ASK, Preferences, Profiles, valid_id},
    },
    tabs::webview,
    ui::{self, Language},
};

pub(crate) fn show(profiles: Profiles, base: &Paths, prefs: Preferences) -> Result<()> {
    let entries = profiles.startup_choices();
    let settings = Settings::load(base);
    let (title, lang) = match settings.ui_language {
        Language::Ru => ("Silqo — Выбор профиля", "ru"),
        Language::En => ("Silqo — Choose a profile", "en"),
    };
    #[cfg(target_os = "linux")]
    crate::system::gpu::apply(settings.gpu, crate::reports::heavy_crashes(&base.root));
    #[cfg(windows)]
    crate::system::webview2::ensure(settings.ui_language)?;

    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title(title)
        .with_window_icon(super::window_icon::load(super::window_icon::selected(
            &settings,
        )))
        .with_inner_size(LogicalSize::new(480.0, 480.0))
        .with_min_inner_size(LogicalSize::new(320.0, 260.0))
        .with_focused(!webview::test_mode())
        .build(&event_loop)?;
    let mut context = WebContext::new(Some(base.root.join("profile-picker")));
    let url = format!("{}profile-start.html?lang={lang}", ui::ORIGIN);
    let origin = url.clone();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("silqo".into(), |_id, request| ui::serve(&request))
        .with_url(&url)
        .with_incognito(true)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_bounds(super::full_bounds(&window))
        .with_navigation_handler(move |to| to == url)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.uri().to_string() == origin && request.body().len() <= 16 {
                let _ = proxy.send_event(request.into_body());
            }
        });
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder
            .with_https_scheme(true)
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
    };
    let view = webview::build_child(builder, &window)?;
    webview::fill_window(&view, super::full_bounds(&window));
    let payload = serde_json::to_string(&(
        &entries,
        &prefs.looks,
        &settings.appearance.get("mode"),
        prefs.startup != ASK,
    ))?;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                webview::fill_window(&view, super::full_bounds(&window));
            }
            Event::UserEvent(msg) if msg == "ready" => {
                let _ = view.evaluate_script(&format!("renderProfiles(...{payload})"));
            }
            Event::UserEvent(msg) if msg == "cancel" => *flow = ControlFlow::Exit,
            Event::UserEvent(id) if valid_id(&id) && entries.iter().any(|e| e.id == id) => {
                if profiles.lookup(&id).is_ok() && crate::launch::spawn(&id, &[]).is_ok() {
                    *flow = ControlFlow::Exit;
                } else {
                    let _ = view.evaluate_script("profileLaunchFailed()");
                }
            }
            _ => {}
        }
    })
}
