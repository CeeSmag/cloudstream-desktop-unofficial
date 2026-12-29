use super::*;

fn parsed(text: &str) -> Vec<(i64, String)> {
    parse_subtitle_lines(text)
        .into_iter()
        .map(|line| (line.start_ms, line.text))
        .collect()
}

fn line(start_ms: i64, text: &str) -> (i64, String) {
    (start_ms, text.to_owned())
}

#[test]
fn srt_lines_come_in_time_order_without_numbers_and_marks() {
    let text = "1\r\n00:00:05,250 --> 00:00:07,000\r\n<i>Second</i>\r\n{\\an8}row\r\n\r\n\
                2\r\n00:00:01,000 --> 00:00:02,000\r\nFirst\r\n\r\n\
                3\r\n01:02:03,004 --> 01:02:04,000\r\nLast one";
    assert_eq!(
        parsed(text),
        [
            line(1_000, "First"),
            line(5_250, "Second row"),
            line(3_723_004, "Last one"),
        ]
    );
}

#[test]
fn vtt_lines_may_leave_out_the_hours_and_carry_settings() {
    let text = "WEBVTT\n\nNOTE a remark\n\nintro\n00:01.500 --> 00:03.000 line:90% align:center\n\
                <v Ann>Tom &amp; Ann &lt;3</v>\n\n01:00:00.000 --> 01:00:01.000\nLater\n";
    assert_eq!(
        parsed(text),
        [line(1_500, "Tom & Ann <3"), line(3_600_000, "Later")]
    );
}

#[test]
fn ass_lines_follow_the_format_row_keep_commas_and_skip_drawings() {
    let text = "[Script Info]\nTitle: x\n\n[V4+ Styles]\nFormat: Name, Fontname\n\n[Events]\n\
                Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
                Comment: 0,0:00:00.00,0:00:01.00,Main,,0,0,0,,note\n\
                Dialogue: 0,0:00:02.05,0:00:03.00,Main,,0,0,0,,{\\b1}Well, yes\\Nand no\n\
                Dialogue: 1,0:00:02.05,0:00:03.00,Main,,0,0,0,,Well, yes\\Nand no\n\
                Dialogue: 0,0:00:01.00,0:00:03.00,Sign,,0,0,0,,{\\p1}m 0 0 l 10 0\n";
    assert_eq!(parsed(text), [line(2_050, "Well, yes and no")]);
}

#[test]
fn every_format_says_when_a_line_goes() {
    let ends = |text: &str| -> Vec<i64> {
        let lines = parse_subtitle_lines(text);
        lines.iter().map(|line| line.end_ms).collect()
    };
    assert_eq!(ends("00:00:01,000 --> 00:00:02,500\nHello\n"), [2_500]);
    assert_eq!(
        ends("00:01.000 --> 00:02.250 align:center\nHello\n"),
        [2_250]
    );
    let ass = "[Events]\nFormat: Start, Name, End, Text\n\
               Dialogue: 0:00:01.00,Ann,0:00:03.50,Hello\n\
               Dialogue: 0:00:01.00,Ann,0:00:04.00,Hello\n";
    assert_eq!(ends(ass), [4_000], "two layers, the longer counts");
    assert_eq!(ends("00:00:05,000 --> soon\nHello\n"), [5_000]);
    assert_eq!(ends("00:00:05,000 --> 00:00:01,000\nHello\n"), [5_000]);
}

#[test]
fn what_cannot_be_read_is_left_out_and_nothing_fails() {
    assert!(parsed("").is_empty());
    assert!(parsed("<SAMI><SYNC Start=1000><P>Hello").is_empty());
    assert!(parsed("soon --> later\nHello\n").is_empty());
    assert!(parsed("00:00:01,000 --> 00:00:02,000\n<i></i>\n").is_empty());
    assert!(parsed("99999999999:00:00,000 --> x\nHello\n").is_empty());
    assert_eq!(
        parsed("00:00:01,000 --> 00:00:02,000\n1 < 2 {really\n"),
        [line(1_000, "1 < 2 {really")]
    );
}

#[test]
fn long_texts_and_long_files_are_cut() {
    let long = format!("00:00:01,000 --> 00:00:02,000\n{}\n", "ü".repeat(500));
    let text = parsed(&long).remove(0).1;
    assert_eq!(text.chars().count(), MAX_TEXT_CHARS);
    assert!(text.ends_with('…'));
    let many: String = (0..MAX_LINES + 50)
        .map(|index| format!("00:00:01,000 --> 00:00:02,000\nline {index}\n\n"))
        .collect();
    assert_eq!(parsed(&many).len(), MAX_LINES);
}

#[test]
fn a_file_is_read_and_a_missing_one_is_an_error() {
    let path = std::env::temp_dir().join(format!("cs_lines_{}.srt", std::process::id()));
    std::fs::write(&path, "00:00:01,000 --> 00:00:02,000\nHello\n").expect("written");
    let lines = read_subtitle_lines(&path).expect("read");
    assert_eq!(lines.first().map(|line| line.start_ms), Some(1_000));
    std::fs::remove_file(&path).expect("removed");
    assert!(read_subtitle_lines(&path).is_err());
}
