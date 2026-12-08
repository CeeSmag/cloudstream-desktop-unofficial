use super::*;
use RecoveryStep::{
    ArchiveBackup, ForgetArchive, RemoveBackup, RemoveJournal, RemoveStaged, RemoveTarget,
    RestoreBackup,
};

const OLD: u8 = 7;
const NEW: u8 = 8;
const OTHER: u8 = 9;

fn digest(byte: u8) -> FileDigest {
    FileDigest::from_bytes([byte; 32])
}

fn file(version: i64, byte: u8) -> RecordedFile {
    RecordedFile::new(
        &InstalledExtension {
            file_name: "ExamplePlugin.cs3".into(),
            internal_name: "ExamplePlugin".into(),
            version,
            ..InstalledExtension::default()
        },
        digest(byte),
    )
}

fn journal(kind: ChangeKind) -> JournalRead {
    let previous = (kind != ChangeKind::Install).then(|| file(7, OLD));
    JournalRead::Found(Box::new(ChangeJournal::new(kind, previous, file(8, NEW))))
}

fn record(byte: Option<u8>) -> InstalledExtension {
    InstalledExtension {
        file_sha256: byte.map(digest),
        ..file(7, OLD).record
    }
}

struct Case {
    journal: JournalRead,
    recorded: Option<InstalledExtension>,
    target: Option<u8>,
    backup: Option<u8>,
    has_staged: bool,
}

impl Case {
    fn with(journal: JournalRead, recorded: Option<u8>) -> Self {
        Self {
            journal,
            recorded: recorded.map(|byte| record(Some(byte))),
            target: None,
            backup: None,
            has_staged: false,
        }
    }

    fn files(mut self, target: Option<u8>, backup: Option<u8>, has_staged: bool) -> Self {
        self.target = target;
        self.backup = backup;
        self.has_staged = has_staged;
        self
    }

    fn plan(&self) -> RecoveryPlan {
        plan_recovery(&RecoveryFacts {
            journal: &self.journal,
            recorded: self.recorded.as_ref(),
            target: self.target.map(digest),
            backup: self.backup.map(digest),
            has_staged: self.has_staged,
        })
    }
}

fn rolled_back(kind: ChangeKind) -> RecoveryOutcome {
    RecoveryOutcome::RolledBack {
        kind: Some(kind),
        version: Some(7),
    }
}

fn rolled_forward(kind: ChangeKind) -> RecoveryOutcome {
    RecoveryOutcome::RolledForward { kind, version: 8 }
}

#[test]
fn plan_recovery_committed_update_archives_the_old_version_and_finishes() {
    let plan = Case::with(journal(ChangeKind::Update), Some(NEW))
        .files(Some(NEW), Some(OLD), true)
        .plan();
    assert_eq!(
        plan.steps,
        vec![
            ArchiveBackup(Box::new(file(7, OLD))),
            RemoveStaged,
            RemoveJournal
        ]
    );
    assert_eq!(plan.outcome, rolled_forward(ChangeKind::Update));
}

#[test]
fn plan_recovery_committed_update_already_archived_only_removes_the_journal() {
    let plan = Case::with(journal(ChangeKind::Update), Some(NEW))
        .files(Some(NEW), None, false)
        .plan();
    assert_eq!(plan.steps, vec![RemoveJournal]);
    assert_eq!(plan.outcome, rolled_forward(ChangeKind::Update));
}

#[test]
fn plan_recovery_committed_revert_discards_the_backup_and_the_used_archive() {
    let plan = Case::with(journal(ChangeKind::Revert), Some(NEW))
        .files(Some(NEW), Some(OLD), false)
        .plan();
    assert_eq!(plan.steps, vec![RemoveBackup, ForgetArchive, RemoveJournal]);
    assert_eq!(plan.outcome, rolled_forward(ChangeKind::Revert));
}

#[test]
fn plan_recovery_committed_change_with_unknown_backup_bytes_deletes_them() {
    let plan = Case::with(journal(ChangeKind::Reinstall), Some(NEW))
        .files(Some(NEW), Some(OTHER), false)
        .plan();
    assert_eq!(plan.steps, vec![RemoveBackup, RemoveJournal]);
}

#[test]
fn plan_recovery_committed_change_whose_file_is_wrong_is_quarantined() {
    let missing = Case::with(journal(ChangeKind::Update), Some(NEW))
        .files(None, Some(OLD), false)
        .plan();
    assert_eq!(
        missing.outcome,
        RecoveryOutcome::Quarantined(QuarantineReason::MissingFile)
    );
    let wrong = Case::with(journal(ChangeKind::Update), Some(NEW))
        .files(Some(OTHER), Some(OLD), false)
        .plan();
    assert!(wrong.steps.is_empty());
    assert_eq!(
        wrong.outcome,
        RecoveryOutcome::Quarantined(QuarantineReason::DigestMismatch {
            recorded: digest(NEW),
            found: digest(OTHER)
        })
    );
}

#[test]
fn plan_recovery_uncommitted_change_after_the_swap_restores_the_backup() {
    for kind in [
        ChangeKind::Update,
        ChangeKind::Revert,
        ChangeKind::Reinstall,
    ] {
        for target in [Some(NEW), None] {
            let plan = Case::with(journal(kind), Some(OLD))
                .files(target, Some(OLD), true)
                .plan();
            assert_eq!(
                plan.steps,
                vec![RestoreBackup, RemoveStaged, RemoveJournal],
                "{kind:?} {target:?}"
            );
            assert_eq!(plan.outcome, rolled_back(kind));
        }
    }
}

#[test]
fn plan_recovery_uncommitted_change_before_the_swap_only_cleans_up() {
    let plan = Case::with(journal(ChangeKind::Update), Some(OLD))
        .files(Some(OLD), None, true)
        .plan();
    assert_eq!(plan.steps, vec![RemoveStaged, RemoveJournal]);
    assert_eq!(plan.outcome, rolled_back(ChangeKind::Update));
}

#[test]
fn plan_recovery_uncommitted_change_that_lost_the_old_version_is_quarantined() {
    let plan = Case::with(journal(ChangeKind::Update), Some(OLD))
        .files(Some(NEW), Some(OTHER), false)
        .plan();
    assert!(plan.steps.is_empty());
    assert_eq!(
        plan.outcome,
        RecoveryOutcome::Quarantined(QuarantineReason::PreviousVersionLost)
    );
}

#[test]
fn plan_recovery_uncommitted_install_removes_its_file() {
    let plan = Case::with(journal(ChangeKind::Install), None)
        .files(Some(NEW), None, true)
        .plan();
    assert_eq!(plan.steps, vec![RemoveTarget, RemoveStaged, RemoveJournal]);
    assert_eq!(
        plan.outcome,
        RecoveryOutcome::RolledBack {
            kind: Some(ChangeKind::Install),
            version: None
        }
    );
    let foreign = Case::with(journal(ChangeKind::Install), None)
        .files(Some(OTHER), None, false)
        .plan();
    assert_eq!(
        foreign.steps,
        vec![RemoveJournal],
        "never deletes other bytes"
    );
}

#[test]
fn plan_recovery_committed_install_finishes() {
    let plan = Case::with(journal(ChangeKind::Install), Some(NEW))
        .files(Some(NEW), None, true)
        .plan();
    assert_eq!(plan.steps, vec![RemoveStaged, RemoveJournal]);
    assert_eq!(plan.outcome, rolled_forward(ChangeKind::Install));
}

#[test]
fn plan_recovery_journal_whose_record_matches_neither_version_is_quarantined() {
    for recorded in [Some(OTHER), None] {
        let plan = Case::with(journal(ChangeKind::Update), recorded)
            .files(Some(NEW), Some(OLD), false)
            .plan();
        assert_eq!(
            plan.outcome,
            RecoveryOutcome::Quarantined(QuarantineReason::RecordMatchesNeitherVersion),
            "{recorded:?}"
        );
    }
}

#[test]
fn plan_recovery_without_journal_matching_file_is_consistent_and_leftovers_go() {
    let plan = Case::with(JournalRead::Missing, Some(OLD))
        .files(Some(OLD), Some(OTHER), true)
        .plan();
    assert_eq!(plan.steps, vec![RemoveBackup, RemoveStaged]);
    assert_eq!(plan.outcome, RecoveryOutcome::Consistent);
    assert_eq!(plan.record_digest, None);
}

#[test]
fn plan_recovery_without_journal_restores_the_recorded_bytes_from_the_backup() {
    let plan = Case::with(JournalRead::Missing, Some(OLD))
        .files(Some(NEW), Some(OLD), false)
        .plan();
    assert_eq!(plan.steps, vec![RestoreBackup]);
    assert_eq!(
        plan.outcome,
        RecoveryOutcome::RolledBack {
            kind: None,
            version: Some(7)
        }
    );
}

#[test]
fn plan_recovery_without_journal_quarantines_a_missing_or_foreign_file() {
    let missing = Case::with(JournalRead::Missing, Some(OLD)).plan();
    assert_eq!(
        missing.outcome,
        RecoveryOutcome::Quarantined(QuarantineReason::MissingFile)
    );
    let foreign = Case::with(JournalRead::Missing, Some(OLD))
        .files(Some(OTHER), None, true)
        .plan();
    assert!(foreign.steps.is_empty(), "nothing is touched");
    assert_eq!(
        foreign.outcome,
        RecoveryOutcome::Quarantined(QuarantineReason::DigestMismatch {
            recorded: digest(OLD),
            found: digest(OTHER)
        })
    );
}

#[test]
fn plan_recovery_row_without_digest_records_the_installed_file_once() {
    let mut case = Case::with(JournalRead::Missing, None).files(Some(OLD), None, false);
    case.recorded = Some(record(None));
    let plan = case.plan();
    assert!(plan.steps.is_empty());
    assert_eq!(plan.outcome, RecoveryOutcome::Consistent);
    assert_eq!(plan.record_digest, Some(digest(OLD)));
}

#[test]
fn plan_recovery_row_without_digest_and_an_old_backup_restores_it_as_before() {
    let mut case = Case::with(JournalRead::Missing, None).files(Some(NEW), Some(OLD), true);
    case.recorded = Some(record(None));
    let plan = case.plan();
    assert_eq!(plan.steps, vec![RestoreBackup, RemoveStaged]);
    assert_eq!(plan.record_digest, Some(digest(OLD)));
    let mut missing = Case::with(JournalRead::Missing, None);
    missing.recorded = Some(record(None));
    assert_eq!(
        missing.plan().outcome,
        RecoveryOutcome::Quarantined(QuarantineReason::MissingFile)
    );
}

#[test]
fn plan_recovery_without_record_or_journal_only_removes_leftovers() {
    let plan = Case::with(JournalRead::Missing, None)
        .files(Some(OTHER), Some(OLD), true)
        .plan();
    assert_eq!(plan.steps, vec![RemoveBackup, RemoveStaged]);
    assert_eq!(plan.outcome, RecoveryOutcome::NotInstalled);
}

#[test]
fn plan_recovery_unreadable_journal_is_dropped_only_when_the_files_agree() {
    let unreadable = JournalRead::Unreadable("damaged".into());
    let agreeing = Case::with(unreadable.clone(), Some(OLD))
        .files(Some(OLD), None, false)
        .plan();
    assert_eq!(agreeing.steps, vec![RemoveJournal]);
    let disagreeing = Case::with(unreadable, Some(OLD))
        .files(Some(OTHER), None, false)
        .plan();
    assert!(disagreeing.steps.is_empty(), "kept for diagnosis");
}

#[test]
fn quarantine_reasons_read_as_sentences() {
    let reasons = [
        QuarantineReason::MissingFile,
        QuarantineReason::DigestMismatch {
            recorded: digest(OLD),
            found: digest(NEW),
        },
        QuarantineReason::PreviousVersionLost,
        QuarantineReason::RecordMatchesNeitherVersion,
    ];
    for reason in reasons {
        assert!(!reason.to_string().is_empty());
    }
}
