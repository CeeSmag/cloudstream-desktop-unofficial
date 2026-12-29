//! What the log says about a check's pages. Cookies are named at most, never quoted.

use cloudflare_bridge::{PassCookie, VerifyRequest};
use url::Url;

use crate::verification::{MainResponse, ObservedResponse};
use crate::viewer_need::Refusal;

/// What the browser's main response says: who wrote it (the declared body and whether the site
/// answered, not Cloudflare's gate), where a redirect leads and which cookies exist. The cookies of a
/// challenge page are looked at only once the check had a box: before that none are listed.
pub(crate) fn response(owner: &VerifyRequest, target: &Url, observed: &ObservedResponse) {
    let ObservedResponse {
        document,
        response,
        cookies,
    } = observed;
    let names: Vec<&str> = cookies.iter().map(PassCookie::name).collect();
    let redirect_origin = response
        .redirect
        .as_ref()
        .map(|url| url.origin().ascii_serialization());
    let leaves_origin = response.leaves_origin(target);
    tracing::debug!(
        id = %owner.id, ?document, status = response.status, challenged = response.challenge,
        body = ?response.body, site_answered = response.site_answered(),
        leaves_origin, ?redirect_origin, cookie_names = ?names, "verification main response"
    );
}

/// The site sent one more challenge after a page the viewer saw. The line tells a refusal by the site
/// (no new pass) from a pass that came and was not taken, and how the viewer's answer was heard of.
pub(crate) fn refusal(
    owner: &VerifyRequest,
    refusal: Refusal,
    response: &MainResponse,
    new_pass: Option<bool>,
) {
    let what = if refusal.is_of_an_answer() {
        "the site did not accept the answer to its check"
    } else {
        "the check loaded itself anew; no answer was heard of"
    };
    tracing::info!(
        host = %owner.host, refused = refusal.count, status = response.status,
        body = ?response.body, ?new_pass, after_box = ?refusal.after_box,
        after_tick = ?refusal.after_tick, after_press = ?refusal.after_press, "{what}"
    );
}
