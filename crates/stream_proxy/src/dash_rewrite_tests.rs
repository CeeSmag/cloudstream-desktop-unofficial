use super::*;

struct FakeRegistrar {
    statics: Vec<(String, EntryKind)>,
    templates: Vec<DashTemplate>,
}

impl FakeRegistrar {
    fn new() -> Self {
        Self {
            statics: Vec::new(),
            templates: Vec::new(),
        }
    }
}

impl DashRegistrar for FakeRegistrar {
    fn register_static(&mut self, url: &str, kind: EntryKind) -> Option<String> {
        let id = self.statics.len();
        self.statics.push((url.to_owned(), kind));
        Some(format!(
            "http://127.0.0.1:9000/s/tok/{id}.{}",
            kind.extension(url)
        ))
    }

    fn register_template(&mut self, template: DashTemplate) -> Option<String> {
        let id = self.templates.len();
        let url = template.proxy_url(9000, "tok", id);
        self.templates.push(template);
        Some(url)
    }
}

#[test]
fn rewrites_nested_base_urls_and_segment_template_placeholders() {
    let mpd = r#"<?xml version="1.0" encoding="UTF-8"?>
<MPD type="static">
  <BaseURL>https://cdn.example/root/</BaseURL>
  <Period id="p1">
    <BaseURL>p1/</BaseURL>
    <AdaptationSet mimeType="video/mp4">
      <BaseURL>video/</BaseURL>
      <SegmentTemplate initialization="$RepresentationID$/init.mp4" media="$RepresentationID$/seg-$Number%04d$.m4s?tok=secret"/>
      <Representation id="1080p" bandwidth="4000000"/>
    </AdaptationSet>
  </Period>
</MPD>"#;
    let mut reg = FakeRegistrar::new();
    let out =
        rewrite_mpd(mpd, "https://origin.example/dash/live.mpd", &mut reg).expect("rewritten");

    assert!(
        !out.contains("cdn.example"),
        "no upstream host leaks: {out}"
    );
    assert!(
        !out.contains("tok=secret"),
        "no upstream query leaks: {out}"
    );
    assert!(
        out.contains(r#"initialization="http://127.0.0.1:9000/s/tok/t/0/$RepresentationID$.mp4""#)
    );
    assert!(out.contains(
        r#"media="http://127.0.0.1:9000/s/tok/t/1/$RepresentationID$/$Number%04d$.m4s""#
    ));
    assert_eq!(reg.templates.len(), 2);
    assert_eq!(
        reg.templates[0].expand(&["1080p".to_owned()]).as_deref(),
        Some("https://cdn.example/root/p1/video/1080p/init.mp4")
    );
    assert_eq!(
        reg.templates[1]
            .expand(&["1080p".to_owned(), "0003".to_owned()])
            .as_deref(),
        Some("https://cdn.example/root/p1/video/1080p/seg-0003.m4s?tok=secret")
    );
}

const SEGMENT_LIST_MPD: &str = r#"<MPD type="static">
  <BaseURL>media/</BaseURL>
  <Period>
    <AdaptationSet>
      <ContentProtection schemeIdUri="urn:uuid:e2719d58-a985-b3c9-781a-b030af78d30e">
        <cenc:laurl>https://drm.example/license</cenc:laurl>
      </ContentProtection>
      <Representation id="list">
        <SegmentList>
          <Initialization sourceURL="init.mp4"/>
          <SegmentURL media="seg1.m4s"/>
          <SegmentURL media="https://other.example/seg2.m4s"/>
        </SegmentList>
      </Representation>
      <Representation id="single">
        <BaseURL>full.mp4</BaseURL>
        <SegmentBase indexRange="0-512"/>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;

#[test]
fn rewrites_segment_list_init_leaf_base_url_and_content_protection_laurl() {
    let mut reg = FakeRegistrar::new();
    let out = rewrite_mpd(
        SEGMENT_LIST_MPD,
        "https://cdn.example/v/manifest.mpd",
        &mut reg,
    )
    .expect("rewritten");
    assert!(!out.contains("drm.example") && !out.contains("other.example"));
    let urls: Vec<(&str, EntryKind)> = reg.statics.iter().map(|(u, k)| (u.as_str(), *k)).collect();
    assert_eq!(
        urls,
        vec![
            ("https://drm.example/license", EntryKind::Key),
            ("https://cdn.example/v/media/init.mp4", EntryKind::Init),
            ("https://cdn.example/v/media/seg1.m4s", EntryKind::Segment),
            ("https://other.example/seg2.m4s", EntryKind::Segment),
            ("https://cdn.example/v/media/full.mp4", EntryKind::Segment),
        ]
    );
    assert!(out.contains("<cenc:laurl>http://127.0.0.1:9000/s/tok/0.key</cenc:laurl>"));
    assert!(out.contains("<BaseURL>http://127.0.0.1:9000/s/tok/4.mp4</BaseURL>"));
}

#[test]
fn rejects_hostile_schemes_and_non_mpd_documents() {
    let mut reg = FakeRegistrar::new();
    let file_scheme = r#"<MPD><Period><AdaptationSet><Representation id="1">
        <BaseURL>file:///etc/passwd</BaseURL></Representation></AdaptationSet></Period></MPD>"#;
    assert!(matches!(
        rewrite_mpd(file_scheme, "https://cdn.example/m.mpd", &mut reg),
        Err(RewriteError::UnsupportedAddress(_))
    ));
    let js_scheme = r#"<MPD><Period><AdaptationSet><Representation id="1">
        <SegmentList><SegmentURL media="javascript:alert(1)"/></SegmentList>
    </Representation></AdaptationSet></Period></MPD>"#;
    assert!(matches!(
        rewrite_mpd(js_scheme, "https://cdn.example/m.mpd", &mut reg),
        Err(RewriteError::UnsupportedAddress(_))
    ));
    assert!(matches!(
        rewrite_mpd(
            "<html>not a manifest</html>",
            "https://cdn.example/m.mpd",
            &mut reg
        ),
        Err(RewriteError::NotAPlaylist)
    ));
}
