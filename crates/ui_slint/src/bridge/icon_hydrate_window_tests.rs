//! The icon work done on the UI thread, against a real (headless) window: which rows ask for an
//! icon, pins, icons already in the store, a loaded icon filed once and shown, the repository
//! header, and stale answers.

use std::rc::Rc;

use poster_artwork::{DecodedArtwork, PixelFormat};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{PhysicalSize, PlatformError, Rgba8Pixel, SharedPixelBuffer, VecModel};

use super::*;
use crate::bridge::asset_store::seed_pooled;

/// Picture pool for the tests: far above what they file.
const TEST_BUDGET_BYTES: usize = 1 << 20;

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

/// The app window, drawn by the software renderer (Slint's platform is per thread, and each
/// test runs on its own thread).
fn headless_ui() -> CloudStream {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(1280, 800));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window))).expect("headless window");
    CloudStream::new().expect("app window")
}

fn pixels() -> Pixels {
    StoredPixels::Rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &[1_u8, 2, 3, 255],
        1,
        1,
    ))
}

fn artwork() -> DecodedArtwork {
    DecodedArtwork {
        width: 1,
        height: 1,
        format: PixelFormat::Rgba8,
        pixels: vec![9, 8, 7, 255],
    }
}

/// Holds `urls` for `list`, as the list does while it asks for them.
fn hold(images: &SharedAssetStore, list: IconList, urls: &[&str]) {
    images.with(|store| store.reconcile(list.into(), urls.iter().map(|url| store_key(url))));
}

fn store_with(urls: &[&str]) -> SharedAssetStore {
    let images = SharedAssetStore::new(TEST_BUDGET_BYTES);
    for url in urls {
        seed_pooled(&images, store_key(url), pixels());
    }
    images
}

fn plugin(url: &str) -> AvailablePlugin {
    AvailablePlugin {
        name: "ExampleTube".into(),
        icon_url: url.into(),
        ..AvailablePlugin::default()
    }
}

fn shown(model: &ModelRc<AvailablePlugin>) -> Vec<bool> {
    model.iter().map(|row| row.has_icon).collect()
}

const STORED: &str = "https://img.test/stored.png";
const MISSING: &str = "https://img.test/missing.png";

#[test]
fn show_stored_icons_shows_stored_ones_and_returns_the_rest_for_every_list() {
    let ui = headless_ui();
    let images = store_with(&[STORED]);
    let rows = |url: &str| RepositoryItem {
        icon_url: url.into(),
        ..RepositoryItem::default()
    };
    ui.set_repositories(ModelRc::new(VecModel::from(vec![
        rows(STORED),
        rows(MISSING),
        rows(""),
    ])));
    let missing = show_stored_icons(&ui, &images, IconList::Repositories);
    let urls: Vec<_> = missing.iter().map(|slot| slot.url.as_str()).collect();
    assert_eq!(urls, [MISSING], "a row without an icon asks for nothing");
    let flags: Vec<_> = ui
        .get_repositories()
        .iter()
        .map(|row| row.has_icon)
        .collect();
    assert_eq!(flags, [true, false, false]);
    assert!(images.with(|store| store.is_held(&store_key(STORED))));
    assert!(images.with(|store| store.is_held(&store_key(MISSING))));

    let catalog = ModelRc::new(VecModel::from(vec![plugin(MISSING), plugin(STORED)]));
    ui.set_available_plugins(catalog.clone());
    assert_eq!(show_stored_icons(&ui, &images, IconList::Catalog).len(), 1);
    assert_eq!(shown(&ui.get_available_plugins()), [false, true]);

    ui.set_plugins(ModelRc::new(VecModel::from(vec![PluginItem {
        icon_url: STORED.into(),
        ..PluginItem::default()
    }])));
    assert!(show_stored_icons(&ui, &images, IconList::Installed).is_empty());
    assert!(ui.get_plugins().row_data(0).is_some_and(|row| row.has_icon));
}

#[test]
fn show_stored_icons_repository_detail_covers_its_rows_and_header() {
    let ui = headless_ui();
    let images = store_with(&[STORED]);
    let detail = ui.global::<RepoDetail>();
    detail.set_plugins(ModelRc::new(VecModel::from(vec![plugin(MISSING)])));
    detail.set_icon_url(STORED.into());
    let missing = show_stored_icons(&ui, &images, IconList::RepositoryDetail);
    assert_eq!(missing.len(), 1);
    assert!(missing
        .first()
        .is_some_and(|slot| slot.target == IconTarget::Row(0) && slot.url == MISSING));
    assert!(detail.get_has_icon(), "the header icon was in the store");
}

#[test]
fn show_stored_icons_header_only_belongs_to_the_repository_detail() {
    let ui = headless_ui();
    let images = store_with(&[]);
    ui.global::<RepoDetail>().set_icon_url(MISSING.into());
    assert!(show_stored_icons(&ui, &images, IconList::Catalog).is_empty());
    assert_eq!(
        show_stored_icons(&ui, &images, IconList::RepositoryDetail)
            .iter()
            .map(|slot| slot.target)
            .collect::<Vec<_>>(),
        [IconTarget::Header]
    );
}

#[test]
fn show_loaded_icon_files_one_buffer_and_shows_it_in_every_row_of_that_address() {
    let ui = headless_ui();
    let images = store_with(&[]);
    ui.set_available_plugins(ModelRc::new(VecModel::from(vec![
        plugin(MISSING),
        plugin(MISSING),
    ])));
    hold(&images, IconList::Catalog, &[MISSING]);
    for index in 0..2 {
        let slot = IconSlot {
            list: IconList::Catalog,
            target: IconTarget::Row(index),
            url: MISSING.to_owned(),
        };
        show_loaded_icon(&ui, &images, &slot, &artwork());
    }
    assert_eq!(
        images.with(|store| store.len()),
        1,
        "one buffer per address"
    );
    assert_eq!(shown(&ui.get_available_plugins()), [true, true]);
}

#[test]
fn show_loaded_icon_reaches_installed_repository_and_detail_rows() {
    let ui = headless_ui();
    let images = store_with(&[]);
    ui.set_repositories(ModelRc::new(VecModel::from(vec![RepositoryItem {
        icon_url: MISSING.into(),
        ..RepositoryItem::default()
    }])));
    ui.set_plugins(ModelRc::new(VecModel::from(vec![PluginItem {
        icon_url: MISSING.into(),
        ..PluginItem::default()
    }])));
    let detail = ui.global::<RepoDetail>();
    detail.set_plugins(ModelRc::new(VecModel::from(vec![plugin(MISSING)])));
    for list in [
        IconList::Repositories,
        IconList::Installed,
        IconList::RepositoryDetail,
    ] {
        hold(&images, list, &[MISSING]);
        let slot = IconSlot {
            list,
            target: IconTarget::Row(0),
            url: MISSING.to_owned(),
        };
        show_loaded_icon(&ui, &images, &slot, &artwork());
    }
    assert!(ui
        .get_repositories()
        .row_data(0)
        .is_some_and(|row| row.has_icon));
    assert!(ui.get_plugins().row_data(0).is_some_and(|row| row.has_icon));
    assert!(detail
        .get_plugins()
        .row_data(0)
        .is_some_and(|row| row.has_icon));
}

#[test]
fn show_loaded_icon_header_of_another_repository_is_skipped() {
    // The repository view was opened, its icon asked for, and another repository opened before
    // the picture came back: the old picture must not land in the new header.
    let ui = headless_ui();
    let images = store_with(&[]);
    let detail = ui.global::<RepoDetail>();
    detail.set_icon_url(STORED.into());
    hold(&images, IconList::RepositoryDetail, &[MISSING, STORED]);
    let stale = IconSlot {
        list: IconList::RepositoryDetail,
        target: IconTarget::Header,
        url: MISSING.to_owned(),
    };
    show_loaded_icon(&ui, &images, &stale, &artwork());
    assert!(!detail.get_has_icon());
    let current = IconSlot {
        url: STORED.to_owned(),
        ..stale
    };
    show_loaded_icon(&ui, &images, &current, &artwork());
    assert!(detail.get_has_icon());
}

#[test]
fn unpin_icons_lets_go_of_one_list_only() {
    let ui = headless_ui();
    let images = store_with(&[STORED, MISSING]);
    ui.set_available_plugins(ModelRc::new(VecModel::from(vec![plugin(STORED)])));
    ui.set_plugins(ModelRc::new(VecModel::from(vec![PluginItem {
        icon_url: MISSING.into(),
        ..PluginItem::default()
    }])));
    let _ = show_stored_icons(&ui, &images, IconList::Catalog);
    let _ = show_stored_icons(&ui, &images, IconList::Installed);
    images.with(|store| store.release_holder(&IconList::Catalog.into()));
    assert!(!images.with(|store| store.is_held(&store_key(STORED))));
    assert!(images.with(|store| store.is_held(&store_key(MISSING))));
}
