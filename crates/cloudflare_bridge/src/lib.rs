//! The Cloudflare verification exchange between the sidecar, the app and the verification helper.
//!
//! The sidecar writes `request-*.txt` (a site wants a "verify you are human" check) and
//! `fetch-*.txt` (a request to make inside a verified browser window) under
//! the `cloudflare` folder of the plugin's data folder. The watcher asks permission for each new site and routes approved
//! requests to the helper process. Each window belongs to a request, and the helper writes scoped
//! cookies and browser answers back.
#![forbid(unsafe_code)]

mod allowed_hosts;
mod ask_reason;
mod build_mark;
mod card_placement;
mod check_picture;
mod check_times;
mod cookie_value;
mod disk_pass_book;
mod exchange;
mod exchange_folders;
mod fetch_exchange;
mod folder_gate;
mod helper_idle;
mod helper_output;
mod helper_protocol;
mod identity_headers;
mod issued_pass;
mod page_input;
mod pass_book;
mod pass_cookie;
mod pass_file;
#[cfg(test)]
mod pass_fixtures;
mod pass_ids;
mod pass_policy;
mod pass_scope;
mod picture_header;
mod playback_gate;
mod prompt_owners;
mod reask_guard;
mod resolve_exchange;
mod saved_pass;
mod skipped_sites;
mod verify_helper;
mod wall_clock;
mod watch;
mod watch_event;
mod watch_expiry;
mod watch_passes;
mod watch_playback;
mod watch_requests;
mod watch_resolves;

pub use allowed_hosts::AllowedHosts;
pub use ask_reason::{AskReason, RejectedPass, RequestNeed};
pub use build_mark::build_mark;
pub use card_placement::{CardHost, CardPlacement, ANSWER_TIME, FULL_SCALE};
pub use check_picture::{CheckPicture, PagePicture, PictureNews};
pub use cookie_value::CookieValue;
pub use disk_pass_book::{DiskPassBook, MAX_PASS_FILE_BYTES};
pub use exchange::{
    format_result, format_saved_result, parse_request, pending_requests, write_result, Outcome,
    VerifyRequest, RESULT,
};
pub use exchange_folders::ExchangeFolders;
pub use fetch_exchange::{
    format_fetch_result, parse_fetch_request, pending_fetches, write_fetch_result, FetchOutcome,
    FetchRequest,
};
pub use helper_protocol::{
    classify_status_line, format_command, format_status, parse_command, parse_status,
    HelperCommand, HelperStatus, StatusLine,
};
pub use identity_headers::{sanitize_identity_headers, IdentityHeaders, MAX_IDENTITY_HEADERS};
pub use issued_pass::{decode_pass, IssuedPass, PassWireError};
pub use page_input::{PageAction, PageInput, PageKey, PagePoint};
pub use pass_book::{MemoryPassBook, PassBook, PassStoreError, PruneReport, MAX_PASSES};
pub use pass_cookie::{
    CookieDomain, CookieExpiry, CookieParts, CookieRefusal, PassCookie, CLEARANCE_COOKIE,
};
pub use pass_ids::{PassId, PassIds, RunId};
pub use pass_scope::SaveOutcome;
pub use picture_header::{picture_gone_line, PictureHeader, PicturePart};
pub use playback_gate::PLAYBACK_QUIET_REASON;
pub use resolve_exchange::{
    format_resolve_event, format_resolve_result, parse_resolve_request, pending_resolves,
    read_resolve_reply, read_resolve_request, write_resolve_event, write_resolve_open,
    write_resolve_result, MatchedUrl, ResolveEvent, ResolveOutcome, ResolveReply, ResolveRequest,
    MAX_RESOLVE_TIMEOUT_MS,
};
pub use saved_pass::{
    PassParts, PassRefusal, SavedPass, ServedPass, MAX_PASS_LIFETIME, SERVE_MARGIN,
};
pub use skipped_sites::CHECK_REFUSED;
pub use verify_helper::{HelperLaunch, VerifyHelper};
pub use wall_clock::{SystemClock, WallClock};
pub use watch::{spawn_watcher, WatchConfig, WatchHandle};
pub use watch_event::CloudflareEvent;
pub use watch_passes::SavedPasses;
