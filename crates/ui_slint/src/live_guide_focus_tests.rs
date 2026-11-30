use super::*;

const SIZES: GuideSizes = GuideSizes {
    groups: 3,
    channels: 4,
};

fn at(column: GuideColumn, group: usize, channel: usize) -> GuideFocus {
    GuideFocus {
        column,
        group,
        channel,
        button: PanelButton::Watch,
    }
}

#[test]
fn press_channels_down_and_up_choose_neighbours() {
    let (focus, action) = press(at(GuideColumn::Channels, 1, 1), GuideKey::Down, SIZES);
    assert_eq!((focus.channel, action), (2, GuideAction::ChannelChanged));
    let (focus, action) = press(focus, GuideKey::Up, SIZES);
    assert_eq!((focus.channel, action), (1, GuideAction::ChannelChanged));
}

#[test]
fn press_channels_down_at_the_end_stays() {
    let (focus, action) = press(at(GuideColumn::Channels, 1, 3), GuideKey::Down, SIZES);
    assert_eq!((focus.channel, action), (3, GuideAction::Moved));
}

#[test]
fn press_up_at_the_top_of_a_list_leaves_for_the_top_bar() {
    for column in [
        GuideColumn::Groups,
        GuideColumn::Channels,
        GuideColumn::Panel,
    ] {
        let (_, action) = press(at(column, 0, 0), GuideKey::Up, SIZES);
        assert_eq!(action, GuideAction::LeaveUp, "{column:?}");
    }
}

#[test]
fn press_groups_down_changes_group_and_starts_at_its_first_channel() {
    let (focus, action) = press(at(GuideColumn::Groups, 0, 3), GuideKey::Down, SIZES);
    assert_eq!(
        (focus.group, focus.channel, action),
        (1, 0, GuideAction::GroupChanged)
    );
}

#[test]
fn press_groups_down_on_the_last_group_stays() {
    let (focus, action) = press(at(GuideColumn::Groups, 2, 0), GuideKey::Down, SIZES);
    assert_eq!((focus.group, action), (2, GuideAction::Moved));
}

#[test]
fn press_left_and_right_walk_the_columns_and_buttons() {
    let start = at(GuideColumn::Groups, 1, 0);
    let (focus, _) = press(start, GuideKey::Right, SIZES);
    assert_eq!(focus.column, GuideColumn::Channels);
    let (focus, _) = press(focus, GuideKey::Right, SIZES);
    assert_eq!(
        (focus.column, focus.button),
        (GuideColumn::Panel, PanelButton::Watch)
    );
    let (focus, _) = press(focus, GuideKey::Right, SIZES);
    assert_eq!(focus.button, PanelButton::Favourite);
    let (focus, _) = press(focus, GuideKey::Left, SIZES);
    assert_eq!(focus.button, PanelButton::Watch);
    let (focus, _) = press(focus, GuideKey::Left, SIZES);
    assert_eq!(focus.column, GuideColumn::Channels);
    let (focus, _) = press(focus, GuideKey::Left, SIZES);
    assert_eq!(focus.column, GuideColumn::Groups);
}

#[test]
fn press_right_from_an_empty_group_stays_on_the_groups() {
    let empty = GuideSizes {
        groups: 3,
        channels: 0,
    };
    let (focus, _) = press(at(GuideColumn::Groups, 0, 0), GuideKey::Right, empty);
    assert_eq!(focus.column, GuideColumn::Groups);
}

#[test]
fn press_enter_watches_from_the_list_and_the_watch_button() {
    let (_, action) = press(at(GuideColumn::Channels, 0, 2), GuideKey::Enter, SIZES);
    assert_eq!(action, GuideAction::Watch);
    let (_, action) = press(at(GuideColumn::Panel, 0, 2), GuideKey::Enter, SIZES);
    assert_eq!(action, GuideAction::Watch);
}

#[test]
fn press_enter_on_the_favourite_button_toggles_it() {
    let focus = GuideFocus {
        button: PanelButton::Favourite,
        ..at(GuideColumn::Panel, 0, 2)
    };
    let (_, action) = press(focus, GuideKey::Enter, SIZES);
    assert_eq!(action, GuideAction::ToggleFavourite);
}

#[test]
fn press_favourite_key_works_anywhere_with_channels() {
    let (_, action) = press(at(GuideColumn::Groups, 0, 0), GuideKey::Favourite, SIZES);
    assert_eq!(action, GuideAction::ToggleFavourite);
    let empty = GuideSizes {
        groups: 1,
        channels: 0,
    };
    let (_, action) = press(at(GuideColumn::Channels, 0, 0), GuideKey::Favourite, empty);
    assert_eq!(action, GuideAction::Moved);
}

#[test]
fn guide_key_from_name_reads_the_window_names() {
    assert_eq!(GuideKey::from_name("favourite"), Some(GuideKey::Favourite));
    assert_eq!(GuideKey::from_name("back"), None);
}
