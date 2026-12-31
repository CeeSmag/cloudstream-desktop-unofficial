use super::*;

/// The shared folder as WebView2 leaves it, with a sign-in of each plugin.
fn shared(label: &str, plugins: &[&str]) -> PathBuf {
    let shared = std::env::temp_dir().join(format!("cs_own_folder_{label}_{}", process::id()));
    remove(&shared).expect("a fresh start");
    for plugin in plugins {
        let network = profile_in(&shared, plugin).join("Network");
        fs::create_dir_all(&network).expect("a profile");
        fs::write(network.join("Cookies"), plugin).expect("a sign-in");
    }
    let state = json!({"os_crypt": {"encrypted_key": "key"}, "profile": plugins});
    fs::write(shared.join(INSIDE).join(STATE), state.to_string()).expect("a key");
    shared
}

fn sign_in(folder: &Path, plugin: &str) -> Option<String> {
    fs::read_to_string(profile_in(folder, plugin).join("Network/Cookies")).ok()
}

#[test]
fn a_plugin_takes_its_own_sign_in_along_and_nothing_of_another_one() {
    let shared = shared("one", &["a", "b"]);
    let own = own_folder(&shared, "a");
    assert_eq!(
        (&own, sign_in(&own, "a")),
        (&shared.join("a"), Some("a".into()))
    );
    let key = fs::read_to_string(own.join(INSIDE).join(STATE)).expect("the key");
    assert_eq!(key, r#"{"os_crypt":{"encrypted_key":"key"}}"#);
    assert_eq!(
        (sign_in(&shared, "a"), sign_in(&shared, "b")),
        (None, Some("b".into()))
    );

    own_folder(&shared, "new");
    assert!(shared.join(INSIDE).exists(), "b is still there");
    assert_eq!(sign_in(&own_folder(&shared, "b"), "b"), Some("b".into()));
    assert!(!shared.join(INSIDE).exists(), "the last one left");
    assert_eq!(sign_in(&own_folder(&shared, "a"), "a"), Some("a".into()));
    fs::remove_dir_all(shared).expect("tidy up");
}

#[test]
fn what_cannot_be_taken_along_stays_and_is_tried_again() {
    let shared = shared("stays", &["a"]);
    fs::write(shared.join("a"), "in the way").expect("no folder can be made");
    let visit = settle(&shared, "a", Duration::ZERO);
    assert_eq!(visit, shared.join("a-meanwhile"));
    assert_eq!(sign_in(&shared, "a"), Some("a".into()));
    fs::remove_file(shared.join("a")).expect("out of the way");
    assert_eq!(sign_in(&own_folder(&shared, "a"), "a"), Some("a".into()));
    fs::remove_dir_all(shared).expect("tidy up");
}

/// Windows of the app that open settings at the same moment, two of them the same plugin's.
#[test]
fn visits_that_start_at_once_leave_every_plugin_its_sign_in() {
    for _ in 0..60 {
        let shared = shared("race", &["a", "b", "c"]);
        let start = std::sync::Barrier::new(6);
        thread::scope(|scope| {
            for plugin in ["a", "b", "c", "a", "b", "c"] {
                let (shared, start) = (&shared, &start);
                scope.spawn(move || {
                    start.wait();
                    let own = own_folder(shared, plugin);
                    assert_eq!(own, shared.join(plugin));
                    assert_eq!(sign_in(&own, plugin), Some(plugin.into()));
                    assert!(own.join(INSIDE).join(STATE).exists(), "the key came first");
                });
            }
        });
        assert!(!shared.join(INSIDE).exists());
        fs::remove_dir_all(shared).expect("tidy up");
    }
}
