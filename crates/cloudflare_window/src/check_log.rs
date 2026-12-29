//! What the ordinary log says of an answer the site did not take. The detailed one has `check_story`.

use cloudflare_bridge::VerifyRequest;

use crate::verification::MainResponse;
use crate::viewer_need::Refusal;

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
