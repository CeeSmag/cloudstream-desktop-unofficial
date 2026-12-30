//! What the ordinary log says of an answer the site did not take. The detailed one has `check_story`.

use cloudflare_bridge::VerifyRequest;

use crate::verification::MainResponse;
use crate::viewer_need::Refusal;

/// The site sent one more challenge after a page the viewer had pressed in. The line tells an answer
/// that brought no pass from a pass that came and was not taken.
pub(crate) fn refusal(
    owner: &VerifyRequest,
    refusal: Refusal,
    response: &MainResponse,
    has_new_pass: bool,
) {
    tracing::info!(
        host = %owner.host, refused = refusal.count, status = response.status,
        body = ?response.body, has_new_pass, after_press = ?refusal.after_press,
        "the site did not accept the answer to its check"
    );
}
