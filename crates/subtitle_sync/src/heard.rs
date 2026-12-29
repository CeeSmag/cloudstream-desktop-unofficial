//! What was heard: how sure the voice detector is, moment by moment, that somebody speaks.

use earshot::{Detector, FRAME_SIZE};

/// Sound must come in at this rate, mono.
pub const SAMPLE_RATE: u32 = 16_000;
/// One step of [`Heard`]: a frame of the voice detector.
pub const STEP_MS: i64 = 16;
/// The longest sound listened to; more is left out. Half an hour is 110 KB of scores.
const MAX_STEPS: usize = 30 * 60 * 1000 / STEP_MS as usize;

/// How much a stretch of sound is like speech, in steps of [`STEP_MS`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Heard {
    /// The film time of the first step.
    pub start_ms: i64,
    /// 0 (surely no voice) to 255 (surely a voice), one per step.
    pub voice: Vec<u8>,
}

impl Heard {
    /// The film time right after the last step.
    pub fn end_ms(&self) -> i64 {
        self.start_ms + self.voice.len() as i64 * STEP_MS
    }

    /// Adds what was heard of another part of the film. What lies between the two counts as
    /// silence; where they overlap the new one counts. Of two that are further apart than may be
    /// kept, only the new one stays.
    pub fn add(&mut self, new: Self) {
        let start_ms = self.start_ms.min(new.start_ms);
        let step_at = |ms: i64| usize::try_from((ms - start_ms) / STEP_MS).unwrap_or(usize::MAX);
        let steps = step_at(self.end_ms().max(new.end_ms()));
        if self.voice.is_empty() || steps > MAX_STEPS {
            *self = new;
            return;
        }
        let mut voice = vec![0; steps];
        for part in [&*self, &new] {
            let places = voice.iter_mut().skip(step_at(part.start_ms));
            for (place, score) in places.zip(&part.voice) {
                *place = *score;
            }
        }
        *self = Self { start_ms, voice };
    }
}

/// Listens to sound piece by piece and keeps only the voice scores.
pub struct Listener {
    detector: Box<Detector>,
    /// Samples that do not fill a frame yet.
    rest: Vec<i16>,
    heard: Heard,
}

impl Listener {
    /// A listener for sound that starts at film time `start_ms`.
    pub fn new(start_ms: i64) -> Self {
        Self {
            detector: Detector::default_boxed(),
            rest: Vec::with_capacity(FRAME_SIZE),
            heard: Heard {
                start_ms,
                voice: Vec::new(),
            },
        }
    }

    /// Takes the next samples (mono, [`SAMPLE_RATE`]).
    pub fn hear(&mut self, samples: &[i16]) {
        let missing = (FRAME_SIZE - self.rest.len()) % FRAME_SIZE;
        let (head, tail) = samples.split_at(missing.min(samples.len()));
        self.rest.extend_from_slice(head);
        if self.rest.len() == FRAME_SIZE {
            let frame = std::mem::take(&mut self.rest);
            self.judge(&frame);
        }
        let (frames, rest) = tail.as_chunks::<FRAME_SIZE>();
        for frame in frames {
            self.judge(frame);
        }
        self.rest.extend_from_slice(rest);
    }

    fn judge(&mut self, frame: &[i16]) {
        if self.heard.voice.len() < MAX_STEPS {
            let score = self.detector.predict(frame).as_f32();
            self.heard.voice.push((score * 255.0).round() as u8);
        }
    }

    /// What was heard; the last piece shorter than a step is left out.
    pub fn finish(self) -> Heard {
        self.heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(samples: usize) -> Vec<i16> {
        let mut seed = 3_u32;
        std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i16::try_from(seed >> 20).unwrap_or(0)
        })
        .take(samples)
        .collect()
    }

    fn listen(pieces: &[&[i16]]) -> Heard {
        let mut listener = Listener::new(5_000);
        for piece in pieces {
            listener.hear(piece);
        }
        listener.finish()
    }

    #[test]
    fn the_size_of_the_pieces_does_not_matter() {
        let sound = noise(FRAME_SIZE * 40 + 11);
        let whole = listen(&[&sound]);
        assert_eq!(whole.voice.len(), 40);
        assert_eq!(whole.end_ms(), 5_000 + 40 * STEP_MS);
        for size in [1, 7, FRAME_SIZE - 1, FRAME_SIZE, FRAME_SIZE + 1, 3_000] {
            let pieces: Vec<&[i16]> = sound.chunks(size).collect();
            assert_eq!(listen(&pieces), whole, "{size}");
        }
    }

    #[test]
    fn silence_is_no_voice() {
        let heard = listen(&[&[0; FRAME_SIZE * 200]]);
        assert!(heard.voice.iter().all(|voice| *voice < 60), "{heard:?}");
    }

    fn part(start_ms: i64, score: u8, steps: usize) -> Heard {
        Heard {
            start_ms,
            voice: vec![score; steps],
        }
    }

    #[test]
    fn parts_of_a_film_are_put_together_in_any_order() {
        let mut all = Heard::default();
        all.add(part(1_600, 9, 10));
        assert_eq!(all, part(1_600, 9, 10), "the first stands alone");
        // Goes on five steps before its end, as copies of the player's sound do.
        all.add(part(1_600 + 5 * STEP_MS, 7, 10));
        assert_eq!(all.voice, [vec![9; 5], vec![7; 10]].concat());
        all.add(part(0, 3, 90));
        assert_eq!((all.start_ms, all.voice.len()), (0, 115));
        assert_eq!(
            all.voice[88..102],
            [3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 9]
        );
        assert_eq!(all.end_ms(), 1_600 + 15 * STEP_MS);
    }

    #[test]
    fn of_parts_too_far_apart_only_the_new_one_is_kept() {
        let mut all = part(0, 9, 10);
        all.add(part(7_200_000, 7, 10));
        assert_eq!(all, part(7_200_000, 7, 10));
        all.add(part(0, 3, 10));
        assert_eq!(all, part(0, 3, 10));
    }
}
