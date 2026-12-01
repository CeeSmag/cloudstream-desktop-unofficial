//! A rating as the CloudStream library stores it.

use serde::{Deserialize, Serialize};

/// The library's `Score`: a decimal stored as an integer from 0 to [`Score::MAX`].
///
/// It reaches the app as `{"data": 750000000}` (7.5 out of 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawScore", into = "RawScore")]
pub struct Score {
    data: u32,
}

/// The highest stored value: a full score.
const MAX_DATA: u32 = 1_000_000_000;

#[derive(Serialize, Deserialize)]
struct RawScore {
    data: i64,
}

impl TryFrom<RawScore> for Score {
    type Error = String;

    fn try_from(raw: RawScore) -> Result<Self, Self::Error> {
        u32::try_from(raw.data)
            .ok()
            .and_then(Self::from_library_data)
            .ok_or_else(|| format!("score {} is outside 0..={MAX_DATA}", raw.data))
    }
}

impl From<Score> for RawScore {
    fn from(score: Score) -> Self {
        Self {
            data: i64::from(score.data),
        }
    }
}

impl Score {
    /// The stored value of a full score.
    pub const MAX: u32 = MAX_DATA;

    /// The score the library stores as `data`, or `None` when it is out of range.
    pub fn from_library_data(data: u32) -> Option<Self> {
        (data <= MAX_DATA).then_some(Self { data })
    }

    /// The score on a 0–10 scale.
    ///
    /// ```
    /// use core_model::Score;
    /// let score = Score::from_library_data(750_000_000).expect("in range");
    /// assert!((score.out_of_ten() - 7.5).abs() < 1e-6);
    /// ```
    pub fn out_of_ten(self) -> f32 {
        // Through f64: f32 cannot hold 10^9 exactly.
        (f64::from(self.data) * 10.0 / f64::from(MAX_DATA)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_reads_the_library_shape() {
        let score: Score = serde_json::from_str(r#"{"data":700000000}"#).expect("reads");
        assert!((score.out_of_ten() - 7.0).abs() < 1e-6);
    }

    #[test]
    fn score_out_of_range_or_negative_fails() {
        assert!(serde_json::from_str::<Score>(r#"{"data":1000000001}"#).is_err());
        assert!(serde_json::from_str::<Score>(r#"{"data":-1}"#).is_err());
    }

    #[test]
    fn score_writes_the_library_shape_back() {
        let score = Score::from_library_data(5).expect("in range");
        assert_eq!(
            serde_json::to_string(&score).expect("writes"),
            r#"{"data":5}"#
        );
    }

    #[test]
    fn score_full_and_empty_are_ten_and_zero() {
        let full = Score::from_library_data(Score::MAX).expect("in range");
        let empty = Score::from_library_data(0).expect("in range");
        assert!((full.out_of_ten() - 10.0).abs() < 1e-6);
        assert!(empty.out_of_ten().abs() < 1e-6);
    }
}
