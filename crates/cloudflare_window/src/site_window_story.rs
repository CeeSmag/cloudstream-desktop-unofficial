//! What a check's window tells its story (`check_story`), if it has one.

use std::time::Instant;

use cloudflare_bridge::Outcome;

use super::SiteWindow;
use crate::check_story::{CheckStory, Place, Sight};

impl SiteWindow {
    /// Adds to the story; without the detailed log there is none and `add` never runs.
    pub(super) fn tell(&mut self, add: impl FnOnce(&mut CheckStory, Instant)) {
        if let Some(story) = self.story.as_mut() {
            add(story, Instant::now());
        }
    }

    pub(super) fn tell_start(&mut self) {
        if self.story.is_some() {
            let (sight, size) = (self.sight(), self.stage.window.inner_size());
            self.tell(|story, now| story.started(sight, (size.width, size.height), now));
        }
    }

    /// Says where the page is when that has changed.
    pub(crate) fn tell_sight(&mut self) {
        if self.story.is_some() {
            let sight = self.sight();
            self.tell(|story, now| story.is_at(sight, now));
        }
    }

    /// Ends the story with `outcome`.
    pub(super) fn tell_end(&mut self, outcome: &Outcome) {
        if let Some(mut story) = self.story.take() {
            story.ended(outcome, Instant::now());
        }
    }

    fn sight(&self) -> Sight {
        let place = if !self.stage.is_attached() {
            Place::OwnWindow
        } else if self.stage.is_shown() && !self.stage.is_out_of_view() {
            Place::OnCard
        } else {
            Place::OutOfSight
        };
        Sight {
            place,
            is_hidden: !self.is_revealed,
        }
    }
}
