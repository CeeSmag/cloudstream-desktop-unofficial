//! Whose cookies the plugin is told. The browser keeps a cookie the moment an answer brings it,
//! which is before anybody can say that the answer came from the viewer's own network.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use core_model::PageCookie;

/// Cookies the plugin made that are remembered; browsers keep fewer than this for a site.
const MOST_MADE: usize = 500;

/// What is known of a site in this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// A page of it was asked for, and no answer has been judged.
    Awaited,
    /// The plugin showed a page of its own under this address; the site was not asked.
    Own,
    Elsewhere,
    /// It leads to the viewer's own network, or did once.
    Home,
}

/// The sites that windows of the plugin went to.
#[derive(Default)]
pub(super) struct Sites {
    known: RefCell<HashMap<String, Standing>>,
    /// Cookies the plugin made itself.
    made: RefCell<VecDeque<PageCookie>>,
    /// Cookies the plugin was told last.
    told: RefCell<Vec<PageCookie>>,
}

impl Sites {
    /// A page of this site is on its way.
    pub(super) fn is_asked(&self, site: &str) {
        let mut known = self.known.borrow_mut();
        let standing = known.entry(site.to_owned()).or_insert(Standing::Awaited);
        if *standing == Standing::Own {
            *standing = Standing::Awaited;
        }
    }

    pub(super) fn is_plugins_own(&self, site: &str) {
        self.settle(site, Standing::Own);
    }

    pub(super) fn is_elsewhere(&self, site: &str) {
        self.settle(site, Standing::Elsewhere);
    }

    fn settle(&self, site: &str, now: Standing) {
        if let Some(standing) = self.known.borrow_mut().get_mut(site) {
            if *standing == Standing::Awaited {
                *standing = now;
            }
        }
    }

    pub(super) fn is_at_home(&self, site: &str) {
        self.known
            .borrow_mut()
            .insert(site.to_owned(), Standing::Home);
    }

    /// The plugin made this cookie, so it is nothing new to it.
    pub(super) fn made(&self, cookie: &PageCookie) {
        let mut made = self.made.borrow_mut();
        made.retain(|other| !is_same(other, cookie));
        if made.len() >= MOST_MADE {
            made.pop_front();
        }
        made.push_back(cookie.clone());
    }

    /// The plugin deleted this cookie, or with `None` all of them.
    pub(super) fn deleted(&self, cookie: Option<&PageCookie>) {
        let mut made = self.made.borrow_mut();
        made.retain(|other| cookie.is_some_and(|cookie| !is_same(other, cookie)));
    }

    /// Splits the browser's cookies into those the plugin may know and those of sites at home, which
    /// are to be deleted. What is new from a site whose answer has not been judged is left out: only
    /// that answer can have brought it.
    pub(super) fn sort(&self, all: Vec<PageCookie>) -> Sorted {
        let (home, others): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|cookie| self.is_home(cookie));
        let may_know: Vec<_> = others
            .into_iter()
            .filter_map(|cookie| self.may_know(cookie))
            .collect();
        self.told.borrow_mut().clone_from(&may_know);
        Sorted { may_know, home }
    }

    fn is_home(&self, cookie: &PageCookie) -> bool {
        let site = cookie.domain.trim_start_matches('.');
        self.known.borrow().get(site) == Some(&Standing::Home)
    }

    /// One for a whole domain starts with a dot. Any site of the domain may have brought it, so a
    /// site that is only asked for does not hold it up, but one at home does.
    fn may_be_from_home(&self, domain: &str) -> bool {
        let known = self.known.borrow();
        if !domain.starts_with('.') {
            return known.get(domain) == Some(&Standing::Awaited);
        }
        let mut sites = known.iter();
        sites.any(|(site, standing)| *standing == Standing::Home && site.ends_with(domain))
    }

    /// The cookie as the plugin may know it: before the site has answered, the one it knows already.
    fn may_know(&self, cookie: PageCookie) -> Option<PageCookie> {
        if !self.may_be_from_home(&cookie.domain) {
            return Some(cookie);
        }
        let (made, told) = (self.made.borrow(), self.told.borrow());
        let is_known = made.iter().chain(told.iter()).any(|one| *one == cookie);
        if is_known {
            return Some(cookie);
        }
        let mut before = told.iter().chain(made.iter());
        before.find(|one| is_same(one, &cookie)).cloned()
    }
}

pub(super) struct Sorted {
    pub(super) may_know: Vec<PageCookie>,
    pub(super) home: Vec<PageCookie>,
}

fn is_same(one: &PageCookie, other: &PageCookie) -> bool {
    (&one.name, &one.domain, &one.path) == (&other.name, &other.domain, &other.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(site: &str, name: &str, value: &str) -> PageCookie {
        PageCookie {
            name: name.into(),
            value: value.into(),
            domain: site.into(),
            path: "/".into(),
            secure: false,
            http_only: true,
            expires: None,
        }
    }

    /// The values the plugin is told of these cookies.
    fn told(sites: &Sites, all: &[PageCookie]) -> Vec<String> {
        let sorted = sites.sort(all.to_vec());
        sorted.may_know.into_iter().map(|one| one.value).collect()
    }

    #[test]
    fn a_new_cookie_waits_until_its_site_is_known_to_be_on_the_internet() {
        let sites = Sites::default();
        let kept = cookie("site.test", "kept", "1");
        assert_eq!(told(&sites, std::slice::from_ref(&kept)), ["1"]);
        sites.is_asked("site.test");
        let new = cookie("site.test", "session", "2");
        let other = cookie("other.test", "x", "3");
        let all = [kept, new, other];
        assert_eq!(told(&sites, &all), ["1", "3"], "only the answer brought it");
        sites.is_elsewhere("site.test");
        assert_eq!(told(&sites, &all), ["1", "2", "3"]);
        sites.is_asked("site.test");
        let newer = cookie("site.test", "session", "4");
        assert_eq!(
            told(&sites, &[newer]),
            ["4"],
            "the next page changes nothing"
        );
    }

    #[test]
    fn a_cookie_from_home_is_never_told_and_deleted() {
        let sites = Sites::default();
        sites.is_asked("home.test");
        let cookies = [
            cookie("home.test", "session", "s3cret"),
            cookie(".home.test", "wide", "s3cret"),
        ];
        assert_eq!(told(&sites, &cookies[..1]), [""; 0]);
        sites.is_at_home("home.test");
        let sorted = sites.sort(cookies.to_vec());
        assert_eq!((sorted.may_know.len(), sorted.home.len()), (0, 2));
        sites.is_elsewhere("home.test");
        assert_eq!(told(&sites, &cookies), [""; 0], "a name that changes sides");
    }

    #[test]
    fn a_new_value_does_not_hide_the_one_the_plugin_knows() {
        let sites = Sites::default();
        let made = cookie("site.test", "lang", "ar");
        sites.is_asked("site.test");
        sites.made(&made);
        assert_eq!(told(&sites, &[]), [""; 0]);
        assert_eq!(told(&sites, &[made]), ["ar"], "its own, told or not");
        let changed = cookie("site.test", "lang", "s3cret");
        let changed = [changed];
        assert_eq!(told(&sites, &changed), ["ar"]);
        sites.deleted(None);
        assert_eq!(told(&sites, &changed), ["ar"], "it was told");
        assert_eq!(told(&sites, &[]), [""; 0]);
        assert_eq!(told(&sites, &changed), [""; 0]);
    }

    #[test]
    fn the_cookies_of_the_plugins_own_page_are_told() {
        let sites = Sites::default();
        sites.is_asked("site.test");
        sites.is_plugins_own("site.test");
        let own = cookie("site.test", "own", "1");
        assert_eq!(told(&sites, std::slice::from_ref(&own)), ["1"]);
        sites.is_asked("site.test");
        let brought = cookie("site.test", "session", "s3cret");
        assert_eq!(
            told(&sites, &[own, brought]),
            ["1"],
            "now the site is asked"
        );
    }

    #[test]
    fn a_wide_cookie_may_be_from_another_site_of_its_domain() {
        let sites = Sites::default();
        sites.is_asked("site.test");
        let sso = cookie(".site.test", "sso", "1");
        assert_eq!(told(&sites, std::slice::from_ref(&sso)), ["1"]);
        // A device at home that has a name in the domain may do so as well.
        sites.is_at_home("nas.site.test");
        let device = cookie(".site.test", "device", "s3cret");
        let elsewhere = cookie(".othersite.test", "x", "2");
        assert_eq!(told(&sites, &[sso, device, elsewhere]), ["1", "2"]);
    }

    #[test]
    fn the_plugin_cannot_fill_the_memory() {
        let sites = Sites::default();
        for number in 0..MOST_MADE * 2 {
            sites.made(&cookie("site.test", &number.to_string(), "1"));
        }
        assert_eq!(sites.made.borrow().len(), MOST_MADE);
    }
}
