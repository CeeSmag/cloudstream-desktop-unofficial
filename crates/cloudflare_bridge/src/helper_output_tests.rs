use log_capture::{captured, Captured};

use super::*;
use crate::check_picture::CheckPicture;
use crate::picture_header::PicturePart;

const SECRET: &str = "cookie-value-never-logged";

#[test]
fn a_malformed_status_line_is_reported_by_its_word_only() {
    for line in [
        format!("passed\t\t{SECRET}"),
        format!("passed\t{SECRET}"),
        format!("failed\t{SECRET}"),
    ] {
        let (status, Captured { text: logs, .. }) = captured(|| status_of(&line));
        assert_eq!(status, None);
        assert!(!logs.contains(SECRET), "{logs}");
        assert!(logs.contains("malformed status line"), "{logs}");
    }
}

#[test]
fn an_unreadable_pass_keeps_the_status_and_hides_the_payload() {
    let line = format!("passed\tsite.test\tr1\t{{\"user_agent\":\"{SECRET}\",\"cookies\":7}}");
    let (status, Captured { text: logs, .. }) = captured(|| status_of(&line));
    assert_eq!(
        status,
        Some(HelperStatus::Passed {
            host: "site.test".into(),
            id: "r1".into(),
            issued: None
        })
    );
    assert!(!logs.contains(SECRET), "{logs}");
    assert!(logs.contains("could not be read"), "{logs}");
}

#[test]
fn the_helper_s_own_log_lines_are_logged_at_their_level() {
    let (status, Captured { text: logs, .. }) = captured(|| {
        [
            "2026 ERROR boom",
            "2026 WARN careful",
            "2026 DEBUG detail, says a site: ERROR ",
            "plain line",
        ]
        .map(status_of)
    });
    assert!(status.iter().all(Option::is_none));
    for (level, text) in [
        ("ERROR", "boom"),
        ("WARN", "careful"),
        ("DEBUG", "detail"),
        ("INFO", "plain line"),
    ] {
        assert!(
            logs.lines()
                .any(|line| line.contains(level) && line.contains(text)),
            "{level} {text}: {logs}"
        );
    }
}

#[test]
fn a_valid_status_is_forwarded_without_a_log_line() {
    let (status, Captured { text: logs, .. }) = captured(|| status_of("open\tsite.test\tr1"));
    assert_eq!(
        status,
        Some(HelperStatus::WindowOpen {
            host: "site.test".into(),
            id: "r1".into()
        })
    );
    assert!(logs.is_empty(), "{logs}");
}

/// Everything `output` says: the statuses, and the picture it leaves behind.
fn heard(output: &[u8]) -> (Vec<HelperStatus>, Option<Vec<u8>>) {
    let picture = CheckPicture::default();
    let source = picture.new_source();
    let (sender, statuses) = std::sync::mpsc::channel();
    follow_output(output, &sender, &source);
    let shown = picture.newer_than(0).and_then(|news| news.picture);
    (
        statuses.try_iter().collect(),
        shown.map(|picture| picture.rgb.to_vec()),
    )
}

fn open(id: &str) -> HelperStatus {
    HelperStatus::WindowOpen {
        host: "site.test".into(),
        id: id.into(),
    }
}

/// A line and the pixels of a whole picture, without the line break after them.
fn picture(pixels: &[u8; 6]) -> Vec<u8> {
    let part = PicturePart {
        left: 0,
        top: 0,
        width: 2,
        height: 1,
    };
    let header = PictureHeader::new(1, (2, 1), part).expect("fits");
    [header.to_line().as_bytes(), pixels].concat()
}

#[test]
fn pictures_and_statuses_share_the_pipe() {
    let output = [
        b"open\tsite.test\tr1\n".as_slice(),
        &picture(b"\nopen\t"),
        b"\nopen\tsite.test\tr2\r\n",
    ]
    .concat();
    let (statuses, shown) = heard(&output);
    assert_eq!(statuses, [open("r1"), open("r2")]);
    assert_eq!(shown.as_deref(), Some(b"\nopen\t".as_slice()));
}

#[test]
fn what_is_not_text_or_too_long_does_not_end_the_talk() {
    let long = vec![b'x'; usize::try_from(MAX_LINE).expect("fits") + 10];
    let output = [
        b"\xff\xfe\n\n".as_slice(),
        &long,
        b"\npicture\tnone\nopen\tsite.test\tr1\n",
    ]
    .concat();
    let ((statuses, shown), Captured { text: logs, .. }) = captured(|| heard(&output));
    assert_eq!(statuses, [open("r1")]);
    assert_eq!(shown, None);
    assert!(logs.contains("too long") && logs.contains("malformed picture"));
    assert!(!logs.contains("xxx"), "a long line is not logged");
}

#[test]
fn a_picture_that_something_broke_into_is_not_shown() {
    let output = [picture(&[1; 6]).as_slice(), b"!\nopen\tsite.test\tr1\n"].concat();
    let (statuses, shown) = heard(&output);
    assert_eq!(statuses, [open("r1")]);
    assert_eq!(shown, None);
}

#[test]
fn a_picture_that_breaks_off_is_not_shown() {
    let whole = picture(&[1; 6]);
    let output = whole.get(..whole.len() - 1).expect("shorter");
    assert_eq!(heard(output), (Vec::new(), None));
}
