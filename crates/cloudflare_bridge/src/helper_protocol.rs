//! Lines the app and the verification helper (`cloudstream-verify`) exchange over its stdin/stdout.
//!
//! One command or status per line, fields separated by tabs (none of them can hold a tab: ids,
//! hosts and web addresses are checked or have their tabs replaced).

use crate::issued_pass::{decode_pass, encode_pass, IssuedPass, PassWireError};
use crate::{CardPlacement, PageInput, PassCookie, VerifyRequest};

/// What the app asks the helper to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperCommand {
    /// Start or join a background check and answer request `id` when the check is passed.
    Verify(VerifyRequest),
    /// Start a check at the viewer's request and present its window.
    Present(VerifyRequest),
    /// Present an ongoing check for this host, if it still exists.
    Show {
        /// The site named by the viewer.
        host: String,
        /// A request belonging to the check the viewer saw.
        id: String,
    },
    /// Activate the shown check after the parent grants this helper foreground permission.
    Activate {
        /// Site of the shown check.
        host: String,
        /// Request associated with the viewer action.
        id: String,
    },
    /// Load the page of an ongoing check once more: the viewer took up the offer.
    LoadAgain {
        /// A request belonging to the check.
        id: String,
    },
    /// Retire a request after the provider or viewer cancels it.
    Cancel {
        /// The pending request to retire.
        id: String,
    },
    /// Run a silent, isolated-profile `WebViewResolver` request described in `resolve-<id>.txt`.
    Resolve {
        /// The resolve request id.
        id: String,
        /// The site's own clearance, when one is kept: the page opens with it, as a new tab would.
        clearance: Option<PassCookie>,
    },
    /// Stop an active or queued `WebViewResolver` request.
    CancelResolve {
        /// The resolve request id.
        id: String,
    },
    /// Where checks are shown from now on; before the first one every check has its own window.
    Card(CardPlacement),
    /// The viewer did something in the page the app draws on the card.
    Input(PageInput),
    /// Whether the log tells the checks that begin from now on in full.
    DetailedLog(bool),
    /// Close every window and exit.
    Quit,
}

/// What the helper reports back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperStatus {
    /// The window for the site is open and waits for the viewer.
    WindowOpen {
        /// The request waiting for this check.
        id: String,
        /// The site.
        host: String,
    },
    /// The site's challenge page runs out of the viewer's sight, or it went after their answer; nothing
    /// is asked of them now.
    Checking {
        /// The site.
        host: String,
        /// The request that owns the check.
        id: String,
    },
    /// The check is now on the card, in front of the viewer.
    Shown {
        /// The site.
        host: String,
        /// The request that owns the check.
        id: String,
    },
    /// The check does not go on without the viewer: all its pages are for them from now on.
    NeedsInput {
        /// The site.
        host: String,
        /// The pending request waiting for this check.
        id: String,
    },
    /// Whether nothing has happened for a while in the page on the card. It may be stuck, or its box
    /// may be waiting: only the viewer can tell, so they are offered to load it again.
    StandsStill {
        /// The site.
        host: String,
        /// The request that owns the check.
        id: String,
        /// False when something happened after all.
        is_still: bool,
    },
    /// The check was passed; the window is hidden and kept for browser fetches.
    Passed {
        /// The site.
        host: String,
        /// The completed request.
        id: String,
        /// The cookies and identity handed to the sidecar, so the app can keep them; None when there are
        /// none to keep (the browser was not challenged) or the line came from an older helper.
        issued: Option<IssuedPass>,
    },
    /// The check was not passed (closed, timed out, could not open).
    Failed {
        /// The site.
        host: String,
        /// The completed request.
        id: String,
        /// Why, for the viewer.
        reason: String,
    },
    /// A browser fetch was answered for the sidecar. The app never sees these requests (the helper
    /// answers them itself), so this is how it learns the helper is busy and must not be closed.
    Fetched {
        /// The site.
        host: String,
        /// The fetch request.
        id: String,
    },
    /// A `WebViewResolver` request completed (or failed because the browser runtime is missing).
    ResolveDone {
        /// The completed resolve id.
        id: String,
        /// True when the browser runtime was unavailable (`gone=true`).
        gone: bool,
        /// Optional failure reason.
        reason: Option<String>,
    },
}

fn field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

/// The line for `command`, newline included.
pub fn format_command(command: &HelperCommand) -> String {
    match command {
        HelperCommand::Verify(request) | HelperCommand::Present(request) => format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            if matches!(command, HelperCommand::Present(_)) {
                "present"
            } else {
                "verify"
            },
            field(&request.id),
            field(&request.host),
            field(&request.url),
            field(&request.method),
            u8::from(request.standalone)
        ),
        HelperCommand::Show { host, id } => format!("show\t{}\t{}\n", field(host), field(id)),
        HelperCommand::Activate { host, id } => {
            format!("activate\t{}\t{}\n", field(host), field(id))
        }
        HelperCommand::LoadAgain { id } => format!("load-again\t{}\n", field(id)),
        HelperCommand::Cancel { id } => format!("cancel\t{}\n", field(id)),
        HelperCommand::Resolve { id, clearance } => match clearance {
            None => format!("resolve\t{}\n", field(id)),
            Some(cookie) => format!("resolve\t{}\t{}\n", field(id), cookie.to_fields()),
        },
        HelperCommand::CancelResolve { id } => format!("cancel-resolve\t{}\n", field(id)),
        HelperCommand::Card(card) => format!("card\t{}\n", card.to_fields()),
        HelperCommand::Input(input) => format!("input\t{}\n", input.to_fields()),
        HelperCommand::DetailedLog(is_on) => format!("log\t{}\n", u8::from(*is_on)),
        HelperCommand::Quit => "quit\n".to_owned(),
    }
}

/// Reads a command line; None for anything else.
pub fn parse_command(line: &str) -> Option<HelperCommand> {
    let mut parts = line.trim_end_matches(['\n', '\r']).split('\t');
    match parts.next()? {
        "activate" => Some(HelperCommand::Activate {
            host: parts.next()?.into(),
            id: parts.next()?.into(),
        }),
        "quit" => Some(HelperCommand::Quit),
        "log" => Some(HelperCommand::DetailedLog(parts.next()? == "1")),
        "card" => CardPlacement::from_fields(parts).map(HelperCommand::Card),
        "input" => PageInput::from_fields(parts).map(HelperCommand::Input),
        "load-again" => Some(HelperCommand::LoadAgain {
            id: parts.next()?.to_owned(),
        }),
        "cancel" => Some(HelperCommand::Cancel {
            id: parts.next()?.to_owned(),
        }),
        "resolve" => Some(HelperCommand::Resolve {
            id: parts.next().filter(|id| !id.is_empty())?.to_owned(),
            clearance: PassCookie::from_fields(parts),
        }),
        "cancel-resolve" => Some(HelperCommand::CancelResolve {
            id: parts.next().filter(|id| !id.is_empty())?.to_owned(),
        }),
        "show" => Some(HelperCommand::Show {
            host: parts.next()?.to_owned(),
            id: parts.next()?.to_owned(),
        }),
        verb @ ("verify" | "present") => {
            let request = check_of(parts)?;
            Some(if verb == "present" {
                HelperCommand::Present(request)
            } else {
                HelperCommand::Verify(request)
            })
        }
        _ => None,
    }
}

/// The check a `verify` or `present` line asks for.
fn check_of<'a>(mut parts: impl Iterator<Item = &'a str>) -> Option<VerifyRequest> {
    let text = format!(
        "id={}\nhost={}\nurl={}\nmethod={}\n",
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?
    );
    let mut request = crate::parse_request(&text)?;
    request.standalone = parts.next() == Some("1");
    Some(request)
}

/// The line for `status`, newline included.
pub fn format_status(status: &HelperStatus) -> String {
    match status {
        HelperStatus::WindowOpen { host, id } => format!("open\t{}\t{}\n", field(host), field(id)),
        HelperStatus::Checking { host, id } => {
            format!("checking\t{}\t{}\n", field(host), field(id))
        }
        HelperStatus::Shown { host, id } => format!("shown\t{}\t{}\n", field(host), field(id)),
        HelperStatus::NeedsInput { host, id } => {
            format!("needs-input\t{}\t{}\n", field(host), field(id))
        }
        HelperStatus::StandsStill { host, id, is_still } => format!(
            "stands-still\t{}\t{}\t{}\n",
            field(host),
            field(id),
            u8::from(*is_still)
        ),
        HelperStatus::Passed { host, id, issued } => match issued {
            None => format!("passed\t{}\t{}\n", field(host), field(id)),
            Some(pass) => format!(
                "passed\t{}\t{}\t{}\n",
                field(host),
                field(id),
                field(&encode_pass(pass))
            ),
        },
        HelperStatus::Failed { host, id, reason } => {
            format!(
                "failed\t{}\t{}\t{}\n",
                field(host),
                field(id),
                field(reason)
            )
        }
        HelperStatus::Fetched { host, id } => format!("fetched\t{}\t{}\n", field(host), field(id)),
        HelperStatus::ResolveDone { id, gone, reason } => match reason {
            Some(reason) if !reason.is_empty() => format!(
                "resolved\t{}\t{}\t{}\n",
                field(id),
                u8::from(*gone),
                field(reason)
            ),
            _ => format!("resolved\t{}\t{}\n", field(id), u8::from(*gone)),
        },
    }
}

/// What one line of the helper's stdout is.
#[derive(Debug)]
pub enum StatusLine {
    /// A status.
    Status(HelperStatus),
    /// A `passed` line whose pass cannot be read. The request did pass (the helper has answered the
    /// sidecar); only the pass is not kept.
    PassUnreadable {
        /// The status, without its pass.
        status: HelperStatus,
        /// Why the pass was refused (never quotes the payload).
        reason: PassWireError,
    },
    /// Starts with a status word but is no valid status. It may hold a pass, so it is never logged as text.
    Malformed {
        /// The status word.
        verb: &'static str,
    },
    /// Anything else: the helper's own log output.
    Log,
}

/// The status words; a line starting with one of them is a status, valid or not.
const STATUS_VERBS: [&str; 9] = [
    "open",
    "checking",
    "shown",
    "needs-input",
    "stands-still",
    "passed",
    "fetched",
    "failed",
    "resolved",
];

/// Sorts one stdout line of the helper.
pub fn classify_status_line(line: &str) -> StatusLine {
    let mut parts = line.trim_end_matches(['\n', '\r']).split('\t');
    let Some(verb) = parts
        .next()
        .and_then(|word| STATUS_VERBS.into_iter().find(|known| *known == word))
    else {
        return StatusLine::Log;
    };
    if verb == "resolved" {
        return parse_resolved_line(parts);
    }
    let host = parts.next().filter(|host| !host.is_empty());
    let id = parts.next().filter(|id| !id.is_empty());
    let (Some(host), Some(id)) = (host, id) else {
        return StatusLine::Malformed { verb };
    };
    let (host, id) = (host.to_owned(), id.to_owned());
    match verb {
        "open" => StatusLine::Status(HelperStatus::WindowOpen { host, id }),
        "checking" => StatusLine::Status(HelperStatus::Checking { host, id }),
        "shown" => StatusLine::Status(HelperStatus::Shown { host, id }),
        "needs-input" => StatusLine::Status(HelperStatus::NeedsInput { host, id }),
        "stands-still" => StatusLine::Status(HelperStatus::StandsStill {
            host,
            id,
            is_still: parts.next() == Some("1"),
        }),
        "fetched" => StatusLine::Status(HelperStatus::Fetched { host, id }),
        "failed" => StatusLine::Status(HelperStatus::Failed {
            host,
            id,
            reason: parts.next().unwrap_or("not verified").to_owned(),
        }),
        _ => passed_line(host, id, parts.next()),
    }
}

fn parse_resolved_line<'a>(mut parts: impl Iterator<Item = &'a str>) -> StatusLine {
    let Some(id) = parts.next().filter(|id| !id.is_empty()) else {
        return StatusLine::Malformed { verb: "resolved" };
    };
    let gone = match parts.next() {
        Some("1") => true,
        Some("0") => false,
        _ => return StatusLine::Malformed { verb: "resolved" },
    };
    let reason = parts
        .next()
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    StatusLine::Status(HelperStatus::ResolveDone {
        id: id.to_owned(),
        gone,
        reason,
    })
}

fn passed_line(host: String, id: String, payload: Option<&str>) -> StatusLine {
    match payload.filter(|text| !text.is_empty()).map(decode_pass) {
        None => StatusLine::Status(HelperStatus::Passed {
            host,
            id,
            issued: None,
        }),
        Some(Ok(pass)) => StatusLine::Status(HelperStatus::Passed {
            host,
            id,
            issued: Some(pass),
        }),
        Some(Err(reason)) => StatusLine::PassUnreadable {
            status: HelperStatus::Passed {
                host,
                id,
                issued: None,
            },
            reason,
        },
    }
}

/// Reads a status line; None for anything else (the helper's own log lines, for example). A `passed`
/// line with an unreadable pass is still a pass of the check, without the pass.
pub fn parse_status(line: &str) -> Option<HelperStatus> {
    match classify_status_line(line) {
        StatusLine::Status(status) | StatusLine::PassUnreadable { status, .. } => Some(status),
        StatusLine::Malformed { .. } | StatusLine::Log => None,
    }
}

#[cfg(test)]
#[path = "helper_protocol_tests.rs"]
mod tests;
