//! Where the check card sits on the app's window, how long it waits for a site, and its line for the
//! helper.

use std::time::Duration;

/// How long the card stays with a site after its page went, a tick for instance, until the site has
/// answered: it passed, failed or asks once more. In the logs that took a tenth of a second to a few
/// seconds; one that never answers must not keep the others waiting. The app and the helper both go
/// by it.
pub const ANSWER_TIME: Duration = Duration::from_secs(10);

/// Largest side of a card in pixels; a line with more is not a card.
const MAX_SIDE: u32 = 10_000;

/// The part of the app's window in which a site's check is shown.
///
/// Distances and sizes are physical pixels. The card hangs from the bottom right corner of the
/// app's window, so the helper can follow the window without hearing about every move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPlacement {
    /// False while the app has no room for a check (a video is playing, a dialog is open).
    pub visible: bool,
    /// Handle of the app's window; 0 shows checks in an ordinary window of their own.
    pub owner: isize,
    /// Distance from the right edge of the app's window to the check.
    pub right: u32,
    /// Distance from the bottom edge of the app's window to the check.
    pub bottom: u32,
    /// Width of the check.
    pub width: u32,
    /// Height of the check.
    pub height: u32,
}

impl CardPlacement {
    /// True when the card is part of the app's window.
    pub fn is_attached(&self) -> bool {
        self.owner != 0
    }

    /// The fields after the command word, separated by tabs.
    pub(crate) fn to_fields(self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            u8::from(self.visible),
            self.owner,
            self.right,
            self.bottom,
            self.width,
            self.height
        )
    }

    /// Reads [`Self::to_fields`]; None when a field is missing, unreadable or out of range.
    pub(crate) fn from_fields<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<Self> {
        let visible = match fields.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let owner = fields.next()?.parse().ok()?;
        let mut side = || fields.next()?.parse().ok().filter(|side| *side <= MAX_SIDE);
        let placement = Self {
            visible,
            owner,
            right: side()?,
            bottom: side()?,
            width: side()?,
            height: side()?,
        };
        (placement.width > 0 && placement.height > 0).then_some(placement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: CardPlacement = CardPlacement {
        visible: true,
        owner: 0x0004_0a2c,
        right: 24,
        bottom: 30,
        width: 420,
        height: 320,
    };

    fn read(text: &str) -> Option<CardPlacement> {
        CardPlacement::from_fields(text.split('\t'))
    }

    #[test]
    fn a_card_survives_the_trip_to_the_helper() {
        let hidden = CardPlacement {
            visible: false,
            owner: 0,
            ..CARD
        };
        for card in [CARD, hidden] {
            assert_eq!(read(&card.to_fields()), Some(card));
        }
        assert!(CARD.is_attached());
        assert!(!hidden.is_attached());
    }

    #[test]
    fn a_card_with_a_bad_field_is_refused() {
        for text in [
            "",
            "2\t1\t2\t3\t4\t5",
            "1\tx\t2\t3\t4\t5",
            "1\t1\t-2\t3\t4\t5",
            "1\t1\t2\t3\t0\t5",
            "1\t1\t2\t3\t4\t0",
            "1\t1\t2\t3\t4",
            "1\t1\t2\t3\t10001\t5",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
        assert!(read("1\t1\t2\t3\t10000\t5").is_some());
    }
}
