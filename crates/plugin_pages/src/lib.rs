//! Web pages in a plugin's own settings windows, for example to sign in to a site
//! (docs/PLUGIN_SETTINGS.md). The pages run in the browser of a program of their own
//! (`cloudstream-verify --pages`); this crate starts it, brings it the plugin's wishes and hands
//! back what happens in the pages.
#![forbid(unsafe_code)]

mod own_folder;
mod page_browser;
mod page_order;

pub use own_folder::own_folder;
pub use page_browser::{PageBrowser, PageLaunch, PageOrders, PageProgram};
pub use page_order::{read_event, read_order, write_event, write_order, PageOrder, PagePlace};
