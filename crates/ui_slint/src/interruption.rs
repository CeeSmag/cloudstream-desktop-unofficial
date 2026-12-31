//! What to do when a film or episode stops well before its end. mpv says that it finished, but its
//! connection was lost (or the file is cut short).
//!
//! The player stays open at the same place. The source's host is asked at once whether it answers
//! again, then after growing pauses for [`PATIENCE`]; when it does, the same stream is opened once
//! more where it stopped. Then the viewer is told, and can try again. Another source is played only
//! when that one answers and this one does not. A file that is cut short stops at the same place
//! each time: the [`MAX_SAME_ENDS`]th time that is its end.
//!
//! Pure, so every case is tested without a player, a window or a clock; `bridge/stream_recovery.rs`
//! carries it out. The official app has nothing like it: there a lost connection is a player error,
//! which goes on to the next source (an owner-approved deviation).

use std::time::{Duration, Instant};

use playback_session::SourcesAnswer;
use player_api::{PlaybackState, PlaybackStatus};

/// The pauses between two tries; the last one repeats.
const PAUSES: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(10),
];
/// How long the app tries by itself.
pub(crate) const PATIENCE: Duration = Duration::from_secs(120);
/// How often a stream may stop at the same place until that counts as its end.
pub(crate) const MAX_SAME_ENDS: u32 = 3;
/// Two stops this close together are at the same place.
const SAME_PLACE_MS: i64 = 2_000;
/// A reopened stream that has moved this far goes on; one that is cut short never does.
const GOES_ON_MS: i64 = 1_000;
/// How often in a row another source must answer while this one is out of reach. The first host to
/// be back after a drop proves nothing about the other.
const ROUNDS_FOR_ANOTHER: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The hosts are asked again at this time.
    Waiting(Instant),
    /// The hosts are being asked.
    Asking,
    /// The stream was opened once more; it has not gone on yet.
    Reopened,
    /// The viewer decides when to try again.
    GivenUp,
}

/// One interruption, from the stop until the stream goes on.
#[derive(Debug)]
struct Running {
    phase: Phase,
    stopped_at: Instant,
    trying_since: Instant,
    pauses: usize,
    rounds_for_another: u32,
    place_ms: i64,
    length_ms: i64,
    /// The viewer paused meanwhile: the stream comes back paused.
    is_paused: bool,
}

/// What a stop means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The stream was interrupted.
    Interrupted,
    /// It stopped again after it had been opened once more.
    Again,
    /// It always stops there: this is its end.
    Over,
}

/// What to do after the hosts were asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Next {
    /// Open the same stream once more.
    Reopen,
    /// Play the source at this address instead.
    Another(String),
    Wait,
    /// The time is over: only the viewer goes on from here.
    GiveUp,
}

/// What the viewer sees while the stream is away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Card {
    Trying,
    GivenUp,
}

/// Follows the stream that plays through its interruptions. A new one starts with a new value.
#[derive(Debug, Default)]
pub(crate) struct Interruption {
    running: Option<Running>,
    /// How often in a row the stream has stopped near `last_stop_ms`.
    same_stops: u32,
    last_stop_ms: i64,
    is_over: bool,
}

impl Interruption {
    pub(crate) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Whether a stop the player reports now is news: not while the stream is known to be away,
    /// nor once that place counts as its end.
    pub(crate) fn hears_stops(&self) -> bool {
        !self.is_over && self.phase().is_none_or(|phase| phase == Phase::Reopened)
    }

    fn phase(&self) -> Option<Phase> {
        self.running.as_ref().map(|running| running.phase)
    }

    /// The stream stopped, as `told` by the player. One that failed while it was opened once more
    /// has no place of its own: it is still where it was.
    pub(crate) fn stopped(&mut self, now: Instant, told: &PlaybackStatus) -> Stop {
        let place_ms = match &self.running {
            Some(running) if told.position_ms <= 0 => running.place_ms,
            _ => told.position_ms,
        };
        let is_same = self.same_stops > 0 && (place_ms - self.last_stop_ms).abs() <= SAME_PLACE_MS;
        self.same_stops = if is_same { self.same_stops + 1 } else { 1 };
        self.last_stop_ms = place_ms;
        if self.same_stops >= MAX_SAME_ENDS {
            self.running = None;
            self.is_over = true;
            return Stop::Over;
        }
        if let Some(running) = &mut self.running {
            running.place_ms = place_ms;
            running.wait(now);
            return Stop::Again;
        }
        self.running = Some(Running {
            phase: Phase::Waiting(now),
            stopped_at: now,
            trying_since: now,
            pauses: 0,
            rounds_for_another: 0,
            place_ms,
            length_ms: told.duration_ms,
            is_paused: false,
        });
        Stop::Interrupted
    }

    /// Whether it is time to ask the hosts; true once per try.
    pub(crate) fn is_due(&mut self, now: Instant) -> bool {
        match &mut self.running {
            Some(running) if matches!(running.phase, Phase::Waiting(until) if until <= now) => {
                running.phase = Phase::Asking;
                true
            }
            _ => false,
        }
    }

    /// The hosts were asked; an answer nobody waits for changes nothing.
    pub(crate) fn answered(&mut self, now: Instant, answer: &SourcesAnswer) -> Next {
        let asking = self.running.as_mut();
        let Some(running) = asking.filter(|running| running.phase == Phase::Asking) else {
            return Next::Wait;
        };
        match answer {
            SourcesAnswer::SameWorks => {
                running.phase = Phase::Reopened;
                return Next::Reopen;
            }
            SourcesAnswer::OtherWorks { url, is_refused } => {
                running.rounds_for_another += 1;
                if *is_refused || running.rounds_for_another >= ROUNDS_FOR_ANOTHER {
                    // Asked once more if that source cannot be started after all.
                    running.wait(now);
                    return Next::Another(url.clone());
                }
            }
            SourcesAnswer::NoneWorks => running.rounds_for_another = 0,
        }
        running.wait(now);
        if running.phase == Phase::GivenUp {
            Next::GiveUp
        } else {
            Next::Wait
        }
    }

    /// Ends the interruption once the reopened stream goes on; returns how long it took.
    pub(crate) fn goes_on(&mut self, now: Instant, told: &PlaybackStatus) -> Option<Duration> {
        let running = self.running.as_ref()?;
        let has_moved = (told.position_ms - running.place_ms).abs() >= GOES_ON_MS;
        let goes_on = match told.state {
            PlaybackState::Playing => is_showing(told) && has_moved,
            PlaybackState::Paused => is_showing(told),
            _ => false,
        };
        if running.phase != Phase::Reopened || !goes_on {
            return None;
        }
        let took = now.saturating_duration_since(running.stopped_at);
        self.running = None;
        Some(took)
    }

    /// The viewer wants to try again. Returns whether there was anything to try.
    pub(crate) fn try_again(&mut self, now: Instant) -> bool {
        match &mut self.running {
            Some(running) if running.phase == Phase::GivenUp => {
                running.phase = Phase::Waiting(now);
                running.trying_since = now;
                running.pauses = 0;
                running.rounds_for_another = 0;
                true
            }
            _ => false,
        }
    }

    /// The viewer jumps while the stream is away: it comes back there. Returns false when the
    /// player itself can jump.
    pub(crate) fn move_to(&mut self, target_ms: i64) -> bool {
        match &mut self.running {
            Some(running) if running.phase != Phase::Reopened => {
                running.place_ms = target_ms.clamp(0, running.length_ms);
                true
            }
            _ => false,
        }
    }

    /// The viewer pauses or goes on while the stream is away; returns what they want now.
    pub(crate) fn toggle_pause(&mut self) -> Option<bool> {
        let running = self.running.as_mut()?;
        running.is_paused = !running.is_paused;
        Some(running.is_paused)
    }

    /// Whether the viewer paused while the stream was away.
    pub(crate) fn is_paused(&self) -> bool {
        self.running.as_ref().is_some_and(|away| away.is_paused)
    }

    /// Where the stream is to go on.
    pub(crate) fn place_ms(&self) -> Option<i64> {
        self.running.as_ref().map(|running| running.place_ms)
    }

    /// What the viewer is told; nothing once the picture is back.
    pub(crate) fn card(&self, told: &PlaybackStatus) -> Option<Card> {
        match self.phase()? {
            Phase::GivenUp => Some(Card::GivenUp),
            Phase::Reopened if is_showing(told) => None,
            _ => Some(Card::Trying),
        }
    }

    /// The status for the screen: while the stream is away it waits at its place, with its length,
    /// instead of being over (or, while it opens, back at 0:00).
    pub(crate) fn shown(&self, told: PlaybackStatus) -> PlaybackStatus {
        let (Some(running), Some(card)) = (&self.running, self.card(&told)) else {
            return told;
        };
        let state = match card {
            Card::GivenUp => PlaybackState::Ended,
            Card::Trying if running.is_paused => PlaybackState::Paused,
            Card::Trying => PlaybackState::Loading,
        };
        PlaybackStatus {
            state,
            position_ms: running.place_ms,
            duration_ms: running.length_ms,
            is_length_known: true,
            has_video: true,
            ..PlaybackStatus::default()
        }
    }
}

impl Running {
    fn wait(&mut self, now: Instant) {
        if now.saturating_duration_since(self.trying_since) >= PATIENCE {
            self.phase = Phase::GivenUp;
            return;
        }
        let pause = PAUSES.get(self.pauses).or(PAUSES.last());
        self.phase = Phase::Waiting(now + pause.copied().unwrap_or_default());
        self.pauses += 1;
    }
}

/// Whether the player has a picture of the stream and does not wait for more.
fn is_showing(told: &PlaybackStatus) -> bool {
    let is_open = matches!(told.state, PlaybackState::Playing | PlaybackState::Paused);
    is_open && told.position_ms > 0 && !told.is_buffering
}

/// For the window tests, which run on the real clock.
#[cfg(test)]
impl Interruption {
    pub(crate) fn is_asking(&self) -> bool {
        self.phase() == Some(Phase::Asking)
    }

    pub(crate) fn skip_the_pause(&mut self) {
        if let Some(running) = &mut self.running {
            if matches!(running.phase, Phase::Waiting(_)) {
                running.phase = Phase::Waiting(Instant::now());
            }
        }
    }

    pub(crate) fn use_up_the_patience(&mut self) {
        if let Some(running) = &mut self.running {
            running.trying_since = Instant::now().checked_sub(PATIENCE).expect("a clock");
        }
    }
}

#[cfg(test)]
#[path = "interruption_tests.rs"]
mod tests;
