//! What the remote's keys do on the Guide list (`docs/LIVE_TV.md`): Left / Right move between
//! the groups, the channels and the panel's buttons; Up / Down move inside a list; Enter watches;
//! F marks a favourite. Pure: the bridge applies the answer.

/// The guide's three columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum GuideColumn {
    Groups,
    #[default]
    Channels,
    Panel,
}

impl GuideColumn {
    /// The column's number in `LiveGuide.focus-column`.
    pub(crate) fn index(self) -> i32 {
        match self {
            Self::Groups => 0,
            Self::Channels => 1,
            Self::Panel => 2,
        }
    }
}

/// The panel's buttons, left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PanelButton {
    #[default]
    Watch,
    Favourite,
}

impl PanelButton {
    /// The button's number in `LiveGuide.panel-button`.
    pub(crate) fn index(self) -> i32 {
        match self {
            Self::Watch => 0,
            Self::Favourite => 1,
        }
    }
}

/// A key the guide reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuideKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Favourite,
}

impl GuideKey {
    /// The key names the window sends (`nav-key`).
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "enter" => Some(Self::Enter),
            "favourite" => Some(Self::Favourite),
            _ => None,
        }
    }
}

/// Where the focus is on the guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct GuideFocus {
    pub(crate) column: GuideColumn,
    pub(crate) group: usize,
    pub(crate) channel: usize,
    pub(crate) button: PanelButton,
}

/// How many groups there are, and channels in the chosen group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GuideSizes {
    pub(crate) groups: usize,
    pub(crate) channels: usize,
}

/// What a key asks for, besides the new focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuideAction {
    /// The focus moved inside the guide (or stayed).
    Moved,
    /// Another group was chosen: show its channels.
    GroupChanged,
    /// Another channel was chosen: show it in the panel.
    ChannelChanged,
    Watch,
    ToggleFavourite,
    /// Up from the top of a list: the focus goes to the top bar.
    LeaveUp,
}

/// The focus after `key`, and what it asks for.
pub(crate) fn press(
    focus: GuideFocus,
    key: GuideKey,
    sizes: GuideSizes,
) -> (GuideFocus, GuideAction) {
    if key == GuideKey::Favourite {
        let action = if sizes.channels > 0 {
            GuideAction::ToggleFavourite
        } else {
            GuideAction::Moved
        };
        return (focus, action);
    }
    match focus.column {
        GuideColumn::Groups => press_in_groups(focus, key, sizes),
        GuideColumn::Channels => press_in_channels(focus, key, sizes),
        GuideColumn::Panel => press_in_panel(focus, key),
    }
}

fn press_in_groups(
    focus: GuideFocus,
    key: GuideKey,
    sizes: GuideSizes,
) -> (GuideFocus, GuideAction) {
    let to_channels = GuideFocus {
        column: GuideColumn::Channels,
        ..focus
    };
    match key {
        GuideKey::Up if focus.group == 0 => (focus, GuideAction::LeaveUp),
        GuideKey::Up => (
            moved_group(focus, focus.group - 1),
            GuideAction::GroupChanged,
        ),
        GuideKey::Down if focus.group + 1 < sizes.groups => (
            moved_group(focus, focus.group + 1),
            GuideAction::GroupChanged,
        ),
        GuideKey::Right | GuideKey::Enter if sizes.channels > 0 => {
            (to_channels, GuideAction::Moved)
        }
        _ => (focus, GuideAction::Moved),
    }
}

fn moved_group(focus: GuideFocus, group: usize) -> GuideFocus {
    GuideFocus {
        group,
        channel: 0,
        ..focus
    }
}

fn press_in_channels(
    focus: GuideFocus,
    key: GuideKey,
    sizes: GuideSizes,
) -> (GuideFocus, GuideAction) {
    let at_channel = |channel| GuideFocus { channel, ..focus };
    match key {
        GuideKey::Up if focus.channel == 0 => (focus, GuideAction::LeaveUp),
        GuideKey::Up => (at_channel(focus.channel - 1), GuideAction::ChannelChanged),
        GuideKey::Down if focus.channel + 1 < sizes.channels => {
            (at_channel(focus.channel + 1), GuideAction::ChannelChanged)
        }
        GuideKey::Left => (
            GuideFocus {
                column: GuideColumn::Groups,
                ..focus
            },
            GuideAction::Moved,
        ),
        GuideKey::Right if sizes.channels > 0 => (
            GuideFocus {
                column: GuideColumn::Panel,
                button: PanelButton::Watch,
                ..focus
            },
            GuideAction::Moved,
        ),
        GuideKey::Enter if sizes.channels > 0 => (focus, GuideAction::Watch),
        _ => (focus, GuideAction::Moved),
    }
}

fn press_in_panel(focus: GuideFocus, key: GuideKey) -> (GuideFocus, GuideAction) {
    let with_button = |button| GuideFocus { button, ..focus };
    match (key, focus.button) {
        (GuideKey::Up, _) => (focus, GuideAction::LeaveUp),
        (GuideKey::Left, PanelButton::Favourite) => {
            (with_button(PanelButton::Watch), GuideAction::Moved)
        }
        (GuideKey::Left, PanelButton::Watch) => (
            GuideFocus {
                column: GuideColumn::Channels,
                ..focus
            },
            GuideAction::Moved,
        ),
        (GuideKey::Right, _) => (with_button(PanelButton::Favourite), GuideAction::Moved),
        (GuideKey::Enter, PanelButton::Watch) => (focus, GuideAction::Watch),
        (GuideKey::Enter, PanelButton::Favourite) => (focus, GuideAction::ToggleFavourite),
        _ => (focus, GuideAction::Moved),
    }
}

#[cfg(test)]
#[path = "live_guide_focus_tests.rs"]
mod tests;
