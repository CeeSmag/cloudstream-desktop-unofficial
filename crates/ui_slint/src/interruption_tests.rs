use super::*;

const MINUTE: i64 = 60_000;
const LENGTH_MS: i64 = 145 * MINUTE;
const PLACE_MS: i64 = 58 * MINUTE;

fn told(state: PlaybackState, position_ms: i64) -> PlaybackStatus {
    PlaybackStatus {
        state,
        position_ms,
        duration_ms: LENGTH_MS,
        is_length_known: true,
        has_video: true,
        ..PlaybackStatus::default()
    }
}

fn ended_at(position_ms: i64) -> PlaybackStatus {
    told(PlaybackState::Ended, position_ms)
}

/// A reopened stream that failed before it had a position.
fn failed() -> PlaybackStatus {
    PlaybackStatus {
        state: PlaybackState::Failed("mpv error -13".to_owned()),
        ..PlaybackStatus::default()
    }
}

fn other(is_refused: bool) -> SourcesAnswer {
    SourcesAnswer::OtherWorks {
        url: "https://other.test/film".to_owned(),
        is_refused,
    }
}

fn another() -> Next {
    Next::Another("https://other.test/film".to_owned())
}

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// An interruption that has begun at `start`, with the hosts being asked.
fn asking(start: Instant) -> Interruption {
    let mut interruption = Interruption::default();
    let stop = interruption.stopped(start, &ended_at(PLACE_MS));
    assert_eq!(stop, Stop::Interrupted);
    assert!(interruption.is_due(start), "asked at once");
    assert!(!interruption.is_due(start), "and once only");
    interruption
}

#[test]
fn a_connection_that_is_back_reopens_the_stream_at_its_place_and_ends_the_interruption() {
    let start = Instant::now();
    let mut away = asking(start);
    let next = away.answered(start, &SourcesAnswer::SameWorks);
    assert_eq!(next, Next::Reopen);
    assert_eq!(away.place_ms(), Some(PLACE_MS));
    let now = start + seconds(3);
    assert_eq!(
        away.goes_on(now, &told(PlaybackState::Loading, 0)),
        None,
        "it opens"
    );
    let at_place = told(PlaybackState::Playing, PLACE_MS + 200);
    assert_eq!(
        away.goes_on(now, &at_place),
        None,
        "a cut file gets this far"
    );
    assert_eq!(away.card(&at_place), None, "but the picture is back");
    let further = told(PlaybackState::Playing, PLACE_MS + GOES_ON_MS);
    assert_eq!(away.goes_on(now, &further), Some(seconds(3)));
    assert!(!away.is_running());
}

/// Looks every 200 ms, as the screen does, until the hosts are to be asked.
fn next_ask(away: &mut Interruption, from: Instant) -> Instant {
    (1..100)
        .map(|tick| from + Duration::from_millis(200) * tick)
        .find(|now| away.is_due(*now))
        .expect("it stands still")
}

#[test]
fn hosts_are_asked_with_growing_pauses_until_the_patience_is_over() {
    let start = Instant::now();
    let mut away = asking(start);
    let mut asked_at = Vec::new();
    let mut now = start;
    while away.answered(now, &SourcesAnswer::NoneWorks) == Next::Wait {
        now = next_ask(&mut away, now);
        asked_at.push((now - start).as_secs());
    }
    assert_eq!(
        asked_at,
        [2, 6, 14, 24, 34, 44, 54, 64, 74, 84, 94, 104, 114, 124]
    );
    assert!(!away.is_due(now + seconds(3_600)), "the viewer decides now");
    assert_eq!(away.card(&ended_at(PLACE_MS)), Some(Card::GivenUp));
    assert!(away.try_again(now));
    assert!(!away.try_again(now), "it is trying already");
    assert!(away.is_due(now));
    assert_eq!(away.answered(now, &SourcesAnswer::NoneWorks), Next::Wait);
}

#[test]
fn another_source_plays_at_once_when_the_host_refuses_this_one() {
    let start = Instant::now();
    assert_eq!(asking(start).answered(start, &other(true)), another());
}

#[test]
fn another_source_plays_only_when_this_one_is_out_of_reach_twice_in_a_row() {
    let start = Instant::now();
    let mut away = asking(start);
    let mut now = start;
    let mut ask = |answer: &SourcesAnswer| {
        let next = away.answered(now, answer);
        now += seconds(20);
        assert!(next != Next::Wait || away.is_due(now));
        next
    };
    assert_eq!(ask(&other(false)), Next::Wait, "it may be back in a moment");
    assert_eq!(ask(&SourcesAnswer::NoneWorks), Next::Wait);
    assert_eq!(ask(&other(false)), Next::Wait, "counted anew");
    assert_eq!(ask(&other(false)), another());
}

/// Opens the stream again and has it stop as `told`, `after` a moment.
fn reopen_and_stop(away: &mut Interruption, now: &mut Instant, told: &PlaybackStatus) -> Stop {
    *now += seconds(20);
    assert!(away.is_due(*now));
    assert_eq!(away.answered(*now, &SourcesAnswer::SameWorks), Next::Reopen);
    assert!(away.hears_stops());
    away.stopped(*now, told)
}

#[test]
fn a_file_that_is_cut_short_is_over_the_third_time_it_stops_there() {
    let start = Instant::now();
    // The same place within a few pictures, or no place at all when nothing is left to play.
    for again in [ended_at(PLACE_MS - 100), failed()] {
        let mut now = start;
        let mut away = Interruption::default();
        away.stopped(now, &ended_at(PLACE_MS));
        let first = reopen_and_stop(&mut away, &mut now, &again);
        assert_eq!(first, Stop::Again);
        let second = reopen_and_stop(&mut away, &mut now, &again);
        assert_eq!(second, Stop::Over);
        assert!(!away.is_running() && !away.hears_stops(), "no loop");
    }
}

#[test]
fn stops_at_different_places_are_interruptions_however_many() {
    let mut now = Instant::now();
    let mut away = Interruption::default();
    away.stopped(now, &ended_at(PLACE_MS));
    for minute in 1..30 {
        let further = ended_at(PLACE_MS + minute * MINUTE);
        away.running.as_mut().expect("away").trying_since = now;
        let stop = reopen_and_stop(&mut away, &mut now, &further);
        assert_eq!(stop, Stop::Again, "minute {minute}");
    }
    assert_eq!(away.place_ms(), Some(PLACE_MS + 29 * MINUTE));
}

/// Interleaving: the drop ends just as the app gives up, or the viewer has stopped waiting.
#[test]
fn an_answer_nobody_waits_for_changes_nothing() {
    let start = Instant::now();
    let mut idle = Interruption::default();
    assert_eq!(idle.answered(start, &SourcesAnswer::SameWorks), Next::Wait);
    assert!(!idle.is_running());

    let late = start + PATIENCE;
    let mut away = asking(start);
    assert_eq!(away.answered(late, &SourcesAnswer::NoneWorks), Next::GiveUp);
    assert_eq!(away.answered(late, &SourcesAnswer::SameWorks), Next::Wait);
    assert_eq!(away.card(&ended_at(PLACE_MS)), Some(Card::GivenUp));
    // Asked when the time was nearly over, and the host is back: it still goes on.
    let mut away = asking(start);
    assert_eq!(away.answered(late, &SourcesAnswer::SameWorks), Next::Reopen);
}

#[test]
fn the_screen_waits_at_the_place_instead_of_the_end_or_the_start() {
    let start = Instant::now();
    let mut away = asking(start);
    let seen = |away: &Interruption, told: PlaybackStatus| {
        let shown = away.shown(told);
        (shown.state, shown.position_ms, shown.duration_ms)
    };
    let waiting = (PlaybackState::Loading, PLACE_MS, LENGTH_MS);
    assert_eq!(seen(&away, ended_at(PLACE_MS)), waiting);
    away.answered(start, &SourcesAnswer::SameWorks);
    let opening = PlaybackStatus {
        state: PlaybackState::Loading,
        ..PlaybackStatus::default()
    };
    assert_eq!(seen(&away, opening), waiting);
    let playing = told(PlaybackState::Playing, PLACE_MS + 40);
    assert_eq!(away.shown(playing.clone()), playing);
}

#[test]
fn a_pause_and_a_jump_while_the_stream_is_away_count_when_it_comes_back() {
    let start = Instant::now();
    let mut away = asking(start);
    assert_eq!(away.toggle_pause(), Some(true));
    assert_eq!(away.shown(ended_at(PLACE_MS)).state, PlaybackState::Paused);
    assert!(away.move_to(PLACE_MS - MINUTE) && away.move_to(LENGTH_MS * 2));
    assert_eq!(away.place_ms(), Some(LENGTH_MS), "not past the end");
    assert!(away.move_to(PLACE_MS - MINUTE));
    away.answered(start, &SourcesAnswer::SameWorks);
    assert!(!away.move_to(0), "the player can jump by itself again");
    let back = told(PlaybackState::Paused, PLACE_MS - MINUTE);
    assert!(away.is_paused());
    assert_eq!(away.goes_on(start, &back), Some(Duration::ZERO));
    assert_eq!(away.toggle_pause(), None);
}
