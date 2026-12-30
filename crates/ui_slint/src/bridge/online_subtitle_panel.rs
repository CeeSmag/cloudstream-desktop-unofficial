//! The player's "Find subtitles online" list: what it shows, choosing a file, and choosing the title
//! when it is not sure which one it is. `online_subtitle_search` asks and remembers.

use std::time::Instant;

use app_services::PlaybackKind;
use core_model::SubtitleTrack;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::online_subtitle_list::{
    list_view, try_again_text, FileState, ListFacts, ListRow, ListView, Message,
};
use crate::ui_events::ReadySubtitleEvent;
use crate::{CloudStream, OnlineSubtitleItem, OnlineSubtitleList};

use super::bridge_context::BridgeContext;
use super::online_subtitle_search::{can_ask, search_all_languages};
use super::player_callbacks::report;
use super::player_feedback::show_feedback;
use super::session::Session;

const NO_LANGUAGE_TEXT: &str = "Choose a subtitle language first.";

/// `PlayerOverlay.open-panel` while the list is open.
pub(crate) const ONLINE_PANEL: i32 = 5;

pub(crate) fn wire_online_subtitle_list(ctx: &BridgeContext, ui: &CloudStream) {
    let list = ui.global::<OnlineSubtitleList>();
    let c = ctx.clone();
    list.on_opened(move || {
        c.session
            .borrow_mut()
            .online
            .forget_failures(Instant::now());
        refresh(&c);
    });
    let c = ctx.clone();
    list.on_retry(move || {
        c.session
            .borrow_mut()
            .online
            .forget_failures(Instant::now());
        refresh(&c);
    });
    let c = ctx.clone();
    list.on_pick(move |address| pick_file(&c, &address));
    let c = ctx.clone();
    list.on_pick_title(move |at| {
        if let Ok(at) = usize::try_from(at) {
            c.session.borrow_mut().choose_title(at);
        }
        refresh(&c);
    });
    let c = ctx.clone();
    list.on_other_title(move || {
        c.session.borrow_mut().unchoose_title();
        refresh(&c);
    });
}

/// Keeps the list in step while it is open; costs nothing while it is closed.
pub(crate) fn show_online_list(ctx: &BridgeContext, ui: &CloudStream) {
    let list = ui.global::<OnlineSubtitleList>();
    list.set_available(is_a_title(&ctx.session.borrow()));
    if ui.get_player_open_panel() != ONLINE_PANEL {
        return;
    }
    search_all_languages(ctx);
    let view = view_now(ctx);
    let chosen = {
        let mut session = ctx.session.borrow_mut();
        if session.online.shown.as_ref() == Some(&view) {
            return;
        }
        session.online.shown = Some(view.clone());
        session.chosen_title_name().unwrap_or_default()
    };
    list.set_chosen_title(chosen.into());
    show_view(&list, view);
}

/// Films and episodes only: a channel or a trailer has no subtitles of its own anywhere.
fn is_a_title(session: &Session) -> bool {
    session
        .target
        .as_ref()
        .is_some_and(|item| item.kind == PlaybackKind::Title)
}

fn view_now(ctx: &BridgeContext) -> ListView {
    let showing = ctx
        .services
        .playback
        .as_ref()
        .and_then(|playback| playback.shown_subtitle_file())
        .map(|file| file.url);
    let can_ask = can_ask(ctx);
    let session = ctx.session.borrow();
    let online = &session.online;
    let languages = session
        .subtitle_delivery
        .as_ref()
        .map(|delivery| delivery.languages())
        .unwrap_or_default();
    list_view(&ListFacts {
        searches: languages
            .iter()
            .map(|language| (*language, online.search_in(language)))
            .collect(),
        titles: online.titles(),
        can_ask,
        state_of: &|address| online.state_of(address, showing.as_deref()),
        now: Instant::now(),
    })
}

fn show_view(list: &OnlineSubtitleList<'_>, view: ListView) {
    let (mut titles, mut text, mut can_retry) = (Vec::new(), "", false);
    let failed;
    match view.message {
        Message::None => {}
        Message::NoLanguage => text = NO_LANGUAGE_TEXT,
        Message::NothingToAsk => text = "This episode has no number, so it can't be looked up.",
        Message::UnknownTitle => text = "thesubtitledb.org doesn't know this title.",
        Message::WhichTitle(names) => {
            text = "Which title is this?";
            titles = names;
        }
        Message::Failed(why, may_retry) => {
            failed = why;
            text = &failed;
            can_retry = may_retry;
        }
    }
    list.set_no_language(text == NO_LANGUAGE_TEXT);
    list.set_message(text.into());
    list.set_can_retry(can_retry);
    list.set_searching(view.is_searching);
    let titles: Vec<SharedString> = titles.into_iter().map(SharedString::from).collect();
    list.set_titles(ModelRc::new(VecModel::from(titles)));
    let mut rows: Vec<OnlineSubtitleItem> = view.rows.into_iter().map(item).collect();
    link_files(&mut rows);
    show_rows(list, rows);
}

fn item(row: ListRow) -> OnlineSubtitleItem {
    match row {
        ListRow::Language { name, note } => OnlineSubtitleItem {
            is_language: true,
            text: name.into(),
            note: note.into(),
            ..OnlineSubtitleItem::default()
        },
        ListRow::File {
            address,
            release,
            marks,
            is_doubtful,
            state,
        } => OnlineSubtitleItem {
            is_language: false,
            text: release.into(),
            note: marks.into(),
            is_doubtful,
            address: address.into(),
            is_showing: state == FileState::Showing,
            is_loading: state == FileState::Loading,
            state: state_text(state).into(),
            ..OnlineSubtitleItem::default()
        },
    }
}

/// Tells every line where the nearest file above and below it is, so the arrow keys pass over the
/// languages.
fn link_files(rows: &mut [OnlineSubtitleItem]) {
    let number = |at: usize| i32::try_from(at).unwrap_or(-1);
    let mut nearest = -1;
    for (at, row) in rows.iter_mut().enumerate() {
        row.file_above = nearest;
        nearest = if row.is_language { nearest } else { number(at) };
    }
    nearest = -1;
    for (at, row) in rows.iter_mut().enumerate().rev() {
        row.file_below = nearest;
        nearest = if row.is_language { nearest } else { number(at) };
    }
}

fn state_text(state: FileState) -> &'static str {
    match state {
        FileState::Offered => "",
        FileState::Loading => "Adding…",
        FileState::Added => "Added",
        FileState::Showing => "On",
        FileState::Failed => "Didn't load",
    }
}

/// Puts `rows` into the list in place: a new list would lose the viewer's place in it, and a click
/// they are in the middle of.
fn show_rows(list: &OnlineSubtitleList<'_>, rows: Vec<OnlineSubtitleItem>) {
    let model = list.get_rows();
    let Some(shown) = model
        .as_any()
        .downcast_ref::<VecModel<OnlineSubtitleItem>>()
    else {
        list.set_rows(ModelRc::new(VecModel::from(rows)));
        return;
    };
    let kept = rows.len();
    for (at, row) in rows.into_iter().enumerate() {
        match shown.row_data(at) {
            Some(known) if known == row => {}
            Some(_) => shown.set_row_data(at, row),
            None => shown.push(row),
        }
    }
    while shown.row_count() > kept {
        shown.remove(kept);
    }
}

fn refresh(ctx: &BridgeContext) {
    if let Some(ui) = ctx.window() {
        show_online_list(ctx, &ui);
    }
}

/// Turns the file at `address` on: at once when it was added before, else when it is downloaded.
fn pick_file(ctx: &BridgeContext, address: &str) {
    let ready = {
        let mut session = ctx.session.borrow_mut();
        let ready = session.online.ready_file(address).cloned();
        if ready.is_none() {
            session.fetch_chosen_file(address);
        }
        ready
    };
    if let Some(track) = ready {
        turn_on(ctx, &track);
    }
    refresh(ctx);
}

fn turn_on(ctx: &BridgeContext, track: &SubtitleTrack) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    let shown = playback.show_subtitle_file(track);
    let has_worked = shown.is_ok();
    report("subtitle file", shown);
    if let (Some(ui), true) = (ctx.window(), has_worked) {
        show_feedback(&ui, "subtitles", format!("{} is on", track.lang), None);
    }
}

/// An online file is ready and in the player's list: turns it on if the viewer chose it.
pub(crate) fn on_online_file_ready(ctx: &BridgeContext, ready: &ReadySubtitleEvent) {
    if !ctx.services.online_subtitles.owns(&ready.remote_url) {
        return;
    }
    let is_chosen = ctx.session.borrow_mut().online.note_ready(ready);
    if is_chosen {
        turn_on(ctx, &ready.track);
    }
    refresh(ctx);
}

/// An online file could not be made ready; says so if the viewer waits for it.
pub(crate) fn on_online_file_failed(ctx: &BridgeContext, address: &str) {
    let is_chosen = ctx.session.borrow_mut().online.note_failed(address);
    if let (Some(ui), true) = (ctx.window(), is_chosen) {
        let hint = ctx
            .services
            .online_subtitles
            .download_wait()
            .map_or_else(|| "Choose another one.".to_owned(), try_again_text);
        let text = format!("This subtitle didn't load. {hint}");
        show_feedback(&ui, "subtitles", text, None);
    }
    refresh(ctx);
}

#[cfg(test)]
#[path = "online_subtitle_panel_window_tests.rs"]
mod tests;
