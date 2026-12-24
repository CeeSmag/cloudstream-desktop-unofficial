//! Web pages a plugin shows inside its own settings windows, such as a site's sign-in
//! (docs/PLUGIN_SETTINGS.md): what the plugin's web view asks of the browser, and what the browser
//! tells it. The plugin's process writes and reads the same JSON.
//!
//! These carry cookies, sign-in tokens and scripts, so their `Debug` text names only the message.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A cookie in a plugin's browser.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCookie {
    /// Its name.
    pub name: String,
    /// Its value, which may be a sign-in.
    pub value: String,
    /// The host it belongs to; a leading dot means its subdomains too.
    pub domain: String,
    /// The path it is sent for.
    pub path: String,
    /// Sent over HTTPS only.
    #[serde(default)]
    pub secure: bool,
    /// Hidden from the page's scripts.
    #[serde(default)]
    pub http_only: bool,
    /// When it ends, in seconds since 1970; `None` for one that ends with the browser.
    #[serde(default)]
    pub expires: Option<f64>,
}

impl fmt::Debug for PageCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PageCookie({} of {})", self.name, self.domain)
    }
}

/// What a web view can do besides loading an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageAction {
    /// Stops loading.
    Stop,
    /// Loads the page once more.
    Reload,
    /// One page back.
    Back,
    /// One page forward.
    Forward,
}

/// A web view's settings (`WebSettings`) that matter to the browser.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSettings {
    /// The browser name the plugin chose; `None` for the browser's own.
    #[serde(default)]
    pub user_agent: Option<String>,
    /// Whether pages may open windows of their own. Otherwise what they want to show there is
    /// shown in the web view itself, as on Android.
    #[serde(default)]
    pub opens_windows: bool,
}

/// What a plugin's web view asks of the browser. `page` is the web view's number.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageCommand {
    /// Loads an address.
    Load {
        /// The web view.
        page: u32,
        /// An `http` or `https` address.
        url: String,
        /// Extra headers for this request.
        #[serde(default)]
        headers: Vec<(String, String)>,
        /// How the plugin set the web view up.
        #[serde(default, flatten)]
        settings: PageSettings,
    },
    /// Shows the plugin's own page.
    ShowHtml {
        /// The web view.
        page: u32,
        /// The address the page is shown under.
        #[serde(default)]
        base_url: Option<String>,
        /// The page.
        html: String,
        /// How the plugin set the web view up.
        #[serde(default, flatten)]
        settings: PageSettings,
    },
    /// Runs a script in the page; the answer comes as [`PageEvent::Evaluated`].
    Evaluate {
        /// The web view.
        page: u32,
        /// Goes back with the answer.
        call: u64,
        /// The script.
        script: String,
    },
    /// Gives the pages loaded from now on an object whose methods reach the plugin.
    Expose {
        /// The web view.
        page: u32,
        /// The object's name in the page.
        object: String,
        /// Its methods.
        methods: Vec<String>,
    },
    /// Stops, loads again or goes through the history.
    Act {
        /// The web view.
        page: u32,
        /// What to do.
        action: PageAction,
    },
    /// Keeps a cookie, or deletes it when its end has passed.
    SetCookie {
        /// Counts the plugin's changes, see [`PageEvent::Cookies`].
        revision: u64,
        /// The cookie.
        cookie: PageCookie,
    },
    /// Deletes every cookie of the plugin's browser.
    ClearCookies {
        /// Counts the plugin's changes, see [`PageEvent::Cookies`].
        revision: u64,
    },
    /// Deletes what pages stored in the plugin's browser, except the cookies.
    ClearStorage,
    /// Closes a web view.
    Close {
        /// The web view.
        page: u32,
    },
}

impl PageCommand {
    /// The web view it is about; `None` when it is about the whole browser.
    pub fn page(&self) -> Option<u32> {
        match self {
            Self::Load { page, .. }
            | Self::ShowHtml { page, .. }
            | Self::Evaluate { page, .. }
            | Self::Expose { page, .. }
            | Self::Act { page, .. }
            | Self::Close { page } => Some(*page),
            Self::SetCookie { .. } | Self::ClearCookies { .. } | Self::ClearStorage => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Load { .. } => "Load",
            Self::ShowHtml { .. } => "ShowHtml",
            Self::Evaluate { .. } => "Evaluate",
            Self::Expose { .. } => "Expose",
            Self::Act { .. } => "Act",
            Self::SetCookie { .. } => "SetCookie",
            Self::ClearCookies { .. } => "ClearCookies",
            Self::ClearStorage => "ClearStorage",
            Self::Close { .. } => "Close",
        }
    }
}

impl fmt::Debug for PageCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PageCommand::{}(page {:?})", self.name(), self.page())
    }
}

/// What the browser tells a plugin's web view.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageEvent {
    /// The browser runs.
    Ready {
        /// Its own name, which pages see unless the plugin chose another.
        user_agent: String,
    },
    /// The page wants to go to another address; the plugin may take it instead.
    Leaving {
        /// The web view.
        page: u32,
        /// The address. One that is not for a browser goes nowhere else.
        url: String,
    },
    /// A page starts to show.
    Started {
        /// The web view.
        page: u32,
        /// Its address.
        url: String,
    },
    /// The page changed its address without loading.
    Moved {
        /// The web view.
        page: u32,
        /// The new address.
        url: String,
    },
    /// Whether there are pages to go back and forward to.
    History {
        /// The web view.
        page: u32,
        /// There is one before this page.
        back: bool,
        /// There is one after it.
        forward: bool,
    },
    /// How much of the page is there.
    Progress {
        /// The web view.
        page: u32,
        /// 0 to 100.
        percent: u8,
    },
    /// The page has another title.
    Title {
        /// The web view.
        page: u32,
        /// The title.
        title: String,
    },
    /// The page is loaded. The cookies it set were sent before.
    Finished {
        /// The web view.
        page: u32,
        /// Its address.
        url: String,
    },
    /// A script's answer.
    Evaluated {
        /// The web view.
        page: u32,
        /// The number of [`PageCommand::Evaluate`].
        call: u64,
        /// The answer as JSON, `null` when there is none.
        value: String,
    },
    /// The page called a method of an object the plugin gave it.
    Called {
        /// The web view.
        page: u32,
        /// The object.
        object: String,
        /// The method.
        method: String,
        /// What it was called with, a JSON array.
        arguments: String,
    },
    /// Every cookie of the plugin's browser.
    Cookies {
        /// The last change of the plugin that is in it. An older one than the plugin made is out of
        /// date.
        revision: u64,
        /// The cookies.
        cookies: Vec<PageCookie>,
    },
    /// A page cannot be shown.
    Failed {
        /// The web view; `None` when the whole browser is gone.
        page: Option<u32>,
        /// Why, for the viewer.
        reason: String,
    },
}

impl PageEvent {
    /// The web view it is about; `None` when it is about the whole browser.
    pub fn page(&self) -> Option<u32> {
        match self {
            Self::Leaving { page, .. }
            | Self::Started { page, .. }
            | Self::Moved { page, .. }
            | Self::History { page, .. }
            | Self::Progress { page, .. }
            | Self::Title { page, .. }
            | Self::Finished { page, .. }
            | Self::Evaluated { page, .. }
            | Self::Called { page, .. } => Some(*page),
            Self::Failed { page, .. } => *page,
            Self::Ready { .. } | Self::Cookies { .. } => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Ready { .. } => "Ready",
            Self::Leaving { .. } => "Leaving",
            Self::Started { .. } => "Started",
            Self::Moved { .. } => "Moved",
            Self::History { .. } => "History",
            Self::Progress { .. } => "Progress",
            Self::Title { .. } => "Title",
            Self::Finished { .. } => "Finished",
            Self::Evaluated { .. } => "Evaluated",
            Self::Called { .. } => "Called",
            Self::Cookies { .. } => "Cookies",
            Self::Failed { .. } => "Failed",
        }
    }
}

impl fmt::Debug for PageEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PageEvent::{}(page {:?})", self.name(), self.page())
    }
}

/// Where a plugin's web view is on its screen ([`crate::SettingsUiScreen`]), in the screen's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    /// The web view.
    pub page: u32,
    /// Its left edge.
    pub x: u32,
    /// Its top edge.
    pub y: u32,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
    /// How large pages are drawn; 1 is a browser's usual size.
    pub zoom: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie() -> PageCookie {
        PageCookie {
            name: "session".into(),
            value: "s3cret".into(),
            domain: ".site.test".into(),
            path: "/".into(),
            secure: true,
            http_only: true,
            expires: None,
        }
    }

    #[test]
    fn commands_read_the_plugins_json() {
        let read = |text: &str| serde_json::from_str::<PageCommand>(text).expect("a command");
        let load = r#"{"kind":"load","page":3,"url":"https://site.test/","userAgent":"Phone","opensWindows":true}"#;
        let expected = PageCommand::Load {
            page: 3,
            url: "https://site.test/".into(),
            headers: Vec::new(),
            settings: PageSettings {
                user_agent: Some("Phone".into()),
                opens_windows: true,
            },
        };
        assert_eq!(read(load), expected);
        assert_eq!(read(r#"{"kind":"clearStorage"}"#).page(), None);
        let act = read(r#"{"kind":"act","page":1,"action":"reload"}"#);
        assert_eq!(
            act,
            PageCommand::Act {
                page: 1,
                action: PageAction::Reload
            }
        );
        let html = read(r#"{"kind":"showHtml","page":2,"baseUrl":"https://a.test/","html":"<p>"}"#);
        assert_eq!(html.page(), Some(2));
    }

    #[test]
    fn events_write_the_json_the_plugin_reads() {
        let event = PageEvent::Cookies {
            revision: 4,
            cookies: vec![cookie()],
        };
        let json = serde_json::to_value(&event).expect("json");
        assert_eq!(json["kind"], "cookies");
        assert_eq!(json["cookies"][0]["httpOnly"], true);
        let failed = PageEvent::Failed {
            page: None,
            reason: "gone".into(),
        };
        let json = serde_json::to_value(&failed).expect("json");
        assert_eq!(
            (&json["kind"], json["page"].is_null()),
            (&"failed".into(), true)
        );
    }

    #[test]
    fn nothing_secret_is_in_the_debug_text() {
        let set = PageCommand::SetCookie {
            revision: 1,
            cookie: cookie(),
        };
        let answer = PageEvent::Evaluated {
            page: 1,
            call: 2,
            value: "s3cret".into(),
        };
        let text = format!("{set:?} {answer:?} {:?}", cookie());
        assert!(!text.contains("s3cret"), "{text}");
        assert!(text.contains("SetCookie") && text.contains("Evaluated"));
    }
}
