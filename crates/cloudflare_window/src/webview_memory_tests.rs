use super::*;

const ALLOWED_PUNCTUATION: &str = "#@$()+-_~. ";

fn is_valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_PROFILE_NAME
        && !name.ends_with(['.', ' '])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ALLOWED_PUNCTUATION.contains(c))
}

#[test]
fn the_default_arguments_have_one_feature_list_and_every_switch() {
    let arguments = browser_arguments("");
    assert_eq!(
        arguments.matches("--disable-features=").count(),
        1,
        "{arguments}"
    );
    for feature in DISABLED_FEATURES {
        assert!(
            arguments.contains(feature),
            "{feature} missing: {arguments}"
        );
    }
    assert!(
        arguments.contains("--disable-background-networking"),
        "{arguments}"
    );
}

#[test]
fn extra_features_join_the_one_list_and_nothing_is_repeated() {
    let arguments = browser_arguments(
        "--disable-gpu --disable-features=Translate,Extra1 --disable-gpu --disable-features=Extra2,",
    );
    assert_eq!(
        arguments.matches("--disable-features=").count(),
        1,
        "{arguments}"
    );
    assert_eq!(arguments.matches("Translate").count(), 1, "{arguments}");
    assert_eq!(arguments.matches("--disable-gpu").count(), 1, "{arguments}");
    assert!(arguments.ends_with(",Extra1,Extra2"), "{arguments}");
    assert!(!arguments.contains(",,"), "{arguments}");
}

#[test]
fn extra_switches_keep_their_order_after_the_defaults() {
    let arguments = browser_arguments("  --renderer-process-limit=2\t--disable-gpu ");
    assert!(
        arguments.starts_with(
            "--disable-background-networking --renderer-process-limit=2 --disable-gpu --disable-features="
        ),
        "{arguments}"
    );
}

#[test]
fn a_resolve_profile_name_is_one_webview2_accepts() {
    let long = "x".repeat(500);
    for id in [
        "963810c7-8526-4135-9207-bdd87832fd3f",
        "res1",
        "",
        "../../etc/passwd",
        "id with spaces.",
        "ünïcödé-🙂",
        long.as_str(),
    ] {
        let name = resolve_profile_name(id);
        assert!(is_valid_profile_name(&name), "{id:?} -> {name:?}");
    }
}

#[test]
fn different_ids_get_different_profiles_and_the_same_id_the_same() {
    // These clean up to the same readable part; the fingerprint still tells them apart.
    let names = [
        resolve_profile_name("a-b"),
        resolve_profile_name("ab"),
        resolve_profile_name("a.b"),
        resolve_profile_name(&format!("{}1", "x".repeat(40))),
        resolve_profile_name(&format!("{}2", "x".repeat(40))),
    ];
    for (i, first) in names.iter().enumerate() {
        for second in names.iter().skip(i + 1) {
            assert_ne!(first, second);
        }
    }
    assert_eq!(resolve_profile_name("res1"), resolve_profile_name("res1"));
    assert!(resolve_profile_name("res1").starts_with("resolve-res1-"));
}

#[test]
fn only_a_verification_page_at_work_keeps_the_usual_memory_level() {
    assert_eq!(memory_level(WindowUse::Working), MemoryLevel::Normal);
    assert_eq!(memory_level(WindowUse::Resolve), MemoryLevel::Low);
    assert_eq!(memory_level(WindowUse::Quiet), MemoryLevel::Low);
}
