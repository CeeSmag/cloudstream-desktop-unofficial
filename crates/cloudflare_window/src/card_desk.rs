//! Decides which site's check is on the card. Checks run out of sight until they need the viewer;
//! then one at a time is shown, and the next one follows by itself.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use cloudflare_bridge::CardPlacement;

use crate::outbox::Outbox;
use crate::site_window::{SiteWindow, Standing};

/// How often the card looks where the app's window is.
const FOLLOW_RESTING: Duration = Duration::from_millis(25);
/// The same while the viewer moves it, so that the card does not trail behind.
const FOLLOW_MOVING: Duration = Duration::from_millis(6);

/// One site's check, as far as the card is concerned.
#[derive(Debug, Clone, Copy)]
struct Candidate<'a> {
    key: &'a str,
    standing: Standing,
    opened: Instant,
}

/// What the viewer asked to see.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Wish {
    /// To see the check even though it does not need them.
    pub(crate) look: bool,
    /// The check may take the keyboard when it is shown.
    pub(crate) activate: bool,
}

/// The check that belongs on the card: the one the viewer asks to see, then the one already there
/// until its page is answered, then one they approved, then the oldest that needs them. A check that
/// needs nobody runs out of sight.
fn pick<'a>(
    candidates: &[Candidate<'a>],
    current: Option<&str>,
    preferred: Option<(&str, Wish)>,
) -> Option<&'a str> {
    let on_card = || {
        candidates
            .iter()
            .find(|check| Some(check.key) == current && check.standing.keeps_card)
    };
    let looks = preferred.is_some_and(|(_, wish)| wish.look);
    let asked_for = preferred.and_then(|(key, _)| {
        candidates.iter().find(|check| {
            let is_wanted = check.standing.needs_viewer || (looks && check.standing.has_page);
            check.key == key && is_wanted
        })
    });
    let waiting = || {
        candidates
            .iter()
            .filter(|check| check.standing.needs_viewer)
            .min_by_key(|check| (check.opened, check.key))
    };
    asked_for
        .filter(|_| looks)
        .or_else(on_card)
        .or(asked_for)
        .or_else(waiting)
        .map(|check| check.key)
}

/// The card and the check on it.
#[derive(Default)]
pub(crate) struct CardDesk {
    placement: Option<CardPlacement>,
    current: Option<String>,
    preferred: Option<(String, Wish)>,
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
        self.serve(sites, out);
    }

    /// The viewer asked for the check `key`: it goes on the card next.
    pub(crate) fn prefer(&mut self, key: &str, wish: Wish) {
        let before = self.preferred.take().filter(|(known, _)| known == key);
        let before = before.map(|(_, wish)| wish).unwrap_or_default();
        let wish = Wish {
            look: wish.look || before.look,
            activate: wish.activate || before.activate,
        };
        self.preferred = Some((key.to_owned(), wish));
    }

    /// How soon to look again where the app's window is; None while no card has to follow it.
    pub(crate) fn follow_delay(&self, sites: &HashMap<String, SiteWindow>) -> Option<Duration> {
        self.placement.filter(|card| card.is_attached())?;
        let site = sites.get(self.current.as_deref()?)?;
        Some(if site.stage.is_moving(Instant::now()) {
            FOLLOW_MOVING
        } else {
            FOLLOW_RESTING
        })
    }

    /// Puts the right check on the card and keeps it where the app's window is.
    pub(crate) fn serve(&mut self, sites: &mut HashMap<String, SiteWindow>, out: &Outbox) {
        let Some(placement) = self.placement else {
            return;
        };
        let next = placement.visible.then(|| self.choose(sites)).flatten();
        let previous = std::mem::replace(&mut self.current, next);
        if let Some(key) = previous.filter(|key| self.current.as_ref() != Some(key)) {
            if let Some(site) = sites.get_mut(&key) {
                site.take_off_card();
            }
        }
        for site in sites.values_mut() {
            site.stage.follow(&placement);
        }
        self.show_current(sites, out);
        for site in sites.values_mut() {
            site.rest_or_wake();
        }
    }

    fn choose(&self, sites: &HashMap<String, SiteWindow>) -> Option<String> {
        let now = Instant::now();
        let candidates: Vec<Candidate<'_>> = sites
            .iter()
            .filter_map(|(key, site)| {
                Some(Candidate {
                    key,
                    standing: site.standing(now)?,
                    opened: site.opened_at(),
                })
            })
            .collect();
        let preferred = self
            .preferred
            .as_ref()
            .map(|(key, wish)| (key.as_str(), *wish));
        pick(&candidates, self.current.as_deref(), preferred).map(str::to_owned)
    }

    fn show_current(&mut self, sites: &mut HashMap<String, SiteWindow>, out: &Outbox) {
        let Some(key) = self.current.as_deref() else {
            return;
        };
        let wish = self
            .preferred
            .take_if(|(asked_for, _)| asked_for == key)
            .map(|(_, wish)| wish)
            .unwrap_or_default();
        if let Some(site) = sites.get_mut(key) {
            if site.put_on_card(wish.activate) {
                out.status(&site.shown_status());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOADING: Standing = Standing {
        has_page: false,
        needs_viewer: false,
        keeps_card: false,
    };
    const ANSWERED: Standing = Standing {
        keeps_card: true,
        ..LOADING
    };
    const RUNNING: Standing = Standing {
        has_page: true,
        needs_viewer: false,
        keeps_card: true,
    };
    const WAITING: Standing = Standing {
        needs_viewer: true,
        ..RUNNING
    };
    const LOOK: Wish = Wish {
        look: true,
        activate: true,
    };

    fn check(key: &str, standing: Standing, age: u64) -> Candidate<'_> {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let start = *START.get_or_init(|| Instant::now() + Duration::from_secs(1_000));
        Candidate {
            key,
            standing,
            opened: start - Duration::from_secs(age),
        }
    }

    #[test]
    fn a_check_that_needs_nobody_is_not_shown() {
        let checks = [check("a", RUNNING, 9), check("b", LOADING, 5)];
        assert_eq!(pick(&checks, None, None), None);
        let approved = Some(("a", Wish::default()));
        assert_eq!(
            pick(&checks, None, approved),
            None,
            "not even when approved"
        );
        assert_eq!(pick(&checks, None, Some(("a", LOOK))), Some("a"));
        assert_eq!(pick(&checks, None, Some(("b", LOOK))), None, "no page yet");
    }

    #[test]
    fn the_oldest_that_needs_the_viewer_goes_first() {
        let checks = [
            check("new", WAITING, 1),
            check("running", RUNNING, 9),
            check("old", WAITING, 5),
        ];
        assert_eq!(pick(&checks, None, None), Some("old"));
        assert_eq!(pick(&[], None, None), None);
    }

    #[test]
    fn the_check_on_the_card_stays_until_its_page_is_answered() {
        let both = [check("a", WAITING, 1), check("b", WAITING, 5)];
        let approved = Some(("b", Wish::default()));
        assert_eq!(pick(&both, Some("a"), None), Some("a"));
        assert_eq!(pick(&both, Some("a"), approved), Some("a"));
        let ticked = [check("a", ANSWERED, 1), check("b", WAITING, 5)];
        assert_eq!(pick(&ticked, Some("a"), None), Some("a"));
        assert_eq!(pick(&ticked, None, None), Some("b"), "it was not there");
        let unanswered = [check("a", LOADING, 1), check("b", WAITING, 5)];
        assert_eq!(pick(&unanswered, Some("a"), None), Some("b"));
        let alone = [check("a", LOADING, 1), check("b", RUNNING, 5)];
        assert_eq!(pick(&alone, Some("a"), None), None);
        assert_eq!(pick(&both, Some("gone"), None), Some("b"));
    }

    #[test]
    fn the_viewer_can_ask_for_another_check_at_any_time() {
        for on_card in [WAITING, ANSWERED] {
            let both = [check("a", on_card, 5), check("b", WAITING, 1)];
            assert_eq!(pick(&both, Some("a"), Some(("b", LOOK))), Some("b"));
            let not_there_yet = [check("a", on_card, 5), check("b", LOADING, 1)];
            let asked = Some(("b", LOOK));
            assert_eq!(pick(&not_there_yet, Some("a"), asked), Some("a"));
        }
    }

    #[test]
    fn the_viewers_choice_goes_before_older_checks() {
        let checks = [check("old", WAITING, 5), check("asked", WAITING, 1)];
        let asked = Some(("asked", Wish::default()));
        assert_eq!(pick(&checks, None, asked), Some("asked"));
        let running = [check("old", WAITING, 5), check("asked", RUNNING, 1)];
        assert_eq!(pick(&running, None, asked), Some("old"));
    }

    #[test]
    fn a_wish_is_added_to_the_one_before() {
        let mut desk = CardDesk::default();
        desk.prefer(
            "a",
            Wish {
                look: true,
                activate: false,
            },
        );
        desk.prefer(
            "a",
            Wish {
                look: false,
                activate: true,
            },
        );
        assert!(desk
            .preferred
            .as_ref()
            .is_some_and(|(_, wish)| wish.look && wish.activate));
        desk.prefer("b", Wish::default());
        assert!(desk
            .preferred
            .is_some_and(|(key, wish)| key == "b" && !wish.look));
    }
}
