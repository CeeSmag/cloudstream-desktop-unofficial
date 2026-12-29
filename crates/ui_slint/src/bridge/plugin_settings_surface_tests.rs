use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use core_model::{
    HomePage, InstalledExtension, LoadDetails, MainPageEntry, PageEvent, PlayableLinks,
    PluginSetting, ProviderInfo, SearchPage, SettingsUiFrame,
};
use extension_api::{GatewayError, ProviderGateway};
use plugin_pages::PageBrowser;
use storage::InstalledExtensionStore;

use super::*;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::plugin_settings_pages::hear_of_pages;
use crate::bridge::test_bridge::TestBridge;
use crate::PluginSettingsDialog;

/// A plugin runtime with one phone screen: it answers from a script, then stays as it is.
#[derive(Default)]
struct PhoneGateway {
    script: Mutex<VecDeque<SettingsUiUpdate>>,
    inputs: Mutex<Vec<String>>,
    asked_for: Mutex<Option<SettingsUiOpenSpec>>,
}

fn refused<T>() -> Result<T, GatewayError> {
    Err(GatewayError::Unavailable("not in this test".to_owned()))
}

impl PhoneGateway {
    fn answer(&self) -> Result<SettingsUiUpdate, GatewayError> {
        let next = self.script.lock().expect("lock").pop_front();
        Ok(next.unwrap_or_else(|| SettingsUiUpdate {
            frame: None,
            ..window(0)
        }))
    }

    fn note(&self, what: String) {
        self.inputs.lock().expect("lock").push(what);
    }

    fn inputs(&self) -> Vec<String> {
        self.inputs.lock().expect("lock").clone()
    }

    fn says(&self, update: SettingsUiUpdate) {
        self.script.lock().expect("lock").push_back(update);
    }
}

impl ProviderGateway for PhoneGateway {
    fn load_extension(&self, _: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        self.note("load".to_owned());
        Ok(Vec::new())
    }
    fn plugin_settings(&self, _: &Path) -> Result<Vec<PluginSetting>, GatewayError> {
        Ok(Vec::new())
    }
    fn open_settings_ui(
        &self,
        _: &Path,
        spec: SettingsUiOpenSpec,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        *self.asked_for.lock().expect("lock") = Some(spec);
        self.answer()
    }
    fn input_settings_ui(
        &self,
        _: &str,
        input: &SettingsUiInput,
    ) -> Result<SettingsUiUpdate, GatewayError> {
        self.note(format!("{input:?}"));
        self.answer()
    }
    fn poll_settings_ui(&self, _: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.answer()
    }
    fn close_settings_ui(&self, _: &str) -> Result<SettingsUiUpdate, GatewayError> {
        self.note("close".to_owned());
        Ok(SettingsUiUpdate::default())
    }
    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        refused()
    }
    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        refused()
    }
    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        refused()
    }
    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
}

/// A phone screen of 400 x 800 with a window at its bottom; the app's window is 1280 x 800.
fn window(shade: u8) -> SettingsUiUpdate {
    SettingsUiUpdate {
        session_id: "ui-1".to_owned(),
        mode: SettingsUiMode::Compose,
        open: true,
        has_more_frames: true,
        screen: SettingsUiScreen {
            width: 400,
            height: 800,
            scale: 1.0,
            backdrop: 0.5,
        },
        frame: Some(SettingsUiFrame {
            x: 50,
            y: 700,
            width: 2,
            height: 1,
            rgba: vec![shade; 8],
        }),
        ..SettingsUiUpdate::default()
    }
}

fn ended() -> SettingsUiUpdate {
    SettingsUiUpdate {
        session_id: "ui-1".to_owned(),
        ..SettingsUiUpdate::default()
    }
}

/// A bridge with one installed plugin that will answer with `script`; its settings are opening.
fn opening(
    label: &str,
    script: impl IntoIterator<Item = SettingsUiUpdate>,
) -> (TestBridge, Arc<PhoneGateway>) {
    let gateway = Arc::new(PhoneGateway::default());
    gateway.script.lock().expect("lock").extend(script);
    let test = TestBridge::with_gateway(label, gateway.clone());
    let plugin = InstalledExtension {
        file_name: "ExampleHub.cs3".to_owned(),
        internal_name: "ExampleHub".to_owned(),
        version: 1,
        declared_types: Some(vec!["Movie".to_owned()]),
        ..InstalledExtension::default()
    };
    std::fs::create_dir_all(test.extensions_dir()).expect("folder");
    std::fs::write(test.extensions_dir().join("ExampleHub.cs3"), b"PK").expect("plugin file");
    InstalledExtensionStore::new(Arc::clone(&test.database))
        .upsert(&plugin)
        .expect("installed");
    wire_plugin_settings_surface(&test.ctx, &test.ui);
    open_surface_or_fallback(&test.ctx, "ExampleHub.cs3".to_owned());
    (test, gateway)
}

fn wait_until(test: &TestBridge, what: &str, is_so: impl Fn(&CloudStream) -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !is_so(&test.ui) {
        assert!(Instant::now() < until, "never happened: {what}");
        drain_events(&test.ctx, &test.ui);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn surface(ui: &CloudStream) -> PluginSettingsSurface<'_> {
    ui.global::<PluginSettingsSurface>()
}

fn is_shown(ui: &CloudStream) -> bool {
    surface(ui).get_open() && !surface(ui).get_loading()
}

#[test]
fn the_plugins_window_is_shown_at_its_place_on_a_phone_screen_in_the_middle() {
    let (test, gateway) = opening("surface_place", [window(1)]);
    assert!(surface(&test.ui).get_open() && surface(&test.ui).get_loading());
    wait_until(&test, "the window", is_shown);
    let shown = surface(&test.ui);
    // (1280 - 400) / 2 + 50, and 700 from the top.
    assert_eq!((shown.get_frame_x(), shown.get_frame_y()), (490.0, 700.0));
    assert_eq!(
        (shown.get_frame_width(), shown.get_frame_height()),
        (2.0, 1.0)
    );
    assert!((shown.get_backdrop() - 0.5).abs() < f32::EPSILON);
    let asked_for = gateway.asked_for.lock().expect("lock").expect("opened");
    assert_eq!((asked_for.width, asked_for.height), (1280, 800));
}

#[test]
fn clicks_reach_the_plugin_as_points_of_its_screen_and_beside_it_as_back() {
    let (test, gateway) = opening("surface_clicks", [window(1)]);
    wait_until(&test, "the window", is_shown);
    let shown = surface(&test.ui);
    shown.invoke_pointer_down(450.0, 30.0);
    shown.invoke_pointer_move(200.0, 40.0);
    shown.invoke_pointer_up(460.0, 50.0);
    // Not pressed any more, and beside the screen.
    shown.invoke_pointer_move(470.0, 50.0);
    shown.invoke_pointer_down(100.0, 50.0);
    shown.invoke_pointer_up(100.0, 50.0);
    let expected = [
        "PointerDown { x: 10.0, y: 30.0 }",
        "PointerMove { x: 0.0, y: 40.0 }",
        "PointerUp { x: 20.0, y: 50.0 }",
        "Back",
    ];
    wait_until(&test, "the clicks", |_| gateway.inputs().len() >= 4);
    assert_eq!(gateway.inputs(), expected);
}

#[test]
fn letters_keys_and_pastes_reach_the_plugin_and_the_app_does_not_react() {
    let (test, gateway) = opening("surface_keys", [window(1)]);
    wait_until(&test, "the window", is_shown);
    let shown = surface(&test.ui);
    let press = |text: &str, ctrl| shown.invoke_key_down(text.into(), ctrl, false, false, false);
    assert!(!press("a", false), "a letter arrives as text");
    shown.invoke_typed("a".into());
    assert!(press("\u{0008}", false));
    assert!(press("c", true));
    shown.invoke_pasted("token".into());
    shown.invoke_typed("".into());
    assert!(surface_takes_key(&test.ctx, &test.ui, "back"));
    wait_until(&test, "the keys", |_| gateway.inputs().len() >= 5);
    let arrived = gateway.inputs();
    assert_eq!(arrived[0], "Text(\"a\")");
    assert!(arrived[1].contains("backspace"), "{}", arrived[1]);
    assert!(arrived[2].contains("\"c\""), "{}", arrived[2]);
    assert_eq!(arrived[3..], ["Paste(\"token\")", "Back"]);
}

#[test]
fn escape_closes_settings_that_are_still_opening() {
    let waiting = SettingsUiUpdate {
        mode: SettingsUiMode::Waiting,
        ..window(0)
    };
    let (test, gateway) = opening("surface_escape", std::iter::repeat_n(waiting, 100_000));
    assert!(surface(&test.ui).invoke_key_down("\u{001b}".into(), false, false, false, false));
    assert!(!surface(&test.ui).get_open());
    wait_until(&test, "the plugin's end", |_| {
        gateway.inputs().contains(&"close".to_owned())
            || gateway.asked_for.lock().expect("lock").is_none()
    });
    assert!(!surface_takes_key(&test.ctx, &test.ui, "back"));
}

#[test]
fn a_plugin_that_shows_nothing_gets_the_form_with_its_stored_values() {
    let (test, _) = opening("surface_form", [ended()]);
    wait_until(&test, "the form", |ui| {
        ui.global::<PluginSettingsDialog>().get_open()
    });
    assert!(!surface(&test.ui).get_open());
}

#[test]
fn a_plugin_that_only_says_something_gets_no_form() {
    let only_toast = SettingsUiUpdate {
        toast: Some("Nothing to set".to_owned()),
        ..ended()
    };
    let (test, _) = opening("surface_toast", [only_toast]);
    wait_until(&test, "the end", |ui| !surface(ui).get_open());
    assert_eq!(surface(&test.ui).get_toast_text(), "Nothing to set");
    assert!(!test.ui.global::<PluginSettingsDialog>().get_open());
}

#[test]
fn the_app_shows_between_two_windows_and_the_next_one_comes_back() {
    let (test, gateway) = opening("surface_next", [window(1)]);
    wait_until(&test, "the first window", is_shown);
    let waiting = SettingsUiUpdate {
        mode: SettingsUiMode::Waiting,
        frame: None,
        ..window(0)
    };
    (0..10).for_each(|_| gateway.says(waiting.clone()));
    wait_until(&test, "the pause", |ui| !surface(ui).get_open());
    assert!(!surface_takes_key(&test.ctx, &test.ui, "back"));
    gateway.says(window(2));
    wait_until(&test, "the second window", is_shown);
}

#[test]
fn questions_and_messages_of_the_plugin_are_shown_and_answered() {
    let asks = SettingsUiUpdate {
        external_url: Some("https://login.example.test/oauth?code=secret".to_owned()),
        copied: Some("backup".to_owned()),
        wants_clipboard: true,
        ..window(1)
    };
    let (test, gateway) = opening("surface_questions", [asks]);
    wait_until(&test, "the window", is_shown);
    let shown = surface(&test.ui);
    assert_eq!(shown.get_web_host(), "login.example.test");
    assert_eq!(
        (shown.get_copied_text().as_str(), shown.get_copied_count()),
        ("backup", 1)
    );
    assert!(shown.get_asks_clipboard());
    shown.invoke_dismiss_web_page();
    assert_eq!(shown.get_web_host(), "");
    assert!(test
        .ctx
        .session
        .borrow()
        .settings_surface
        .web_page
        .is_none());
    shown.invoke_give_clipboard("token".into());
    assert!(!shown.get_asks_clipboard());
    wait_until(&test, "the answer", |_| !gateway.inputs().is_empty());
    assert_eq!(gateway.inputs(), ["Clipboard(\"token\")"]);
}

/// A web view of the whole phone screen but its top, with a sign-in page in it.
fn with_a_page() -> SettingsUiUpdate {
    SettingsUiUpdate {
        page_view: Some(core_model::PageView {
            page: 1,
            x: 0,
            y: 100,
            width: 400,
            height: 700,
            zoom: 1.0,
        }),
        ..window(1)
    }
}

/// Where the page browser was told to show a page: top and height.
fn page_spot(test: &TestBridge) -> Option<(i32, u32)> {
    let session = test.ctx.session.borrow();
    let open = session.settings_surface.session.as_ref()?;
    open.pages.shown.map(|place| (place.top, place.height))
}

#[test]
fn a_web_page_has_the_browsers_address_above_it_and_makes_room_for_questions() {
    let (test, gateway) = opening("surface_page", [window(1)]);
    wait_until(&test, "the window", is_shown);
    // The program that shows pages needs a real window; here nobody listens to its orders.
    let browser = PageBrowser::new(None);
    if let Some(open) = test
        .ctx
        .session
        .borrow_mut()
        .settings_surface
        .session
        .as_mut()
    {
        open.pages = ShownPages::of(Some(&browser));
    }
    gateway.says(with_a_page());
    let tell = |event| hear_of_pages(&test.ctx, &test.ui, &[event]);
    let started = |url: &str| PageEvent::Started {
        page: 1,
        url: url.to_owned(),
    };
    tell(started("https://sign-in.site.test/form?token=1"));
    wait_until(&test, "the page", |ui| surface(ui).get_page_shown());
    let bar = surface(&test.ui);
    assert_eq!(bar.get_page_host(), "sign-in.site.test");
    assert!(bar.get_page_is_secure());
    let (top, height) = page_spot(&test).expect("a place");
    assert!((bar.get_page_y() + 30.0 - top as f32).abs() < 1.0, "{top}");

    gateway.says(SettingsUiUpdate {
        external_url: Some("https://help.test/".to_owned()),
        ..with_a_page()
    });
    wait_until(&test, "the question", |ui| {
        !surface(ui).get_web_host().is_empty()
    });
    let lower = page_spot(&test).expect("a place").1;
    assert!(lower < height, "{lower} is not less than {height}");
    surface(&test.ui).invoke_dismiss_web_page();
    assert_eq!(page_spot(&test), Some((top, height)));

    tell(started("http://site.test/"));
    assert!(!surface(&test.ui).get_page_is_secure());
    tell(PageEvent::Failed {
        page: None,
        reason: "gone".to_owned(),
    });
    assert_eq!(page_spot(&test), None);
    assert!(!surface(&test.ui).get_page_shown());
}

#[test]
fn a_web_page_goes_with_the_plugins_window() {
    let (test, gateway) = opening("surface_page_ends", [window(1)]);
    wait_until(&test, "the window", is_shown);
    let browser = PageBrowser::new(None);
    if let Some(open) = test
        .ctx
        .session
        .borrow_mut()
        .settings_surface
        .session
        .as_mut()
    {
        open.pages = ShownPages::of(Some(&browser));
    }
    let event = PageEvent::Started {
        page: 1,
        url: "https://site.test/".to_owned(),
    };
    hear_of_pages(&test.ctx, &test.ui, &[event]);
    gateway.says(with_a_page());
    wait_until(&test, "the page", |ui| surface(ui).get_page_shown());
    // The plugin closed the window with the page; the one below it is still there.
    gateway.says(window(2));
    wait_until(&test, "no page", |ui| !surface(ui).get_page_shown());
    assert_eq!(page_spot(&test), None);
    gateway.says(with_a_page());
    wait_until(&test, "the page again", |ui| surface(ui).get_page_shown());
    gateway.says(ended());
    wait_until(&test, "the end", |ui| !is_shown(ui));
    assert!(!surface(&test.ui).get_page_shown());
}

#[test]
fn a_plugin_that_wants_a_restart_is_loaded_anew_and_the_viewer_is_told() {
    let restart = SettingsUiUpdate {
        restart: true,
        ..ended()
    };
    let (test, gateway) = opening("surface_restart", [window(1), restart]);
    wait_until(&test, "the message", |ui| {
        ui.get_app_notice() == "Saved the settings of ExampleHub"
    });
    assert!(gateway.inputs().contains(&"load".to_owned()));
    assert!(!surface(&test.ui).get_open());
}

#[test]
fn closing_ends_the_plugins_side_and_late_answers_change_nothing() {
    let (test, gateway) = opening("surface_close", [window(1)]);
    wait_until(&test, "the window", is_shown);
    close_surface(&test.ctx, &test.ui);
    assert!(!surface(&test.ui).get_open());
    gateway.says(window(2));
    wait_until(&test, "the plugin's end", |_| {
        gateway.inputs().contains(&"close".to_owned())
    });
    drain_events(&test.ctx, &test.ui);
    assert!(!surface(&test.ui).get_open());
}

/// The viewer opens and closes settings faster than the plugin answers. Whatever the order of the
/// answers, the last thing the viewer did decides what is shown, and every opened session ends.
#[test]
fn race_opening_and_closing_quickly_ends_as_the_viewer_left_it() {
    let (test, gateway) = opening("surface_race", []);
    for round in 0..60 {
        open_surface_or_fallback(&test.ctx, "ExampleHub.cs3".to_owned());
        if round % 3 == 0 {
            std::thread::sleep(Duration::from_millis(3));
        }
        drain_events(&test.ctx, &test.ui);
        if round % 2 == 0 {
            close_surface(&test.ctx, &test.ui);
            drain_events(&test.ctx, &test.ui);
            assert!(!surface(&test.ui).get_open(), "round {round}");
        }
    }
    wait_until(&test, "the last window", is_shown);
    close_surface(&test.ctx, &test.ui);
    let turn = {
        let mut session = test.ctx.session.borrow_mut();
        Arc::clone(
            session
                .settings_surface
                .turns
                .entry("ExampleHub.cs3".to_owned())
                .or_default(),
        )
    };
    wait_until(&test, "every session's end", |_| {
        Arc::strong_count(&turn) == 2
    });
    assert!(gateway.inputs().iter().all(|what| what == "close"));
    drain_events(&test.ctx, &test.ui);
    assert!(!surface(&test.ui).get_open());
}
