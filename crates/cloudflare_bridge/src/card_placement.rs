//! Where the check card sits on the app's window, how long it waits for a site, and its line for the
//! helper.

use std::time::Duration;

/// How long the card stays with a site after its page went, a tick for instance, until the site has
/// answered: it passed, failed or asks once more. In the logs that took a tenth of a second to a few
/// seconds; one that never answers must not keep the others waiting. The app and the helper both go
/// by it.
pub const ANSWER_TIME: Duration = Duration::from_secs(10);

/// Largest side of a card in pixels; a line with more is not a card.
pub(crate) const MAX_SIDE: u32 = 10_000;

/// The scale of an app drawn at 100 %, in [`CardHost::Picture`].
pub const FULL_SCALE: u32 = 1_000;
/// Scales an app can have: 25 % to 1000 %.
const SCALES: std::ops::RangeInclusive<u32> = 250..=10_000;
/// Before the scale on the line.
const PICTURE_MARK: &str = "picture:";

/// Where a site's check is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardHost {
    /// In an ordinary window of its own.
    OwnWindow,
    /// In a window without a frame that lies over the card. Holds the handle of the app's window.
    AppWindow(isize),
    /// The app draws the page itself from the pictures the helper sends, for systems that let no program
    /// place its windows.
    Picture {
        /// How large the app draws everything; [`FULL_SCALE`] is 100 %.
        scale: u32,
    },
}

impl CardHost {
    /// An app's window handle of 0 stands for none, as older lines have it.
    fn to_field(self) -> String {
        match self {
            Self::OwnWindow => "0".to_owned(),
            Self::AppWindow(handle) => handle.to_string(),
            Self::Picture { scale } => format!("{PICTURE_MARK}{scale}"),
        }
    }

    fn from_field(text: &str) -> Option<Self> {
        if let Some(scale) = text.strip_prefix(PICTURE_MARK) {
            let scale = scale.parse().ok().filter(|scale| SCALES.contains(scale))?;
            return Some(Self::Picture { scale });
        }
        Some(match text.parse().ok()? {
            0 => Self::OwnWindow,
            handle => Self::AppWindow(handle),
        })
    }
}

/// The part of the app's window in which a site's check is shown.
///
/// Distances and sizes are physical pixels. The card hangs from the bottom right corner of the
/// app's window, so the helper can follow the window without hearing about every move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPlacement {
    /// False while the app has no room for a check (a video is playing, a dialog is open).
    pub visible: bool,
    /// What shows the check there.
    pub host: CardHost,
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
    /// The fields after the command word, separated by tabs.
    pub(crate) fn to_fields(self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            u8::from(self.visible),
            self.host.to_field(),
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
        let host = CardHost::from_field(fields.next()?)?;
        let mut side = || fields.next()?.parse().ok().filter(|side| *side <= MAX_SIDE);
        let placement = Self {
            visible,
            host,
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
        host: CardHost::AppWindow(0x0004_0a2c),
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
            host: CardHost::OwnWindow,
            ..CARD
        };
        let picture = CardPlacement {
            host: CardHost::Picture { scale: 1_500 },
            ..CARD
        };
        for card in [CARD, hidden, picture] {
            assert_eq!(read(&card.to_fields()), Some(card));
        }
    }

    #[test]
    fn a_card_with_a_bad_field_is_refused() {
        for text in [
            "",
            "2\t1\t2\t3\t4\t5",
            "1\tpicture:\t2\t3\t4\t5",
            "1\tpicture:249\t2\t3\t4\t5",
            "1\tpicture:10001\t2\t3\t4\t5",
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
