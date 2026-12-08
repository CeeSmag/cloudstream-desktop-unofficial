use extension_repo::QuarantineReason;

use super::*;

fn recovered(notice: RecoveryNotice) -> RecoveredChange {
    RecoveredChange {
        file_name: "ExamplePlugin.cs3".into(),
        plugin: "ExamplePlugin".into(),
        notice,
    }
}

#[test]
fn leftovers_name_the_installed_file() {
    assert_eq!(
        leftover_of("ExamplePlugin.cs3.old").as_deref(),
        Some("ExamplePlugin.cs3")
    );
    assert_eq!(
        leftover_of("ExamplePlugin.cs3.part").as_deref(),
        Some("ExamplePlugin.cs3")
    );
    assert_eq!(leftover_of("ExamplePlugin.cs3"), None);
    assert_eq!(leftover_of(".journal"), None);
}

#[test]
fn only_changes_worth_telling_become_notices() {
    assert_eq!(notice_for(RecoveryOutcome::Consistent), None);
    assert_eq!(notice_for(RecoveryOutcome::NotInstalled), None);
    assert_eq!(
        notice_for(RecoveryOutcome::RolledForward {
            kind: ChangeKind::Update,
            version: 8
        }),
        Some(RecoveryNotice::Finished {
            change: "update",
            version: 8
        })
    );
    assert_eq!(
        notice_for(RecoveryOutcome::Quarantined(QuarantineReason::MissingFile)),
        Some(RecoveryNotice::NeedsReinstall {
            reason: "its file is missing".into()
        })
    );
}

#[test]
fn notices_read_as_sentences() {
    let cases = [
        (
            RecoveryNotice::Finished {
                change: "update",
                version: 8,
            },
            "Finished the interrupted update of ExamplePlugin (v8)",
        ),
        (
            RecoveryNotice::Undone {
                change: Some("revert"),
                version: Some(8),
            },
            "Restored ExamplePlugin v8 after an interrupted revert",
        ),
        (
            RecoveryNotice::Undone {
                change: None,
                version: Some(7),
            },
            "Restored ExamplePlugin v7 after an interrupted update",
        ),
        (
            RecoveryNotice::Undone {
                change: Some("install"),
                version: None,
            },
            "Removed the unfinished install of ExamplePlugin",
        ),
        (
            RecoveryNotice::NeedsReinstall {
                reason: "its file is missing".into(),
            },
            "ExamplePlugin needs reinstalling: its file is missing",
        ),
        (
            RecoveryNotice::Failed {
                reason: "disk full".into(),
            },
            "ExamplePlugin was not loaded: an interrupted change could not be finished (disk full)",
        ),
    ];
    for (notice, message) in cases {
        assert_eq!(recovered(notice).message(), message);
    }
}
