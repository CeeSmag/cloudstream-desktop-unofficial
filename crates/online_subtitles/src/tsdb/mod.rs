//! TheSubtitleDB (<https://thesubtitledb.org>), a site with subtitles that needs no key.
//!
//! Its terms: a product that uses it shows "This product uses the TSDB API but is not endorsed by
//! or affiliated with TSDB." with a link. Settings > Audio & subtitles does.

mod tsdb_address;
mod tsdb_answer;
mod tsdb_site;

pub use tsdb_site::Tsdb;
