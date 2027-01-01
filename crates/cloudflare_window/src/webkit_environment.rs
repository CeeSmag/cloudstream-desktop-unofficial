//! Shared WebKitGTK 4.1 context and view helpers (Linux).

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use cloudflare_window::webview_memory::{
    webkit_cache_mode, webkit_gpu_env, webkit_page_settings, Gpu, WebKitCacheMode, WebKitGpuPolicy,
    WindowUse,
};
use gtk::prelude::{BoxExt, ContainerExt, GtkSettingsExt, WidgetExt};
use javascriptcore::ValueExt;
use webkit2gtk::gio::Cancellable;
use webkit2gtk::glib::SourceId;
use webkit2gtk::{
    CacheModel, CookieManagerExt, CookiePersistentStorage, DownloadExt, HardwareAccelerationPolicy,
    SettingsExt, UserContentManager, WebContext, WebContextExt, WebView, WebViewExt,
    WebsiteDataManager, WebsiteDataManagerExt,
};

/// Applies WebKitGTK pre-init GPU environment overrides when GPU is off (`CS_VERIFY_GPU!=on`),
/// unless the caller already set the variable explicitly. Must run before GTK/WebKit initializes.
pub(crate) fn apply_gpu_env() {
    let gpu = Gpu::from_env();
    for &(name, value) in webkit_gpu_env(gpu) {
        if std::env::var_os(name).is_none() {
            std::env::set_var(name, value);
        }
    }
}

/// Schedules a one-shot GLib timer so `tao`'s Linux GTK loop wakes at `ControlFlow::WaitUntil`.
///
/// `tao`'s GTK backend blocks in `gtk_main_iteration_do(true)` without registering a timer for
/// `WaitUntil`, so quiet windows waiting on reply files or timeouts would otherwise sleep until
/// an unrelated GTK event arrived.
#[derive(Default)]
pub(crate) struct LinuxTickWakeup {
    pending: Rc<RefCell<Option<(Instant, SourceId)>>>,
}

impl LinuxTickWakeup {
    pub(crate) fn schedule(&self, deadline: Instant) {
        let mut slot = self.pending.borrow_mut();
        if let Some((current, _)) = *slot {
            if current <= deadline {
                return;
            }
            if let Some((_, id)) = slot.take() {
                id.remove();
            }
        }
        // Pad by 2 ms so GLib's 1 ms timer never wakes `tao` fractionally before `deadline`
        // (which would cause `tao` to skip `ResumeTimeReached` and block again with no timer).
        let delay = deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(2);
        let clear = Rc::clone(&self.pending);
        let id = webkit2gtk::glib::timeout_add_local_once(delay, move || {
            clear.borrow_mut().take();
        });
        *slot = Some((deadline, id));
    }
}

/// Asks pages for their dark version, whatever the desktop is set to: the app around them is dark.
fn prefer_dark() {
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }
}

/// Builds a persistent `WebContext` storing cookies and data under `profile`, with downloads denied.
pub(crate) fn build_persistent_context(profile: &Path) -> WebContext {
    prefer_dark();
    let dir = profile.to_string_lossy();
    let data_manager = WebsiteDataManager::builder()
        .base_cache_directory(dir.as_ref())
        .base_data_directory(dir.as_ref())
        .build();
    if let Some(cookie_manager) = data_manager.cookie_manager() {
        cookie_manager.set_persistent_storage(
            &profile.join("cookies").to_string_lossy(),
            CookiePersistentStorage::Text,
        );
    }
    let context = WebContext::builder()
        .website_data_manager(&data_manager)
        .build();
    context.set_cache_model(match webkit_cache_mode() {
        WebKitCacheMode::DocumentViewer => CacheModel::DocumentViewer,
        WebKitCacheMode::WebBrowser => CacheModel::WebBrowser,
    });
    context.set_spell_checking_enabled(false);
    context.set_favicon_database_directory(None);
    context.set_automation_allowed(false);
    context.set_use_system_appearance_for_scrollbars(false);
    context.connect_download_started(|_, download| download.cancel());
    context
}

/// Builds a new concealed `WebView` attached to `context` inside `container`, denying popups.
pub(crate) fn open_gtk_view(
    context: &WebContext,
    container: &gtk::Box,
    use_: WindowUse,
) -> WebView {
    let view = WebView::builder()
        .user_content_manager(&UserContentManager::new())
        .web_context(context)
        .build();
    attach_view(container, &view, use_);
    view
}

/// Builds a concealed `WebView` for a slimmed tiny-page fetch stub, sharing one `WebKitWebProcess`
/// with `related` when another slimmed view is already open.
pub(crate) fn open_slim_gtk_view(
    context: &WebContext,
    related: Option<&WebView>,
    container: &gtk::Box,
) -> WebView {
    let mut builder = WebView::builder().user_content_manager(&UserContentManager::new());
    builder = match related {
        Some(anchor) => builder.related_view(anchor),
        None => builder.web_context(context),
    };
    let view = builder.build();
    attach_view(container, &view, WindowUse::Quiet);
    view
}

/// Builds a concealed, muted, ephemeral `WebView` inside the shared `context` (in-memory only,
/// never writing to disk or sharing cookies with the persistent pass profile).
pub(crate) fn open_ephemeral_gtk_view(context: &WebContext, container: &gtk::Box) -> WebView {
    let view = WebView::builder()
        .user_content_manager(&UserContentManager::new())
        .web_context(context)
        .is_ephemeral(true)
        .is_muted(true)
        .build();
    attach_view(container, &view, WindowUse::Resolve);
    view
}

/// Packs `view` into `container` concealed, applies page/GPU settings, and refuses popup windows.
pub(crate) fn attach_view(container: &gtk::Box, view: &WebView, use_: WindowUse) {
    apply_page_settings(view, use_);
    container.pack_start(view, true, true, 0);
    view.set_visible(false);
    view.connect_create(|_, _| None);
}

fn apply_page_settings(view: &WebView, use_: WindowUse) {
    let chosen = webkit_page_settings(use_, Gpu::from_env());
    view.set_is_muted(chosen.muted);
    let Some(settings) = WebViewExt::settings(view) else {
        return;
    };
    settings.set_enable_page_cache(chosen.page_cache);
    settings.set_enable_dns_prefetching(chosen.dns_prefetching);
    settings.set_enable_smooth_scrolling(chosen.smooth_scrolling);
    settings.set_enable_back_forward_navigation_gestures(chosen.back_forward_gestures);
    settings.set_enable_html5_database(chosen.html5_database);
    settings.set_enable_offline_web_application_cache(chosen.offline_app_cache);
    settings.set_auto_load_images(chosen.auto_load_images);
    settings.set_enable_webgl(chosen.webgl);
    settings.set_enable_webaudio(chosen.webaudio);
    settings.set_enable_media_stream(chosen.media_stream);
    if !chosen.webrtc {
        // Only ever turned off: turning it on would turn capture on with it.
        settings.set_enable_webrtc(false);
    }
    let policy = match chosen.gpu_policy {
        WebKitGpuPolicy::Never => HardwareAccelerationPolicy::Never,
        WebKitGpuPolicy::Always => HardwareAccelerationPolicy::Always,
    };
    settings.set_hardware_acceleration_policy(policy);
}

/// Stops `view`, clears transient context caches, and removes it from `container` so GTK disposes
/// its widget and web processes.
pub(crate) fn detach_view(container: &gtk::Box, view: &WebView) {
    view.stop_loading();
    view.set_visible(false);
    if let Some(context) = view.context() {
        context.clear_cache();
    }
    container.remove(view);
}

/// Runs `script` in `view` and returns its JSON-encoded result (or empty string on failure).
pub(crate) fn eval_javascript(
    view: &WebView,
    script: &str,
    done: impl Fn(String) + Send + 'static,
) {
    view.evaluate_javascript(script, None, None, None::<&Cancellable>, move |result| {
        let raw = result
            .ok()
            .and_then(|value| value.to_json(0))
            .map(|text| text.to_string())
            .unwrap_or_default();
        done(raw);
    });
}
