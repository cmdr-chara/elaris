// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::browser::folders::Node;
use crate::engine::{Engine, FakeEngine, Update};
use crate::tab::{FolderId, TabSection};
use crate::toast::Toasts;
use elaris_ui::{Env, PointerPress, Runtime};

fn window(urls: &[&str]) -> (AppState, Vec<TabId>) {
    let mut state = AppState::new(Some("https://zero.example/"));
    let mut tabs = vec![state.browser.active_tab().unwrap().id()];
    tabs.extend(urls.iter().map(|url| state.browser.open_tab(url).unwrap()));
    (state, tabs)
}

fn many(count: usize) -> Vec<String> {
    (1..=count)
        .map(|n| format!("https://page{n}.example/"))
        .collect()
}

fn active(state: &AppState) -> Option<TabId> {
    state.browser.active_tab().map(Tab::id)
}

fn root(state: &AppState, section: TabSection) -> Vec<Node> {
    state.browser.section_root(section).to_vec()
}

fn folder_named(state: &AppState, name: &str) -> Option<FolderId> {
    state
        .browser
        .folders()
        .iter()
        .find(|folder| folder.name == name)
        .map(|folder| folder.id)
}

fn urls(state: &AppState, folder: FolderId) -> Vec<String> {
    state
        .browser
        .folder_tabs(folder)
        .map(|tab| tab.url.clone())
        .collect()
}

fn undo(state: &mut AppState) {
    let toast = state
        .toasts
        .shown
        .iter()
        .rev()
        .find(|shown| shown.toast.action.is_some())
        .expect("an Undo toast is up");
    let id = toast.id;
    Toasts::run_action(state, id, &mut Tx::default());
}

fn confirm_close(state: &mut AppState, folder: FolderId) {
    state.ask_delete_folder(folder, &mut Tx::default());
    assert_eq!(state.folder_close_prompt(), Some(folder));
    state.close_folder(folder, &mut Tx::default());
}

fn remember(state: &mut AppState, url: &str) {
    state.remember_closed(RecentlyClosedTab {
        url: url.to_owned(),
        title: url.to_owned(),
        section: TabSection::Regular,
        pinned_page: None,
        custom_title: None,
        folder: None,
        space: state.browser.active_space(),
        slot: 0,
        reopened: Default::default(),
        order: 0,
    });
}

#[test]
fn undo_brings_back_a_large_folder_with_its_subfolders_split_and_place() {
    let pages = many(12);
    let mut urls_in: Vec<&str> = pages.iter().map(String::as_str).collect();
    urls_in.push("https://after.example/");
    let (mut state, tabs) = window(&urls_in);
    let inside = &tabs[1..13];
    let folder = state.browser.create_folder(inside, "Work").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(folder), "Inner")
        .unwrap();
    state.move_tab_into_folder(inside[11], inner);
    let empty = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(inner), "Empty")
        .unwrap();
    state.browser.activate_tab(inside[2]);
    state.browser.place_split(inside[2], 0);
    state.browser.place_split(inside[3], 1);
    state.activate(tabs[0]);
    state.activate(inside[2]);
    for n in 0..5 {
        remember(&mut state, &format!("https://closed{n}.example/"));
    }
    let closed_before = state.recently_closed().to_vec();
    let root_before = root(&state, TabSection::Regular);
    let slot = root_before
        .iter()
        .position(|node| *node == Node::Folder(folder))
        .unwrap();
    let urls_before = urls(&state, folder);

    confirm_close(&mut state, folder);
    assert!(state.browser.folder(folder).is_none());
    assert!(state.browser.folder(inner).is_none());
    assert!(state.browser.folder(empty).is_none());
    assert!(inside.iter().all(|tab| state.browser.tab(*tab).is_none()));
    assert_eq!(state.browser.tabs().len(), 2);
    assert_eq!(state.folder_close_prompt, None);
    let toast = state.toasts.shown.last().unwrap();
    assert_eq!(
        toast.toast.message,
        "Deleted \u{201c}Work\u{201d} and 12 tabs"
    );
    assert!(state.browser.splits().all(|split| {
        split
            .panes()
            .iter()
            .flatten()
            .all(|tab| state.browser.tab(*tab).is_some())
    }));

    undo(&mut state);
    let copy = folder_named(&state, "Work").expect("the folder is back");
    assert_eq!(urls(&state, copy), urls_before);
    let root_after = root(&state, TabSection::Regular);
    assert_eq!(root_after.len(), root_before.len());
    assert_eq!(root_after[slot], Node::Folder(copy));
    let inner_copy = folder_named(&state, "Inner").unwrap();
    let empty_copy = folder_named(&state, "Empty").unwrap();
    assert_eq!(
        state.browser.parent_of(Node::Folder(inner_copy)),
        Some(copy)
    );
    assert_eq!(
        state.browser.parent_of(Node::Folder(empty_copy)),
        Some(inner_copy)
    );
    assert_eq!(urls(&state, empty_copy), Vec::<String>::new());
    assert_eq!(state.browser.tabs().len(), 14);
    let shown = state.browser.active_tab().unwrap();
    assert_eq!(shown.url, "https://page3.example/");
    let split = state.browser.split.expect("the split comes back on screen");
    let panes: Vec<String> = split
        .panes()
        .iter()
        .flatten()
        .map(|tab| state.browser.tab(*tab).unwrap().url.clone())
        .collect();
    assert_eq!(panes, ["https://page3.example/", "https://page4.example/"]);
    assert!(
        state
            .browser
            .folder_tabs(copy)
            .filter(|tab| tab.id() != shown.id())
            .all(|tab| tab.engine.deferred_load && !tab.engine.opened)
    );
    assert_eq!(
        state.recently_closed(),
        closed_before,
        "undo leaves exactly the reopen list it found"
    );
}

#[test]
fn undo_puts_a_subfolder_back_in_its_parent_or_at_the_root_when_the_parent_is_gone() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(folder), "Inner")
        .unwrap();
    state.move_tab_into_folder(tabs[2], inner);
    state.move_tab_into_folder(tabs[1], folder);

    confirm_close(&mut state, inner);
    assert_eq!(state.browser.folder_tabs(folder).count(), 1);
    undo(&mut state);
    let copy = folder_named(&state, "Inner").unwrap();
    assert_eq!(state.browser.parent_of(Node::Folder(copy)), Some(folder));

    confirm_close(&mut state, copy);
    state.ungroup_folder(folder);
    undo(&mut state);
    let copy = folder_named(&state, "Inner").unwrap();
    assert_eq!(state.browser.parent_of(Node::Folder(copy)), None);
    assert_eq!(
        root(&state, TabSection::Regular).last(),
        Some(&Node::Folder(copy))
    );
}

#[test]
fn a_pinned_folder_comes_back_pinned_with_its_pinned_pages() {
    let (mut state, tabs) = window(&["https://pin.example/", "https://other.example/"]);
    state
        .browser
        .move_tab_to(tabs[1], TabSection::Pinned, 0)
        .unwrap();
    let pinned_page = state.browser.tab(tabs[1]).unwrap().pinned_page().cloned();
    assert!(pinned_page.is_some());
    let folder = state.browser.create_folder(&[tabs[1]], "Pins").unwrap();
    confirm_close(&mut state, folder);
    assert!(state.browser.tab(tabs[1]).is_none());
    undo(&mut state);
    let copy = folder_named(&state, "Pins").unwrap();
    assert_eq!(state.browser.folder_section(copy), Some(TabSection::Pinned));
    let tab = state.browser.folder_tabs(copy).next().unwrap();
    assert_eq!(tab.section(), TabSection::Pinned);
    assert_eq!(tab.pinned_page().cloned(), pinned_page);
}

#[test]
fn a_mixed_split_is_not_brought_back_and_undo_leaves_the_tab_on_screen_alone() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    state.browser.activate_tab(tabs[0]);
    state.browser.place_split(tabs[0], 0);
    state.browser.place_split(tabs[1], 1);
    confirm_close(&mut state, folder);
    assert_eq!(
        active(&state),
        Some(tabs[0]),
        "the outside pane stays on screen"
    );
    assert!(state.browser.split.is_none());
    let other = state.browser.open_tab("https://later.example/").unwrap();
    state.activate(other);
    undo(&mut state);
    let copy = folder_named(&state, "Work").unwrap();
    let copies: Vec<TabId> = state.browser.folder_tabs(copy).map(Tab::id).collect();
    assert!(
        state
            .browser
            .splits()
            .all(|split| copies.iter().all(|tab| !split.contains(*tab)))
    );
    assert_eq!(
        active(&state),
        Some(other),
        "undo after moving on does not take the screen back"
    );
}

#[test]
fn closing_and_undoing_work_in_a_private_window() {
    let mut state = AppState::new_private_window_with_url("https://a.example/");
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("https://b.example/").unwrap();
    let folder = state.browser.create_folder(&[second], "Work").unwrap();
    confirm_close(&mut state, folder);
    assert!(state.browser.tab(second).is_none());
    assert!(state.browser.tab(first).is_some());
    undo(&mut state);
    let copy = folder_named(&state, "Work").unwrap();
    assert_eq!(urls(&state, copy), ["https://b.example/"]);
}

#[test]
fn closing_a_folder_that_holds_every_tab_opens_the_new_tab_omnibox() {
    let (mut state, tabs) = window(&["https://a.example/"]);
    let folder = state.browser.create_folder(&tabs, "All").unwrap();
    confirm_close(&mut state, folder);
    assert!(state.browser.tabs().is_empty());
    assert!(state.omnibox.open);
    undo(&mut state);
    assert_eq!(state.browser.tabs().len(), 2);
}

fn engine_window() -> (AppState, FakeEngine, Vec<TabId>, FolderId) {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    for tab in &tabs {
        state.browser.tab_mut(*tab).unwrap().engine.pending_load = None;
    }
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    fake.commands.try_iter().count();
    (state, fake, tabs, folder)
}

fn decide(state: &mut AppState, fake: &FakeEngine, tab: TabId, approved: bool) {
    fake.updates
        .send(Update::CloseDecision(tab, approved))
        .unwrap();
    let polled = state.browser.poll();
    state.poll_tab_close(&polled, &mut Tx::default());
}

#[test]
fn every_page_must_agree_before_anything_closes() {
    let (mut state, fake, tabs, folder) = engine_window();
    confirm_close(&mut state, folder);
    assert!(tabs.iter().all(|tab| state.browser.tab(*tab).is_some()));
    decide(&mut state, &fake, tabs[1], true);
    assert!(
        state.browser.tab(tabs[1]).is_some(),
        "nothing closes before the last page agrees"
    );
    decide(&mut state, &fake, tabs[2], true);
    assert!(state.browser.folder(folder).is_none());
    assert_eq!(state.browser.tabs().len(), 1);
    assert!(
        state
            .toasts
            .shown
            .iter()
            .any(|shown| shown.toast.action.is_some())
    );
}

#[test]
fn a_page_that_stays_or_a_changed_folder_closes_nothing() {
    let (mut state, fake, tabs, folder) = engine_window();
    confirm_close(&mut state, folder);
    decide(&mut state, &fake, tabs[1], true);
    decide(&mut state, &fake, tabs[2], false);
    assert!(tabs.iter().all(|tab| state.browser.tab(*tab).is_some()));
    assert!(state.browser.folder(folder).is_some());
    assert!(state.toasts.shown.is_empty());

    confirm_close(&mut state, folder);
    state.move_tab_out_of_folder(tabs[2]);
    decide(&mut state, &fake, tabs[1], true);
    decide(&mut state, &fake, tabs[2], true);
    assert!(tabs.iter().all(|tab| state.browser.tab(*tab).is_some()));
    assert!(state.browser.folder(folder).is_some());
    assert!(state.recently_closed().is_empty());
}

fn menu_window(state: AppState, folder: FolderId) -> Runtime<AppState> {
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        Env::new(false, 1.0),
    );
    open_menu(&mut runtime, folder);
    runtime
}

/// Opens `folder`'s menu and lets its rows settle.
fn open_menu(runtime: &mut Runtime<AppState>, folder: FolderId) {
    let point = PointerPress { x: 120.0, y: 160.0 };
    runtime.update(|state, _| state.open_folder_menu(folder, point));
    runtime.frame(0.016);
    runtime.frame(0.5);
}

fn click(runtime: &mut Runtime<AppState>, label: &str) {
    runtime.frame(0.0);
    let element = runtime
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("{label} is rendered"));
    let [x, y, w, h] = element.rect;
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.frame(0.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(0.0);
}

fn shows_text(runtime: &Runtime<AppState>, text: &str) -> bool {
    runtime
        .elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(text))
}

#[test]
fn deleting_an_empty_folder_asks_nothing() {
    let (mut state, _) = window(&[]);
    let empty = state
        .browser
        .create_empty_folder(TabSection::Regular, None, "Empty")
        .unwrap();
    let mut runtime = menu_window(state, empty);
    assert!(!shows_text(&runtime, "0 tabs"));
    click(&mut runtime, "Delete Folder");
    assert!(runtime.state.browser.folder(empty).is_none());
    assert_eq!(runtime.state.folder_close_prompt(), None);
}

#[test]
fn the_delete_prompt_counts_every_tab_and_subfolder_inside() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..2], "Reading").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(folder), "Papers")
        .unwrap();
    state.move_tab_into_folder(tabs[2], inner);
    let mut runtime = menu_window(state, folder);
    assert!(shows_text(&runtime, "2 tabs"));
    click(&mut runtime, "Delete Folder");
    assert_eq!(runtime.state.folder_close_prompt(), Some(folder));
    runtime.frame(0.0);
    assert!(shows_text(&runtime, "Delete \u{201c}Reading\u{201d}?"));
    assert!(shows_text(
        &runtime,
        "Its 2 tabs and 1 subfolder will be closed."
    ));
    click(&mut runtime, "Cancel");
    assert!(runtime.state.browser.folder(folder).is_some());
}

#[test]
fn dont_ask_again_skips_the_prompt_until_settings_turn_it_back_on() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let first = state.browser.create_folder(&tabs[1..2], "One").unwrap();
    let second = state.browser.create_folder(&tabs[2..], "Two").unwrap();
    let mut runtime = menu_window(state, first);
    click(&mut runtime, "Delete Folder");
    click(&mut runtime, "Don\u{2019}t ask again");
    click(&mut runtime, "Delete");
    assert!(runtime.state.browser.folder(first).is_none());
    assert!(!runtime.state.settings.confirm_folder_delete);

    open_menu(&mut runtime, second);
    click(&mut runtime, "Delete Folder");
    assert_eq!(runtime.state.folder_close_prompt(), None);
    assert!(runtime.state.browser.folder(second).is_none());

    let (mut state, tabs) = window(&["https://c.example/"]);
    state.settings.confirm_folder_delete = false;
    let third = state.browser.create_folder(&tabs[1..], "Three").unwrap();
    let mut runtime = menu_window(state, third);
    runtime.update(|state, _| state.set_confirm_folder_delete(true));
    open_menu(&mut runtime, third);
    click(&mut runtime, "Delete Folder");
    assert_eq!(runtime.state.folder_close_prompt(), Some(third));
}

#[test]
fn the_menu_dialog_and_toast_close_and_bring_back_the_folder() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    let mut runtime = menu_window(state, folder);
    click(&mut runtime, "Delete Folder");
    assert_eq!(runtime.state.folder_close_prompt(), Some(folder));
    assert!(runtime.state.browser.tab(tabs[1]).is_some());
    click(&mut runtime, "Delete");
    assert!(runtime.state.browser.folder(folder).is_none());
    assert_eq!(runtime.state.browser.tabs().len(), 1);
    click(&mut runtime, "Undo");
    let copy = folder_named(&runtime.state, "Work").unwrap();
    assert_eq!(
        urls(&runtime.state, copy),
        ["https://a.example/", "https://b.example/"]
    );
}

fn press(runtime: &mut Runtime<AppState>, key: elaris_ui::Key, shift: bool) {
    runtime.key(elaris_ui::KeyEvent {
        key,
        mods: elaris_ui::Mods {
            shift,
            ..elaris_ui::Mods::default()
        },
    });
    runtime.frame(0.0);
}

fn focused(runtime: &Runtime<AppState>) -> Option<String> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.label)
}

/// Shift-Tabs from the first control in the window round to the toasts, as the page keeps Tab, and presses Space twice.
fn undo_from_keyboard(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(|_, tx| tx.focus("toggle-sidebar", true));
    runtime.frame(0.0);
    press(&mut runtime, elaris_ui::Key::Tab, true);
    assert_eq!(focused(&runtime).as_deref(), Some("Undo"));
    assert!(runtime.state.toasts.held());
    press(&mut runtime, elaris_ui::Key::Text(" ".into()), false);
    press(&mut runtime, elaris_ui::Key::Text(" ".into()), false);
    runtime
}

#[test]
fn the_undo_button_takes_shift_tab_and_space_once() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    confirm_close(&mut state, folder);

    let runtime = undo_from_keyboard(state);
    let copy = folder_named(&runtime.state, "Work").expect("the folder is back");
    assert_eq!(
        urls(&runtime.state, copy),
        ["https://a.example/", "https://b.example/"]
    );
    assert_eq!(runtime.state.browser.tabs().len(), 3);
    assert!(!runtime.state.toasts.focused);
}

#[test]
fn the_keyboard_reaches_an_undo_hidden_behind_newer_notices() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    confirm_close(&mut state, folder);
    for n in 0..3 {
        state.toasts.show(&mut Tx::default(), format!("Copied {n}"));
    }

    let runtime = undo_from_keyboard(state);
    let copy = folder_named(&runtime.state, "Work").expect("the folder is back");
    assert_eq!(urls(&runtime.state, copy).len(), 2);
    assert_eq!(runtime.state.browser.tabs().len(), 3);
}

#[test]
fn undo_after_reopening_one_tab_builds_only_the_rest_and_leaves_that_tab_alone() {
    let (mut state, tabs) = window(&[
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
    ]);
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    remember(&mut state, "https://older.example/");
    let older = state.recently_closed().to_vec();
    confirm_close(&mut state, folder);

    let reopened = state.reopen_recently_closed(0).unwrap();
    assert_eq!(
        state.browser.tab(reopened).unwrap().url,
        "https://a.example/"
    );
    undo(&mut state);

    let copy = folder_named(&state, "Work").expect("the folder is back");
    assert_eq!(
        urls(&state, copy),
        ["https://b.example/", "https://c.example/"]
    );
    let a_tabs = state
        .browser
        .tabs()
        .iter()
        .filter(|tab| tab.url == "https://a.example/")
        .count();
    assert_eq!(a_tabs, 1, "the reopened tab is not built a second time");
    assert_eq!(state.browser.tab(reopened).unwrap().folder(), None);
    assert_eq!(
        active(&state),
        Some(reopened),
        "undo does not take the screen"
    );
    assert_eq!(state.recently_closed(), older);
}

#[test]
fn two_folders_approved_in_one_poll_both_get_an_undo() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    for tab in &tabs {
        state.browser.tab_mut(*tab).unwrap().engine.pending_load = None;
    }
    let first = state.browser.create_folder(&tabs[1..2], "First").unwrap();
    let second = state.browser.create_folder(&tabs[2..], "Second").unwrap();
    confirm_close(&mut state, first);
    confirm_close(&mut state, second);
    for tab in &tabs[1..] {
        fake.updates
            .send(Update::CloseDecision(*tab, true))
            .unwrap();
    }
    let polled = state.browser.poll();
    state.poll_tab_close(&polled, &mut Tx::default());
    assert!(state.browser.folder(first).is_none());
    assert!(state.browser.folder(second).is_none());
    let undos = state
        .toasts
        .shown
        .iter()
        .filter(|shown| shown.toast.action.is_some())
        .count();
    assert_eq!(undos, 2);

    undo(&mut state);
    undo(&mut state);
    assert!(folder_named(&state, "First").is_some());
    assert!(folder_named(&state, "Second").is_some());
    assert_eq!(state.browser.tabs().len(), 3);
}

fn three_pane_split_in_nested_folder() -> (AppState, Vec<TabId>, FolderId, FolderId) {
    let (mut state, tabs) = window(&[
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
    ]);
    let outer = state.browser.create_folder(&tabs[1..], "Outer").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(outer), "Inner")
        .unwrap();
    for tab in &tabs[1..] {
        state.move_tab_into_folder(*tab, inner);
    }
    state.set_split_view_limit(3);
    let mut split = crate::browser::split::Split::of(&tabs[1..], 0.5).unwrap();
    let mut rows = [0; crate::browser::split::MAX_PANES];
    rows[2] = 1;
    split.rows = Some(rows);
    state.browser.split = Some(split);
    state.activate(tabs[2]);
    (state, tabs, outer, inner)
}

#[test]
fn exiting_a_split_in_a_nested_folder_and_undoing_keeps_the_folder_and_split() {
    let (mut state, tabs, outer, inner) = three_pane_split_in_nested_folder();
    let before = state.browser.split.unwrap();
    state.exit_split_of(tabs[2], &mut Tx::default());
    assert!(state.browser.split.is_none());
    assert_eq!(
        urls(&state, inner).len(),
        3,
        "exiting leaves the tabs in the folder"
    );

    undo(&mut state);
    assert!(state.browser.split == Some(before));
    assert_eq!(active(&state), Some(tabs[2]));
    assert_eq!(state.browser.parent_of(Node::Folder(inner)), Some(outer));
    assert!(
        tabs[1..]
            .iter()
            .all(|tab| state.browser.tab(*tab).unwrap().folder() == Some(inner))
    );
}

#[test]
fn closing_a_folder_and_undoing_brings_back_its_split_with_rows() {
    let (mut state, tabs, outer, _) = three_pane_split_in_nested_folder();
    let urls_before = urls(&state, outer);
    confirm_close(&mut state, outer);
    assert!(state.browser.split.is_none());
    assert_eq!(state.browser.tabs().len(), 1);

    undo(&mut state);
    let copy = folder_named(&state, "Outer").unwrap();
    let inner = folder_named(&state, "Inner").unwrap();
    assert_eq!(state.browser.parent_of(Node::Folder(inner)), Some(copy));
    assert_eq!(urls(&state, copy), urls_before);
    let split = state.browser.split.expect("the split comes back on screen");
    let panes: Vec<String> = split
        .panes()
        .iter()
        .flatten()
        .map(|tab| state.browser.tab(*tab).unwrap().url.clone())
        .collect();
    assert_eq!(
        panes,
        [
            "https://a.example/",
            "https://b.example/",
            "https://c.example/"
        ]
    );
    assert_eq!(split.row_ranges(), [0..2, 2..3]);
    assert_eq!(
        state.browser.active_tab().unwrap().url,
        "https://b.example/"
    );
    assert!(state.browser.tab(tabs[1]).is_none());
}

fn undo_named(state: &mut AppState, name: &str) {
    let id = state
        .toasts
        .shown
        .iter()
        .find(|shown| {
            shown
                .toast
                .message
                .contains(&format!("\u{201c}{name}\u{201d}"))
        })
        .expect("that folder's Undo toast is up")
        .id;
    Toasts::run_action(state, id, &mut Tx::default());
}

#[test]
fn undoing_two_folder_closes_in_either_order_keeps_only_older_history() {
    for small_first in [true, false] {
        let pages = many(11);
        let urls_in: Vec<&str> = pages.iter().map(String::as_str).collect();
        let (mut state, tabs) = window(&urls_in);
        let small = state.browser.create_folder(&tabs[1..2], "Small").unwrap();
        let big = state.browser.create_folder(&tabs[2..], "Big").unwrap();
        remember(&mut state, "https://older.example/");
        let older = state.recently_closed().to_vec();
        confirm_close(&mut state, small);
        confirm_close(&mut state, big);

        if small_first {
            undo_named(&mut state, "Small");
            undo_named(&mut state, "Big");
        } else {
            undo_named(&mut state, "Big");
            undo_named(&mut state, "Small");
        }

        assert_eq!(
            state.recently_closed(),
            older,
            "undo order small_first={small_first} leaves only the older entry"
        );
        assert_eq!(state.browser.tabs().len(), 12);
    }
}

#[test]
fn undo_trims_a_split_to_a_lower_maximum_panes() {
    let (mut state, tabs) = window(&[
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
    ]);
    state.browser.split_view_limit = 3;
    let inside = &tabs[1..4];
    let folder = state.browser.create_folder(inside, "Work").unwrap();
    state.browser.activate_tab(inside[0]);
    state.browser.place_split(inside[0], 0);
    state.browser.place_split(inside[1], 1);
    state.browser.place_split(inside[2], 2);
    assert_eq!(state.browser.split.unwrap().pane_count, 3);
    state.activate(tabs[0]);

    confirm_close(&mut state, folder);
    state.browser.set_split_view_limit(2);
    undo(&mut state);

    let copy = folder_named(&state, "Work").expect("the folder is back");
    assert_eq!(urls(&state, copy).len(), 3);
    assert!(state.browser.splits().all(|split| split.pane_count <= 2));
}

#[test]
fn undo_leaves_a_split_picker_opened_after_the_close_empty() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.activate(tabs[1]);

    confirm_close(&mut state, folder);
    let left = active(&state).unwrap();
    state.begin_split_picker(left, 1);
    assert!(state.has_split_picker());
    undo(&mut state);

    assert!(folder_named(&state, "Work").is_some());
    assert!(state.has_split_picker());
    assert_eq!(active(&state), Some(left));
}

#[test]
fn undo_reopens_every_tab_it_can_and_names_the_rest() {
    let (mut state, tabs) = window(&["https://a.example/", "https://b.example/"]);
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    let blob = "blob:https://b.example/1";
    state.browser.tab_mut(tabs[2]).unwrap().url = blob.to_owned();

    confirm_close(&mut state, folder);
    undo(&mut state);

    let copy = folder_named(&state, "Work").expect("the folder is back");
    assert_eq!(urls(&state, copy), ["https://a.example/"]);
    assert!(
        state
            .recently_closed()
            .iter()
            .any(|entry| entry.url == blob)
    );
    assert!(
        state
            .toasts
            .shown
            .iter()
            .any(|shown| shown.toast.message.contains("reopen 1 tab"))
    );
}

#[test]
fn undoing_the_older_of_two_folder_closes_first_gives_back_all_older_history_in_order() {
    let pages = many(12);
    let urls_in: Vec<&str> = pages.iter().map(String::as_str).collect();
    let (mut state, tabs) = window(&urls_in);
    let first = state.browser.create_folder(&tabs[1..7], "A").unwrap();
    let second = state.browser.create_folder(&tabs[7..13], "B").unwrap();
    for n in (1..=10).rev() {
        remember(&mut state, &format!("https://older{n}.example/"));
    }
    let older = state.recently_closed().to_vec();
    confirm_close(&mut state, first);
    confirm_close(&mut state, second);

    undo_named(&mut state, "A");
    undo_named(&mut state, "B");

    assert_eq!(state.recently_closed(), older);
}

#[test]
fn undo_trims_a_split_across_subfolders_without_moving_its_tabs() {
    let (mut state, tabs) = window(&[
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
    ]);
    state.browser.split_view_limit = 3;
    let work = state.browser.create_folder(&tabs[1..4], "Work").unwrap();
    for (name, inside) in [("F1", &tabs[1..3]), ("F2", &tabs[3..4])] {
        let folder = state
            .browser
            .create_empty_folder(TabSection::Regular, Some(work), name)
            .unwrap();
        for tab in inside {
            state.move_tab_into_folder(*tab, folder);
        }
    }
    state.browser.activate_tab(tabs[1]);
    for (pane, tab) in tabs[1..4].iter().enumerate() {
        state.browser.place_split(*tab, pane);
    }
    assert_eq!(state.browser.split.unwrap().pane_count, 3);
    state.activate(tabs[0]);

    confirm_close(&mut state, work);
    state.browser.set_split_view_limit(2);
    undo(&mut state);

    let f1 = folder_named(&state, "F1").expect("F1 is back");
    let f2 = folder_named(&state, "F2").expect("F2 is back");
    assert_eq!(
        urls(&state, f1),
        ["https://a.example/", "https://b.example/"]
    );
    assert_eq!(urls(&state, f2), ["https://c.example/"]);
    assert!(state.browser.splits().all(|split| split.pane_count <= 2));
}

#[test]
fn keyboard_reopens_a_folder_once_in_its_original_space() {
    let (mut state, tabs, outer, _) = three_pane_split_in_nested_folder();
    let space = state.browser.active_space();
    let work = state.browser.create_space("Work", None, None).unwrap();
    let before = urls(&state, outer);
    confirm_close(&mut state, outer);
    state.switch_space(work, &mut Tx::default());
    state.browser.open_tab("other.test").unwrap();

    crate::shortcuts::dispatch(
        &mut state,
        crate::shortcuts::Shortcut::ReopenClosedTab,
        &mut Tx::default(),
    );
    assert_eq!(state.browser.active_space(), space);
    let copy = folder_named(&state, "Outer").unwrap();
    assert_eq!(urls(&state, copy), before);
    assert_eq!(state.browser.split.unwrap().row_ranges(), [0..2, 2..3]);
    assert_eq!(state.browser.active_tab().unwrap().url, before[1]);
    assert_eq!(state.browser.space_tab_count(work), 1);
    assert!(state.browser.tab(tabs[2]).is_none());
    assert!(state.recently_closed().is_empty());

    // The earlier toast, if still visible, must not build another folder.
    undo(&mut state);
    assert_eq!(state.browser.folders().len(), 2);
    assert_eq!(state.browser.tabs().len(), 5);
}
