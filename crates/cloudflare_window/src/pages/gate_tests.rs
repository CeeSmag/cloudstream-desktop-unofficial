use std::collections::VecDeque;

use super::*;

fn called(method: &str) -> PageEvent {
    PageEvent::Called {
        page: 1,
        object: "Android".to_owned(),
        method: method.to_owned(),
        arguments: "[]".to_owned(),
    }
}

fn title(title: &str) -> PageEvent {
    PageEvent::Title {
        page: 1,
        title: title.to_owned(),
    }
}

/// A gate behind which page 1 is on its way.
fn waiting() -> Gate {
    let gate = Gate::open();
    gate.begin(1, Trust::Unknown);
    gate
}

#[test]
fn what_a_page_says_while_it_is_checked_is_kept_in_order() {
    let gate = waiting();
    for said in [called("one"), title("Sign in"), called("two")] {
        assert_eq!(gate.hear(said), None);
    }
    assert_eq!(
        gate.let_in(),
        [called("one"), title("Sign in"), called("two")]
    );
    assert_eq!(gate.let_in(), []);
    assert_eq!(gate.hear(called("three")), Some(called("three")));
}

#[test]
fn a_page_from_the_own_network_never_reaches_the_plugin() {
    let gate = waiting();
    assert_eq!(gate.hear(called("early")), None);
    gate.bar();
    gate.shows(1);
    assert_eq!(gate.hear(called("late")), None);
    assert!(gate.is_shut_out());
    assert!(!gate.may_lead_on(), "nor the address it leads to");
    assert_eq!(gate.ended(1, false), Ok(vec![]));
    gate.begin(2, Trust::Unknown);
    assert_eq!(gate.hear(title("it is still in the view")), None);
    assert_eq!(gate.let_in(), [], "the next page answers for its own");
    assert_eq!(gate.hear(title("until the next one shows")), None);
    gate.shows(2);
    assert!(gate.hear(title("the next one")).is_some());
}

#[test]
fn a_page_from_home_is_not_heard_while_the_next_one_comes() {
    let gate = waiting();
    gate.bar();
    // It still came into the view, and the browser says so only after it has begun with the next.
    gate.begin(2, Trust::Unknown);
    assert_eq!(gate.hear(title("home")), None);
    assert!(!gate.may_lead_on());
    assert_eq!(gate.let_in(), []);
}

#[test]
fn a_page_cannot_fill_the_memory() {
    let gate = waiting();
    for _ in 0..MOST_HELD * 2 {
        assert_eq!(gate.hear(called("again")), None);
        assert_eq!(gate.hear(title("again")), None);
    }
    let kept = gate.let_in();
    assert!(kept.len() <= MOST_HELD + 1, "{}", kept.len());
    assert!(kept.contains(&title("again")));
}

#[test]
fn the_gate_closes_when_a_page_is_asked_for() {
    let gate = Gate::open();
    let ask = gate.ask();
    assert_eq!(gate.trust(), Trust::Unknown);
    gate.let_in();
    let late = "a late word about the page before says nothing of this one";
    assert_eq!(gate.trust(), Trust::Unknown, "{late}");
    gate.begin(1, Trust::Unknown);
    assert_eq!(gate.led_nowhere(ask), None);
    assert_eq!(gate.trust(), Trust::Unknown, "the page has begun meanwhile");
    gate.let_in();
    assert_eq!(gate.trust(), Trust::Open);
}

#[test]
fn an_ask_that_leads_nowhere_changes_nothing() {
    let gate = Gate::open();
    let ask = gate.ask();
    assert_eq!(gate.hear(called("meanwhile")), None);
    assert_eq!(gate.led_nowhere(ask), Some(vec![called("meanwhile")]));
    assert_eq!(gate.trust(), Trust::Open);
    let (old, new) = (gate.ask(), gate.ask());
    assert_eq!(gate.led_nowhere(old), None);
    assert_eq!(gate.trust(), Trust::Unknown, "there is a newer one");
    gate.bar();
    assert_eq!(gate.led_nowhere(new), Some(vec![]));
    assert_eq!(gate.trust(), Trust::Barred);
}

#[test]
fn a_page_on_its_way_is_not_forgotten_over_an_ask_that_leads_nowhere() {
    let gate = waiting();
    let ask = gate.ask();
    assert_eq!(gate.led_nowhere(ask), Some(vec![]));
    assert_eq!(gate.trust(), Trust::Unknown, "page 1 still has no answer");
    let ask = gate.ask();
    gate.bar();
    gate.shows(1);
    assert_eq!(gate.led_nowhere(ask), Some(vec![]));
    assert_eq!(gate.trust(), Trust::Barred);
}

#[test]
fn a_download_or_a_replaced_page_leaves_the_page_in_the_view() {
    let gate = waiting();
    assert_eq!(gate.hear(called("meanwhile")), None);
    assert_eq!(gate.ended(1, false), Ok(vec![called("meanwhile")]));
    assert_eq!(gate.trust(), Trust::Open);
    gate.begin(2, Trust::Unknown);
    gate.begin(3, Trust::Unknown);
    assert_eq!(gate.ended(2, false), Ok(vec![]));
    assert_eq!(gate.trust(), Trust::Unknown, "page 3 is still on its way");
}

#[test]
fn a_page_nothing_was_said_about_stays_shut_out() {
    let gate = waiting();
    gate.shows(1);
    assert!(!gate.may_lead_on(), "nobody knows yet whose page this is");
    assert_eq!(gate.hear(title("who am I")), None);
    assert_eq!(gate.ended(1, false), Err(Untold));
    assert_eq!(gate.trust(), Trust::Barred);
    // Neither is it heard when another page comes before it is done.
    let gate = waiting();
    gate.shows(1);
    assert_eq!(gate.hear(title("who am I")), None);
    gate.begin(2, Trust::Unknown);
    assert_eq!(gate.let_in(), []);
}

#[test]
fn the_browsers_own_note_is_for_the_plugin() {
    let gate = waiting();
    gate.shows(1);
    assert_eq!(gate.hear(title("site.test")), None);
    assert_eq!(gate.ended(1, true), Ok(vec![title("site.test")]));
    assert_eq!(gate.trust(), Trust::Open);
}

#[test]
fn an_answer_counts_only_if_no_page_was_shut_out_since() {
    let gate = Gate::open();
    let (first, second) = (gate.send_script(), gate.send_script());
    assert!(!gate.is_quiet());
    assert!(gate.script_is_back(first));
    gate.begin(1, Trust::Unknown);
    assert!(!gate.is_quiet(), "one is still out");
    gate.bar();
    gate.begin(2, Trust::Unknown);
    gate.let_in();
    assert!(!gate.script_is_back(second));
    assert!(!gate.is_quiet(), "the gate is open");
    gate.ask();
    assert!(gate.is_quiet());
}

/// Whose page it is, in the play below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Public,
    /// From home, and the browser says so before it is there.
    Home,
    /// From home, kept from an earlier visit: the browser says so only when it is let come.
    KeptHome,
    /// From the internet, and kept as well.
    Kept,
    /// The browser's own note, or the empty page.
    Note,
}

impl Page {
    fn is_home(self) -> bool {
        matches!(self, Self::Home | Self::KeptHome)
    }

    fn title(self) -> PageEvent {
        title(if self.is_home() { "home" } else { "fine" })
    }
}

#[derive(Debug, Clone, Copy)]
enum Wish {
    Load(Page),
    Script,
}

/// What the app tells the browser, in order.
enum Order {
    Go(Page),
    Note(u64),
    Run(ScriptOut),
    LetCome(u64),
    AskAgain(u64),
    Refuse(u64),
}

/// What the browser tells the app, in order.
enum News {
    Starts(u64, Page),
    Waits(u64, Page),
    From(Page),
    Shows(u64),
    Says(PageEvent),
    Done(u64, bool),
    Noted(u64),
    Ran(ScriptOut, Page),
}

/// How many first steps are played in every possible order, and how many rounds end a play.
const STEPS: u32 = 9;
const DRAIN: u32 = 40;

/// The app with its gate, and a browser that keeps scripts for the page that comes.
struct Play {
    gate: Gate,
    wishes: VecDeque<Wish>,
    scripts: u32,
    answers: usize,
    dropped: usize,
    told: Vec<PageEvent>,
    orders: VecDeque<Order>,
    news: VecDeque<News>,
    view: Page,
    leads_to: Option<Page>,
    coming: Option<(u64, Page)>,
    is_held_up: bool,
    pages: u64,
    held: Vec<ScriptOut>,
}

impl Play {
    fn new(wishes: &[Wish], leads_to: Option<Page>) -> Self {
        Self {
            gate: Gate::open(),
            wishes: wishes.iter().copied().collect(),
            scripts: 0,
            answers: 0,
            dropped: 0,
            told: Vec::new(),
            orders: VecDeque::new(),
            news: VecDeque::new(),
            view: Page::Public,
            leads_to,
            coming: None,
            is_held_up: false,
            pages: 0,
            held: Vec::new(),
        }
    }

    fn plugin_wishes(&mut self) {
        match self.wishes.pop_front() {
            Some(Wish::Load(page)) => self.go(page),
            Some(Wish::Script) => self.scripts += 1,
            None => {}
        }
        self.run_scripts();
    }

    fn go(&mut self, page: Page) {
        let ask = self.gate.ask();
        self.orders.extend([Order::Go(page), Order::Note(ask)]);
    }

    fn run_scripts(&mut self) {
        while self.scripts > 0 && self.gate.trust() != Trust::Unknown {
            self.scripts -= 1;
            if self.gate.trust() == Trust::Barred {
                self.answers += 1;
            } else {
                self.orders.push_back(Order::Run(self.gate.send_script()));
            }
        }
    }

    fn app_hears(&mut self) {
        match self.news.pop_front() {
            Some(News::Starts(page, whose)) => {
                let trust = if whose == Page::Note {
                    Trust::Barred
                } else {
                    Trust::Unknown
                };
                self.gate.begin(page, trust);
                self.is_held_up = false;
                if whose != Page::Note {
                    self.news.push_back(News::Waits(page, whose));
                }
            }
            Some(News::Waits(page, Page::Home)) => {
                self.orders.push_back(Order::Refuse(page));
                self.gate.bar();
            }
            Some(News::Waits(page, Page::KeptHome | Page::Kept)) if !self.gate.is_quiet() => {
                self.orders.push_back(Order::AskAgain(page));
            }
            Some(News::Waits(page, _)) => self.orders.push_back(Order::LetCome(page)),
            Some(News::From(whose)) if whose.is_home() => {
                let is_left_anyway = self.gate.is_asked_for_another();
                self.gate.bar();
                if !is_left_anyway {
                    self.go(Page::Note);
                }
            }
            Some(News::From(_)) => self.told.extend(self.gate.let_in()),
            Some(News::Shows(page)) => self.gate.shows(page),
            Some(News::Says(said)) => self.told.extend(self.gate.hear(said)),
            Some(News::Done(page, is_note)) => {
                let said = self.gate.ended(page, is_note);
                self.told.extend(said.expect("the browser always says"));
            }
            Some(News::Noted(ask)) => {
                self.told
                    .extend(self.gate.led_nowhere(ask).into_iter().flatten());
            }
            Some(News::Ran(script, page)) => {
                self.answers += 1;
                let may_know = self.gate.script_is_back(script);
                self.dropped += usize::from(!may_know);
                assert!(!(may_know && page.is_home()), "an answer from home");
            }
            None => {}
        }
        self.run_scripts();
    }

    fn browser_works(&mut self) {
        if self.is_held_up {
            return; // it asks the app before it starts on a page
        }
        match self.orders.pop_front() {
            Some(Order::Go(page)) => self.start(page),
            Some(Order::Note(ask)) => self.news.push_back(News::Noted(ask)),
            Some(Order::Run(script)) if self.coming.is_some() => self.held.push(script),
            Some(Order::Run(script)) => self.run(script),
            Some(Order::LetCome(page)) => self.show(page, false),
            Some(Order::AskAgain(page)) => self.ask_again(page),
            Some(Order::Refuse(page)) => self.show(page, true),
            None => match (self.leads_to.take(), self.coming) {
                (Some(page), _) => self.start(page),
                (None, Some((page, Page::Note))) => self.show(page, false),
                _ => {}
            },
        }
    }

    fn start(&mut self, page: Page) {
        if let Some((replaced, _)) = self.coming.take() {
            self.news.push_back(News::Done(replaced, false));
        }
        self.pages += 1;
        self.coming = Some((self.pages, page));
        self.news.push_back(News::Starts(self.pages, page));
        self.is_held_up = true;
    }

    /// The browser forgets what it kept, so now it knows at once whose page it is.
    fn ask_again(&mut self, number: u64) {
        let Some((page, whose)) = self.coming.filter(|(page, _)| *page == number) else {
            return;
        };
        let told = if whose.is_home() {
            Page::Home
        } else {
            Page::Public
        };
        self.coming = Some((page, told));
        self.news.push_back(News::Starts(page, told));
        self.is_held_up = true;
    }

    fn show(&mut self, number: u64, is_refused: bool) {
        let Some((page, whose)) = self.coming.filter(|(page, _)| *page == number) else {
            return;
        };
        self.coming = None;
        self.view = if is_refused { Page::Note } else { whose };
        if self.view != Page::Note {
            self.news.push_back(News::From(whose));
        }
        self.news.push_back(News::Shows(page));
        self.news.push_back(News::Says(self.view.title()));
        for script in std::mem::take(&mut self.held) {
            self.run(script);
        }
        self.news.push_back(News::Done(page, is_refused));
    }

    fn run(&mut self, script: ScriptOut) {
        assert!(!self.view.is_home(), "a script ran in a page from home");
        self.news.push_back(News::Ran(script, self.view));
    }

    /// Plays on in one of the orders that are possible, given as the digits of `course`.
    fn run_course(&mut self, mut course: u32) {
        for _ in 0..STEPS {
            match course % 3 {
                0 => self.plugin_wishes(),
                1 => self.app_hears(),
                _ => self.browser_works(),
            }
            course /= 3;
        }
        for _ in 0..DRAIN {
            self.browser_works();
            self.app_hears();
            self.plugin_wishes();
        }
        assert!(self.told.iter().all(|event| *event != title("home")));
    }
}

/// Every order in which the plugin, the app and the browser can act in the first steps.
#[test]
fn whatever_comes_first_nothing_of_a_page_from_home_gets_through() {
    use Page::{Home, KeptHome, Public};
    use Wish::{Load, Script};
    let plays: [(&[Wish], Option<Page>); 6] = [
        (&[Script, Load(Home), Script], None),
        (&[Script, Load(KeptHome), Script], None),
        (&[Load(Home), Script, Load(Public), Script], None),
        (&[Load(KeptHome), Script, Load(Public), Script], None),
        // The page in the view leads on by itself while the plugin sends scripts.
        (&[Script, Script, Script], Some(Home)),
        (&[Script, Load(Public), Script], Some(KeptHome)),
    ];
    for (wishes, leads_to) in plays {
        let scripts = wishes.iter().filter(|wish| matches!(wish, Script)).count();
        for course in 0..3_u32.pow(STEPS) {
            let mut play = Play::new(wishes, leads_to);
            play.run_course(course);
            assert_eq!(play.answers, scripts, "a script has no answer: {course}");
        }
    }
}

#[test]
fn a_page_of_a_site_gets_everything_whatever_comes_first() {
    use Page::{Kept, Public};
    use Wish::{Load, Script};
    for (page, leads_to) in [
        (Public, Public),
        (Kept, Public),
        (Public, Kept),
        (Kept, Kept),
    ] {
        for course in 0..3_u32.pow(STEPS) {
            let mut play = Play::new(&[Script, Load(page), Script], Some(leads_to));
            play.run_course(course);
            assert_eq!((play.answers, play.dropped), (2, 0), "{course}");
            assert_eq!(play.gate.trust(), Trust::Open);
            assert_eq!(play.told.last(), Some(&title("fine")));
        }
    }
}
