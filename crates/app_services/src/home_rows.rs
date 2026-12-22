//! A provider's Home rows, several at once.
//!
//! The official app asks for every row side by side unless the provider wants them one after the
//! other (`sequentialMainPage`); here at most [`ROW_WORKERS`] run together, so a provider with
//! twenty rows does not send its site twenty requests in one burst.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use core_model::{HomePage, ProviderInfo};

use crate::{CatalogService, ServiceError};

/// Home rows asked for at the same time.
const ROW_WORKERS: usize = 4;

/// Longest pause between two rows a provider can ask for; its plugin decides the value.
const MAX_ROW_DELAY: Duration = Duration::from_secs(10);

/// What one Home row answered; `None` when the provider has nothing for it.
pub type HomeRowAnswer = Result<Option<HomePage>, ServiceError>;

impl CatalogService {
    /// Asks for the first page of every Home row of `provider`. `on_row` gets each answer with the
    /// row's index as soon as it is there, from several threads and in any order. After `stop` is
    /// set no further row is asked for (the ones under way still answer).
    pub fn home_rows(
        &self,
        provider: &ProviderInfo,
        stop: &AtomicBool,
        on_row: &(dyn Fn(usize, HomeRowAnswer) + Sync),
    ) {
        let next = AtomicUsize::new(0);
        let ask_rows = || {
            while !stop.load(Ordering::SeqCst) {
                let index = next.fetch_add(1, Ordering::SeqCst);
                let Some(entry) = provider.main_page.get(index) else {
                    break;
                };
                if index > 0 && provider.sequential_main_page {
                    std::thread::sleep(row_delay(provider));
                }
                on_row(index, self.home_for_provider(provider, 1, entry));
            }
        };
        std::thread::scope(|scope| {
            // This thread asks too, so rows are read even where no other thread can start.
            for _ in 1..workers_for(provider) {
                scope.spawn(ask_rows);
            }
            ask_rows();
        });
    }
}

fn workers_for(provider: &ProviderInfo) -> usize {
    if provider.sequential_main_page {
        1
    } else {
        ROW_WORKERS.min(provider.main_page.len())
    }
}

/// The pause the provider wants before every row but the first.
fn row_delay(provider: &ProviderInfo) -> Duration {
    let millis = u64::try_from(provider.sequential_main_page_delay).unwrap_or(0);
    Duration::from_millis(millis).min(MAX_ROW_DELAY)
}

#[cfg(test)]
#[path = "home_rows_tests.rs"]
mod tests;
