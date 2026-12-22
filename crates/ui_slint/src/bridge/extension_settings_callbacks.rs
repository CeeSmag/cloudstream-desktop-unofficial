//! Settings > Extensions and the Home provider: wiring. Every plugin or repository change runs off
//! the UI thread ([`super::extension_changes`]); installing used to freeze the window.

use std::time::{SystemTime, UNIX_EPOCH};

use slint::SharedString;

use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::catalog_events::show_continue_watching;
use super::extension_catalog::{load_extensions_catalog, sync_provider_has_settings};
use super::extension_changes::{
    add_repository, apply_set_trusted, install_plugin, remove_repository, uninstall,
};
use super::home_expanded::close_expanded_shelf;
use super::home_loading::load_home;
use super::preference_callbacks::saved;
use super::security_dialog::open_trust_confirm;
use super::viewport_hydration::on_settings_page_changed;

/// The Extensions page's index in the Settings side bar.
const EXTENSIONS_PAGE: i32 = 2;

pub(crate) fn wire_extension_settings(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_set_provider(move |name| set_provider(&c, name));
    let c = ctx.clone();
    ui.on_settings_page_shown(move |page| {
        if let Some(ui) = c.window() {
            on_settings_page_changed(&c, &ui, page);
        }
        if page == EXTENSIONS_PAGE {
            load_extensions_catalog(&c);
        }
    });
    let c = ctx.clone();
    ui.on_set_trusted(move |file, trusted| request_set_trusted(&c, file.to_string(), trusted));
    let c = ctx.clone();
    ui.on_uninstall_plugin(move |file| uninstall(&c, file.to_string()));
    let c = ctx.clone();
    ui.on_install_repo(move |url| add_repository(&c, url.trim().to_owned()));
    let c = ctx.clone();
    ui.on_remove_repo(move |url| remove_repository(&c, url.to_string()));
    let c = ctx.clone();
    ui.on_install_plugin(move |key| install_plugin(&c, &key));
}

fn request_set_trusted(ctx: &BridgeContext, file: String, trusted: bool) {
    if !trusted {
        apply_set_trusted(ctx, file, false);
        return;
    }
    let Some(ui) = ctx.window() else {
        return;
    };
    let name = ctx
        .services
        .extensions
        .installed()
        .ok()
        .and_then(|list| list.into_iter().find(|ext| ext.file_name == file))
        .map_or_else(|| file.clone(), |ext| ext.internal_name);
    open_trust_confirm(ctx, &ui, file, name);
}

fn set_provider(ctx: &BridgeContext, name: SharedString) {
    super::layer_lifecycle::invalidate_page(ctx, page_cache::PageId::Home);
    // Coming back to this provider later shows it from scratch, not over the saved Home.
    ctx.session.borrow_mut().home_from_last_run = None;
    close_expanded_shelf(ctx);
    if let Some(ui) = ctx.window() {
        ui.set_selected_provider(name.clone());
        sync_provider_has_settings(ctx, &ui, name.as_str());
        show_continue_watching(ctx, &ui);
    }
    saved(
        "home provider",
        ctx.services.settings.set_home_provider(&name),
    );
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    saved(
        "provider switch time",
        ctx.services.settings.set_sources_valid_from(now),
    );
    let valid_from = ctx.services.title_cache.invalidate_now();
    tracing::info!(
        valid_from,
        "saved sources of the previous provider are no longer used"
    );
    load_home(ctx);
}
