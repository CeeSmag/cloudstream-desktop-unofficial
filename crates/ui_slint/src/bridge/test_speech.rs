//! Made-up dialogue and the subtitle file that goes with it, for tests of the automatic sync.

use subtitle_sync::Span;

/// Ten minutes of dialogue without a rhythm.
pub(crate) fn dialogue(mut seed: i64) -> Vec<Span> {
    let mut roll = |from: i64, to: i64| {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        from + (seed >> 8) % (to - from)
    };
    let (mut lines, mut at) = (Vec::new(), 1_000);
    while at < 600_000 {
        let end = at + roll(800, 3_500);
        lines.push(Span {
            start_ms: at,
            end_ms: end,
        });
        at = end + roll(200, 4_000);
    }
    lines
}

/// `lines` as a subtitle file that shows them `late_ms` too late.
pub(crate) fn srt(lines: &[Span], late_ms: i64) -> String {
    let time = |ms: i64| {
        format!(
            "00:{:02}:{:02},{:03}",
            ms / 60_000,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let cue = |line: &Span| {
        let (start, end) = (line.start_ms + late_ms, line.end_ms + late_ms);
        format!("{} --> {}\nأين كنت؟\n\n", time(start), time(end))
    };
    lines.iter().map(cue).collect()
}
