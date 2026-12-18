// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::{Key, KeyEvent, Tx};

use super::AppState;
mod poll;
#[cfg(feature = "ladybird-bridge")]
use crate::engine::Engine;
use crate::omnibox;
use crate::ui::viewport::focus_key;
use elaris_session::internal::InternalPage;
pub(crate) use poll::poll;

/// Connect worker notifications once Rune can schedule a poll.
pub(crate) fn start_workers(state: &mut AppState, waker: elaris_ui::Waker) {
    crate::engine::register_window_waker(state.window_id, waker.clone());
    #[cfg(all(feature = "update-preview", debug_assertions))]
    crate::ui::updates::start_preview();
    #[cfg(all(
        target_os = "macos",
        feature = "sparkle",
        not(all(feature = "update-preview", debug_assertions))
    ))]
    if !elaris_ui::is_headless() {
        elaris_updater::sparkle::start(
            env!("ELARIS_BUILD_VERSION"),
            env!("ELARIS_CHANNEL"),
            crate::engine::wake_all_windows,
        );
        let (checks, downloads) = elaris_updater::sparkle::preferences();
        if checks != state.settings.automatic_update_checks {
            elaris_updater::sparkle::toggle(true);
        }
        if downloads != state.settings.automatic_update_downloads {
            elaris_updater::sparkle::toggle(false);
        }
    }
    #[cfg(all(
        target_os = "linux",
        feature = "linux-updates",
        not(all(feature = "update-preview", debug_assertions))
    ))]
    if !elaris_ui::is_headless() {
        super::linux_updates::start(
            state.settings.automatic_update_checks,
            state.settings.automatic_update_downloads,
        );
    }
    state.images = elaris_ui::ImageCache::new(waker.clone());
    state.filter_file_import.set_waker(waker.clone());
    state.feedback.set_waker(waker.clone());
    state.custom_filter_validation.set_waker(waker.clone());
    // Rune's real-time replays call both the headless setup and the native ready hook.
    if std::mem::replace(&mut state.workers_started, true) {
        return;
    }
    if let Some(storage) = &state.storage {
        storage.set_notify(std::sync::Arc::new(crate::engine::wake_all_windows));
    }
    // List fonts after the first frame so the picker usually opens with them ready.
    super::fonts::scan();
    #[cfg(feature = "ladybird-bridge")]
    start_engine(state);
    #[cfg(all(windows, not(feature = "ladybird-bridge")))]
    if !elaris_ui::is_headless() && std::env::var_os("ELARIS_UI_ONLY").is_none() {
        if let Some(profile) = &state._profile {
            let engine =
                crate::platform::windows::connect(state.window_id, state.engine_owner(), profile);
            if let Some(tab) = state.browser.active_tab().map(|tab| tab.id()) {
                engine
                    .application()
                    .send(crate::engine::Command::GetContentBlockerLists(tab));
            }
            state.browser.connect(engine);
        } else {
            state.browser.fail("Cannot open the browser profile".into());
        }
    }
}

/// Ladybird starts on its own thread after Rune's first frame.
#[cfg(feature = "ladybird-bridge")]
fn start_engine(state: &mut AppState) {
    let Some(profile_dir) = state.profile_dir.clone() else {
        state.browser.fail(
            state
                .storage_error
                .clone()
                .unwrap_or_else(|| "Cannot locate the browser profile directory".to_owned()),
        );
        return;
    };
    crate::startup_perf::mark_once("ladybird_connection_requested");
    match Engine::start_shared(
        std::sync::Arc::new(crate::engine::wake_all_windows),
        profile_dir,
        state.engine_download_directory(),
    ) {
        Ok(engine) => {
            // The window's views belong to its profile and browsing mode, whichever others share
            // the engine.
            let owner = state.engine_owner();
            let lease = state._profile.as_ref().map(|profile| profile.lease());
            let engine = engine.owned_by(owner).leased_by(lease);
            engine.send(crate::engine::Command::SetPermissions(
                state.permission_store.clone(),
            ));
            for kind in elaris_core::permissions::PermissionKind::ALL {
                if state.permission_store.default_blocked(kind) {
                    engine.send(crate::engine::Command::SetPermissionDefault(kind, true));
                }
            }
            if let Some(tab) = state.browser.active_tab().map(|tab| tab.id()) {
                engine
                    .application()
                    .send(crate::engine::Command::GetContentBlockerLists(tab));
            }
            state.browser.connect(engine);
            crate::startup_perf::mark_once("browser_connected_to_engine");
            state.sync_engine_autoplay();
            // The engine starts from its own saved settings, so hand it the configured ones.
            state.sync_engine_content_blocking();
            state.sync_engine_force_dark();
        }
        Err(error) => state.browser.fail(error),
    }
}

/// Headless tooling has no native `on_ready`, so connect workers during Rune's setup callback.
pub(crate) fn setup_headless(state: &mut AppState, waker: elaris_ui::Waker) {
    if elaris_ui::is_headless() {
        start_workers(state, waker);
    }
}

/// A query was submitted from the focused omnibox.
pub(crate) fn submit_omnibox(state: &mut AppState, tx: &mut Tx) {
    if !state.omnibox.open || !state.omnibox.armed() {
        return;
    }
    let suggestions = state.suggestions();
    if let Some(suggestion) = suggestions.get(state.omnibox.selected).cloned() {
        state.choose_suggestion(suggestion, tx);
    } else if !matches!(
        state.omnibox.scope,
        omnibox::Scope::Commands | omnibox::Scope::Engine
    ) {
        state.submit_omnibox();
        if state.address_error.is_none() {
            state.omnibox.close();
            let key = if state.has_split_picker() {
                crate::ui::viewport::PICKER
            } else {
                focus_key(&state.browser)
            };
            tx.focus(key, false);
        }
    }
}

/// The sidebar launcher edits the current address.
pub(crate) fn open_from_launcher(state: &mut AppState, tx: &mut Tx) {
    state.open_omnibox(omnibox::Mode::Current);
    state.omnibox.from_compact_launcher = state.compact_toolbar();
    tx.focus("omnibox-input", false);
}

/// Opens the new-tab omnibox over the current page without creating a tab yet.
pub(crate) fn open_new_tab_omnibox(state: &mut AppState, tx: &mut Tx) {
    if state.mini {
        return;
    }
    state.open_omnibox(omnibox::Mode::New);
    tx.focus("omnibox-input", false);
}

pub(crate) fn search_bookmarks(state: &mut AppState, tx: &mut Tx) {
    state.open_bookmark_search();
    tx.focus("omnibox-input", false);
}

/// A new tab starts on Elaris's native blank page, with the omnibox ready to type.
pub(crate) fn new_tab(state: &mut AppState, tx: &mut Tx) {
    if state.mini {
        return;
    }
    if state.cancel_tab_drag() {
        tx.animated();
        tx.motion(crate::ui::TAB_REORDER_MOTION);
    }
    if let Err(error) = state.open_tab_in_front(InternalPage::NewTab.address()) {
        state.address_error = Some(error.to_string());
        return;
    }
    tx.animated();
    // The New Tab carries the omnibox with it, so it shows in this very call.
    state.sync_omnibox_tab();
    tx.focus("omnibox-input", false);
}

/// Opens the existing settings tab, or creates it once, and returns focus to the native page.
pub(crate) fn open_settings(state: &mut AppState, tx: &mut Tx) {
    state.dismiss_find();
    state.omnibox.close();
    state.address_error = None;
    let tab = state.settings_tab();
    state.activate_internal_tab(tab, tx);
    tx.focus(focus_key(&state.browser), false);
}

pub(crate) fn open_history(state: &mut AppState, tx: &mut Tx) {
    state.dismiss_find();
    state.omnibox.close();
    let tab = state
        .active_history_tab()
        .or_else(|| state.browser.internal_tab(InternalPage::History))
        .unwrap_or_else(|| {
            state
                .browser
                .open_tab(InternalPage::History.address())
                .expect("valid built-in History route")
        });
    state.activate_internal_tab(tab, tx);
    tx.focus(crate::ui::HISTORY_SEARCH, false);
}

pub(crate) fn open_privacy_notice(state: &mut AppState, tx: &mut Tx) {
    state.dismiss_find();
    state.omnibox.close();
    let tab = state
        .browser
        .internal_tab(InternalPage::Privacy)
        .unwrap_or_else(|| {
            state
                .browser
                .open_tab(InternalPage::Privacy.address())
                .expect("valid built-in Privacy route")
        });
    state.activate_internal_tab(tab, tx);
    tx.focus(focus_key(&state.browser), false);
}

/// Runs after each edit to the omnibox's text.
pub(crate) fn omnibox_input_change(state: &mut AppState, tx: &mut Tx) {
    tx.instant();
    state.omnibox.selected = 0;
    state.omnibox.selection_moved = false;
    state.omnibox_edited();
    state.request_history_search();
}

/// Keyboard input the omnibox uses before the text editor handles it.
pub(crate) fn omnibox_input_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::ui::tab_switcher::cycle_key(state, event, tx) {
        return true;
    }
    state.omnibox.settle_completion();
    let plain = event.mods == Default::default();
    match &event.key {
        // Escape first gives up the search engine, keeping the text, then closes.
        Key::Escape if state.omnibox.scope == omnibox::Scope::Engine => {
            state.leave_omnibox_scope(tx);
            true
        }
        Key::Escape => {
            state.omnibox.close();
            tx.focus(focus_key(&state.browser), false);
            true
        }
        // Tab, → and End accept an inline completion as typed.
        Key::Tab | Key::Right | Key::End if plain && state.omnibox.accept_completion() => {
            state.request_history_search();
            tx.animated();
            true
        }
        // Tab switches between searching everything and searching bookmarks.
        Key::Tab if plain => {
            let scope = state.omnibox.scope.toggled();
            state.omnibox.set_scope(scope);
            state.request_history_search();
            tx.animated();
            true
        }
        // Deleting past the start of an empty query leaves its scope. An engine is left from the
        // start of any query, since its keyword comes back before it.
        Key::Backspace
            if state.omnibox.scope != omnibox::Scope::All
                && (state.omnibox.input.text.is_empty()
                    || (state.omnibox.scope == omnibox::Scope::Engine
                        && state.omnibox.input.range() == (0, 0))) =>
        {
            state.leave_omnibox_scope(tx);
            true
        }
        Key::Up | Key::Down => {
            let count = state.suggestions().len();
            let direction = if event.key == Key::Up { -1 } else { 1 };
            state.omnibox.move_selection(count, direction);
            if count > 0 {
                tx.scroll_into_view(format!("omnibox-result-{}", state.omnibox.selected));
            }
            true
        }
        Key::Backspace | Key::Delete if state.omnibox.query().trim().is_empty() => {
            let Some(crate::omnibox::Suggestion {
                section: crate::omnibox::Section::Recent,
                action: crate::omnibox::Action::VisitRecent(url),
                ..
            }) = state.suggestions().get(state.omnibox.selected).cloned()
            else {
                return false;
            };
            state.remove_history_address(url);
            state.suggestion_cache.borrow_mut().take();
            state.omnibox.move_selection(state.suggestions().len(), 0);
            tx.animated();
            true
        }
        _ => false,
    }
}

pub(crate) fn on_window_focus(state: &mut AppState, focused: bool, tx: &mut Tx) {
    if focused {
        super::activate_window(state.window_id);
    }
    #[cfg(target_os = "macos")]
    crate::platform::macos::menu::set_active_window(state.window_id, focused);
    state.browser.set_window_focus(focused);
    state.poll_idle(tx);
    if !focused {
        state.spaces_ui.cancel_swipe();
        crate::ui::dismiss_tab_preview(state);
        crate::ui::tab_switcher::finish(state, None, tx);
    }
    #[cfg(target_os = "macos")]
    let deactivated = !focused && !crate::platform::macos::window::application_active();
    #[cfg(not(target_os = "macos"))]
    let deactivated = false;
    if deactivated {
        cancel_deactivated_drag(state, tx);
    } else if !focused && state.cancel_tab_drag() {
        tx.animated();
        tx.motion(crate::ui::TAB_REORDER_MOTION);
    }
}

pub(super) fn cancel_deactivated_drag(state: &mut AppState, tx: &mut Tx) -> bool {
    let changed =
        super::detach::cancel(state) | state.cancel_tab_transfer() | state.cancel_tab_drag();
    if changed {
        tx.animated();
        tx.motion(crate::ui::TAB_REORDER_MOTION);
    }
    changed
}

pub(crate) fn shut_down(state: &mut AppState, _: &mut Tx) {
    state.filter_file_import.cancel();
    #[cfg(target_os = "macos")]
    crate::platform::macos::drag_overlay::hide(state.window_id);
    super::detach::closing(state);
    super::cross_window_drag::clear(state.window_id);
    state.closing_tab_transfer();
    #[cfg(all(target_os = "linux", feature = "linux-updates"))]
    super::linux_updates::unregister_window(state.window_id);
    super::unregister_window(state.window_id);
    crate::engine::unregister_window_waker(state.window_id);
    if let Some(storage) = &state.storage {
        storage.history().forget_window(state.window_id);
    }
    #[cfg(target_os = "macos")]
    crate::platform::macos::menu::unregister_window(state.window_id);
    state.persist_session();
    state.clear_browsing_data_on_quit();
    state.browser.shut_down();
    if let Some(storage) = &state.storage
        && let Err(error) = storage.flush_on_close()
    {
        elaris_core::log::error!("lifecycle", "cannot flush storage on close: {error}");
        #[cfg(all(target_os = "linux", feature = "linux-updates"))]
        super::linux_updates::cancel_install();
    }
}

/// Reopen an existing queued window, or create a fresh one after the final window was closed.
pub(crate) fn on_reopen(_: &mut AppState, has_visible_windows: bool, _: &mut Tx) -> bool {
    if has_visible_windows {
        return false;
    }
    // A deliberately closed final macOS window was removed from the window registry. Create a
    // fresh Rune window on Dock activation; Rune then skips reopening its retained closed host.
    super::reopen_or_create_window();
    true
}

/// Saves the browser before Rune hides the last window but keeps the app available to reopen.
pub(crate) fn window_closed(state: &mut AppState, _: &mut Tx) {
    if state.window_was_closed || elaris_ui::quitting() {
        return;
    }
    state.filter_file_import.cancel();
    #[cfg(target_os = "macos")]
    crate::platform::macos::drag_overlay::hide(state.window_id);
    super::detach::closing(state);
    super::cross_window_drag::clear(state.window_id);
    state.closing_tab_transfer();
    #[cfg(all(target_os = "linux", feature = "linux-updates"))]
    super::linux_updates::unregister_window(state.window_id);
    super::unregister_window(state.window_id);
    crate::engine::unregister_window_waker(state.window_id);
    if state.browser.private && super::private_window_count() == 0 {
        // The engine resets the private session with its last view, discarding its downloads.
        state.browser.forget_private_downloads();
    }
    if let Some(storage) = &state.storage {
        storage.history().forget_window(state.window_id);
    }
    #[cfg(target_os = "macos")]
    crate::platform::macos::menu::unregister_window(state.window_id);
    state.persist_session();
    state.release_bookmark_fetches();
    state.browser.close_window_views();
    if !state.pending_detach
        && !state.merged_away
        && !state.mini
        && !state.browser.private
        && let Some(storage) = &state.storage
    {
        if state.profile_has_windows(state.window_profile()) {
            super::remove_window_session(&state.shared, state.window_id, storage);
        } else {
            super::save_closed_final_session(&state.shared, state.window_id, storage);
        }
    }
    state.window_was_closed = true;
    if let Some(storage) = &state.storage
        && let Err(error) = storage.queue_close_flush()
    {
        elaris_core::log::error!("lifecycle", "cannot queue the close flush: {error}");
    }
}
