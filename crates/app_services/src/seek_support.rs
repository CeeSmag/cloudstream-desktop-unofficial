//! Whether the player can jump into a stream, or only read it from its start.
//!
//! Some hosts ignore HTTP ranges and always send the whole file from byte 0. On such a source the
//! player can start or jump only by reading everything before that point (a 4K film resumed at
//! 8:09 read 4.8 GB first). The stream check finds out from how the host answered the player's
//! own `Range: bytes=0-`.

use extension_repo::{ProbeResponse, RangeAnswer};

/// Whether a stream can be jumped into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeekSupport {
    /// The player can start or jump anywhere. Also what an unchecked stream counts as.
    #[default]
    Seekable,
    /// The host sends the file only from its start: reaching a point means reading up to it.
    FromStartOnly,
}

impl SeekSupport {
    /// True for [`SeekSupport::Seekable`].
    pub fn is_seekable(self) -> bool {
        self == Self::Seekable
    }
}

/// How a stream that answered like media can be sought. A playlist (HLS, DASH) is played piece
/// by piece, so it is always seekable; a file is when the host served the range or says it
/// accepts ranges.
pub(crate) fn seek_support(is_playlist: bool, response: &ProbeResponse) -> SeekSupport {
    if is_playlist || response.range == RangeAnswer::Partial || response.accepts_ranges {
        SeekSupport::Seekable
    } else {
        SeekSupport::FromStartOnly
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answered(range: RangeAnswer, accepts_ranges: bool) -> ProbeResponse {
        ProbeResponse {
            status: 200,
            range,
            accepts_ranges,
            ..ProbeResponse::default()
        }
    }

    #[test]
    fn seek_support_a_partial_answer_is_seekable() {
        let partial = answered(RangeAnswer::Partial, false);
        assert_eq!(seek_support(false, &partial), SeekSupport::Seekable);
    }

    #[test]
    fn seek_support_a_whole_file_for_a_range_can_only_be_read_from_the_start() {
        let whole = answered(RangeAnswer::Whole, false);
        assert_eq!(seek_support(false, &whole), SeekSupport::FromStartOnly);
        let refused = answered(RangeAnswer::Refused, false);
        assert_eq!(seek_support(false, &refused), SeekSupport::FromStartOnly);
    }

    #[test]
    fn seek_support_a_host_that_accepts_ranges_is_seekable_even_with_a_whole_answer() {
        let whole = answered(RangeAnswer::Whole, true);
        assert_eq!(seek_support(false, &whole), SeekSupport::Seekable);
    }

    #[test]
    fn seek_support_a_playlist_is_always_seekable() {
        let whole = answered(RangeAnswer::Whole, false);
        assert_eq!(seek_support(true, &whole), SeekSupport::Seekable);
    }

    #[test]
    fn seek_support_unchecked_streams_count_as_seekable() {
        assert!(SeekSupport::default().is_seekable());
        assert!(!SeekSupport::FromStartOnly.is_seekable());
    }
}
