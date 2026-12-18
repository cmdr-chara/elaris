// SPDX-License-Identifier: GPL-3.0-only

//! Window-level key routing, menu refresh and browser command execution.

use elaris_core::keybindings::{Chord, KeyBindings};
use elaris_ui::{FileDialogOptions, Key, KeyEvent, Tx};

use crate::app::{self, AppState};
use crate::browser::Browser;
use crate::tab::{Tab, TabId, TabSection};
use crate::ui;
pub(crate) use elaris_commands::{
    Conflict, Shortcut, chord_keycaps, chord_label, conflicts, owner, reserved_by, settings_list,
    title,
};

fn command_chord(event: &KeyEvent) -> Option<Chord> {
    let Key::Command(typed) = event.key else {
        return None;
    };
    Some(elaris_commands::typed_chord(
        typed,
        event.mods.shift,
        event.mods.alt,
    ))
}

/// Recording cannot express a separate Control modifier on macOS.
pub(crate) fn chord_of(event: &KeyEvent) -> Option<Chord> {
    if cfg!(target_os = "macos") && event.mods.ctrl {
        return None;
    }
    command_chord(event)
}

pub(crate) fn shortcut(event: &KeyEvent) -> Option<Shortcut> {
    elaris_commands::shortcut(command_chord(event)?)
}

/// Makes `overrides` the process's keymap and updates the menu bar's key equivalents. Returns
/// a message for each override that could not be used.
pub(crate) fn apply_keybindings(overrides: &KeyBindings) -> Vec<String> {
    // Parallel browser tests share the process keymap and must leave defaults installed.
    if cfg!(test) {
        return conflicts(overrides)
            .into_iter()
            .map(|issue| issue.message)
            .collect();
    }
    let issues = elaris_commands::install(overrides);
    #[cfg(target_os = "macos")]
    crate::platform::macos::menu::apply_key_equivalents();
    issues
}
/// Rune's hook for keys nothing focused took: runs the shortcut the key is, if any.
pub(crate) fn on_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape && state.browser.exit_web_fullscreen() {
        return true;
    }
    if event.key == Key::Escape
        && (crate::app::detach::cancel(state) || state.cancel_tab_transfer())
    {
        state.cancel_tab_drag();
        tx.animated();
        tx.motion(ui::TAB_REORDER_MOTION);
        return true;
    }
    if event.key == Key::Escape && ui::peek::dismiss(state, tx) {
        return true;
    }
    if crate::ui::tab_switcher::cycle_key(state, event, tx) {
        return true;
    }
    if event.key == Key::Escape
        && (state.tab_drag.is_dragging() || crate::app::cross_window_drag::clear(state.window_id))
    {
        state.cancel_tab_drag();
        tx.animated();
        tx.motion(ui::TAB_REORDER_MOTION);
        return true;
    }
    if event.key == Key::Escape
        && let Some(side) = state.split_picker_side()
    {
        state.browser.cancel_split_picker(side);
        tx.focus(ui::viewport::focus_key(&state.browser), false);
        tx.animated();
        return true;
    }
    // A menu sits over the find bar, so it closes first.
    if event.key == Key::Escape && crate::ui::components::menu::escape(state) {
        return true;
    }
    if event.key == Key::Escape && state.find_open {
        state.close_find(tx);
        return true;
    }
    if crate::ui::site_permissions::escape(state, event) {
        return true;
    }
    if event.key == Key::Escape && state.toolbar_customize.is_some() {
        state.close_toolbar_customize(tx);
        return true;
    }
    let Some(shortcut) = shortcut(event) else {
        return false;
    };
    dispatch(state, shortcut, tx);
    true
}

/// Runs a browser shortcut from either Rune's key hook or a native menu action.
pub(crate) fn dispatch(state: &mut AppState, shortcut: Shortcut, tx: &mut Tx) {
    dispatch_with_repeat(state, shortcut, tx.key_repeat(), tx);
}

/// Native menu actions can arrive without the originating key in the transaction.
pub(crate) fn dispatch_with_repeat(
    state: &mut AppState,
    shortcut: Shortcut,
    key_repeat: bool,
    tx: &mut Tx,
) {
    if ui::peek::dismiss(state, tx)
        && matches!(
            shortcut,
            Shortcut::Close | Shortcut::ClosePinnedTab | Shortcut::SleepTab
        )
    {
        return;
    }
    crate::ui::tab_switcher::finish(state, None, tx);
    match shortcut {
        Shortcut::NewWindow => crate::open_browser_window(),
        Shortcut::NewPrivateWindow => crate::open_private_browser_window(),
        Shortcut::NewTab => toggle_new_tab_omnibox(state, tx),
        Shortcut::OpenFile => open_file(tx),
        Shortcut::ReopenClosedTab => {
            if state.reopen_last_close(tx) {
                tx.focus(ui::viewport::focus_key(&state.browser), false);
            }
        }
        Shortcut::Close | Shortcut::ClosePinnedTab => {
            if state.omnibox.open {
                state.omnibox.close();
                tx.focus(ui::viewport::focus_key(&state.browser), false);
            } else if let Some(tab) = state.browser.active_tab().map(Tab::id) {
                if shortcut == Shortcut::ClosePinnedTab {
                    if key_repeat {
                        return;
                    }
                    state.forget_close_prompt();
                    state.close_now(tab);
                } else if state.confirm_close(tab, key_repeat, tx) {
                    state.close(tab);
                }
                if state.browser.active_tab().is_some() {
                    tx.focus(ui::viewport::focus_key(&state.browser), false);
                }
            } else if shortcut == Shortcut::Close {
                tx.close_window();
            }
        }
        Shortcut::SleepTab => {
            if tx.key_repeat() {
                return;
            }
            if let Some(tab) = state.browser.active_tab().map(Tab::id) {
                state.sleep_now(tab);
                if state.browser.active_tab().map(Tab::id) != Some(tab) {
                    tx.focus(ui::viewport::focus_key(&state.browser), false);
                }
            }
        }
        Shortcut::BackToPinnedPage => {
            if let Some(tab) = state
                .browser
                .active_tab()
                .filter(|tab| tab.pinned_page().is_some())
                .map(Tab::id)
            {
                state.reset_pinned(tab);
                tx.focus(ui::viewport::focus_key(&state.browser), false);
            }
        }
        // Private windows keep no pinned tabs, and a held key would pin and unpin in turn.
        Shortcut::TogglePin if state.browser.private || tx.key_repeat() => {}
        Shortcut::TogglePin => {
            if let Some(tab) = state.browser.active_tab() {
                let section = match tab.section() {
                    TabSection::Pinned => TabSection::Regular,
                    TabSection::Favourite | TabSection::Regular => TabSection::Pinned,
                };
                state.move_tab_to_section_animated(tab.id(), section, tx);
            }
        }
        // Command-Y is Redo while the omnibox is being typed in, as Control-Y is in every field.
        #[cfg(target_os = "macos")]
        Shortcut::OpenHistory if state.omnibox.open => {
            let text = state.omnibox.input.text.clone();
            state.omnibox.input.redo();
            if state.omnibox.input.text != text {
                crate::app::omnibox_input_change(state, tx);
            }
        }
        #[cfg(target_os = "macos")]
        Shortcut::OpenHistory if ui::viewport::redo(state, tx) => {}
        Shortcut::FocusOmnibox => focus_omnibox(state, tx),
        Shortcut::CopyAddress => copy_address(state, tx),
        Shortcut::Find => state.open_find(tx),
        Shortcut::FindNext | Shortcut::FindPrevious => {
            if !state.find_open {
                state.open_find(tx);
            }
            if let Some(tab) = state.find_tab {
                if shortcut == Shortcut::FindPrevious {
                    let _ = state.browser.find_previous(tab);
                } else {
                    let _ = state.browser.find_next(tab);
                }
                tx.focus(ui::FIND_INPUT, false);
            }
        }
        Shortcut::Back => state.with_active_tab(Browser::go_back),
        Shortcut::Forward => state.with_active_tab(Browser::go_forward),
        Shortcut::Reload => state.with_active_tab(Browser::reload),
        Shortcut::ReloadBypassingCache => state.with_active_tab(Browser::reload_bypassing_cache),
        Shortcut::ViewSource => state.with_active_tab(Browser::view_source),
        Shortcut::ZoomIn | Shortcut::ZoomOut | Shortcut::ResetZoom => {
            if let Some(id) = state.browser.active_tab().map(|tab| tab.id()) {
                let delta = match shortcut {
                    Shortcut::ZoomIn => 10,
                    Shortcut::ZoomOut => -10,
                    _ => 0,
                };
                state.change_page_zoom(id, delta);
            }
        }
        Shortcut::ToggleSidebar => ui::toggle_sidebar(state, tx),
        Shortcut::OpenSettings => app::open_settings(state, tx),
        Shortcut::OpenHistory => app::open_history(state, tx),
        Shortcut::OpenDownloads if !state.is_mini() => ui::toggle_downloads(state, tx),
        Shortcut::OpenDownloads => {}
        Shortcut::OpenShortcutCheatsheet => ui::toggle_shortcut_cheatsheet(state, tx),
        Shortcut::BookmarkPage => state.bookmark_active_tab_with_toast(tx),
        Shortcut::BookmarkAllTabs => state.bookmark_all_tabs(tx),
        Shortcut::OpenBookmarks => app::open_bookmarks(state, tx),
        Shortcut::SearchBookmarks => app::search_bookmarks(state, tx),
        Shortcut::OpenTaskManager => app::open_task_manager(state, tx),
        Shortcut::OpenPerformanceInspector => app::open_performance_inspector(state, tx),
        Shortcut::AddSplitPane => state.add_split_pane(false, tx),
        Shortcut::AddSplitPaneBelow => state.add_split_pane(true, tx),
        Shortcut::FocusNextPane => state.focus_pane(1, tx),
        Shortcut::FocusPreviousPane => state.focus_pane(-1, tx),
        Shortcut::MovePaneRight => state.move_active_pane(1, tx),
        Shortcut::MovePaneLeft => state.move_active_pane(-1, tx),
        Shortcut::PreviousSpace => state.switch_space_beside(-1, tx),
        Shortcut::NextSpace => state.switch_space_beside(1, tx),
        Shortcut::PreviousTab
        | Shortcut::NextTab
        | Shortcut::SelectTab(_)
        | Shortcut::SelectLastTab => {
            if let Some(tab) = target(&state.browser, shortcut) {
                state.activate(tab);
            }
        }
    }
}

pub(crate) fn open_file(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Open File".into(),
        ..Default::default()
    };
    tx.open_file(options, |state: &mut AppState, result, tx| match result {
        Ok(Some(path)) => {
            let url = elaris_core::address::file_url(&path);
            match state.browser.open_tab(&url) {
                Ok(tab) => {
                    state.omnibox.close();
                    state.activate(tab);
                    tx.focus(ui::viewport::focus_key(&state.browser), false);
                }
                Err(error) => {
                    elaris_core::log::warn!("commands", "cannot open the chosen file: {error}")
                }
            }
        }
        Ok(None) => {}
        Err(error) => elaris_core::log::warn!("commands", "file dialog failed: {error}"),
    });
}

/// The tab a tab-selecting shortcut picks.
fn target(browser: &Browser, shortcut: Shortcut) -> Option<TabId> {
    let active = || browser.active_tab().map(Tab::id);
    match shortcut {
        Shortcut::PreviousTab => browser.tab_beside(active()?, -1),
        Shortcut::NextTab => browser.tab_beside(active()?, 1),
        Shortcut::SelectTab(index) => browser.space_tabs().nth(index).map(Tab::id),
        Shortcut::SelectLastTab => browser.space_tabs().last().map(Tab::id),
        _ => None,
    }
}

/// Cmd+T shows the omnibox for a new tab, or hides it again, without making a tab: the tab is
/// created when an address is committed.
fn toggle_new_tab_omnibox(state: &mut AppState, tx: &mut Tx) {
    if state.omnibox.open {
        state.omnibox.close();
        tx.focus(ui::viewport::focus_key(&state.browser), false);
    } else {
        state.open_omnibox(crate::omnibox::Mode::New);
        tx.focus("omnibox-input", false);
    }
}

/// Opens the omnibox over the active page, whether or not the sidebar is shown.
fn focus_omnibox(state: &mut AppState, tx: &mut Tx) {
    state.open_omnibox(crate::omnibox::Mode::Current);
    tx.focus("omnibox-input", false);
}

/// Copies the address the omnibox shows, as the sidebar's copy button does, and confirms it.
fn copy_address(state: &mut AppState, tx: &mut Tx) {
    let address = state
        .browser
        .active_tab()
        .map(|tab| tab.url.as_str())
        .filter(|url| !url.is_empty() && *url != "about:blank")
        .map(str::to_owned);
    match address {
        Some(address) => state.toasts.copy_url(tx, &address),
        None => state.toasts.show(tx, "No address to copy"),
    }
}

#[cfg(test)]
mod tests {
    use elaris_ui::Mods;

    use super::*;
    #[test]
    fn text_input_is_never_a_command() {
        let typed = KeyEvent {
            key: Key::Text("t".into()),
            mods: Mods::default(),
        };
        assert_eq!(shortcut(&typed), None);
        assert_eq!(chord_of(&typed), None);
    }

    #[test]
    fn new_tab_shortcut_toggles_the_omnibox_without_making_a_tab() {
        let mut state = AppState::new(Some("example.com"));
        let original = state.browser.active_tab().unwrap().id();
        let address = state.browser.active_tab().unwrap().url.clone();

        dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
        assert_eq!(state.browser.tabs().len(), 1);
        assert!(state.omnibox.open);
        assert_eq!(state.omnibox.mode, crate::omnibox::Mode::New);
        assert_eq!(state.omnibox.input.text, "");

        dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
        assert_eq!(state.browser.tabs().len(), 1);
        assert!(!state.omnibox.open);

        dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
        dispatch(&mut state, Shortcut::Close, &mut Tx::default());
        assert!(!state.omnibox.open, "Close dismisses the omnibox first");
        assert_eq!(state.browser.tabs().len(), 1);
        assert_eq!(state.browser.active_tab().unwrap().id(), original);
        assert_eq!(state.browser.active_tab().unwrap().url, address);
    }

    #[test]
    fn an_address_committed_after_new_tab_opens_a_tab_and_keeps_the_page() {
        let mut state = AppState::new(Some("example.com"));
        let original = state.browser.active_tab().unwrap().id();
        let address = state.browser.active_tab().unwrap().url.clone();

        dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
        state
            .omnibox
            .input
            .replace_text("https://example.org/".to_owned());
        state.submit_omnibox();

        assert_eq!(state.browser.tabs().len(), 2);
        let active = state.browser.active_tab().unwrap();
        assert_ne!(active.id(), original);
        assert_eq!(active.url, "https://example.org/");
        assert_eq!(state.browser.tab(original).unwrap().url, address);
    }

    #[test]
    fn new_tab_shortcut_toggles_the_omnibox_of_a_window_without_tabs() {
        let mut state = AppState::new(None);
        assert!(state.browser.tabs().is_empty());

        for _ in 0..2 {
            dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
            assert!(state.omnibox.open);
            dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
            assert!(!state.omnibox.open);
        }
        dispatch(&mut state, Shortcut::NewTab, &mut Tx::default());
        state
            .omnibox
            .input
            .replace_text("https://example.org/".to_owned());
        state.submit_omnibox();
        assert_eq!(state.browser.tabs().len(), 1);
    }

    #[test]
    fn cmd_t_toggles_the_omnibox_off_and_on_while_its_field_has_focus() {
        use elaris_ui::{Env, Runtime};

        let mut state = AppState::new(Some("example.com"));
        state.open_omnibox(crate::omnibox::Mode::New);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.on_key = Some(crate::shortcuts::on_key);
        runtime.update(|_, tx| tx.focus("omnibox-input", false));
        runtime.frame(0.0);
        let cmd_t = KeyEvent {
            key: Key::Command('t'),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        };
        for expected in [false, true, false] {
            runtime.key(cmd_t.clone());
            runtime.frame(0.1);
            assert_eq!(runtime.state.omnibox.open, expected);
            assert_eq!(runtime.state.browser.tabs().len(), 1);
        }
    }

    #[test]
    fn copy_address_confirms_with_a_toast() {
        let mut state = AppState::new(Some("example.com"));
        dispatch(&mut state, Shortcut::CopyAddress, &mut Tx::default());
        let toast = &state.toasts.shown.last().unwrap().toast;
        assert_eq!(toast.message, "Copied address");
        assert!(toast.detail.is_some());

        let mut empty = AppState::new(Some("about:blank"));
        dispatch(&mut empty, Shortcut::CopyAddress, &mut Tx::default());
        assert_eq!(
            empty.toasts.shown.last().unwrap().toast.message,
            "No address to copy"
        );
    }

    #[test]
    fn sleep_tab_dispatch_moves_off_the_active_tab() {
        let mut state = AppState::new(Some("example.com"));
        let (engine, fake) = crate::engine::Engine::fake();
        state.browser.connect(engine);
        let background = state.browser.open_tab("https://example.org/").unwrap();
        let active = state.browser.active_tab().unwrap().id();
        fake.commands.try_iter().count();

        dispatch(&mut state, Shortcut::SleepTab, &mut Tx::default());
        assert_eq!(state.browser.active_tab().map(Tab::id), Some(background));
        assert!(
            fake.commands.try_iter().any(|command| command
                == crate::engine::Command::View(
                    active,
                    crate::engine::ViewCommand::Sleep {
                        memory_pressure: true,
                        force: true
                    }
                )),
            "the tab left behind is asked to sleep"
        );

        // With no active tab there is nothing to sleep.
        let mut blank = AppState::new(Some("example.com"));
        blank.browser.show_no_tab();
        dispatch(&mut blank, Shortcut::SleepTab, &mut Tx::default());
        assert!(blank.browser.active_tab().is_none());
    }

    #[test]
    fn sleep_tab_first_closes_an_open_peek() {
        use crate::browser::peek::PeekState;

        let mut state = AppState::new(Some("example.com"));
        let active = state.browser.active_tab().unwrap().id();
        state.browser.peek = Some(PeekState {
            extension: None,
            page: Tab::new(TabId::next(), "https://example.org/".into()),
            source: active,
            origin: [0.0, 0.0],
        });
        dispatch(&mut state, Shortcut::SleepTab, &mut Tx::default());
        assert!(state.browser.peek.is_none());
        assert_eq!(state.browser.active_tab().map(Tab::id), Some(active));
        assert!(
            !state.browser.tab(active).unwrap().engine.sleep_requested,
            "the first press only closes Peek"
        );
    }

    #[test]
    fn sleep_tab_ignores_key_repeat() {
        use elaris_ui::{Env, Runtime};

        let mut state = AppState::new(Some("example.com"));
        let (engine, fake) = crate::engine::Engine::fake();
        state.browser.connect(engine);
        let background = state.browser.open_tab("https://example.org/").unwrap();
        let active = state.browser.active_tab().unwrap().id();
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.on_key = Some(crate::shortcuts::on_key);
        runtime.frame(0.0);
        fake.commands.try_iter().for_each(drop);

        let sleep = KeyEvent {
            key: Key::Command('s'),
            mods: Mods {
                cmd: true,
                alt: true,
                ..Mods::default()
            },
        };
        runtime.key(sleep.clone());
        runtime.frame(0.0);
        assert_eq!(
            runtime.state.browser.active_tab().map(Tab::id),
            Some(background)
        );
        assert!(
            fake.commands.try_iter().any(|command| command
                == crate::engine::Command::View(
                    active,
                    crate::engine::ViewCommand::Sleep {
                        memory_pressure: true,
                        force: true
                    }
                )),
            "the first press sleeps the active tab"
        );

        // Holding the shortcut repeats the key without sleeping another tab.
        runtime.repeat_key(sleep);
        runtime.frame(0.0);
        assert_eq!(
            runtime.state.browser.active_tab().map(Tab::id),
            Some(background),
            "a repeat never sleeps the next tab"
        );
        assert!(
            fake.commands.try_iter().next().is_none(),
            "a repeat asks Ladybird for nothing"
        );
    }

    #[test]
    fn holding_close_does_not_confirm_its_own_prompt() {
        use elaris_ui::{Env, Runtime};

        let mut state = AppState::new(Some("example.com"));
        state.settings.pinned_close = elaris_core::settings::PinnedClose::Close;
        let pinned = state.browser.active_tab().unwrap().id();
        state
            .browser
            .move_tab_to(pinned, crate::tab::TabSection::Pinned, 0)
            .unwrap();
        state.browser.open_tab("https://example.org/").unwrap();
        state.activate(pinned);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.on_key = Some(crate::shortcuts::on_key);
        runtime.frame(0.0);

        let close = KeyEvent {
            key: Key::Command('w'),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        };
        runtime.key(close.clone());
        runtime.frame(0.0);
        runtime.repeat_key(close.clone());
        runtime.frame(0.0);
        assert!(
            runtime.state.browser.tab(pinned).is_some(),
            "a repeat never answers the prompt"
        );

        runtime.key(close);
        runtime.frame(0.0);
        assert!(
            runtime.state.browser.tab(pinned).is_none(),
            "a second press closes it"
        );
    }

    #[test]
    fn holding_close_for_good_closes_one_tab() {
        use elaris_ui::{Env, Runtime};

        let mut state = AppState::new(Some("example.com"));
        let pinned = state.browser.active_tab().unwrap().id();
        state
            .browser
            .move_tab_to(pinned, crate::tab::TabSection::Pinned, 0)
            .unwrap();
        let next = state.browser.open_tab("https://example.org/").unwrap();
        state.activate(pinned);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.on_key = Some(crate::shortcuts::on_key);
        runtime.frame(0.0);

        let close = KeyEvent {
            key: Key::Command('w'),
            mods: Mods {
                cmd: true,
                shift: true,
                ..Mods::default()
            },
        };
        runtime.key(close.clone());
        runtime.frame(0.0);
        assert!(runtime.state.browser.tab(pinned).is_none());
        runtime.repeat_key(close);
        runtime.frame(0.0);
        assert!(
            runtime.state.browser.tab(next).is_some(),
            "a repeat never closes the next tab"
        );
    }

    #[test]
    fn sleep_tab_without_a_change_keeps_omnibox_focus() {
        use elaris_ui::{Env, Runtime};

        let mut state = AppState::new(Some("example.com"));
        // The toolbar keeps the address bar focusable, so a stray refocus would leave it.
        state.settings.address_bar = elaris_core::settings::AddressBarPosition::Toolbar;
        let (engine, fake) = crate::engine::Engine::fake();
        state.browser.connect(engine);
        let background = state.browser.open_tab("https://example.org/").unwrap();
        let active = state.browser.active_tab().unwrap().id();
        state.open_omnibox(crate::omnibox::Mode::New);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.on_key = Some(crate::shortcuts::on_key);
        runtime.update(|_, tx| {
            tx.focus("omnibox-input", false);
        });
        runtime.frame(0.0);
        assert!(runtime.state.omnibox.open);
        assert!(
            runtime
                .elements()
                .iter()
                .any(|element| element.focused && element.key.as_deref() == Some("omnibox-input")),
            "the omnibox starts focused"
        );
        fake.commands.try_iter().for_each(drop);

        let sleep = KeyEvent {
            key: Key::Command('s'),
            mods: Mods {
                cmd: true,
                alt: true,
                ..Mods::default()
            },
        };
        // A private window sleeps nothing, so focus stays where it was.
        runtime.update(|state, _| state.browser.private = true);
        runtime.frame(0.0);
        fake.commands.try_iter().for_each(drop);
        runtime.key(sleep.clone());
        runtime.frame(0.0);
        assert_eq!(
            runtime.state.browser.active_tab().map(Tab::id),
            Some(active)
        );
        assert!(runtime.state.omnibox.open);
        assert!(
            runtime
                .elements()
                .iter()
                .any(|element| element.focused && element.key.as_deref() == Some("omnibox-input")),
            "a tab that sleeps nothing keeps omnibox focus"
        );
        assert!(
            fake.commands.try_iter().next().is_none(),
            "a private tab is left alone"
        );

        // Once the tab can sleep, the same shortcut moves on and refocuses.
        runtime.update(|state, _| state.browser.private = false);
        runtime.frame(0.0);
        fake.commands.try_iter().for_each(drop);
        runtime.key(sleep);
        runtime.frame(0.0);
        assert_eq!(
            runtime.state.browser.active_tab().map(Tab::id),
            Some(background)
        );
    }
}
