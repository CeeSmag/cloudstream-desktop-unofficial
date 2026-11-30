//! A repository's or plugin's icon address with its size placeholders filled in, as the official
//! app does (`PluginAdapter`: `%size%` is a power of two, `%exact_size%` the size itself).

use poster_artwork::ICON_ARTWORK_WIDTH;

/// Smallest size `%size%` is given (the official `findClosestBase2` floor).
const MIN_PLACEHOLDER_SIZE: u32 = 16;
/// Largest size `%size%` is given (the official ceiling).
const MAX_PLACEHOLDER_SIZE: u32 = 512;

/// `raw` with `%size%` and `%exact_size%` filled in for an icon [`ICON_ARTWORK_WIDTH`] pixels
/// wide; `None` when there is no address. Example: `…/icon?s=%size%` -> `…/icon?s=128`.
pub(crate) fn icon_address(raw: Option<&str>) -> Option<String> {
    let raw = raw.map(str::trim).filter(|address| !address.is_empty())?;
    let exact = ICON_ARTWORK_WIDTH;
    Some(
        raw.replace("%size%", &power_of_two_at_least(exact).to_string())
            .replace("%exact_size%", &exact.to_string()),
    )
}

/// The smallest power of two that is at least `target`, kept within the placeholder bounds.
fn power_of_two_at_least(target: u32) -> u32 {
    target
        .clamp(MIN_PLACEHOLDER_SIZE, MAX_PLACEHOLDER_SIZE)
        .next_power_of_two()
        .min(MAX_PLACEHOLDER_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_address_fills_both_size_placeholders() {
        assert_eq!(
            icon_address(Some("https://img.test/i.png?a=%size%&b=%exact_size%")).as_deref(),
            Some("https://img.test/i.png?a=128&b=96")
        );
    }

    #[test]
    fn icon_address_keeps_an_address_without_placeholders() {
        assert_eq!(
            icon_address(Some(" https://img.test/i.png ")).as_deref(),
            Some("https://img.test/i.png")
        );
    }

    #[test]
    fn icon_address_missing_or_blank_returns_none() {
        assert_eq!(icon_address(None), None);
        assert_eq!(icon_address(Some("  ")), None);
    }

    #[test]
    fn power_of_two_at_least_stays_within_bounds() {
        assert_eq!(power_of_two_at_least(1), 16);
        assert_eq!(power_of_two_at_least(32), 32);
        assert_eq!(power_of_two_at_least(33), 64);
        assert_eq!(power_of_two_at_least(96), 128);
        assert_eq!(power_of_two_at_least(10_000), 512);
    }
}
