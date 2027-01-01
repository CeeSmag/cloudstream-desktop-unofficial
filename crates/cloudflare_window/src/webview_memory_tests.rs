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

/// How many times `switch` is one of the words of `arguments`.
fn times(arguments: &str, switch: &str) -> usize {
    arguments
        .split_whitespace()
        .filter(|word| *word == switch)
        .count()
}

#[test]
fn the_default_arguments_have_one_feature_list_and_every_switch() {
    let arguments = browser_arguments("", Gpu::Off);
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
    for switch in SWITCHES.iter().chain(GPU_OFF_SWITCHES) {
        assert_eq!(times(&arguments, switch), 1, "{switch}: {arguments}");
    }
}

#[test]
fn the_gpu_switches_are_left_out_only_when_the_gpu_is_on() {
    let on = browser_arguments("", Gpu::On);
    for switch in GPU_OFF_SWITCHES {
        assert_eq!(times(&on, switch), 0, "{switch} still there: {on}");
    }
    assert_eq!(times(&on, "--disable-background-networking"), 1, "{on}");
}

#[test]
fn only_the_word_on_gives_the_gpu_back() {
    for value in ["on", "ON", " On\n"] {
        assert_eq!(Gpu::from_setting(Some(value)), Gpu::On, "{value:?}");
    }
    for value in [
        None,
        Some(""),
        Some("off"),
        Some("1"),
        Some("true"),
        Some("only"),
    ] {
        assert_eq!(Gpu::from_setting(value), Gpu::Off, "{value:?}");
    }
}

#[test]
fn extra_features_join_the_one_list_and_nothing_is_repeated() {
    let arguments = browser_arguments(
        "--disable-gpu --disable-features=Translate,Extra1 --disable-gpu --disable-features=Extra2,",
        Gpu::Off,
    );
    assert_eq!(
        arguments.matches("--disable-features=").count(),
        1,
        "{arguments}"
    );
    assert_eq!(arguments.matches("Translate").count(), 1, "{arguments}");
    assert_eq!(times(&arguments, "--disable-gpu"), 1, "{arguments}");
    assert!(arguments.ends_with(",Extra1,Extra2"), "{arguments}");
    assert!(!arguments.contains(",,"), "{arguments}");
}

#[test]
fn extra_switches_keep_their_order_after_the_defaults() {
    let arguments = browser_arguments("  --renderer-process-limit=2\t--no-pings ", Gpu::Off);
    assert!(
        arguments.starts_with(
            "--disable-background-networking --disable-gpu --disable-gpu-compositing \
             --renderer-process-limit=2 --no-pings --disable-features="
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

#[test]
fn gpu_from_env_values_prefers_primary_and_falls_back_to_legacy_variable() {
    assert_eq!(Gpu::from_env_values(Some("on"), None), Gpu::On);
    assert_eq!(Gpu::from_env_values(Some("ON"), Some("off")), Gpu::On);
    assert_eq!(Gpu::from_env_values(Some("off"), Some("on")), Gpu::Off);
    assert_eq!(Gpu::from_env_values(None, Some("on")), Gpu::On);
    assert_eq!(Gpu::from_env_values(Some("  "), Some("on")), Gpu::On);
    assert_eq!(Gpu::from_env_values(None, None), Gpu::Off);
    assert_eq!(Gpu::from_env_values(Some("true"), Some("1")), Gpu::Off);
}

#[test]
fn webkit_cache_mode_disables_resource_caches_for_the_helper() {
    assert_eq!(webkit_cache_mode(), WebKitCacheMode::DocumentViewer);
}

#[test]
fn webkit_gpu_policy_and_env_follow_the_gpu_setting() {
    assert_eq!(webkit_gpu_policy(Gpu::Off), WebKitGpuPolicy::Never);
    assert_eq!(webkit_gpu_policy(Gpu::On), WebKitGpuPolicy::Always);
    assert!(!webkit_gpu_env(Gpu::Off).is_empty());
    assert!(webkit_gpu_env(Gpu::Off)
        .iter()
        .any(|(name, value)| *name == "WEBKIT_DISABLE_DMABUF_RENDERER" && *value == "1"));
    assert!(webkit_gpu_env(Gpu::Off)
        .iter()
        .any(|(name, value)| *name == "GDK_GL" && *value == "disable"));
    assert!(webkit_gpu_env(Gpu::On).is_empty());
}

#[test]
fn webkit_page_settings_trim_unused_features_and_mute_non_interactive_views() {
    assert_eq!(
        webkit_page_settings(WindowUse::Working, Gpu::Off),
        WebKitPageSettings {
            page_cache: false,
            dns_prefetching: false,
            smooth_scrolling: false,
            back_forward_gestures: false,
            html5_database: false,
            offline_app_cache: false,
            auto_load_images: true,
            webgl: true,
            webaudio: true,
            muted: false,
            media_stream: false,
            webrtc: true,
            gpu_policy: WebKitGpuPolicy::Never,
        }
    );
    let expected_hidden = WebKitPageSettings {
        page_cache: false,
        dns_prefetching: false,
        smooth_scrolling: false,
        back_forward_gestures: false,
        html5_database: false,
        offline_app_cache: false,
        auto_load_images: false,
        webgl: false,
        webaudio: false,
        muted: true,
        media_stream: false,
        webrtc: false,
        gpu_policy: WebKitGpuPolicy::Always,
    };
    assert_eq!(
        webkit_page_settings(WindowUse::Resolve, Gpu::On),
        expected_hidden
    );
    // The window of a passed check, which may be asked for the next one.
    let expected_quiet = WebKitPageSettings {
        webrtc: true,
        ..expected_hidden
    };
    assert_eq!(
        webkit_page_settings(WindowUse::Quiet, Gpu::On),
        expected_quiet
    );
}

#[test]
fn concurrent_resolves_are_capped_by_window_budget() {
    assert_eq!(max_concurrent_resolves(0), 1);
    assert_eq!(max_concurrent_resolves(1), 1);
    assert_eq!(max_concurrent_resolves(2), 1);
    assert_eq!(max_concurrent_resolves(3), MAX_CONCURRENT_RESOLVES);
    assert_eq!(max_concurrent_resolves(4), MAX_CONCURRENT_RESOLVES);
    assert_eq!(max_concurrent_resolves(8), MAX_CONCURRENT_RESOLVES);
}
