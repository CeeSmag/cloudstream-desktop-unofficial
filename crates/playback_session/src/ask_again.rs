//! Asks the hosts of the open video, after its stream broke off, whether it can go on: the source
//! that played first, and only when that one gives nothing, the ones a fallback would come to. No
//! other host is ever asked, so "is the internet back?" is answered by the video's own sources.

use std::sync::Arc;

use app_services::{LinkHealth, StreamChecker, StreamResolver};
use core_model::PlayableLink;
use extension_repo::{RepoError, UreqProbe};

/// The sources to ask.
#[derive(Debug, Clone)]
pub struct SourcesToAsk {
    /// The one that broke off.
    pub playing: PlayableLink,
    /// The ones a fallback may come to, in that order.
    pub others: Vec<PlayableLink>,
}

/// What the hosts said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourcesAnswer {
    /// The source that broke off can be opened again.
    SameWorks,
    /// That one cannot, but the source at `url` works: the internet is there.
    OtherWorks {
        /// The address of the source that works.
        url: String,
        /// The first one's host was reached and refused the stream; else it was out of reach.
        is_refused: bool,
    },
    /// None works, or there is no connection at all.
    NoneWorks,
}

/// Asks one source after the other until one works. Stops when `is_wanted` says that nobody waits
/// for the answer any more.
pub fn ask_again(
    streams: &StreamResolver,
    sources: SourcesToAsk,
    is_wanted: &dyn Fn() -> bool,
) -> SourcesAnswer {
    let checker = streams.stream_checker(Arc::new(UreqProbe::default()));
    ask_with(&checker, sources, is_wanted)
}

fn ask_with(
    checker: &StreamChecker,
    mut sources: SourcesToAsk,
    is_wanted: &dyn Fn() -> bool,
) -> SourcesAnswer {
    let first = ask_one(checker, &mut sources.playing);
    let is_refused = match first {
        Ok(true) => return SourcesAnswer::SameWorks,
        Ok(false) => true,
        Err(_) => false,
    };
    for mut other in sources.others {
        if !is_wanted() {
            break;
        }
        match ask_one(checker, &mut other) {
            Ok(true) => {
                return SourcesAnswer::OtherWorks {
                    url: other.url,
                    is_refused,
                }
            }
            Ok(false) => {}
            // Two hosts out of reach: it is the connection, and asking on would only take time.
            Err(_) => break,
        }
    }
    SourcesAnswer::NoneWorks
}

/// Whether the stream works; an error when its host could not be reached.
fn ask_one(checker: &StreamChecker, link: &mut PlayableLink) -> Result<bool, RepoError> {
    let answer = checker.ask(link);
    let host = link.url.split('/').nth(2).unwrap_or_default();
    match &answer {
        Ok(LinkHealth::Broken(reason)) => tracing::debug!(host, %reason, "the source refuses"),
        Ok(LinkHealth::Working { .. }) => tracing::debug!(host, "the source answers"),
        Err(error) => tracing::debug!(host, %error, "the source is out of reach"),
    }
    answer.map(|health| health.is_working())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Mutex;

    use extension_repo::{HttpProbe, ProbeResponse};

    use super::*;

    const NO_CONNECTION: u16 = 0;

    /// Hosts that answer with the status in their name, and what was asked.
    #[derive(Default)]
    struct Hosts {
        asked: Mutex<Vec<String>>,
    }

    impl HttpProbe for Hosts {
        fn probe(&self, url: &str, _: &[(String, String)]) -> Result<ProbeResponse, RepoError> {
            self.asked.lock().expect("asked").push(url.to_owned());
            let status = url.rsplit('/').next().and_then(|code| code.parse().ok());
            let status = status.expect("a status in the address");
            if status == NO_CONNECTION {
                return Err(RepoError::Download {
                    url: "host".to_owned(),
                    reason: "no such host".to_owned(),
                });
            }
            Ok(ProbeResponse {
                status,
                head: b"#EXTM3U".to_vec(),
                ..ProbeResponse::default()
            })
        }
    }

    fn link(host: &str, status: u16) -> PlayableLink {
        PlayableLink {
            url: format!("https://{host}.test/{status}"),
            link_type: "M3U8".to_owned(),
            ..PlayableLink::default()
        }
    }

    /// The answer when the hosts of the sources behave as said, and how many were asked.
    fn answer(playing: u16, others: &[u16]) -> (SourcesAnswer, usize) {
        let hosts = Arc::new(Hosts::default());
        let checker = StreamChecker::new(Arc::clone(&hosts) as Arc<dyn HttpProbe>);
        let named = |(at, status): (usize, &u16)| link(&format!("other{at}"), *status);
        let sources = SourcesToAsk {
            playing: link("playing", playing),
            others: others.iter().enumerate().map(named).collect(),
        };
        let answer = ask_with(&checker, sources, &|| true);
        let asked = hosts.asked.lock().expect("asked").len();
        (answer, asked)
    }

    fn other(url: &str, is_refused: bool) -> SourcesAnswer {
        SourcesAnswer::OtherWorks {
            url: format!("https://{url}"),
            is_refused,
        }
    }

    #[test]
    fn ask_again_asks_nobody_else_while_the_source_that_played_works() {
        assert_eq!(answer(206, &[206]), (SourcesAnswer::SameWorks, 1));
    }

    #[test]
    fn ask_again_tells_a_host_that_refuses_from_one_out_of_reach() {
        let works = "other0.test/206";
        assert_eq!(answer(404, &[206]).0, other(works, true));
        assert_eq!(answer(NO_CONNECTION, &[206]).0, other(works, false));
    }

    #[test]
    fn ask_again_goes_past_a_source_that_refuses_but_not_past_a_second_one_out_of_reach() {
        let (found, asked) = answer(NO_CONNECTION, &[503, 206]);
        assert_eq!((found, asked), (other("other1.test/206", false), 3));
        let (found, asked) = answer(NO_CONNECTION, &[NO_CONNECTION, 206]);
        assert_eq!((found, asked), (SourcesAnswer::NoneWorks, 2));
        assert_eq!(answer(404, &[]).0, SourcesAnswer::NoneWorks);
    }

    #[test]
    fn ask_again_asks_no_further_host_once_nobody_waits_for_the_answer() {
        let hosts = Arc::new(Hosts::default());
        let checker = StreamChecker::new(Arc::clone(&hosts) as Arc<dyn HttpProbe>);
        let sources = SourcesToAsk {
            playing: link("playing", NO_CONNECTION),
            others: vec![link("other0", 503), link("other1", 206)],
        };
        let looks = Cell::new(0);
        let is_wanted = || looks.replace(looks.get() + 1) == 0;
        assert_eq!(
            ask_with(&checker, sources, &is_wanted),
            SourcesAnswer::NoneWorks
        );
        assert_eq!(hosts.asked.lock().expect("asked").len(), 2);
    }
}
