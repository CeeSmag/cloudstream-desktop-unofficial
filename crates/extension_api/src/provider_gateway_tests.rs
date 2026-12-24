use std::path::Path;
use std::time::Duration;

use core_model::{
    HomePage, LinkSearchCursor, LoadDetails, MainPageEntry, PlayableLink, PlayableLinks,
    PluginSettingChange, ProviderInfo, SearchPage, SettingsUiInput, SettingsUiOpenSpec,
    SettingsUiUpdate,
};

use crate::{
    GatewayError, InterceptedBodyId, InterceptedRequest, ProviderGateway, VerifierJobId,
    VideoInterceptorId,
};

struct MinimalGateway;

impl ProviderGateway for MinimalGateway {
    fn load_extension(
        &self,
        _path: &Path,
        _trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        Ok(Vec::new())
    }

    fn search(
        &self,
        _provider: &str,
        _query: &str,
        _page: u32,
    ) -> Result<SearchPage, GatewayError> {
        Ok(SearchPage {
            items: Vec::new(),
            has_next: false,
        })
    }

    fn main_page(
        &self,
        _provider: &str,
        _page: u32,
        _entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        Ok(None)
    }

    fn load(&self, _provider: &str, _url: &str) -> Result<Option<LoadDetails>, GatewayError> {
        Ok(None)
    }

    fn load_links(&self, _provider: &str, _data: &str) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks {
            success: false,
            links: Vec::new(),
            subtitles: Vec::new(),
        })
    }

    fn extract(&self, _url: &str, _referer: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks {
            success: false,
            links: Vec::new(),
            subtitles: Vec::new(),
        })
    }
}

fn sample_link() -> PlayableLink {
    PlayableLink {
        source: "Example".into(),
        name: "1080p".into(),
        url: "https://example.test/video.mp4".into(),
        referer: String::new(),
        quality: 1080,
        headers: Default::default(),
        link_type: "VIDEO".into(),
        kid: None,
        key: None,
        audio_tracks: Vec::new(),
        extractor_data: None,
    }
}

fn assert_unavailable<T: std::fmt::Debug>(result: Result<T, GatewayError>) {
    assert!(
        matches!(result, Err(GatewayError::Unavailable(_))),
        "expected Unavailable, got {result:?}"
    );
}

#[test]
fn default_settings_and_ui_methods_return_expected_fallbacks() {
    let gw = MinimalGateway;
    let path = Path::new("example.cs3");

    assert_eq!(gw.unload_extension(path), Ok(()));
    assert_unavailable(gw.plugin_settings(path));
    let change = PluginSettingChange {
        file: "Example_".into(),
        key: "host".into(),
        value: Some("https://example.test".into()),
    };
    assert_unavailable(gw.save_plugin_settings(path, &[change]));

    let spec = SettingsUiOpenSpec {
        width: 800,
        height: 600,
        scale: 1.0,
        shows_pages: false,
    };
    assert_unavailable(gw.open_settings_ui(path, spec));
    assert_unavailable(gw.input_settings_ui("sess-1", &SettingsUiInput::Back));
    assert_unavailable(gw.poll_settings_ui("sess-1"));
    assert_eq!(
        gw.close_settings_ui("sess-1"),
        Ok(SettingsUiUpdate::default())
    );
}

#[test]
fn default_link_search_and_lifecycle_methods_return_expected_fallbacks() {
    let gw = MinimalGateway;

    assert_unavailable(gw.start_link_search("SampleCine", "ep-1"));
    assert_unavailable(gw.poll_link_search(
        "search-1",
        LinkSearchCursor {
            links: 0,
            subtitles: 0,
        },
        Duration::from_millis(50),
    ));
    assert_eq!(gw.cancel_link_search("search-1"), Ok(()));
    assert_eq!(gw.take_added_repositories(), Ok(Vec::new()));
    assert_eq!(gw.set_debug_logging(true), Ok(()));
    gw.extend_call_deadline(Duration::from_secs(10));
    gw.set_resident_worker_limit(Some(4));
    gw.shutdown();
}

#[test]
fn default_video_interceptor_and_verifier_methods_return_expected_fallbacks() {
    let gw = MinimalGateway;
    let link = sample_link();
    let interceptor_id = VideoInterceptorId("vi-1".into());
    let body_id = InterceptedBodyId("body-1".into());
    let job_id = VerifierJobId("job-1".into());

    assert_eq!(interceptor_id.as_str(), "vi-1");
    assert_eq!(body_id.as_str(), "body-1");
    assert_eq!(job_id.as_str(), "job-1");

    assert_unavailable(gw.open_video_interceptor(&link));
    let req = InterceptedRequest {
        url: "https://example.test/seg.ts".into(),
        headers: vec![("Accept".into(), "*/*".into())],
        range: Some("bytes=0-1023".into()),
    };
    assert_unavailable(gw.intercepted_fetch(&interceptor_id, &req));
    assert_unavailable(gw.read_intercepted_body(&body_id, 4096));
    assert_eq!(gw.close_intercepted_body(&body_id), Ok(()));
    assert_eq!(gw.close_video_interceptor(&interceptor_id), Ok(()));
    assert_unavailable(gw.start_verifier_job(&link));
    assert_eq!(gw.cancel_verifier_job(&job_id), Ok(()));
}

#[test]
fn gateway_error_display_covers_remaining_variants() {
    assert_eq!(
        GatewayError::Unavailable("missing".into()).to_string(),
        "extension runtime is not available: missing"
    );
    assert_eq!(
        GatewayError::Transport("broken pipe".into()).to_string(),
        "extension runtime transport failed: broken pipe"
    );
    assert_eq!(
        GatewayError::Decode {
            method: "load".into(),
            reason: "bad json".into(),
        }
        .to_string(),
        "cannot decode reply of 'load': bad json"
    );
}
