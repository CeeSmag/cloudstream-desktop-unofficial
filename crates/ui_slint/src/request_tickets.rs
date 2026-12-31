//! Which background answer is still wanted.
//!
//! Home, search, Browse, a title page and the opening of a video run on worker threads and can be
//! replaced while they run: the viewer picks another provider, types a new search, clicks a second
//! title, or opens another video. Without a check, the older answer could land last and win (an old
//! title page reopening after it was closed, the first of two opened videos starting to play).
//! Every request gets a ticket; an answer is shown only while its ticket is the newest of its kind.

/// The kinds of request that replace each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestKind {
    Home,
    HomePreview,
    HomeSection,
    Search,
    Browse,
    Details,
    Open,
    /// Online skip times of the playing stream.
    Skips,
    /// The plugin settings dialog: reading a plugin's settings, or saving them.
    PluginSettings,
    /// The description of the channel chosen on the live guide.
    ChannelInfo,
    /// Finding the stream data of a channel to watch (guide, or zapping in the player).
    ChannelOpen,
    /// Finding the streams of the open title page's trailers.
    Trailers,
    /// Reading what was watched of the open title page's title, after the player.
    WatchedState,
    /// Background data-only warm-up of Layer 2 (`N-1`) after returning from Layer 4 to Layer 3.
    PagePreload,
    /// The lines of the subtitle that shows, to choose one from.
    SubtitleLines,
    /// Looking for the open video's subtitles online.
    OnlineSubtitles,
    /// Reading the repositories and the plugins they offer.
    ExtensionsCatalog,
    /// Asking the open video's sources whether they answer again (`stream_recovery`).
    AskSources,
}

/// Names one request; answers carry it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ticket {
    kind: RequestKind,
    generation: u64,
}

impl Ticket {
    /// The kind of request this ticket belongs to.
    pub(crate) fn kind(self) -> RequestKind {
        self.kind
    }
}

/// The newest generation of each kind.
#[derive(Debug, Default)]
pub(crate) struct RequestTickets {
    home: u64,
    home_preview: u64,
    home_section: u64,
    search: u64,
    browse: u64,
    details: u64,
    open: u64,
    skips: u64,
    plugin_settings: u64,
    channel_info: u64,
    channel_open: u64,
    trailers: u64,
    watched_state: u64,
    page_preload: u64,
    subtitle_lines: u64,
    online_subtitles: u64,
    extensions_catalog: u64,
    ask_sources: u64,
}

impl RequestTickets {
    fn generation_mut(&mut self, kind: RequestKind) -> &mut u64 {
        match kind {
            RequestKind::Home => &mut self.home,
            RequestKind::HomePreview => &mut self.home_preview,
            RequestKind::HomeSection => &mut self.home_section,
            RequestKind::Search => &mut self.search,
            RequestKind::Browse => &mut self.browse,
            RequestKind::Details => &mut self.details,
            RequestKind::Open => &mut self.open,
            RequestKind::Skips => &mut self.skips,
            RequestKind::PluginSettings => &mut self.plugin_settings,
            RequestKind::ChannelInfo => &mut self.channel_info,
            RequestKind::ChannelOpen => &mut self.channel_open,
            RequestKind::Trailers => &mut self.trailers,
            RequestKind::WatchedState => &mut self.watched_state,
            RequestKind::PagePreload => &mut self.page_preload,
            RequestKind::SubtitleLines => &mut self.subtitle_lines,
            RequestKind::OnlineSubtitles => &mut self.online_subtitles,
            RequestKind::ExtensionsCatalog => &mut self.extensions_catalog,
            RequestKind::AskSources => &mut self.ask_sources,
        }
    }

    fn generation(&self, kind: RequestKind) -> u64 {
        match kind {
            RequestKind::Home => self.home,
            RequestKind::HomePreview => self.home_preview,
            RequestKind::HomeSection => self.home_section,
            RequestKind::Search => self.search,
            RequestKind::Browse => self.browse,
            RequestKind::Details => self.details,
            RequestKind::Open => self.open,
            RequestKind::Skips => self.skips,
            RequestKind::PluginSettings => self.plugin_settings,
            RequestKind::ChannelInfo => self.channel_info,
            RequestKind::ChannelOpen => self.channel_open,
            RequestKind::Trailers => self.trailers,
            RequestKind::WatchedState => self.watched_state,
            RequestKind::PagePreload => self.page_preload,
            RequestKind::SubtitleLines => self.subtitle_lines,
            RequestKind::OnlineSubtitles => self.online_subtitles,
            RequestKind::ExtensionsCatalog => self.extensions_catalog,
            RequestKind::AskSources => self.ask_sources,
        }
    }

    /// A new request of `kind`: every earlier ticket of that kind is stale from now on.
    pub(crate) fn issue(&mut self, kind: RequestKind) -> Ticket {
        let generation = self.generation_mut(kind);
        *generation += 1;
        Ticket {
            kind,
            generation: *generation,
        }
    }

    /// The viewer abandoned `kind` (closed the page or the player): no earlier answer is shown.
    pub(crate) fn cancel(&mut self, kind: RequestKind) {
        *self.generation_mut(kind) += 1;
    }

    /// True when `ticket`'s answer is still wanted.
    pub(crate) fn is_current(&self, ticket: Ticket) -> bool {
        self.generation(ticket.kind) == ticket.generation
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn is_current_newer_request_makes_older_stale() {
        let mut tickets = RequestTickets::default();
        let first = tickets.issue(RequestKind::Details);
        let second = tickets.issue(RequestKind::Details);
        assert!(!tickets.is_current(first));
        assert!(tickets.is_current(second));
    }

    #[test]
    fn is_current_kinds_do_not_affect_each_other() {
        let mut tickets = RequestTickets::default();
        let home = tickets.issue(RequestKind::Home);
        tickets.issue(RequestKind::Search);
        tickets.cancel(RequestKind::Open);
        assert!(tickets.is_current(home));
    }

    #[test]
    fn is_current_skip_times_of_a_replaced_stream_are_dropped() {
        // Stream A's lookup is slow; the viewer switches to stream B, whose lookup starts.
        let mut tickets = RequestTickets::default();
        let stream_a = tickets.issue(RequestKind::Skips);
        let stream_b = tickets.issue(RequestKind::Skips);
        tickets.issue(RequestKind::Open);
        assert!(!tickets.is_current(stream_a), "A's late answer is dropped");
        assert!(
            tickets.is_current(stream_b),
            "opening steps do not touch skip lookups"
        );
    }

    #[test]
    fn cancel_closed_page_answer_arriving_late_is_dropped() {
        // Title page opened, viewer closes it, the slow answer arrives afterwards.
        let mut tickets = RequestTickets::default();
        let opened = tickets.issue(RequestKind::Details);
        tickets.cancel(RequestKind::Details);
        assert!(!tickets.is_current(opened));
    }

    #[test]
    fn ticket_kind_matches_what_was_issued() {
        let mut tickets = RequestTickets::default();
        let open = tickets.issue(RequestKind::Open);
        assert_eq!(open.kind(), RequestKind::Open);
        assert!(tickets.is_current(open));
    }

    #[test]
    fn is_current_second_refresh_open_ticket_drops_the_first() {
        // Two Refresh clicks: the slower first OpenUpdate must not overwrite the newer list.
        let mut tickets = RequestTickets::default();
        let first = tickets.issue(RequestKind::Open);
        let second = tickets.issue(RequestKind::Open);
        let (answers, received) = mpsc::channel();
        let workers = [
            std::thread::spawn({
                let answers = answers.clone();
                move || answers.send((first, 1)).expect("send")
            }),
            std::thread::spawn({
                let answers = answers.clone();
                move || answers.send((second, 2)).expect("send")
            }),
        ];
        drop(answers);
        for worker in workers {
            worker.join().expect("worker");
        }
        let mut shown = None;
        while let Ok((ticket, generation)) = received.recv_timeout(Duration::from_secs(1)) {
            if tickets.is_current(ticket) {
                shown = Some(generation);
            }
        }
        assert_eq!(shown, Some(2));
    }

    #[test]
    fn is_current_answers_in_any_order_only_newest_request_is_shown() {
        // Workers answer 200 searches in a scrambled order; the screen must end on the last one.
        let mut tickets = RequestTickets::default();
        let issued: Vec<(Ticket, usize)> = (0..200)
            .map(|query| (tickets.issue(RequestKind::Search), query))
            .collect();
        let (answers, received) = mpsc::channel();
        let workers: Vec<_> = issued
            .chunks(25)
            .map(|chunk| {
                let (chunk, answers) = (chunk.to_vec(), answers.clone());
                std::thread::spawn(move || {
                    for (ticket, query) in chunk.into_iter().rev() {
                        answers.send((ticket, query)).expect("send");
                    }
                })
            })
            .collect();
        drop(answers);
        for worker in workers {
            worker.join().expect("worker");
        }
        let mut shown = None;
        while let Ok((ticket, query)) = received.recv_timeout(Duration::from_secs(1)) {
            if tickets.is_current(ticket) {
                assert!(shown.is_none(), "a second answer was shown");
                shown = Some(query);
            }
        }
        assert_eq!(shown, Some(199));
    }

    /// Channel picks or zaps in a burst: every press issues a ticket; the descriptions and stream
    /// data of the earlier channels answer in any order, from many workers.
    fn burst_of(kind: RequestKind, presses: usize) -> (RequestTickets, Vec<(Ticket, usize)>) {
        let mut tickets = RequestTickets::default();
        let issued = (0..presses)
            .map(|press| (tickets.issue(kind), press))
            .collect();
        (tickets, issued)
    }

    fn answers_in_scrambled_order(issued: Vec<(Ticket, usize)>) -> mpsc::Receiver<(Ticket, usize)> {
        let (answers, received) = mpsc::channel();
        let workers: Vec<_> = issued
            .chunks(16)
            .map(|chunk| {
                let (chunk, answers) = (chunk.to_vec(), answers.clone());
                std::thread::spawn(move || {
                    for (ticket, press) in chunk.into_iter().rev() {
                        answers.send((ticket, press)).expect("send");
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("worker");
        }
        received
    }

    #[test]
    fn is_current_channel_zap_burst_only_the_last_channel_opens() {
        for kind in [RequestKind::ChannelInfo, RequestKind::ChannelOpen] {
            let (tickets, issued) = burst_of(kind, 160);
            let received = answers_in_scrambled_order(issued);
            let opened: Vec<usize> = received
                .try_iter()
                .filter(|(ticket, _)| tickets.is_current(*ticket))
                .map(|(_, press)| press)
                .collect();
            assert_eq!(opened, [159], "{kind:?}");
        }
    }

    #[test]
    fn is_current_channel_info_delay_fires_after_a_newer_pick_is_skipped() {
        // Interleaving: pick A, pick B, then A's delay fires (must not load), then B's (loads).
        let mut tickets = RequestTickets::default();
        let first = tickets.issue(RequestKind::ChannelInfo);
        let second = tickets.issue(RequestKind::ChannelInfo);
        assert!(!tickets.is_current(first));
        assert!(tickets.is_current(second));
        // Zapping does not drop a description, nor a description a zap.
        let zap = tickets.issue(RequestKind::ChannelOpen);
        assert!(tickets.is_current(second));
        tickets.issue(RequestKind::ChannelInfo);
        assert!(tickets.is_current(zap));
    }

    #[test]
    fn is_current_home_preview_burst_only_keeps_newest_batch() {
        let (tickets, issued) = burst_of(RequestKind::HomePreview, 120);
        let received = answers_in_scrambled_order(issued);
        let kept: Vec<usize> = received
            .try_iter()
            .filter(|(ticket, _)| tickets.is_current(*ticket))
            .map(|(_, batch)| batch)
            .collect();
        assert_eq!(kept, [119]);
    }
}
