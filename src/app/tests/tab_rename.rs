// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::engine::TabUpdate;
use crate::tab::TabSection;
use elaris_session::internal::{InternalPage, InternalRoute};
use elaris_ui::TextEdit;

const PAGE: &str = "https://mail.example/";

fn renamed(state: &mut AppState, tab: TabId, name: &str) {
    state.start_tab_rename(tab, &mut Tx::default());
    state.tab_name_input = TextEdit::new(name.to_owned());
    state.commit_tab_rename();
}

fn titled(url: &str, title: &str) -> (AppState, TabId) {
    let mut state = AppState::new(Some(url));
    let tab = state.browser.active_tab().unwrap().id();
    state
        .browser
        .tab_mut(tab)
        .unwrap()
        .update(TabUpdate::Title(title.into()));
    (state, tab)
}

#[test]
fn the_name_field_starts_on_the_shown_name_and_names_the_tab() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    state.start_tab_rename(tab, &mut Tx::default());
    let input = &state.tab_name_input;
    assert_eq!(input.text, "Inbox");
    assert_eq!((input.anchor, input.focus), (0, input.text.len()));

    let revision = state.browser.session_revision();
    state.tab_name_input = TextEdit::new(" Mail ".to_owned());
    state.commit_tab_rename();
    let found = state.browser.tab(tab).unwrap();
    assert_eq!((found.label(), found.title.as_str()), ("Mail", "Inbox"));
    assert_ne!(state.browser.session_revision(), revision);
    assert_eq!(state.renaming_tab, None);
}

#[test]
fn keeping_the_page_title_or_cancelling_names_nothing() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    renamed(&mut state, tab, "Inbox");
    assert_eq!(state.browser.tab(tab).unwrap().custom_title(), None);

    state.start_tab_rename(tab, &mut Tx::default());
    state.tab_name_input = TextEdit::new("Mail".to_owned());
    state.cancel_tab_rename();
    state.commit_tab_rename();
    assert_eq!(state.browser.tab(tab).unwrap().custom_title(), None);
}

#[test]
fn a_blank_name_gives_back_the_live_page_title() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    renamed(&mut state, tab, "Mail");
    state
        .browser
        .tab_mut(tab)
        .unwrap()
        .update(TabUpdate::Title("Inbox (2)".into()));
    assert_eq!(state.browser.tab(tab).unwrap().label(), "Mail");
    renamed(&mut state, tab, "   ");
    let found = state.browser.tab(tab).unwrap();
    assert_eq!((found.custom_title(), found.label()), (None, "Inbox (2)"));
}

#[test]
fn the_name_survives_navigation_internal_pages_and_a_pinned_reset() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    state
        .browser
        .move_tab_to(tab, TabSection::Pinned, 0)
        .unwrap();
    renamed(&mut state, tab, "Mail");
    state
        .browser
        .navigate(tab, "https://mail.example/deep")
        .unwrap();
    state
        .browser
        .navigate_internal(tab, InternalRoute::Page(InternalPage::Settings))
        .unwrap();
    assert_eq!(state.browser.tab(tab).unwrap().label(), "Mail");
    state
        .browser
        .navigate(tab, "https://other.example/")
        .unwrap();
    state.browser.reset_to_pinned_page(tab, true).unwrap();
    let found = state.browser.tab(tab).unwrap();
    assert_eq!((found.url.as_str(), found.label()), (PAGE, "Mail"));
    state.browser.force_sleep_tab(tab);
    state
        .browser
        .move_tab_to(tab, TabSection::Favourite, 0)
        .unwrap();
    assert_eq!(state.browser.tab(tab).unwrap().label(), "Mail");
}

#[test]
fn the_name_comes_back_with_a_reopened_tab_and_a_copied_folder() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    let other = state.browser.open_tab("https://other.example/").unwrap();
    renamed(&mut state, tab, "Mail");
    let folder = state.browser.create_folder(&[tab], "Work").unwrap();
    let (copy, _) = state.browser.duplicate_folder(folder).unwrap();
    let copied = state.browser.folder_tabs(copy).next().unwrap();
    assert_eq!(copied.custom_title(), Some("Mail"));

    state.activate(other);
    state.close(tab);
    let reopened = state.reopen_recently_closed(0).unwrap();
    let found = state.browser.tab(reopened).unwrap();
    assert_eq!((found.label(), found.title.as_str()), ("Mail", "Inbox"));
}

#[test]
fn the_session_keeps_the_name_apart_from_the_page_title() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    let pinned = state.browser.open_tab("https://news.example/").unwrap();
    state
        .browser
        .move_tab_to(pinned, TabSection::Pinned, 0)
        .unwrap();
    renamed(&mut state, tab, "Mail");
    renamed(&mut state, pinned, "News");
    let saved = state.session_snapshot();
    let bytes = elaris_session::encode(std::slice::from_ref(&saved), true).unwrap();
    let decoded = elaris_session::decode(&bytes).unwrap().unwrap();

    let mut restored = AppState::new(None);
    restored.restore_session(&decoded[0]);
    let names: Vec<_> = restored
        .browser
        .tabs()
        .iter()
        .map(|tab| (tab.custom_title(), tab.title.as_str()))
        .collect();
    assert!(names.contains(&(Some("Mail"), "Inbox")), "{names:?}");
    assert!(
        names.iter().any(|(name, _)| *name == Some("News")),
        "{names:?}"
    );

    renamed(&mut state, tab, "");
    renamed(&mut state, pinned, "");
    let cleared = state.session_snapshot();
    let bytes = elaris_session::encode(&[cleared], true).unwrap();
    assert!(!String::from_utf8(bytes).unwrap().contains("custom_title"));
}

#[test]
fn a_page_retitled_while_the_field_is_open_keeps_updating() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    state.start_tab_rename(tab, &mut Tx::default());
    state
        .browser
        .tab_mut(tab)
        .unwrap()
        .update(TabUpdate::Title("Inbox (2)".into()));
    state.commit_tab_rename();
    let found = state.browser.tab(tab).unwrap();
    assert_eq!((found.custom_title(), found.label()), (None, "Inbox (2)"));
}

#[test]
fn an_untitled_tab_starts_from_its_label_and_keeps_it_unnamed() {
    for (url, label) in [("about:blank", "New Tab"), (PAGE, "mail.example")] {
        let mut state = AppState::new(None);
        let tab = state.browser.open_tab(url).unwrap();
        state.start_tab_rename(tab, &mut Tx::default());
        assert_eq!(state.tab_name_input.text, label);
        state.commit_tab_rename();
        assert_eq!(state.browser.tab(tab).unwrap().custom_title(), None);
    }
}

#[test]
fn closing_the_tab_closes_its_name_field() {
    let (mut state, tab) = titled(PAGE, "Inbox");
    state.browser.open_tab("https://news.example/").unwrap();
    state.start_tab_rename(tab, &mut Tx::default());
    state.browser.close_tab(tab);
    crate::app::poll(&mut state, 0.0, &mut Tx::default());
    assert_eq!(state.renaming_tab, None);
    assert!(state.tab_name_input.text.is_empty());
}

mod ui {
    use elaris_ui::{Env, Ime, Key, KeyEvent, Mods, PointerPress, Runtime};

    use super::*;
    use crate::app::tab_rename::rename_key;

    fn runtime(state: AppState) -> Runtime<AppState> {
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1040.0, 640.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.frame(1.0);
        runtime
    }

    fn two_tabs() -> (AppState, TabId, TabId) {
        let (mut state, mail) = titled(PAGE, "Inbox");
        let news = state.browser.open_tab("https://news.example/").unwrap();
        (state, mail, news)
    }

    fn focused(runtime: &Runtime<AppState>) -> Option<String> {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn press(runtime: &mut Runtime<AppState>, key: Key) {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        runtime.frame(2.0);
    }

    fn click(runtime: &mut Runtime<AppState>, key: &str, times: usize) {
        let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("no {key}"));
        for _ in 0..times {
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
        }
        runtime.frame(1.5);
    }

    /// The focused element that draws its focus ring.
    fn ring(runtime: &Runtime<AppState>) -> Option<String> {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.focused && element.focus_visible)
            .and_then(|element| element.key)
    }

    /// Picks Rename Tab with the arrows and Return in the tab menu that has focus.
    fn pick_rename(runtime: &mut Runtime<AppState>) {
        let focused_label = |runtime: &Runtime<AppState>| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.focused)
                .and_then(|element| element.label)
        };
        for _ in 0..8 {
            if focused_label(runtime).as_deref() == Some("Rename Tab") {
                break;
            }
            press(runtime, Key::Down);
        }
        assert_eq!(focused_label(runtime).as_deref(), Some("Rename Tab"));
        press(runtime, Key::Enter);
        runtime.frame(2.1);
    }

    fn label(runtime: &Runtime<AppState>, tab: TabId) -> String {
        runtime.state.browser.tab(tab).unwrap().label().to_owned()
    }

    #[test]
    fn double_clicking_a_sidebar_tab_types_a_name_into_its_row() {
        let (state, mail, _) = two_tabs();
        let mut runtime = runtime(state);
        let row = format!("tab-{}", mail.raw());
        click(&mut runtime, &row, 1);
        assert_eq!(runtime.state.browser.active_tab().unwrap().id(), mail);
        assert_eq!(
            runtime.state.renaming_tab, None,
            "one click only shows the tab"
        );

        click(&mut runtime, &row, 2);
        assert_eq!(runtime.state.renaming_tab, Some(mail));
        assert_eq!(focused(&runtime), Some(rename_key(mail)), "not the page");
        runtime.ime(Ime::Commit("Mail".into()));
        press(&mut runtime, Key::Enter);
        assert_eq!(runtime.state.renaming_tab, None);
        assert_eq!(label(&runtime, mail), "Mail");
        assert!(runtime.find(&rename_key(mail)).is_none());
    }

    #[test]
    fn double_clicking_a_split_tab_keeps_focus_in_its_name_field() {
        let (mut state, mail, news) = two_tabs();
        state.activate(mail);
        state.place_split_tab(news, 1);
        let mut runtime = runtime(state);
        let row = format!("tab-{}", mail.raw());
        click(&mut runtime, &row, 1);
        assert_eq!(
            focused(&runtime).as_deref(),
            Some(crate::ui::viewport::focus_key(&runtime.state.browser)),
            "one click focuses the page"
        );

        click(&mut runtime, &row, 2);
        assert_eq!(runtime.state.renaming_tab, Some(mail));
        assert_eq!(focused(&runtime), Some(rename_key(mail)));
    }

    #[test]
    fn escape_keeps_the_name_and_leaving_the_field_saves_it() {
        let (state, mail, news) = two_tabs();
        let mut runtime = runtime(state);
        runtime.update(|state, tx| state.start_tab_rename(mail, tx));
        runtime.frame(1.2);
        runtime.ime(Ime::Commit("Junk".into()));
        press(&mut runtime, Key::Escape);
        assert_eq!(runtime.state.renaming_tab, None);
        assert_eq!(label(&runtime, mail), "Inbox");

        runtime.update(|state, tx| state.start_tab_rename(mail, tx));
        runtime.frame(2.2);
        runtime.ime(Ime::Commit("Mail".into()));
        click(&mut runtime, &format!("tab-{}", news.raw()), 1);
        assert_eq!(label(&runtime, mail), "Mail");
        assert_eq!(runtime.state.browser.active_tab().unwrap().id(), news);
    }

    #[test]
    fn clearing_the_field_gives_back_the_page_title() {
        let (mut state, mail, _) = two_tabs();
        renamed(&mut state, mail, "Mail");
        let mut runtime = runtime(state);
        runtime.update(|state, tx| state.start_tab_rename(mail, tx));
        runtime.frame(1.2);
        press(&mut runtime, Key::Backspace);
        press(&mut runtime, Key::Enter);
        let tab = runtime.state.browser.tab(mail).unwrap();
        assert_eq!((tab.custom_title(), tab.label()), (None, "Inbox"));
    }

    #[test]
    fn the_menu_key_on_a_focused_tab_reaches_rename() {
        let (state, mail, _) = two_tabs();
        let mut runtime = runtime(state);
        let row = format!("tab-{}", mail.raw());
        runtime.update(|_, tx| tx.focus(row.clone(), true));
        runtime.frame(1.2);
        assert_eq!(focused(&runtime), Some(row));
        press(&mut runtime, Key::ContextMenu);
        assert_eq!(
            focused(&runtime).as_deref(),
            Some("sidebar-context-menu-item0"),
            "the menu takes focus"
        );
        pick_rename(&mut runtime);
        assert_eq!(focused(&runtime), Some(rename_key(mail)));
        runtime.ime(Ime::Commit("Mail".into()));
        press(&mut runtime, Key::Enter);
        assert_eq!(label(&runtime, mail), "Mail");
    }

    #[test]
    fn escape_from_the_keyboard_tab_menu_returns_focus_to_the_tab() {
        let (state, mail, _) = two_tabs();
        let mut runtime = runtime(state);
        let row = format!("tab-{}", mail.raw());
        runtime.update(|_, tx| tx.focus(row.clone(), true));
        runtime.frame(1.2);
        press(&mut runtime, Key::ContextMenu);
        assert_eq!(
            focused(&runtime).as_deref(),
            Some("sidebar-context-menu-item0")
        );
        press(&mut runtime, Key::Escape);
        runtime.frame(2.5);
        assert!(runtime.state.context_menu().is_none());
        assert_eq!(focused(&runtime), Some(row));
    }

    #[test]
    fn the_menu_renames_an_icon_only_tab_in_a_card() {
        let (mut state, mail, _) = two_tabs();
        state
            .browser
            .move_tab_to(mail, TabSection::Favourite, 0)
            .unwrap();
        state.open_context_menu(Some(mail), PointerPress { x: 120.0, y: 160.0 });
        let mut runtime = runtime(state);
        let [x, y, w, h] = runtime
            .elements()
            .into_iter()
            .find(|element| {
                element.role == "menuitem" && element.label.as_deref() == Some("Rename Tab")
            })
            .expect("the tab menu offers Rename Tab")
            .rect;
        runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        runtime.frame(1.5);
        runtime.frame(1.6);
        assert!(runtime.find("tab-name-card").is_some());
        assert_eq!(focused(&runtime), Some(rename_key(mail)));
        runtime.ime(Ime::Commit("Mail".into()));
        press(&mut runtime, Key::Enter);
        assert_eq!(label(&runtime, mail), "Mail");
        assert!(runtime.find("tab-name-card").is_none());
    }

    #[test]
    fn a_rename_the_pointer_started_shows_no_focus_ring_once_it_closes() {
        for (case, end) in [
            ("plain", Key::Enter),
            ("plain", Key::Escape),
            ("folder", Key::Enter),
            ("split", Key::Enter),
        ] {
            let (mut state, mail, news) = two_tabs();
            match case {
                "folder" => {
                    state.browser.create_folder(&[mail, news], "Work").unwrap();
                }
                "split" => {
                    state.activate(mail);
                    state.place_split_tab(news, 1);
                }
                _ => {}
            }
            let mut runtime = runtime(state);
            click(&mut runtime, &format!("tab-{}", mail.raw()), 2);
            assert_eq!(focused(&runtime), Some(rename_key(mail)), "{case}");
            runtime.ime(Ime::Commit("Microfab".into()));
            press(&mut runtime, end.clone());
            runtime.frame(3.0);
            assert_eq!(runtime.state.renaming_tab, None, "{case}");
            assert_eq!(ring(&runtime), None, "{case} {end:?}");
        }
    }

    #[test]
    fn a_rename_the_keys_started_hands_focus_back_to_the_tab_with_its_ring() {
        for favourite in [false, true] {
            let (mut state, mail, _) = two_tabs();
            let row = if favourite {
                state
                    .browser
                    .move_tab_to(mail, TabSection::Favourite, 0)
                    .unwrap();
                format!("favourite-{}", mail.raw())
            } else {
                format!("tab-{}", mail.raw())
            };
            let mut runtime = runtime(state);
            runtime.update(|_, tx| tx.focus(row.clone(), true));
            runtime.frame(1.2);
            press(&mut runtime, Key::ContextMenu);
            pick_rename(&mut runtime);
            assert_eq!(focused(&runtime), Some(rename_key(mail)), "{row}");
            runtime.ime(Ime::Commit("Microfab".into()));
            press(&mut runtime, Key::Enter);
            runtime.frame(3.0);
            assert_eq!(label(&runtime, mail), "Microfab", "{row}");
            assert_eq!(ring(&runtime), Some(row));
        }
    }
}
