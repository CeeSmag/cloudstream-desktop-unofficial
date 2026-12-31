//! When a checked open may start playback: full scan, skip, or time cap — best working by
//! whether it is surely a bad choice, whether it can skip ahead, preferred resolution and file
//! size (with `link_rank` and index as tie-breakers).
//!
//! The first two are deliberate deviations from the official app (which ranks by quality only). A
//! source without sound, or whose length shows that it is another video, plays only when nothing
//! better works. A source whose host ignores HTTP ranges can be resumed only by reading everything
//! before the resume point, so a smaller seekable file is the better pick. So is, at the same
//! resolution, a stream the graphics card can decode: the largest file is often the one it cannot.

use std::cmp::Reverse;

use app_services::{link_rank, LinkHealth, PreferredResolution, SeekSupport, SourceFlaw};
use core_model::PlayableLink;

/// Whether sources that can only be read from their start may be played (Settings > Playback >
/// "Sources that can't skip ahead").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeekPolicy {
    /// Play them when nothing seekable works (the default).
    #[default]
    AllowFromStartOnly,
    /// Never pick them: they count as not working for the open.
    SeekableOnly,
}

/// What the open prefers when it picks the stream to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PickRules {
    /// Preferred resolution group.
    pub(crate) resolution: PreferredResolution,
    /// Whether sources that can't skip ahead may be played.
    pub(crate) seek: SeekPolicy,
}

impl PickRules {
    /// True when `health` is a working stream these rules let the open play.
    pub(crate) fn can_play(&self, health: &LinkHealth) -> bool {
        match health.seek() {
            Some(SeekSupport::Seekable) => true,
            Some(SeekSupport::FromStartOnly) => self.seek == SeekPolicy::AllowFromStartOnly,
            None => false,
        }
    }
}

fn is_seekable(health: Option<&LinkHealth>) -> bool {
    health
        .and_then(LinkHealth::seek)
        .is_some_and(SeekSupport::is_seekable)
}

/// How surely a stream is a good choice, the better the greater: nothing known against it, then
/// one without sound, then another video than the title.
type Soundness = Reverse<Option<SourceFlaw>>;

fn soundness(health: Option<&LinkHealth>) -> Soundness {
    Reverse(health.and_then(LinkHealth::flaw))
}

fn size_of(health: Option<&LinkHealth>) -> Option<u64> {
    match health {
        Some(LinkHealth::Working { size_bytes, .. }) => *size_bytes,
        _ => None,
    }
}

/// Priority key for probing an unchecked stream (newtype avoids tuple mutation explosion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CheckPriorityKey(bool, bool, i32, Reverse<usize>);

/// Comparison key for a working stream (newtype avoids tuple mutation explosion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct WorkingScore(
    Soundness,
    bool,
    bool,
    bool,
    bool,
    Option<u64>,
    i32,
    Reverse<usize>,
);

/// Priority for probing an unchecked stream: video first, preferred resolution first, then higher
/// `link_rank`, with earlier index breaking ties.
pub(crate) fn check_priority_key(
    link: &PlayableLink,
    index: usize,
    preferred: PreferredResolution,
) -> CheckPriorityKey {
    let rank = link_rank(link);
    CheckPriorityKey(
        rank >= 0,
        preferred.matches_quality(link.quality),
        rank,
        Reverse(index),
    )
}

/// Comparison key for a working stream: one without a known flaw first, video over audio-only,
/// seekable first, preferred resolution first, one the graphics card can decode, largest known file size first, then higher
/// `link_rank`, then earlier index.
fn working_score(
    link: &PlayableLink,
    health: Option<&LinkHealth>,
    index: usize,
    preferred: PreferredResolution,
) -> WorkingScore {
    let rank = link_rank(link);
    WorkingScore(
        soundness(health),
        rank >= 0,
        is_seekable(health),
        preferred.matches_quality(link.quality),
        !health.is_some_and(LinkHealth::is_heavy),
        size_of(health),
        rank,
        Reverse(index),
    )
}

/// Best playable index so far after stream `index` checked as working; `best` stays when `rules`
/// do not let the open play `index`.
pub(crate) fn best_after_working(
    best: Option<usize>,
    index: usize,
    links: &[(PlayableLink, Option<LinkHealth>)],
    rules: PickRules,
) -> Option<usize> {
    let playable = links
        .get(index)
        .and_then(|(_, health)| health.as_ref())
        .is_some_and(|health| rules.can_play(health));
    if !playable {
        return best;
    }
    let Some(current) = best else {
        return Some(index);
    };
    let score = |slot: usize| {
        links
            .get(slot)
            .map(|(link, health)| working_score(link, health.as_ref(), slot, rules.resolution))
    };
    [current, index].into_iter().max_by_key(|&slot| score(slot))
}

/// The place of the checked source an open with these rules would start now; `None` when nothing
/// works.
pub fn best_source(
    links: &[(PlayableLink, Option<LinkHealth>)],
    resolution: PreferredResolution,
    seek: SeekPolicy,
) -> Option<usize> {
    let rules = PickRules { resolution, seek };
    (0..links.len()).fold(None, |best, index| {
        best_after_working(best, index, links, rules)
    })
}

/// Flags that decide whether playback may start.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ReadyWhen {
    pub(crate) has_working: bool,
    pub(crate) search_done: bool,
    pub(crate) all_checked: bool,
    pub(crate) skip: bool,
    pub(crate) total_timed_out: bool,
}

/// Start now when there is a working stream and the wait is over (complete, skip, or total cap).
pub(crate) fn should_announce_ready(when: ReadyWhen) -> bool {
    if !when.has_working {
        return false;
    }
    when.skip || when.total_timed_out || (when.search_done && when.all_checked)
}

/// No candidate at all after the first-stream wait: fail the open.
pub(crate) fn no_streams_timed_out(
    found: usize,
    elapsed_secs: u64,
    first_stream_secs: u64,
) -> bool {
    found == 0 && elapsed_secs >= first_stream_secs
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_services::{Decoding, LinkHealth, SeekSupport};
    use core_model::PlayableLink;

    fn link(quality: i32, url: &str) -> PlayableLink {
        PlayableLink {
            url: url.to_owned(),
            quality,
            link_type: "VIDEO".into(),
            ..PlayableLink::default()
        }
    }

    /// `best_after_working` with every source allowed, for the tests that only rank.
    fn pick(
        best: Option<usize>,
        index: usize,
        links: &[(PlayableLink, Option<LinkHealth>)],
        resolution: PreferredResolution,
    ) -> usize {
        let rules = PickRules {
            resolution,
            seek: SeekPolicy::AllowFromStartOnly,
        };
        best_after_working(best, index, links, rules).expect("a working stream")
    }

    fn working(size_bytes: Option<u64>) -> Option<LinkHealth> {
        Some(LinkHealth::Working {
            size_bytes,
            subtitles: Vec::new(),
            seek: app_services::SeekSupport::Seekable,
            decoding: Decoding::default(),
            flaw: None,
        })
    }

    #[test]
    fn check_priority_key_prefers_matching_resolution_then_rank_then_index() {
        let hd = link(1080, "https://a/1080.mp4");
        let uhd = link(2160, "https://a/2160.mp4");
        let audio = link(1080, "https://a/audio.mp3");
        let unknown_video = link(0, "https://a/video.mp4");
        assert!(
            check_priority_key(&uhd, 1, PreferredResolution::Any)
                > check_priority_key(&hd, 0, PreferredResolution::Any)
        );
        assert!(
            check_priority_key(&hd, 1, PreferredResolution::Hd)
                > check_priority_key(&uhd, 0, PreferredResolution::Hd)
        );
        assert!(
            check_priority_key(&hd, 0, PreferredResolution::Hd)
                > check_priority_key(&hd, 2, PreferredResolution::Hd)
        );
        assert!(
            check_priority_key(&unknown_video, 1, PreferredResolution::Hd)
                > check_priority_key(&audio, 0, PreferredResolution::Hd),
            "even a non-preferred video stream must be probed before an audio-only stream"
        );
    }

    #[test]
    fn best_after_working_prefers_largest_file_size_when_any() {
        let links = vec![
            (link(2160, "https://a/small-4k.mp4"), working(Some(900_000))),
            (
                link(1080, "https://a/big-1080.mp4"),
                working(Some(3_000_000)),
            ),
            (link(720, "https://a/mid-720.mp4"), working(Some(1_500_000))),
        ];
        let best = pick(None, 0, &links, PreferredResolution::Any);
        let best = pick(Some(best), 1, &links, PreferredResolution::Any);
        let best = pick(Some(best), 2, &links, PreferredResolution::Any);
        assert_eq!(best, 1);
    }

    #[test]
    fn best_after_working_prefers_preferred_resolution_with_largest_file() {
        let links = vec![
            (
                link(2160, "https://a/huge-4k.mp4"),
                working(Some(9_000_000_000)),
            ),
            (
                link(1080, "https://a/small-hd.mp4"),
                working(Some(1_000_000_000)),
            ),
            (
                link(720, "https://a/big-hd.mp4"),
                working(Some(2_500_000_000)),
            ),
        ];
        let best = pick(None, 0, &links, PreferredResolution::Hd);
        let best = pick(Some(best), 1, &links, PreferredResolution::Hd);
        let best = pick(Some(best), 2, &links, PreferredResolution::Hd);
        assert_eq!(best, 2, "largest file within 1080p group wins over 2160p");
    }

    #[test]
    fn best_after_working_prefers_what_the_graphics_card_decodes_at_the_same_resolution() {
        let heavy = |size_bytes| {
            let mut health = working(size_bytes);
            if let Some(LinkHealth::Working { decoding, .. }) = &mut health {
                *decoding = Decoding::Processor;
            }
            health
        };
        let links = vec![
            (link(1440, "https://a/big-2k.mkv"), heavy(Some(9_000_000))),
            (link(1440, "https://a/2k.mkv"), working(Some(4_000_000))),
            (link(1080, "https://a/hd.mkv"), working(Some(8_000_000))),
        ];
        let best = pick(Some(0), 1, &links, PreferredResolution::Uhd);
        assert_eq!(best, 1, "smaller, but the graphics card plays it");
        assert_eq!(pick(Some(best), 2, &links, PreferredResolution::Uhd), 1);
        let best = pick(Some(0), 2, &links, PreferredResolution::Uhd);
        assert_eq!(best, 0, "the resolution the viewer wants comes first");
    }

    #[test]
    fn best_after_working_falls_back_to_largest_overall_when_preferred_absent() {
        let links = vec![
            (link(720, "https://a/small.mp4"), working(Some(800_000_000))),
            (
                link(1080, "https://a/big.mp4"),
                working(Some(2_000_000_000)),
            ),
        ];
        let best = pick(None, 0, &links, PreferredResolution::Uhd);
        let best = pick(Some(best), 1, &links, PreferredResolution::Uhd);
        assert_eq!(
            best, 1,
            "when no 2160p stream exists, falls back to largest working stream"
        );
    }

    #[test]
    fn best_after_working_tiebreaks_unknown_or_equal_sizes_by_rank_then_index() {
        let links = vec![
            (link(720, "https://a/low.mp4"), working(None)),
            (link(1080, "https://a/hi-a.mp4"), working(None)),
            (link(1080, "https://a/hi-b.mp4"), working(None)),
        ];
        let best = pick(None, 0, &links, PreferredResolution::Any);
        let best = pick(Some(best), 1, &links, PreferredResolution::Any);
        let best = pick(Some(best), 2, &links, PreferredResolution::Any);
        assert_eq!(best, 1);
    }

    #[test]
    fn best_after_working_prefers_video_over_larger_audio_only() {
        let links = vec![
            (link(1080, "https://a/audio.mp3"), working(Some(50_000_000))),
            (link(720, "https://a/video.m3u8"), working(None)),
        ];
        let best = pick(None, 0, &links, PreferredResolution::Hd);
        let best = pick(Some(best), 1, &links, PreferredResolution::Hd);
        assert_eq!(best, 1);
    }

    fn flawed(found: SourceFlaw, size_bytes: Option<u64>) -> Option<LinkHealth> {
        let mut health = working(size_bytes);
        if let Some(LinkHealth::Working { flaw, .. }) = &mut health {
            *flaw = Some(found);
        }
        health
    }

    /// The best source, found from both ends of the list: the order never decides.
    fn best_either_way(links: &[(PlayableLink, Option<LinkHealth>)]) -> usize {
        let any = PreferredResolution::Any;
        let best = best_source(links, any, SeekPolicy::AllowFromStartOnly).expect("one works");
        let backwards: Vec<_> = links.iter().rev().cloned().collect();
        let other = best_source(&backwards, any, SeekPolicy::AllowFromStartOnly);
        assert_eq!(other, Some(links.len() - 1 - best));
        best
    }

    #[test]
    fn best_source_leaves_a_silent_one_for_any_other_that_works() {
        let silent = flawed(SourceFlaw::NoSound, Some(9_000_000_000));
        let links = [
            (link(2160, "https://a/silent-4k.mp4"), silent),
            (link(360, "https://a/low.mkv"), from_start_only(Some(1))),
        ];
        assert_eq!(best_either_way(&links), 1);
        assert_eq!(best_either_way(&links[..1]), 0, "the only one plays");
    }

    #[test]
    fn best_source_takes_another_video_than_the_title_only_as_the_last_choice() {
        let links = [
            (
                link(1080, "https://a/season.mp4"),
                flawed(SourceFlaw::WrongLength, Some(9_000_000_000)),
            ),
            (
                link(480, "https://a/silent.mp4"),
                flawed(SourceFlaw::NoSound, None),
            ),
        ];
        assert_eq!(best_either_way(&links), 1);
        assert_eq!(best_either_way(&links[..1]), 0);
    }

    #[test]
    fn best_source_never_takes_an_unchecked_or_broken_one() {
        let broken = Some(LinkHealth::Broken("HTTP 404".to_owned()));
        let links = [
            (link(1080, "https://a/new.mp4"), None),
            (link(1080, "https://a/gone.mp4"), broken),
        ];
        let best = |links| best_source(links, PreferredResolution::Any, SeekPolicy::default());
        assert_eq!(best(&links), None);
        assert_eq!(best(&[]), None);
    }

    fn from_start_only(size_bytes: Option<u64>) -> Option<LinkHealth> {
        Some(LinkHealth::Working {
            size_bytes,
            subtitles: Vec::new(),
            seek: SeekSupport::FromStartOnly,
            decoding: Decoding::default(),
            flaw: None,
        })
    }

    fn rules(seek: SeekPolicy) -> PickRules {
        PickRules {
            resolution: PreferredResolution::Any,
            seek,
        }
    }

    #[test]
    fn best_after_working_prefers_a_seekable_source_over_a_larger_one_that_cant_skip_ahead() {
        let links = vec![
            (
                link(2160, "https://a/whole-4k.mkv"),
                from_start_only(Some(88_000_000_000)),
            ),
            (
                link(1080, "https://a/part.mkv"),
                working(Some(4_000_000_000)),
            ),
        ];
        let best = pick(None, 0, &links, PreferredResolution::Any);
        assert_eq!(pick(Some(best), 1, &links, PreferredResolution::Any), 1);
        let best = pick(None, 1, &links, PreferredResolution::Any);
        assert_eq!(pick(Some(best), 0, &links, PreferredResolution::Any), 1);
    }

    #[test]
    fn best_after_working_plays_a_source_that_cant_skip_ahead_when_nothing_else_works() {
        let links = vec![(link(1080, "https://a/whole.mkv"), from_start_only(None))];
        let allowed = rules(SeekPolicy::AllowFromStartOnly);
        assert_eq!(best_after_working(None, 0, &links, allowed), Some(0));
    }

    #[test]
    fn best_after_working_never_picks_a_source_that_cant_skip_ahead_when_they_are_off() {
        let links = vec![
            (link(2160, "https://a/whole.mkv"), from_start_only(Some(9))),
            (link(720, "https://a/part.mkv"), working(Some(1))),
        ];
        let off = rules(SeekPolicy::SeekableOnly);
        assert_eq!(best_after_working(None, 0, &links, off), None);
        assert_eq!(best_after_working(None, 1, &links, off), Some(1));
        assert_eq!(best_after_working(Some(1), 0, &links, off), Some(1));
    }

    #[test]
    fn can_play_follows_the_policy_and_never_a_broken_stream() {
        let whole = LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek: SeekSupport::FromStartOnly,
            decoding: Decoding::default(),
            flaw: None,
        };
        assert!(rules(SeekPolicy::AllowFromStartOnly).can_play(&whole));
        assert!(!rules(SeekPolicy::SeekableOnly).can_play(&whole));
        let broken = LinkHealth::Broken("HTTP 404".to_owned());
        assert!(!rules(SeekPolicy::AllowFromStartOnly).can_play(&broken));
    }

    #[test]
    fn working_stream_does_not_announce_while_search_or_checks_go_on() {
        let mid = ReadyWhen {
            has_working: true,
            search_done: false,
            all_checked: false,
            skip: false,
            total_timed_out: false,
        };
        assert!(!should_announce_ready(mid));
        assert!(!should_announce_ready(ReadyWhen {
            search_done: true,
            ..mid
        }));
        assert!(!should_announce_ready(ReadyWhen {
            all_checked: true,
            ..mid
        }));
    }

    #[test]
    fn announces_on_complete_skip_or_total_cap_when_something_works() {
        assert!(should_announce_ready(ReadyWhen {
            has_working: true,
            search_done: true,
            all_checked: true,
            skip: false,
            total_timed_out: false,
        }));
        assert!(should_announce_ready(ReadyWhen {
            has_working: true,
            search_done: false,
            all_checked: false,
            skip: true,
            total_timed_out: false,
        }));
        assert!(should_announce_ready(ReadyWhen {
            has_working: true,
            search_done: false,
            all_checked: false,
            skip: false,
            total_timed_out: true,
        }));
        assert!(!should_announce_ready(ReadyWhen {
            has_working: false,
            search_done: true,
            all_checked: true,
            skip: true,
            total_timed_out: true,
        }));
    }

    #[test]
    fn no_streams_timed_out_only_when_empty_past_the_first_wait() {
        assert!(!no_streams_timed_out(0, 29, 30));
        assert!(no_streams_timed_out(0, 30, 30));
        assert!(!no_streams_timed_out(1, 60, 30));
    }
}
