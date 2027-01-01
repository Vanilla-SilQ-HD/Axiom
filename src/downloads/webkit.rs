//! One WebKit download handler per context. Starting at WebKitGTK 2.40,
//! decide-destination may return true and provide the path asynchronously.
//! Hold the Download until the scheduler grants a slot or the user cancels.
use super::{DownloadEvent, DownloadId, Outcome, next_id};
use crate::{events::UserEvent, tabs::TabId};
use gtk::glib::{
    self, WeakRef, gobject_ffi as gobj,
    prelude::{ObjectExt, StaticType},
    translate::{IntoGlib, from_glib_none},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use webkit2gtk::{
    Download, DownloadExt, URIRequestExt, URIResponseExt, WebContext, WebContextExt,
    WebView as GtkView, WebViewExt,
};
use wry::{WebView, WebViewExtUnix};

struct Job {
    download: Download,
    path: Option<PathBuf>,
    cancelled: bool,
    failed: bool,
}
struct Owner {
    window: WeakRef<GtkView>,
    id: Option<TabId>,
    private: bool,
}

struct Browser {
    context: WeakRef<WebContext>,
    private: bool,
    events: EventLoopProxy<UserEvent>,
}
thread_local! {
    static CONTEXTS:RefCell<Vec<Browser>>=const{RefCell::new(Vec::new())};
    static VIEWS:RefCell<Vec<Owner>>=const{RefCell::new(Vec::new())};
    static JOBS:RefCell<HashMap<DownloadId,Job>>=RefCell::new(HashMap::new());
}

pub fn supports_queue() -> bool {
    // SAFETY: WebKit version accessors take no arguments and return unsigned values.
    unsafe {
        (
            webkit2gtk::ffi::webkit_get_major_version(),
            webkit2gtk::ffi::webkit_get_minor_version(),
        ) >= (2, 40)
    }
}

pub fn install(
    view: &WebView,
    tab: Option<TabId>,
    private: bool,
    events: EventLoopProxy<UserEvent>,
) {
    let widget = view.webview();
    let Some(context) = widget.context() else {
        return;
    };
    VIEWS.with(|views| {
        let mut v = views.borrow_mut();
        v.retain(|e| e.window.upgrade().is_some());
        v.push(Owner {
            window: widget.downgrade(),
            id: tab,
            private,
        });
    });
    CONTEXTS.with(|list| {
        let mut v = list.borrow_mut();
        v.retain(|e| e.context.upgrade().is_some());
        if !v
            .iter()
            .any(|e| e.context.upgrade().as_ref() == Some(&context))
        {
            v.push(Browser {
                context: context.downgrade(),
                private,
                events,
            });
        }
    });
    // Wry 0.57 installs a destination chooser even with no user callback.
    // Register our chooser at signal emission, before any of those handlers.
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        // SAFETY: WebContext is initialised, and hook is a static callback with
        // the ABI and signature of GSignalEmissionHook. No user pointer is held.
        let ok = unsafe {
            let signal = gobj::g_signal_lookup(
                c"download-started".as_ptr(),
                WebContext::static_type().into_glib(),
            );
            signal != 0
                && gobj::g_signal_add_emission_hook(
                    signal,
                    0,
                    Some(hook),
                    std::ptr::null_mut(),
                    None,
                ) != 0
        };
        if !ok {
            eprintln!("WebKitGTK: не удалось включить диспетчер загрузок");
        }
    });
}

unsafe extern "C" fn hook(
    _: *mut gobj::GSignalInvocationHint,
    n: u32,
    args: *const gobj::GValue,
    _: glib::ffi::gpointer,
) -> glib::ffi::gboolean {
    if n == 2 && !args.is_null() {
        // SAFETY: download-started is emitted on GTK's main thread with
        // WebContext and Download. Values live until the signal returns.
        let (ctx, d): (WebContext, Download) = unsafe {
            (
                from_glib_none(
                    gobj::g_value_get_object(args).cast::<webkit2gtk::ffi::WebKitWebContext>(),
                ),
                from_glib_none(
                    gobj::g_value_get_object(args.add(1)).cast::<webkit2gtk::ffi::WebKitDownload>(),
                ),
            )
        };
        let owner = CONTEXTS.with(|list| {
            list.borrow()
                .iter()
                .find(|c| c.context.upgrade().as_ref() == Some(&ctx))
                .map(|c| (c.private, c.events.clone()))
        });
        if let Some((private, events)) = owner {
            let source = d.web_view();
            let fallback = ctx.is_ephemeral() || private;
            let (tab, private) = VIEWS.with(|views| {
                views
                    .borrow()
                    .iter()
                    .find(|e| source.is_some() && e.window.upgrade() == source)
                    .map_or((None, fallback), |e| (e.id, e.private || fallback))
            });
            track(&d, tab, private, events);
        }
    }
    glib::ffi::GTRUE
}

fn track(d: &Download, tab: Option<TabId>, private: bool, events: EventLoopProxy<UserEvent>) {
    let id = next_id();
    let begin = events.clone();
    d.connect_decide_destination(move |d, suggested| {
        let deferred = supports_queue();
        let url = d
            .request()
            .and_then(|r| r.uri())
            .map_or_else(String::new, |u| u.to_string());
        let total = d.response().map(|r| r.content_length()).filter(|n| *n > 0);
        let path = if deferred {
            PathBuf::from(suggested)
        } else {
            let Some(dir) = super::folder().filter(|p| std::fs::create_dir_all(p).is_ok()) else {
                d.cancel();
                return true;
            };
            super::place(&dir, Path::new(suggested))
        };
        JOBS.with(|map| {
            map.borrow_mut().insert(
                id,
                Job {
                    download: d.clone(),
                    path: None,
                    cancelled: false,
                    failed: false,
                },
            )
        });
        let sent = begin
            .send_event(UserEvent::Download(DownloadEvent::Started {
                id,
                url,
                path: path.clone(),
                total,
                tab,
                private,
                deferred,
            }))
            .is_ok();
        if !sent || (!deferred && !start(id, &path)) {
            cancel(id);
        }
        true
    });
    let progress = events.clone();
    let last = Cell::new(None::<Instant>);
    d.connect_received_data(move |d, _| {
        if last
            .get()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        last.set(Some(Instant::now()));
        let _ = progress.send_event(UserEvent::Download(DownloadEvent::Progress {
            id,
            received: d.received_data_length(),
            total: None,
        }));
    });
    d.connect_failed(move |_, _| {
        JOBS.with(|map| {
            if let Some(job) = map.borrow_mut().get_mut(&id) {
                job.failed = true;
            }
        });
    });
    d.connect_finished(move |d| {
        let Some(job) = JOBS.with(|map| map.borrow_mut().remove(&id)) else {
            return;
        };
        let path = job.path;
        let received = d.received_data_length();
        let ok = !job.failed && !job.cancelled && path.as_ref().is_some_and(|p| p.is_file());
        let event = if let Some(name) = path
            .as_ref()
            .filter(|p| ok && super::confirmed(p).is_some())
        {
            DownloadEvent::Disguised {
                id,
                path: name.clone(),
                received,
                program: false,
            }
        } else {
            let outcome = if ok {
                Outcome::Done
            } else if job.cancelled {
                Outcome::Cancelled
            } else {
                Outcome::Failed("Не удалось скачать".into())
            };
            DownloadEvent::Finished {
                id,
                outcome,
                path,
                received: Some(received),
            }
        };
        let _ = events.send_event(UserEvent::Download(event));
    });
}
pub fn start(id: DownloadId, path: &Path) -> bool {
    if std::fs::symlink_metadata(path).is_ok() {
        return false;
    }
    let Ok(uri) = glib::filename_to_uri(path, None) else {
        return false;
    };
    let d = JOBS.with(|map| {
        let mut jobs = map.borrow_mut();
        let job = jobs.get_mut(&id)?;
        if job.cancelled || job.failed || job.path.is_some() {
            return None;
        }
        job.path = Some(path.to_owned());
        Some(job.download.clone())
    });
    let Some(d) = d else { return false };
    d.set_allow_overwrite(false);
    d.set_destination(&uri);
    true
}

pub fn cancel(id: DownloadId) -> bool {
    let job = JOBS.with(|map| {
        let mut jobs = map.borrow_mut();
        let job = jobs.get_mut(&id)?;
        job.cancelled = true;
        Some(job.download.clone())
    });
    let Some(d) = job else { return false };
    d.cancel();
    true
}
