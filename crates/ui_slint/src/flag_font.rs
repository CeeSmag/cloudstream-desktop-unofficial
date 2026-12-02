//! A small colour font of country flags, so plugin languages read "🇬🇧 English" on every PC.
//!
//! A flag is a pair of regional-indicator letters that a font joins into one picture. Windows'
//! emoji font (Segoe UI Emoji) has no flags and draws the pair as two letters ("GB"), so the app
//! bundles the flags of Mozilla's Twemoji (CC-BY 4.0, `fonts/LICENSE-Twemoji.md`), cut down to the
//! flags by `scripts/subset_flag_font.py`. It is registered on Windows and Linux alike, so both
//! show the same flags.

use std::sync::Arc;

use slint::fontique_012::fontique::{self, Blob, FallbackKey, FamilyId, GenericFamily, Script};

/// The flags-only font (about 215 KB).
const FLAG_FONT: &[u8] = include_bytes!("../fonts/TwemojiFlags.ttf");

/// Adds the flag font to Slint's shared font collection. Call it before other fallback fonts
/// are appended (`windows_fonts`): the first family that has the regional-indicator letters
/// draws them, and Segoe UI Emoji has them only as plain letters.
pub(crate) fn register_flag_font() {
    let mut collection = slint::fontique_012::shared_collection();
    match add_flag_font(&mut collection) {
        Some(family) => tracing::debug!(?family, "registered the flag font"),
        None => tracing::warn!("the flag font could not be registered; flags show as letters"),
    }
}

/// Registers the flag font in `collection`, placing it right after the primary font of each UI
/// sans-serif generic family (preserving normal text metrics while beating symbol/emoji fallbacks
/// such as `Segoe UI Symbol`, `Noto Sans Symbols 2`, and `Segoe UI Emoji`), and first in both
/// `GenericFamily::Emoji` and the common-script fallback. Returns its family, or `None` when the
/// font could not be read.
pub(crate) fn add_flag_font(collection: &mut fontique::Collection) -> Option<FamilyId> {
    let registered = collection.register_fonts(Blob::new(Arc::new(FLAG_FONT)), None);
    let (family, _) = registered.into_iter().next()?;
    for generic in [
        GenericFamily::SystemUi,
        GenericFamily::UiSansSerif,
        GenericFamily::SansSerif,
    ] {
        insert_after_primary(collection, generic, family);
    }
    let existing_emoji: Vec<FamilyId> = collection
        .generic_families(GenericFamily::Emoji)
        .filter(|&id| id != family)
        .collect();
    collection.set_generic_families(
        GenericFamily::Emoji,
        std::iter::once(family).chain(existing_emoji),
    );
    let existing_fallbacks: Vec<FamilyId> = collection
        .fallback_families(common_script())
        .filter(|&id| id != family)
        .collect();
    let updated_fallbacks = std::iter::once(family).chain(existing_fallbacks);
    collection.set_fallbacks(common_script(), updated_fallbacks);
    Some(family)
}

fn insert_after_primary(
    collection: &mut fontique::Collection,
    generic: GenericFamily,
    family: FamilyId,
) {
    let existing: Vec<FamilyId> = collection
        .generic_families(generic)
        .filter(|&id| id != family)
        .collect();
    let mut updated = Vec::with_capacity(existing.len() + 1);
    if let Some((&primary, rest)) = existing.split_first() {
        updated.push(primary);
        updated.push(family);
        updated.extend_from_slice(rest);
    } else {
        updated.push(family);
    }
    collection.set_generic_families(generic, updated.into_iter());
}

/// The fallback key of characters shared by every script, such as the regional indicators.
pub(crate) fn common_script() -> FallbackKey {
    FallbackKey::new(Script::from_bytes(*b"Zyyy"), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_collection() -> fontique::Collection {
        fontique::Collection::new(fontique::CollectionOptions {
            shared: false,
            system_fonts: false,
        })
    }

    #[test]
    fn add_flag_font_registers_its_family() {
        let mut collection = empty_collection();
        let family = add_flag_font(&mut collection).expect("the bundled font reads");
        assert_eq!(collection.family_name(family), Some("CloudStream Flags"));
    }

    #[test]
    fn add_flag_font_comes_first_in_the_common_script_fallback() {
        let mut collection = empty_collection();
        let family = add_flag_font(&mut collection).expect("registered");
        let fallbacks: Vec<_> = collection.fallback_families(common_script()).collect();
        assert_eq!(fallbacks.first(), Some(&family));
        let sans: Vec<_> = collection
            .generic_families(GenericFamily::SansSerif)
            .collect();
        assert!(sans.contains(&family));
    }

    struct HeadlessPlatform(std::rc::Rc<slint::platform::software_renderer::MinimalSoftwareWindow>);

    impl slint::platform::Platform for HeadlessPlatform {
        fn create_window_adapter(
            &self,
        ) -> Result<std::rc::Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
    }

    /// The shared collection starts Slint's backend; a CI runner with no screen (Linux without
    /// `DISPLAY` / `WAYLAND_DISPLAY`) has none, so this thread gets a headless one first (Slint's
    /// platform is per thread, and each test runs on its own thread).
    fn use_headless_platform() {
        let window = slint::platform::software_renderer::MinimalSoftwareWindow::new(
            slint::platform::software_renderer::RepaintBufferType::NewBuffer,
        );
        slint::platform::set_platform(Box::new(HeadlessPlatform(window)))
            .expect("headless platform");
    }

    #[test]
    fn register_flag_font_adds_it_to_the_shared_collection() {
        use_headless_platform();
        register_flag_font();
        let mut shared = slint::fontique_012::shared_collection();
        let family = shared.family_id("CloudStream Flags");
        assert!(
            family.is_some(),
            "the app's font collection knows the flags"
        );
        let fallbacks: Vec<_> = shared.fallback_families(common_script()).collect();
        assert!(family.is_some_and(|family| fallbacks.contains(&family)));
    }

    #[test]
    fn add_flag_font_draws_every_regional_indicator() {
        let mut collection = empty_collection();
        add_flag_font(&mut collection).expect("registered");
        let mut sources = fontique::SourceCache::default();
        let mut query = collection.query(&mut sources);
        query.set_families([fontique::QueryFamily::Named("CloudStream Flags")]);
        let mut covered = false;
        query.matches_with(|font| {
            let Some(charmap) = font.charmap() else {
                return fontique::QueryStatus::Continue;
            };
            covered = ('\u{1F1E6}'..='\u{1F1FF}').all(|letter| charmap.map(letter).is_some());
            fontique::QueryStatus::Stop
        });
        assert!(covered, "every letter A-Z of the flags is in the font");
    }
}
