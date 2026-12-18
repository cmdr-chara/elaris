// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::omnibox;
use elaris_ui::Mods;

#[test]
fn starts_with_an_empty_window_without_an_about_blank_tab() {
    let state = AppState::new(None);
    assert!(state.browser.tabs().is_empty());
    assert!(!state.omnibox.open);
    assert_eq!(state.omnibox.input.text, "");
    assert_eq!(state.address_error, None);
}

#[test]
fn a_new_browser_window_starts_on_the_native_new_tab_page() {
    let first = AppState::new(Some("first.example"));
    let second = AppState::new_window();
    assert_ne!(first.window_id, second.window_id);
    assert!(first.browser.active_tab().is_some());
    assert_eq!(
        second.browser.active_tab().unwrap().url,
        elaris_session::internal::InternalPage::NewTab.address()
    );
    assert_eq!(second.browser.tabs().len(), 1);
    assert!(second.omnibox.open);
}
#[test]
fn blank_window_startup_does_not_create_a_web_tab() {
    let mut state = AppState::new(None);
    state.settings.set_startup(StartupMode::BlankWindow);
    state.open_start_page(None, None);
    assert!(state.browser.tabs().is_empty());
    assert!(!state.omnibox.open);
}

#[test]
fn url_windows_drop_the_startup_blank_tab() {
    let mut state = AppState::new_window();
    assert_eq!(state.browser.tabs().len(), 1);

    state.discard_startup_tab();
    assert!(state.browser.tabs().is_empty());

    state.make_private();
    state.browser.open_tab("https://private.example/").unwrap();
    assert_eq!(state.browser.tabs().len(), 1);
    assert_eq!(
        state.browser.active_tab().unwrap().url,
        "https://private.example/"
    );
    assert!(state.browser.private);
}

#[test]
fn reduced_motion_anchors_the_resized_omnibox_immediately() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.set_system_reduced_motion(true);
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);
    let panel = runtime
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("omnibox-panel"))
        .unwrap();
    assert_eq!(panel.rect, panel.target);
    let [x, y, width, _] = panel.rect;
    assert_eq!(
        (x + width / 2.0, y),
        (480.0, crate::ui::theme::OMNIBOX_TOP_OFFSET)
    );
}

#[test]
fn blank_window_startup_keeps_pinned_splits_parked() {
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    state.browser.open_tab("three.example").unwrap();
    for (index, tab) in [one, two].into_iter().enumerate() {
        state
            .browser
            .move_tab_to(tab, TabSection::Pinned, index)
            .unwrap();
    }
    state.browser.place_split(one, 0);
    state.browser.place_split(two, 1);
    let session = state.session_snapshot();
    assert!(session.split.is_some());

    let mut restored = AppState::new(None);
    restored.settings.set_startup(StartupMode::BlankWindow);
    restored.open_start_page(None, Some(&session));
    assert!(restored.browser.active_tab().is_none());
    assert!(restored.browser.split.is_none());
    let tab = restored.browser.tabs()[0].id();
    restored.activate(tab);
    let shown: Vec<_> = restored
        .browser
        .visible_tabs()
        .into_iter()
        .flatten()
        .map(|id| restored.browser.tab(id).unwrap().url.clone())
        .collect();
    assert_eq!(shown, ["https://one.example", "https://two.example"]);
}

#[test]
fn blank_window_startup_keeps_the_splits_of_pinned_tabs_parked() {
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let others: Vec<_> = ["two.example", "three.example", "four.example"]
        .into_iter()
        .map(|url| state.browser.open_tab(url).unwrap())
        .collect();
    let [two, three, four] = others[..] else {
        unreachable!()
    };
    let regular = state.browser.open_tab("five.example").unwrap();
    for tab in [one, two, three, four] {
        state
            .browser
            .move_tab_to(tab, crate::tab::TabSection::Pinned, 0)
            .unwrap();
    }
    state.browser.begin_split(one, 0);
    state.browser.place_split(two, 1);
    state.browser.begin_split(three, 0);
    state.browser.place_split(four, 1);
    state.activate(regular);
    let session = state.session_snapshot();
    assert!(session.split.is_some());
    assert_eq!(session.parked_splits.len(), 1);

    let mut restored = AppState::new(None);
    restored.settings.set_startup(StartupMode::BlankWindow);
    restored.open_start_page(None, Some(&session));
    assert_eq!(restored.browser.tabs().len(), 4);
    assert!(restored.browser.active_tab().is_none());
    assert!(restored.browser.split.is_none());
    assert_eq!(restored.browser.parked_splits.len(), 2);
    for tab in restored
        .browser
        .tabs()
        .iter()
        .map(|tab| tab.id())
        .collect::<Vec<_>>()
    {
        restored.activate(tab);
        assert_eq!(restored.browser.visible_tabs().iter().flatten().count(), 2);
    }
}
