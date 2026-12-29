//! Sound that the voice detector takes for speech, for tests: this repository holds no recordings.

use crate::heard::SAMPLE_RATE;
use crate::lines::Span;

/// The resonances of a few vowels, in Hz.
const VOWELS: [[f64; 3]; 4] = [
    [730.0, 1_090.0, 2_440.0],
    [270.0, 2_290.0, 3_010.0],
    [570.0, 840.0, 2_410.0],
    [530.0, 1_840.0, 2_480.0],
];
/// How long one vowel lasts, in seconds.
const SYLLABLE: f64 = 0.18;

/// Sound from `from_ms` to `to_ms` of a film in which somebody speaks during `lines`.
pub fn made_up_speech(lines: &[Span], from_ms: i64, to_ms: i64) -> Vec<i16> {
    let mut mouth = Mouth::default();
    let steps = (to_ms - from_ms) * i64::from(SAMPLE_RATE) / 1000;
    let mut line = lines.iter().skip_while(|line| line.end_ms <= from_ms);
    let mut now = line.next();
    (0..steps)
        .map(|step| {
            let at_ms = from_ms + step * 1000 / i64::from(SAMPLE_RATE);
            while now.is_some_and(|line| line.end_ms <= at_ms) {
                now = line.next();
            }
            let speaks = now.is_some_and(|line| line.start_ms <= at_ms);
            mouth.sample(step as f64 / f64::from(SAMPLE_RATE), speaks)
        })
        .collect()
}

/// A voice: pulses of the vocal cords, coloured by the three resonances of a vowel.
#[derive(Default)]
struct Mouth {
    cords: f64,
    resonances: [(f64, f64); 3],
}

impl Mouth {
    fn sample(&mut self, seconds: f64, speaks: bool) -> i16 {
        let syllable = (seconds / SYLLABLE).fract();
        let vowel = VOWELS
            .get((seconds / SYLLABLE) as usize % VOWELS.len())
            .unwrap_or(&VOWELS[0]);
        let pitch = 130.0 + 25.0 * (seconds * 2.1).sin();
        self.cords += pitch / f64::from(SAMPLE_RATE);
        let pulse = if self.cords >= 1.0 { 1.0 } else { 0.0 };
        self.cords = self.cords.fract();
        let loud = if speaks {
            (syllable * std::f64::consts::PI).sin()
        } else {
            0.0
        };
        let sound: f64 = self
            .resonances
            .iter_mut()
            .zip(vowel)
            .map(|(state, hertz)| resonate(state, *hertz, pulse * loud))
            .sum();
        (sound * 2_500.0).clamp(-20_000.0, 20_000.0) as i16
    }
}

/// One step of a resonance that rings for about 80 Hz around `hertz`.
fn resonate(state: &mut (f64, f64), hertz: f64, input: f64) -> f64 {
    let turn = std::f64::consts::TAU * hertz / f64::from(SAMPLE_RATE);
    let ring = (-std::f64::consts::PI * 80.0 / f64::from(SAMPLE_RATE)).exp();
    let output = input + 2.0 * ring * turn.cos() * state.0 - ring * ring * state.1;
    *state = (output, state.0);
    output
}
