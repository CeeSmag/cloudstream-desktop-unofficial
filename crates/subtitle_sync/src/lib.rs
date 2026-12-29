//! Finds how far a subtitle is off, by comparing when its lines show with when people speak.
//!
//! Pure: samples and line times go in, a [`Verdict`] comes out. The idea of comparing "somebody
//! talks" and "somebody starts to talk" with the lines, of measuring how far the best shift stands
//! out, and of asking parts of the film separately comes from lapse (GPL-3.0,
//! <https://github.com/Schwponaco-org/lapse>); the code here is our own.
#![forbid(unsafe_code)]

mod evidence;
mod groups;
mod heard;
mod lines;
#[cfg(any(test, feature = "test-support"))]
mod made_up_speech;
mod search;
mod verdict;

pub use heard::{Heard, Listener, SAMPLE_RATE, STEP_MS};
pub use lines::{spoken_spans, Span};
#[cfg(any(test, feature = "test-support"))]
pub use made_up_speech::made_up_speech;
pub use verdict::{judge, Answer, Fix, Measure, Verdict};
