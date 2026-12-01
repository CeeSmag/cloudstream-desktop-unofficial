//! The installed hook writes a panic to the log (its own test binary: the hook is process-wide).
#![allow(clippy::expect_used, clippy::panic)] // test code: the panic is the point

use app_shell::install_panic_hook;

#[test]
fn a_panic_is_written_to_the_log_with_its_message_and_place() {
    install_panic_hook();
    let (outcome, logged) =
        log_capture::captured(|| std::panic::catch_unwind(|| panic!("RefCell already borrowed")));
    assert!(outcome.is_err(), "the panic still unwinds as before");
    assert!(
        logged.text.contains("RefCell already borrowed"),
        "{}",
        logged.text
    );
    assert!(
        logged.text.contains("panic_hook.rs:"),
        "the place is logged: {}",
        logged.text
    );
    assert!(logged.text.contains("the app hit a bug"), "{}", logged.text);
    assert_eq!(logged.count(tracing::Level::ERROR), 1, "{}", logged.text);
}
