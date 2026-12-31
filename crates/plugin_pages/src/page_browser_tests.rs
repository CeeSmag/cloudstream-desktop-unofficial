use std::collections::HashMap;
use std::sync::{Arc, Barrier};

use super::*;
use crate::page_order::{read_order, write_event, PagePlace};

/// This test program itself, run as the page browser: it only runs [`the_fake_page_browser`].
fn fake() -> Option<PageLaunch> {
    Some(PageLaunch {
        program: std::env::current_exe().expect("this program"),
        args: ["--ignored", "--exact", "--nocapture", FAKE]
            .map(str::to_owned)
            .to_vec(),
    })
}

const FAKE: &str = "page_browser::tests::the_fake_page_browser";

/// Answers every `Load` with `Started`, every `Expose` with the object's name as `Title`, and ends with its input, or at once for `about:crash`.
#[test]
#[ignore = "started by the other tests as the page browser"]
fn the_fake_page_browser() {
    let mut out = std::io::stdout();
    for line in std::io::stdin().lines() {
        match read_order(&line.expect("a line")).expect("an order") {
            PageOrder::Plugin(PageCommand::Load { url, .. }) if url == "about:crash" => {
                std::process::exit(3);
            }
            PageOrder::Plugin(PageCommand::Expose { page, object, .. }) => {
                let title = object;
                let line = write_event(&PageEvent::Title { page, title }).expect("an event");
                out.write_all(line.as_bytes()).expect("the event");
                out.flush().expect("the output");
            }
            PageOrder::Plugin(PageCommand::Load { page, url, .. }) => {
                let line = write_event(&PageEvent::Started { page, url }).expect("an event");
                out.write_all(b"a line of its log\n").expect("the log");
                out.write_all(line.as_bytes()).expect("the event");
                out.flush().expect("the output");
            }
            _ => {}
        }
    }
}

fn load(page: u32, url: &str) -> PageOrder {
    PageOrder::Plugin(PageCommand::Load {
        page,
        url: url.to_owned(),
        headers: Vec::new(),
        settings: core_model::PageSettings::default(),
    })
}

fn wait_for(browser: &PageBrowser, count: usize) -> Vec<PageEvent> {
    let until = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    while seen.len() < count && Instant::now() < until {
        seen.extend(browser.events());
        thread::sleep(Duration::from_millis(5));
    }
    seen
}

#[test]
fn what_happens_in_the_pages_comes_back() {
    let browser = PageBrowser::new(fake());
    browser.orders().give(load(1, "https://a.test/"));
    browser.orders().give(load(2, "https://b.test/"));
    let started = |page, url: &str| PageEvent::Started {
        page,
        url: url.to_owned(),
    };
    assert_eq!(
        wait_for(&browser, 2),
        [started(1, "https://a.test/"), started(2, "https://b.test/")]
    );
}

/// A plugin gives its page an object before it loads the page.
#[test]
fn the_first_order_of_all_is_not_lost() {
    let browser = PageBrowser::new(fake());
    browser
        .orders()
        .give(PageOrder::Plugin(PageCommand::Expose {
            page: 1,
            object: "Android".to_owned(),
            methods: vec!["onToken".to_owned()],
        }));
    browser.orders().give(load(1, "https://a.test/"));
    let seen = wait_for(&browser, 2);
    assert!(
        matches!(
            seen.as_slice(),
            [PageEvent::Title { title, .. }, PageEvent::Started { .. }] if title == "Android"
        ),
        "{seen:?}"
    );
}

#[test]
fn pages_fail_where_there_is_no_browser() {
    let browser = PageBrowser::new(None);
    let place = PagePlace {
        page: 7,
        left: 0,
        top: 0,
        width: 10,
        height: 10,
        zoom: 1.0,
    };
    browser.orders().give(PageOrder::Show(Some(place)));
    browser.orders().give(load(7, "https://a.test/"));
    let seen = wait_for(&browser, 1);
    assert!(
        matches!(seen.as_slice(), [PageEvent::Failed { page: None, .. }]),
        "{seen:?}"
    );
}

#[test]
fn every_plugin_has_a_browser_profile_of_its_own_that_can_be_forgotten() {
    let folder = std::env::temp_dir().join(format!("cs_pages_{}", std::process::id()));
    let pages = PageProgram {
        program: PathBuf::from("browser"),
        folder: folder.clone(),
    };
    let profile = |file: &str| pages.launch(file, 7).args.get(4).cloned();
    let (one, other) = (profile("One.cs3"), profile("Other.cs3"));
    assert_ne!(one, other);
    // In the plugin's own folder, and in the shared one of older versions.
    let kept = |name: &Option<String>| {
        let name = name.clone().expect("a name");
        let shared = folder.join("EBWebView");
        [
            folder.join(&name),
            shared.join(format!("WV2Profile_{name}")),
        ]
    };
    for place in [kept(&one), kept(&other)].iter().flatten() {
        std::fs::create_dir_all(place.join("Network")).expect("a profile");
    }
    pages.forget("One.cs3").expect("it is gone");
    pages.forget("One.cs3").expect("it was gone already");
    assert!(kept(&one).iter().all(|place| !place.exists()));
    assert!(kept(&other).iter().all(|place| place.exists()));
    std::fs::remove_dir_all(folder).expect("tidy up");
}

#[test]
fn a_browser_that_ends_by_itself_is_noticed() {
    let browser = PageBrowser::new(fake());
    browser.orders().give(load(1, "about:crash"));
    let seen = wait_for(&browser, 1);
    assert!(
        matches!(seen.first(), Some(PageEvent::Failed { page: None, .. })),
        "{seen:?}"
    );
}

/// Orders come from the app's window and from the plugin's thread at the same time, while the
/// settings are being closed: none is lost before the end, each side's stay in order, and the
/// program and its thread end although copies of the orders' channel are still around.
#[test]
fn orders_from_many_threads_keep_their_order_and_the_end_is_the_end() {
    const THREADS: u32 = 4;
    const EACH: usize = 200;
    let (orders, waiting) = mpsc::channel();
    let (events_tx, events) = mpsc::channel();
    let desk = Desk {
        launch: fake(),
        events: events_tx,
        running: None,
    };
    let serving = thread::spawn(move || desk.serve(&waiting));
    let orders = PageOrders(orders);
    let start = Arc::new(Barrier::new(THREADS as usize));
    let givers: Vec<_> = (0..THREADS)
        .map(|page| {
            let (orders, start) = (orders.clone(), Arc::clone(&start));
            thread::spawn(move || {
                start.wait();
                (0..EACH).for_each(|count| orders.give(load(page, &count.to_string())));
                orders
            })
        })
        .collect();
    let kept: Vec<_> = givers
        .into_iter()
        .map(|giver| giver.join().expect("a giver"))
        .collect();
    let _ = orders.0.send(Message::Quit);
    serving.join().expect("the desk ends");

    let mut seen: HashMap<u32, Vec<String>> = HashMap::new();
    for event in events {
        if let PageEvent::Started { page, url } = event {
            seen.entry(page).or_default().push(url);
        }
    }
    let expected: Vec<_> = (0..EACH).map(|count| count.to_string()).collect();
    for page in 0..THREADS {
        assert_eq!(seen.get(&page), Some(&expected), "page {page}");
    }
    for orders in kept {
        orders.give(load(0, "after the end"));
    }
}
