//! Puts the files that suit the playing video first.
//!
//! Files of another episode, of a trailer or of a recording made in a cinema are left out. The rest
//! is ordered by: written by people; made for a video of this length and speed; the same release
//! group; the same kind of source; the length nearest to the video's; and then by what makes one of
//! two equal files the better one, down to its address, so the order is the same every time.

use std::cmp::Reverse;
use std::collections::HashSet;

use crate::online_file::OnlineFile;
use crate::release_name::ReleaseName;
use crate::video_query::Place;

/// The most files offered for one language.
const MAX_LISTED: usize = 25;
/// The most files taken without the viewer choosing.
const MAX_AUTOMATIC: usize = 3;
/// How much later than the video the last line may end: a translator's name after the picture.
const MAX_AFTER_END_S: u32 = 90;
/// The last line of a film or episode is spoken in its last fifth; what stops earlier is a part, or
/// was made for a shorter cut.
const MIN_COVERED_PERCENT: u32 = 80;
/// A file covering less than this is one half of a film that was split in two.
const HALF_COVERED_PERCENT: u32 = 70;
/// 24 to 25 pictures a second: a file made for the faster one ends at 959 thousandths of the time.
const FASTER_PERMILLE: std::ops::RangeInclusive<u32> = 953..=965;
/// Lengths are compared in steps of this share of the video, so a few seconds decide nothing.
const DISTANCE_STEPS: u32 = 100;

/// What is known of the playing video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayingVideo {
    /// Its length in seconds; `None` while unknown.
    pub length_s: Option<u32>,
    /// The name of the playing source, which sometimes is a release name.
    pub release: String,
}

impl PlayingVideo {
    /// A video of `length_s` seconds whose source goes by `names` (its title, its file's name): the
    /// one that says most about the release counts.
    pub fn named(length_s: Option<u32>, names: &[&str]) -> Self {
        // The last of equal ones is taken, so the names are looked at from behind.
        let best = names
            .iter()
            .rev()
            .max_by_key(|name| ReleaseName::new(name).tells());
        Self {
            length_s,
            release: best.copied().unwrap_or_default().to_owned(),
        }
    }
}

/// What the viewer should know about a file before choosing it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileMarks {
    /// Describes sounds too.
    pub hearing_impaired: bool,
    /// Written or translated by a program.
    pub machine_made: bool,
    /// Its length or speed does not suit the playing video.
    pub other_version: bool,
}

/// A file with its marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedFile {
    /// The file.
    pub file: OnlineFile,
    /// What to know about it.
    pub marks: FileMarks,
}

/// How a file's length suits the video, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Suits,
    Unknown,
    OtherVersion,
    HalfAFilm,
}

struct Judged {
    file: OnlineFile,
    release: ReleaseName,
    machine_made: bool,
    fit: Fit,
}

/// The files worth offering for `place` of the playing video, the best first.
pub fn rank_files(files: &[OnlineFile], place: Place, video: &PlayingVideo) -> Vec<RankedFile> {
    let playing = ReleaseName::new(&video.release);
    let offered = files.len();
    let useful: Vec<(OnlineFile, ReleaseName)> = files
        .iter()
        .map(|file| (file.clone(), ReleaseName::new(&file.release)))
        .filter(|(file, release)| is_useful(file, release, place, &playing))
        .collect();
    let usual_end = usual_end(&useful, video.length_s);
    let mut judged: Vec<Judged> = useful
        .into_iter()
        .map(|(file, release)| Judged {
            fit: fit_of(&file, &release, video.length_s, usual_end),
            machine_made: file.machine_made || release.is_machine_made(),
            file,
            release,
        })
        .collect();
    judged.sort_by_cached_key(|one| order_key(one, &playing, video.length_s));
    let suitable = judged.len();
    let kept = without_copies(judged);
    tracing::debug!(
        offered,
        // Copies of another one, and what a list of this length has no room for.
        not_listed = suitable - kept.len(),
        kept = kept.len(),
        ?usual_end,
        "online subtitles put in order"
    );
    kept
}

/// The files to load without asking the viewer: those that suit the video, or else the best of the
/// others (their time can still be put right), and never half a film when there is a whole one.
pub fn automatic_picks(ranked: &[RankedFile]) -> &[RankedFile] {
    let suiting = ranked
        .iter()
        .take_while(|one| !one.marks.other_version && !one.marks.machine_made)
        .count();
    let count = if suiting > 0 { suiting } else { ranked.len() };
    ranked.get(..count.min(MAX_AUTOMATIC)).unwrap_or_default()
}

fn is_useful(
    file: &OnlineFile,
    release: &ReleaseName,
    place: Place,
    playing: &ReleaseName,
) -> bool {
    let reason = if file.lines == 0 {
        "empty"
    } else if release.is_trailer() {
        "trailer"
    } else if release.is_cinema_recording() && !playing.is_cinema_recording() {
        "made for a cinema recording"
    } else if !is_of_place(release, place) {
        "another episode"
    } else {
        return true;
    };
    tracing::debug!(reason, release = %file.release, "online subtitle left out");
    false
}

/// Whether the name speaks against `place`; most names say nothing.
fn is_of_place(release: &ReleaseName, place: Place) -> bool {
    match (place, release.episodes()) {
        (Place::Episode { season, episode }, Some((named, episodes))) => {
            episodes.contains(&episode) && season.is_none_or(|season| season == named)
        }
        _ => true,
    }
}

/// Whether the file's name says that it holds `place`.
pub(crate) fn names_place(file: &OnlineFile, place: Place) -> bool {
    let release = ReleaseName::new(&file.release);
    release.episodes().is_some() && is_of_place(&release, place)
}

/// When most of the files that cover the video end: the end of the talking, before the credits.
fn usual_end(files: &[(OnlineFile, ReleaseName)], video_s: Option<u32>) -> Option<u32> {
    let video_s = video_s?;
    let mut ends: Vec<u32> = files
        .iter()
        .filter_map(|(file, _)| file.length_s)
        .filter(|end| covers(*end, video_s) && *end <= video_s.saturating_add(MAX_AFTER_END_S))
        .collect();
    ends.sort_unstable();
    ends.get(ends.len() / 2).copied()
}

fn covers(end_s: u32, video_s: u32) -> bool {
    u64::from(end_s) * 100 >= u64::from(video_s) * u64::from(MIN_COVERED_PERCENT)
}

fn fit_of(
    file: &OnlineFile,
    release: &ReleaseName,
    video_s: Option<u32>,
    usual_end: Option<u32>,
) -> Fit {
    let (Some(video_s), Some(end_s)) = (video_s, file.length_s) else {
        return if release.is_half_a_film() {
            Fit::HalfAFilm
        } else {
            Fit::Unknown
        };
    };
    let covered = u64::from(end_s) * 100 / u64::from(video_s.max(1));
    if release.is_half_a_film() || covered < u64::from(HALF_COVERED_PERCENT) {
        Fit::HalfAFilm
    } else if end_s > video_s.saturating_add(MAX_AFTER_END_S)
        || !covers(end_s, video_s)
        || is_for_faster_video(file, release, end_s, usual_end)
    {
        Fit::OtherVersion
    } else {
        Fit::Suits
    }
}

/// Timed for 25 pictures a second while most files are for 24: it ends about 4 % earlier than they
/// do. What the uploader says about the speed is often wrong, so it counts only when the end agrees.
fn is_for_faster_video(
    file: &OnlineFile,
    release: &ReleaseName,
    end_s: u32,
    usual_end: Option<u32>,
) -> bool {
    let Some(usual) = usual_end.filter(|usual| *usual > 0) else {
        return false;
    };
    let permille = u64::from(end_s) * 1000 / u64::from(usual);
    let permille = u32::try_from(permille).unwrap_or(u32::MAX);
    let says_so = file.fps_milli == Some(25_000) || release.is_for_25_fps();
    FASTER_PERMILLE.contains(&permille) || (says_so && permille < *FASTER_PERMILLE.start())
}

/// Smaller is better, field by field.
type OrderKey = (
    bool,
    Fit,
    bool,
    u8,
    bool,
    u32,
    bool,
    Reverse<u32>,
    String,
    String,
);

fn order_key(one: &Judged, playing: &ReleaseName, video_s: Option<u32>) -> OrderKey {
    let is_other_group = !playing
        .group()
        .is_some_and(|group| one.release.mentions(group));
    let source = match (playing.source(), one.release.source()) {
        (Some(wanted), Some(source)) if wanted == source => 0,
        (None, _) | (_, None) => 1,
        _ => 2,
    };
    let distance = match (video_s, one.file.length_s) {
        (Some(video_s), Some(end_s)) => {
            let apart = u64::from(video_s.abs_diff(end_s)) * u64::from(DISTANCE_STEPS);
            u32::try_from(apart / u64::from(video_s.max(1))).unwrap_or(u32::MAX)
        }
        _ => u32::MAX,
    };
    (
        one.machine_made,
        one.fit,
        is_other_group,
        source,
        one.file.is_converted,
        distance,
        one.file.hearing_impaired,
        Reverse(one.file.lines),
        one.file.release.clone(),
        one.file.address.clone(),
    )
}

/// Leaves out what is the same text under another name (as many lines, the same end), and what
/// nobody would scroll to.
fn without_copies(judged: Vec<Judged>) -> Vec<RankedFile> {
    let mut seen = HashSet::new();
    judged
        .into_iter()
        .filter(|one| {
            one.file.length_s.is_none() || seen.insert((one.file.lines, one.file.length_s))
        })
        .take(MAX_LISTED)
        .map(|one| RankedFile {
            marks: FileMarks {
                hearing_impaired: one.file.hearing_impaired,
                machine_made: one.machine_made,
                other_version: matches!(one.fit, Fit::OtherVersion | Fit::HalfAFilm),
            },
            file: one.file,
        })
        .collect()
}

#[cfg(test)]
#[path = "file_ranking_tests.rs"]
mod tests;
