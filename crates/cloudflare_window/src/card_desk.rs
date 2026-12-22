//! Decides which site's check is on the card. One check at a time is shown to the viewer; the
//! others wait their turn, and the next one follows by itself.

use std::collections::HashMap;
use std::time::Instant;

use cloudflare_bridge::CardPlacement;

use crate::outbox::Outbox;
use crate::site_window::SiteWindow;

/// One site's check, as far as the card is concerned.
#[derive(Debug, Clone, Copy)]
struct Candidate<'a> {
    key: &'a str,
    /// The check has no answer yet.
    pending: bool,
    /// Its challenge page is loaded, so there is something to show.
    ready: bool,
    opened: Instant,
}

/// The check that belongs on the card: the one already there until it has its answer, then the one
/// the viewer asked for, then the oldest.
fn pick<'a>(
    candidates: &[Candidate<'a>],
    current: Option<&str>,
    preferred: Option<&str>,
) -> Option<&'a str> {
    let find = |key: Option<&str>, wanted: fn(&Candidate<'_>) -> bool| {
        candidates
            .iter()
            .find(|check| Some(check.key) == key && wanted(check))
    };
    let on_card = find(current, |check| check.pending);
    let waiting = || {
        candidates
            .iter()
            .filter(|check| check.pending && check.ready)
            .min_by_key(|check| (check.opened, check.key))
    };
    on_card
        .or_else(|| find(preferred, |check| check.pending && check.ready))
        .or_else(waiting)
        .map(|check| check.key)
}

/// The card and the check on it.
#[derive(Default)]
pub(crate) struct CardDesk {
    placement: Option<CardPlacement>,
    current: Option<String>,
    preferred: Option<String>,
    /// The viewer asked for the preferred check, so it may take the keyboard when it is shown.
    activate: bool,
}

impl CardDesk {
    /// Where checks are shown; None until the app has said so.
    pub(crate) fn placement(&self) -> Option<CardPlacement> {
        self.placement
    }

    /// The app moved, resized, opened or closed the card.
    pub(crate) fn place(
        &mut self,
        placement: CardPlacement,
        sites: &mut HashMap<String, SiteWindow>,
        out: &Outbox,
    ) {
        self.placement = Some(placement);
        if !placement.visible {
            if let Some(site) = self.current.take().and_then(|key| sites.get_mut(&key)) {
                site.take_off_card();
            }
        }
        self.serve(sites, out);
    }

    /// The viewer asked for the check `key`: it goes on the card next.
    pub(crate) fn prefer(&mut self, key: &str, activate: bool) {
        self.preferred = Some(key.to_owned());
        self.activate |= activate;
    }

    /// True while a card is on screen that has to follow the app's window.
    pub(crate) fn follows_app(&self) -> bool {
        self.current.is_some() && self.placement.is_some_and(|card| card.is_attached())
    }

    /// Puts the right check on the card and keeps it where the app's window is.
    pub(crate) fn serve(&mut self, sites: &mut HashMap<String, SiteWindow>, out: &Outbox) {
        let Some(placement) = self.placement.filter(|card| card.visible) else {
            return;
        };
        let candidates: Vec<Candidate<'_>> = sites
            .iter()
            .map(|(key, site)| Candidate {
                key,
                pending: site.is_pending(),
                ready: site.has_challenge(),
                opened: site.opened_at(),
            })
            .collect();
        let next = pick(
            &candidates,
            self.current.as_deref(),
            self.preferred.as_deref(),
        )
        .map(str::to_owned);
        self.current = next;
        let Some(key) = self.current.as_deref() else {
            return;
        };
        let asked_for = self.preferred.as_deref() == Some(key);
        if let Some(site) = sites.get_mut(key) {
            site.follow(&placement);
            if site.put_on_card(asked_for && self.activate) {
                out.status(&site.shown_status());
            }
        }
        if asked_for {
            self.preferred = None;
            self.activate = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn check(key: &str, pending: bool, ready: bool, age: u64) -> Candidate<'_> {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let start = *START.get_or_init(|| Instant::now() + Duration::from_secs(1_000));
        Candidate {
            key,
            pending,
            ready,
            opened: start - Duration::from_secs(age),
        }
    }

    #[test]
    fn the_oldest_loaded_check_goes_first() {
        let checks = [
            check("new", true, true, 1),
            check("loading", true, false, 9),
            check("old", true, true, 5),
            check("passed", false, true, 20),
        ];
        assert_eq!(pick(&checks, None, None), Some("old"));
        assert_eq!(pick(&[], None, None), None);
    }

    #[test]
    fn the_check_on_the_card_stays_until_it_has_its_answer() {
        let reloading = [check("a", true, false, 1), check("b", true, true, 5)];
        assert_eq!(pick(&reloading, Some("a"), Some("b")), Some("a"));
        let answered = [check("a", false, false, 1), check("b", true, true, 5)];
        assert_eq!(pick(&answered, Some("a"), None), Some("b"));
        assert_eq!(pick(&answered, Some("gone"), None), Some("b"));
    }

    #[test]
    fn the_viewers_choice_goes_before_older_checks() {
        let checks = [check("old", true, true, 5), check("asked", true, true, 1)];
        assert_eq!(pick(&checks, None, Some("asked")), Some("asked"));
        let loading = [check("old", true, true, 5), check("asked", true, false, 1)];
        assert_eq!(pick(&loading, None, Some("asked")), Some("old"));
    }
}
