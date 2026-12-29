//! Sends every subtitle download the right way: a file of the online subtitle site only through the
//! site's own guarded requests, everything else to its host as before. That way online files take the
//! same path as a provider's: cleaned, saved, counted and attached by the same code.

use std::sync::Arc;

use online_subtitles::{OnlineSubtitles, SiteError};
use subtitle_store::{FetchError, SubtitleFetcher};

/// Chooses who downloads an address.
pub(crate) struct SubtitleFileRouter {
    online: Arc<OnlineSubtitles>,
    provider: Arc<dyn SubtitleFetcher>,
}

impl SubtitleFileRouter {
    /// Files of the site behind `online` go there, all others to `provider`.
    pub(crate) fn new(online: Arc<OnlineSubtitles>, provider: Arc<dyn SubtitleFetcher>) -> Self {
        Self { online, provider }
    }
}

impl SubtitleFetcher for SubtitleFileRouter {
    fn fetch(&self, url: &str, headers: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
        if self.online.owns(url) {
            return self.online.download(url).map_err(fetch_error);
        }
        self.provider.fetch(url, headers)
    }

    fn may_name_addresses(&self, url: &str) -> bool {
        !self.online.owns(url) && self.provider.may_name_addresses(url)
    }
}

fn fetch_error(error: SiteError) -> FetchError {
    match error {
        SiteError::Status { status } => FetchError::Status { status },
        SiteError::Network { reason } => FetchError::Network { reason },
        SiteError::Unreadable { .. } => FetchError::TooLarge,
        SiteError::Wait { .. } | SiteError::Forbidden { .. } => FetchError::NotAsked {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use online_subtitles::{SiteFetcher, SiteReply, Tsdb};

    use super::*;

    #[derive(Default)]
    struct Host(Mutex<Vec<String>>);

    impl SubtitleFetcher for Host {
        fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
            self.0.lock().expect("asked").push(url.to_owned());
            Ok(b"from the host".to_vec())
        }
    }

    impl SiteFetcher for Host {
        fn get(&self, address: &str, _max_bytes: u64) -> Result<SiteReply, SiteError> {
            self.0.lock().expect("asked").push(address.to_owned());
            Ok(SiteReply {
                status: 200,
                body: b"from the site".to_vec(),
                ..SiteReply::default()
            })
        }
    }

    const ONLINE: &str = "https://api.thesubtitledb.org/get/abcdefghijklmnop";

    fn router() -> (SubtitleFileRouter, Arc<Host>, Arc<Host>) {
        let (site, host) = (Arc::new(Host::default()), Arc::new(Host::default()));
        let tsdb = Tsdb::new(Arc::clone(&site) as Arc<dyn SiteFetcher>);
        let online = Arc::new(OnlineSubtitles::new(Arc::new(tsdb)));
        let provider = Arc::clone(&host) as Arc<dyn SubtitleFetcher>;
        (SubtitleFileRouter::new(online, provider), site, host)
    }

    #[test]
    fn fetch_goes_to_the_site_only_for_its_own_files() {
        let (router, site, host) = router();
        assert_eq!(router.fetch(ONLINE, &[]), Ok(b"from the site".to_vec()));
        let other = "https://subs.test/ar.vtt";
        assert_eq!(router.fetch(other, &[]), Ok(b"from the host".to_vec()));
        assert_eq!(*site.0.lock().expect("site"), [ONLINE]);
        assert_eq!(*host.0.lock().expect("host"), [other]);
    }

    #[test]
    fn fetch_an_odd_address_on_the_site_is_never_asked_by_anyone() {
        let (router, site, host) = router();
        let odd = "https://api.thesubtitledb.org/v1/by-search?q=x";
        let refused = router.fetch(odd, &[("Cookie".into(), "a=b".into())]);
        assert!(
            matches!(refused, Err(FetchError::NotAsked { .. })),
            "{refused:?}"
        );
        assert!(site.0.lock().expect("site").is_empty() && host.0.lock().expect("host").is_empty());
    }

    #[test]
    fn may_name_addresses_only_a_providers_playlist_leads_on() {
        let (router, _, _) = router();
        assert!(!router.may_name_addresses(ONLINE));
        assert!(router.may_name_addresses("https://subs.test/ar.m3u8"));
    }

    #[test]
    fn fetch_error_a_site_to_be_left_alone_is_not_tried_again() {
        let wait = SiteError::Wait {
            wait: std::time::Duration::from_secs(60),
        };
        assert!(!fetch_error(wait).is_transient());
        assert!(fetch_error(SiteError::Status { status: 503 }).is_transient());
    }
}
