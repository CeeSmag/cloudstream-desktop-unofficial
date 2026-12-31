//! Which other source plays more smoothly when this PC cannot keep up with the one that plays.

use app_services::{is_audio_only_url, LinkHealth, SeekSupport};
use core_model::PlayableLink;

/// The open video's sources and what is known about them.
pub(crate) type Sources = [(PlayableLink, Option<LinkHealth>)];

/// The place of a source that is easier to play than `playing`: one the graphics card decodes when
/// it does not decode this one, else one with a smaller picture. The best picture among those,
/// and the smallest file of that; only sources that were checked, work, have no known flaw and can
/// skip ahead, since the viewer keeps their place.
pub(crate) fn smoother_source(sources: &Sources, playing: usize) -> Option<usize> {
    let (now, health) = sources.get(playing)?;
    let is_heavy_now = health.as_ref().is_some_and(LinkHealth::is_heavy);
    let mut easier: Vec<(usize, i32, u64)> = Vec::new();
    for (index, (link, health)) in sources.iter().enumerate() {
        let Some(health) = health.as_ref().filter(|health| can_replace(link, health)) else {
            continue;
        };
        let is_smaller = link.quality > 0 && link.quality < now.quality;
        let is_decoded = is_heavy_now && !health.is_heavy() && link.quality <= now.quality;
        // A smaller picture helps nothing if it moves the work to the processor.
        let is_easier = is_decoded || (is_smaller && (is_heavy_now || !health.is_heavy()));
        if index != playing && is_easier {
            easier.push((index, link.quality, size_of(health)));
        }
    }
    let is_decoded = |index: usize| {
        let health = sources.get(index).and_then(|(_, health)| health.as_ref());
        !health.is_some_and(LinkHealth::is_heavy)
    };
    easier
        .into_iter()
        .max_by_key(|(index, quality, size)| {
            let earlier_first = std::cmp::Reverse(*index);
            let smaller_first = std::cmp::Reverse(*size);
            (is_decoded(*index), *quality, smaller_first, earlier_first)
        })
        .map(|(index, _, _)| index)
}

fn can_replace(link: &PlayableLink, health: &LinkHealth) -> bool {
    health.seek() == Some(SeekSupport::Seekable)
        && health.flaw().is_none()
        && !is_audio_only_url(&link.url)
}

/// The size of the file; one nobody told counts as the largest.
fn size_of(health: &LinkHealth) -> u64 {
    match health {
        LinkHealth::Working {
            size_bytes: Some(size),
            ..
        } => *size,
        _ => u64::MAX,
    }
}

#[cfg(test)]
mod tests {
    use app_services::Decoding;

    use super::*;

    const GB: u64 = 1_000_000_000;

    fn source(
        quality: i32,
        decoding: Decoding,
        size: Option<u64>,
    ) -> (PlayableLink, Option<LinkHealth>) {
        let link = PlayableLink {
            url: format!("https://host.test/{quality}.mkv"),
            quality,
            ..PlayableLink::default()
        };
        let health = LinkHealth::Working {
            size_bytes: size,
            subtitles: Vec::new(),
            seek: SeekSupport::Seekable,
            decoding,
            flaw: None,
        };
        (link, Some(health))
    }

    use Decoding::{GraphicsCard, Processor};

    #[test]
    fn a_source_the_graphics_card_decodes_comes_before_a_smaller_picture() {
        let sources = [
            source(1440, Processor, Some(4 * GB)),
            source(1080, Processor, Some(GB)),
            source(1440, GraphicsCard, Some(5 * GB)),
            source(1440, GraphicsCard, Some(3 * GB)),
            source(720, GraphicsCard, Some(GB)),
        ];
        assert_eq!(smoother_source(&sources, 0), Some(3), "the smaller file");
    }

    #[test]
    fn otherwise_the_next_smaller_picture_is_offered() {
        let sources = [
            source(2160, GraphicsCard, None),
            source(1440, Processor, Some(GB)),
            source(1080, GraphicsCard, None),
            source(720, GraphicsCard, Some(GB)),
            source(0, GraphicsCard, Some(GB)),
        ];
        assert_eq!(smoother_source(&sources, 0), Some(2));
        assert_eq!(smoother_source(&sources, 3), None, "nothing below 720p");
    }

    #[test]
    fn with_only_heavy_sources_the_smaller_one_still_helps() {
        let sources = [source(1440, Processor, None), source(720, Processor, None)];
        assert_eq!(smoother_source(&sources, 0), Some(1));
    }

    #[test]
    fn sources_that_cannot_take_over_are_not_offered() {
        let mut from_start = source(720, GraphicsCard, None);
        if let Some(LinkHealth::Working { seek, .. }) = &mut from_start.1 {
            *seek = SeekSupport::FromStartOnly;
        }
        let mut unchecked = source(720, GraphicsCard, None);
        unchecked.1 = None;
        let mut broken = source(720, GraphicsCard, None);
        broken.1 = Some(LinkHealth::Broken("HTTP 404".to_owned()));
        let mut audio = source(720, GraphicsCard, None);
        audio.0.url = "https://host.test/sound.mp3".to_owned();
        let mut silent = source(720, GraphicsCard, None);
        if let Some(LinkHealth::Working { flaw, .. }) = &mut silent.1 {
            *flaw = Some(app_services::SourceFlaw::NoSound);
        }
        let sources = [
            source(1080, GraphicsCard, None),
            silent,
            from_start,
            unchecked,
            broken,
            audio,
            source(1440, GraphicsCard, None),
        ];
        assert_eq!(smoother_source(&sources, 0), None);
        assert_eq!(smoother_source(&sources, 99), None, "nothing plays");
    }

    #[test]
    fn a_source_of_unknown_size_is_replaced_only_by_one_known_to_be_easier() {
        let sources = [source(0, Processor, None), source(0, GraphicsCard, None)];
        assert_eq!(smoother_source(&sources, 0), Some(1));
        let sources = [
            source(0, GraphicsCard, None),
            source(720, GraphicsCard, None),
        ];
        assert_eq!(smoother_source(&sources, 0), None);
    }
}
