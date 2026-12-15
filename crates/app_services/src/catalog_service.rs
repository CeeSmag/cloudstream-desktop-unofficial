use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use core_model::{HomePage, LoadDetails, MainPageEntry, ProviderInfo, SearchPage};
use extension_api::{GatewayError, ProviderGateway};

use crate::ServiceError;

/// Providers one search asks at the same time. Each plugin is a JVM of its own (~230 MiB to
/// start), so this matches the default resident limit rather than starting every plugin at once.
const SEARCH_WORKERS: usize = 4;

/// The outcome of searching one provider; a failing provider never hides the others.
#[derive(Debug)]
pub struct ProviderSearchOutcome {
    /// Provider that was searched.
    pub provider: String,
    /// Its results, or why it failed.
    pub result: Result<SearchPage, GatewayError>,
}

/// Browsing: search, home pages and title details.
#[derive(Clone)]
pub struct CatalogService {
    gateway: Arc<dyn ProviderGateway>,
}

impl CatalogService {
    /// Creates the service over the extension runtime.
    pub fn new(gateway: Arc<dyn ProviderGateway>) -> Self {
        Self { gateway }
    }

    /// Searches every given provider (page 1) and reports each outcome separately, in the
    /// providers' order. Up to [`SEARCH_WORKERS`] providers are asked at once: one at a time, a
    /// search waited for every plugin in turn, and each slow or Cloudflare-checked site held up
    /// all the others.
    #[tracing::instrument(level = "debug", skip_all, fields(query = ?query))]
    pub fn search(&self, providers: &[ProviderInfo], query: &str) -> Vec<ProviderSearchOutcome> {
        let next = AtomicUsize::new(0);
        let found: Mutex<Vec<(usize, ProviderSearchOutcome)>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..SEARCH_WORKERS.min(providers.len()) {
                scope.spawn(|| loop {
                    let position = next.fetch_add(1, Ordering::SeqCst);
                    let Some(provider) = providers.get(position) else {
                        break;
                    };
                    let outcome = self.search_one(provider, query);
                    found
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((position, outcome));
                });
            }
        });
        let mut found = found.into_inner().unwrap_or_else(PoisonError::into_inner);
        found.sort_by_key(|(position, _)| *position);
        found.into_iter().map(|(_, outcome)| outcome).collect()
    }

    fn search_one(&self, provider: &ProviderInfo, query: &str) -> ProviderSearchOutcome {
        let result = self.gateway.search(&provider.name, query, 1);
        if let Err(error) = &result {
            tracing::warn!(provider = %provider.name, %error, "search failed");
        }
        ProviderSearchOutcome {
            provider: provider.name.clone(),
            result,
        }
    }

    /// Loads the first page of one home page category of a provider.
    #[tracing::instrument(level = "debug", skip_all, fields(provider = ?provider), err)]
    pub fn home(
        &self,
        provider: &str,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, ServiceError> {
        self.home_page(provider, 1, entry)
    }

    /// Loads `page` (1-based) of one home page category of a provider.
    #[tracing::instrument(level = "debug", skip_all, fields(provider = ?provider, page), err)]
    pub fn home_page(
        &self,
        provider: &str,
        page: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, ServiceError> {
        Ok(self.gateway.main_page(provider, page, entry)?)
    }

    /// Loads `page` (1-based) of one home page category when `provider` declares a Home page
    /// (`has_main_page == true`), returning `Ok(None)` without calling the gateway otherwise.
    #[tracing::instrument(
        level = "debug",
        skip_all,
        fields(provider = ?provider.name, page, has_main_page = provider.has_main_page),
        err
    )]
    pub fn home_for_provider(
        &self,
        provider: &ProviderInfo,
        page: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, ServiceError> {
        if !provider.has_main_page {
            tracing::debug!(
                provider = %provider.name,
                "provider has no main page; skipping Home fetch"
            );
            return Ok(None);
        }
        self.home_page(&provider.name, page, entry)
    }

    /// Loads the details of a title.
    #[tracing::instrument(level = "debug", skip_all, fields(provider = ?provider, url = ?url), err)]
    pub fn details(&self, provider: &str, url: &str) -> Result<LoadDetails, ServiceError> {
        self.gateway
            .load(provider, url)?
            .ok_or_else(|| ServiceError::NotFound(format!("{provider} returned nothing for {url}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeGateway;

    fn provider(name: &str) -> ProviderInfo {
        ProviderInfo {
            name: name.to_owned(),
            ..ProviderInfo::default()
        }
    }

    #[test]
    fn one_failing_provider_does_not_hide_the_others() {
        let gateway = FakeGateway::with_search("Good", &["Apollo 11"]);
        let service = CatalogService::new(Arc::new(gateway));
        let outcomes = service.search(&[provider("Broken"), provider("Good")], "apollo");
        assert!(outcomes[0].result.is_err());
        assert_eq!(
            outcomes[1].result.as_ref().expect("good works").items[0].name,
            "Apollo 11"
        );
    }

    #[test]
    fn search_asks_several_providers_at_once_and_keeps_their_order() {
        let gateway = Arc::new(FakeGateway::with_search("P3", &["Dune"]));
        *gateway.search_delay.lock().expect("lock") = Some(std::time::Duration::from_millis(150));
        let service = CatalogService::new(gateway.clone());
        let names = ["P0", "P1", "P2", "P3", "P4", "P5"];
        let providers: Vec<ProviderInfo> = names.iter().map(|name| provider(name)).collect();

        let started = std::time::Instant::now();
        let outcomes = service.search(&providers, "dune");
        let elapsed = started.elapsed();

        let order: Vec<&str> = outcomes.iter().map(|o| o.provider.as_str()).collect();
        assert_eq!(order, names, "results keep the providers' order");
        assert_eq!(
            outcomes[3].result.as_ref().expect("P3 answers").items[0].name,
            "Dune"
        );
        let most = gateway.most_searches_at_once.load(Ordering::SeqCst);
        assert!(
            (2..=SEARCH_WORKERS).contains(&most),
            "searches overlap, never past the cap: {most}"
        );
        // One at a time, six 150 ms searches take 900 ms; four at once take two rounds.
        assert!(
            elapsed < std::time::Duration::from_millis(700),
            "searches ran one after another: {elapsed:?}"
        );
    }

    #[test]
    fn search_with_no_providers_finds_nothing() {
        let service = CatalogService::new(Arc::new(FakeGateway::default()));
        assert!(service.search(&[], "dune").is_empty());
    }

    #[test]
    fn details_reports_not_found_when_provider_returns_nothing() {
        let gateway = FakeGateway::default();
        *gateway.load_reply.lock().expect("lock") = Some(Ok(None));
        let service = CatalogService::new(Arc::new(gateway));
        assert!(matches!(
            service.details("P", "u"),
            Err(ServiceError::NotFound(_))
        ));
    }

    #[test]
    fn details_returns_what_the_provider_loaded() {
        let gateway = FakeGateway::default();
        let details = LoadDetails {
            name: "Apollo".into(),
            ..LoadDetails::default()
        };
        *gateway.load_reply.lock().expect("lock") = Some(Ok(Some(details)));
        let service = CatalogService::new(Arc::new(gateway));
        assert_eq!(service.details("P", "u").expect("loads").name, "Apollo");
    }

    #[test]
    fn home_page_forwards_requested_page_number_to_gateway() {
        let gateway = Arc::new(FakeGateway::default());
        *gateway.main_page_reply.lock().expect("lock") = Some(Ok(Some(HomePage {
            items: Vec::new(),
            has_next: true,
        })));
        let service = CatalogService::new(gateway.clone());
        let entry = MainPageEntry {
            name: "Popular Movies".into(),
            data: "popular".into(),
            horizontal_images: false,
        };
        let page = service
            .home_page("StreamFlix", 3, &entry)
            .expect("loads")
            .expect("has page");
        assert!(page.has_next);
        assert_eq!(
            *gateway.main_page_calls.lock().expect("lock"),
            vec![("StreamFlix".to_owned(), 3, "Popular Movies".to_owned())]
        );
    }

    #[test]
    fn home_for_provider_skips_gateway_when_has_main_page_is_false() {
        let gateway = Arc::new(FakeGateway::default());
        let service = CatalogService::new(gateway.clone());
        let search_only = ProviderInfo {
            name: "ExampleSearchOnly".into(),
            has_main_page: false,
            ..ProviderInfo::default()
        };
        let page = service
            .home_for_provider(&search_only, 1, &MainPageEntry::default())
            .expect("returns ok");
        assert!(page.is_none());
        assert!(gateway.main_page_calls.lock().expect("lock").is_empty());
    }

    #[test]
    fn home_for_provider_calls_gateway_when_has_main_page_is_true() {
        let gateway = Arc::new(FakeGateway::default());
        *gateway.main_page_reply.lock().expect("lock") = Some(Ok(Some(HomePage {
            items: Vec::new(),
            has_next: false,
        })));
        let service = CatalogService::new(gateway.clone());
        let with_home = ProviderInfo {
            name: "SampleCine".into(),
            has_main_page: true,
            ..ProviderInfo::default()
        };
        let entry = MainPageEntry {
            name: "Trending".into(),
            data: "trending".into(),
            horizontal_images: false,
        };
        let page = service
            .home_for_provider(&with_home, 1, &entry)
            .expect("loads");
        assert!(page.is_some());
        assert_eq!(
            *gateway.main_page_calls.lock().expect("lock"),
            vec![("SampleCine".to_owned(), 1, "Trending".to_owned())]
        );
    }
}
