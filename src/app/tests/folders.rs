// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::browser::folders::{FolderSort, LineKind, Node};
use crate::tab::FolderId;
use crate::tab::TabSection;
use elaris_ui::TextEdit;

fn four_tabs() -> (AppState, [TabId; 4]) {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let rest = ["two.example", "three.example", "four.example"]
        .map(|url| state.browser.open_tab(url).unwrap());
    (state, [first, rest[0], rest[1], rest[2]])
}

#[test]
fn a_new_folder_opens_its_name_field_and_takes_the_typed_name() {
    let (mut state, tabs) = four_tabs();
    state.new_folder_with_tab(tabs[1], &mut Tx::default());
    let folder = state.renaming_folder.expect("the name field opens");
    assert_eq!(state.browser.tab(tabs[1]).unwrap().folder(), Some(folder));
    let name = &state.folder_name_input;
    assert_eq!((name.anchor, name.focus), (0, name.text.len()));
    state.folder_name_input = TextEdit::new("Work".to_string());
    state.commit_folder_rename();
    assert_eq!(state.browser.folder(folder).unwrap().name, "Work");
    assert_eq!(state.renaming_folder, None);
}

fn hidden_tabs(state: &AppState) -> Vec<TabId> {
    state
        .folder_outline(TabSection::Regular)
        .into_iter()
        .filter(|line| line.hidden)
        .filter_map(|line| match line.kind {
            LineKind::Tab(tab) => Some(tab),
            LineKind::Header(_) => None,
        })
        .collect()
}

#[test]
fn closing_a_folder_hides_every_tab_in_it_until_one_comes_on_screen() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.browser.activate_tab(tabs[1]);
    assert!(hidden_tabs(&state).is_empty());
    state.toggle_folder(folder);
    assert_eq!(hidden_tabs(&state), [tabs[1], tabs[2]]);
    state.browser.activate_tab(tabs[2]);
    assert_eq!(hidden_tabs(&state), [tabs[1]]);
    state.browser.activate_tab(tabs[3]);
    assert_eq!(
        hidden_tabs(&state),
        [tabs[1]],
        "a peeking tab stays until the folder toggles"
    );
    state.toggle_folder(folder);
    assert!(hidden_tabs(&state).is_empty());
    state.toggle_folder(folder);
    assert_eq!(hidden_tabs(&state), [tabs[1], tabs[2]]);
}

#[test]
fn a_split_shown_from_a_closed_folder_peeks_out_whole() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..4], "Work").unwrap();
    state.browser.activate_tab(tabs[1]);
    state.browser.place_split(tabs[1], 0);
    state.browser.place_split(tabs[2], 1);
    state.browser.activate_tab(tabs[0]);
    state.toggle_folder(folder);
    assert_eq!(hidden_tabs(&state), [tabs[1], tabs[2], tabs[3]]);
    state.browser.activate_tab(tabs[1]);
    assert_eq!(hidden_tabs(&state), [tabs[3]]);
}

#[test]
fn a_pane_split_with_a_root_tab_peeks_out_of_its_closed_folder() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.browser.activate_tab(tabs[0]);
    state.browser.place_split(tabs[0], 0);
    state.browser.place_split(tabs[1], 1);
    state.browser.activate_tab(tabs[3]);
    state.browser.set_folder_collapsed(folder, true);
    state.browser.activate_tab(tabs[0]);
    assert_eq!(state.browser.visible_tabs(), [Some(tabs[0]), Some(tabs[1])]);
    assert_eq!(hidden_tabs(&state), [tabs[2]]);
}

#[test]
fn the_tab_on_screen_peeks_when_moved_into_a_closed_folder_but_others_do_not() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..2], "Work").unwrap();
    state.toggle_folder(folder);
    state.browser.activate_tab(tabs[3]);
    state.move_tab_into_folder(tabs[2], folder);
    assert_eq!(hidden_tabs(&state), [tabs[1], tabs[2]]);
    state.move_tab_into_folder(tabs[3], folder);
    assert_eq!(hidden_tabs(&state), [tabs[1], tabs[2]]);
}

#[test]
fn the_tab_on_screen_peeks_when_its_folder_moves_into_a_closed_one() {
    let (mut state, tabs) = four_tabs();
    let inner = state.browser.create_folder(&tabs[1..2], "Inner").unwrap();
    let outer = state.browser.create_folder(&tabs[3..4], "Outer").unwrap();
    state.browser.activate_tab(tabs[1]);
    state.toggle_folder(outer);
    assert!(state.browser.move_folder(inner, Some(outer), 0));
    assert_eq!(hidden_tabs(&state), [tabs[3]]);
}

#[test]
fn moving_one_pane_of_a_split_leaves_its_partner_hidden_in_a_closed_folder() {
    let (mut state, tabs) = four_tabs();
    let closed = state.browser.create_folder(&tabs[1..2], "Closed").unwrap();
    let other = state.browser.create_folder(&tabs[3..4], "Other").unwrap();
    state.browser.activate_tab(tabs[0]);
    state.browser.place_split(tabs[0], 0);
    state.browser.place_split(tabs[1], 1);
    state.toggle_folder(closed);
    assert_eq!(hidden_tabs(&state), [tabs[1]]);
    state.browser.move_into_folder(&tabs[0..1], other);
    assert_eq!(hidden_tabs(&state), [tabs[1]]);
}

#[test]
fn a_split_shows_its_row_when_only_its_second_pane_peeks_from_a_closed_folder() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[0..1], "Closed").unwrap();
    state.browser.activate_tab(tabs[0]);
    state.browser.place_split(tabs[0], 0);
    state.browser.place_split(tabs[1], 1);
    state.toggle_folder(folder);
    assert_eq!(hidden_tabs(&state), [tabs[0]]);
    state.move_tab_into_folder(tabs[1], folder);
    assert_eq!(hidden_tabs(&state), [tabs[0]]);
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    assert!(
        runtime
            .find(&crate::ui::split_tabs::group_key(tabs[0]))
            .is_some()
    );
}

#[test]
fn a_tab_that_leaves_a_closed_folder_stops_peeking_from_it() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.browser.activate_tab(tabs[0]);
    state.toggle_folder(folder);
    state.browser.activate_tab(tabs[1]);
    state.move_tab_out_of_folder(tabs[1]);
    state.browser.activate_tab(tabs[0]);
    state.move_tab_into_folder(tabs[1], folder);
    assert_eq!(hidden_tabs(&state), [tabs[2], tabs[1]]);
    assert!(state.browser.folder(folder).unwrap().peeking.is_empty());
}

#[test]
fn reselecting_the_hidden_tab_on_screen_peeks_it_out() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.browser.activate_tab(tabs[1]);
    state.toggle_folder(folder);
    assert_eq!(hidden_tabs(&state), [tabs[1], tabs[2]]);
    state.browser.activate_tab(tabs[1]);
    assert_eq!(hidden_tabs(&state), [tabs[2]]);
}

#[test]
fn the_folder_menu_belongs_to_its_folder_until_another_menu_opens() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    let point = elaris_ui::PointerPress { x: 100.0, y: 100.0 };
    state.open_folder_menu(folder, point);
    assert_eq!(state.context_folder(), Some(folder));
    state.open_context_menu(Some(tabs[1]), point);
    assert_eq!(state.context_folder(), None);
    state.open_folder_menu(folder, point);
    state.dismiss_context_menu();
    assert_eq!(state.context_folder(), None);
}

#[test]
fn moving_tabs_in_and_out_and_ungrouping_keep_every_tab() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..2], "Work").unwrap();
    state.move_tab_into_folder(tabs[3], folder);
    let order = |state: &AppState| -> Vec<(TabId, bool)> {
        state
            .browser
            .section_tabs(TabSection::Regular)
            .map(|tab| (tab.id(), tab.folder().is_some()))
            .collect()
    };
    assert_eq!(
        order(&state),
        [
            (tabs[0], false),
            (tabs[1], true),
            (tabs[3], true),
            (tabs[2], false)
        ]
    );
    state.move_tab_out_of_folder(tabs[1]);
    assert_eq!(
        order(&state),
        [
            (tabs[0], false),
            (tabs[3], true),
            (tabs[1], false),
            (tabs[2], false)
        ]
    );
    state.new_folder_with_tab(tabs[0], &mut Tx::default());
    let renaming = state.renaming_folder.unwrap();
    state.ungroup_folder(renaming);
    assert_eq!(state.renaming_folder, None);
    state.ungroup_folder(folder);
    assert_eq!(
        order(&state),
        [
            (tabs[0], false),
            (tabs[3], false),
            (tabs[1], false),
            (tabs[2], false)
        ]
    );
}

#[test]
fn typing_a_name_in_the_sidebar_and_pressing_enter_renames_the_folder() {
    use elaris_ui::{Env, Ime, Key, KeyEvent, Mods, Runtime};

    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Folder").unwrap();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(|state, tx| state.start_folder_rename(folder, tx));
    runtime.frame(0.016);
    let key = crate::app::folders::rename_key(folder);
    assert!(
        runtime
            .elements()
            .iter()
            .any(|element| element.focused && element.key.as_deref() == Some(key.as_str())),
        "the name field takes focus"
    );
    runtime.ime(Ime::Commit("Work".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.032);
    assert_eq!(runtime.state.renaming_folder, None);
    assert_eq!(runtime.state.browser.folder(folder).unwrap().name, "Work");
}

#[test]
fn renaming_another_folder_keeps_the_first_edit_and_the_second_field() {
    use elaris_ui::{Env, Ime, Runtime};

    let (mut state, tabs) = four_tabs();
    let alpha = state.browser.create_folder(&tabs[0..1], "A").unwrap();
    let beta = state.browser.create_folder(&tabs[2..3], "B").unwrap();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(|state, tx| state.start_folder_rename(alpha, tx));
    runtime.frame(0.016);
    runtime.ime(Ime::Commit("Alpha".into()));
    runtime.frame(0.024);
    runtime.update(|state, tx| state.start_folder_rename(beta, tx));
    runtime.frame(0.032);
    runtime.frame(0.048);
    assert_eq!(runtime.state.browser.folder(alpha).unwrap().name, "Alpha");
    assert_eq!(runtime.state.renaming_folder, Some(beta));
    let key = crate::app::folders::rename_key(beta);
    assert!(
        runtime
            .elements()
            .iter()
            .any(|element| element.focused && element.key.as_deref() == Some(key.as_str()))
    );
}

fn section_ids(state: &AppState, section: TabSection) -> Vec<TabId> {
    state.browser.section_tabs(section).map(Tab::id).collect()
}

#[test]
fn taking_a_split_out_of_its_folder_keeps_its_pane_order() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    state.browser.activate_tab(tabs[1]);
    state.browser.place_split(tabs[2], 1);
    state.move_tab_out_of_folder(tabs[2]);
    assert_eq!(
        section_ids(&state, TabSection::Regular),
        [tabs[0], tabs[3], tabs[1], tabs[2]]
    );
    assert_eq!(state.browser.folder_tabs(folder).count(), 1);
    assert_eq!(state.browser.split_members(tabs[2]), [tabs[1], tabs[2]]);
    assert_eq!(state.browser.visible_tabs(), [Some(tabs[1]), Some(tabs[2])]);

    // Back in, the split lands at the folder's end in pane order.
    state.move_tab_into_folder(tabs[1], folder);
    assert_eq!(
        section_ids(&state, TabSection::Regular),
        [tabs[0], tabs[3], tabs[1], tabs[2]]
    );
    assert_eq!(state.browser.folder_tabs(folder).count(), 3);
}

/// Four tabs with an a|b|c split of the last three.
fn three_pane_split() -> (AppState, [TabId; 4]) {
    let (mut state, tabs) = four_tabs();
    state.browser.split_view_limit = 3;
    state.browser.activate_tab(tabs[1]);
    state.browser.place_split(tabs[2], 1);
    assert!(state.browser.add_split_pane(false));
    state.browser.place_split(tabs[3], 2);
    assert_eq!(state.browser.split_members(tabs[1]), tabs[1..]);
    (state, tabs)
}

#[test]
fn a_split_scattered_across_folders_moves_sections_one_tab_at_a_time() {
    // a and b share a folder, c sits outside it: the sidebar shows no joined row, so pinning a
    // takes a alone.
    let (mut state, tabs) = three_pane_split();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state
        .commit_tab_move_group(&[tabs[1]], TabSection::Pinned, 0, None, None)
        .unwrap();
    assert_eq!(section_ids(&state, TabSection::Pinned), [tabs[1]]);
    assert_eq!(
        section_ids(&state, TabSection::Regular),
        [tabs[0], tabs[2], tabs[3]]
    );
    assert_eq!(state.browser.folder_tabs(folder).count(), 1);
    assert_eq!(state.browser.split_members(tabs[1]), tabs[1..]);

    let (mut state, tabs) = three_pane_split();
    state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.move_tab_to_section_animated(tabs[2], TabSection::Pinned, &mut Tx::default());
    assert_eq!(section_ids(&state, TabSection::Pinned), [tabs[2]]);

    // With no folders, partners in the same section still travel, as before folders.
    let (mut state, tabs) = three_pane_split();
    state
        .browser
        .move_tab_to(tabs[3], TabSection::Pinned, 0)
        .unwrap();
    state.move_tab_to_section_animated(tabs[1], TabSection::Pinned, &mut Tx::default());
    assert_eq!(
        section_ids(&state, TabSection::Pinned),
        [tabs[3], tabs[1], tabs[2]]
    );
    assert_eq!(state.browser.split_members(tabs[1]), tabs[1..]);
}

fn root(state: &AppState, section: TabSection) -> Vec<Node> {
    state.browser.section_root(section).to_vec()
}

fn children(state: &AppState, folder: FolderId) -> Vec<Node> {
    state.browser.folder(folder).unwrap().children.clone()
}

#[test]
fn an_empty_folder_keeps_its_place_when_its_last_tab_closes_or_leaves() {
    let (mut state, tabs) = four_tabs();
    let outer = state.browser.create_folder(&tabs[1..3], "Outer").unwrap();
    state.browser.close_tab(tabs[1]);
    state.move_tab_out_of_folder(tabs[2]);
    assert_eq!(
        root(&state, TabSection::Regular),
        [
            Node::Tab(tabs[0]),
            Node::Folder(outer),
            Node::Tab(tabs[2]),
            Node::Tab(tabs[3])
        ]
    );
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(outer), "Inner")
        .unwrap();
    state.move_tab_into_folder(tabs[3], inner);
    assert_eq!(state.browser.tab(tabs[3]).unwrap().folder(), Some(inner));
    assert_eq!(state.browser.folder_depth(inner), 2);
    state.browser.close_tab(tabs[3]);
    assert_eq!(children(&state, outer), [Node::Folder(inner)]);
    state.delete_empty_folder(outer);
    assert!(state.browser.folders().is_empty());
}

#[test]
fn folders_refuse_cycles_other_sections_and_a_sixth_level() {
    let (mut state, tabs) = four_tabs();
    let mut chain = vec![state.browser.create_folder(&tabs[1..2], "1").unwrap()];
    for depth in 2..=5 {
        let parent = *chain.last().unwrap();
        chain.push(
            state
                .browser
                .create_empty_folder(TabSection::Regular, Some(parent), &depth.to_string())
                .unwrap(),
        );
    }
    assert!(!state.browser.can_add_subfolder(chain[4]));
    assert_eq!(
        state
            .browser
            .create_empty_folder(TabSection::Regular, Some(chain[4]), "6"),
        None
    );
    assert!(!state.browser.move_folder(chain[0], Some(chain[2]), 0));
    assert!(!state.browser.move_folder(chain[1], Some(chain[1]), 0));
    let pinned = state
        .browser
        .create_empty_folder(TabSection::Pinned, None, "Pins")
        .unwrap();
    assert!(!state.browser.move_folder(pinned, Some(chain[0]), 0));
    let other = state.browser.create_folder(&tabs[3..], "Other").unwrap();
    // Moving 2..5 (four levels) under Other (level 1) fits; under the chain's own leaf it would not.
    assert!(state.browser.move_folder(chain[1], Some(other), 0));
    assert_eq!(state.browser.folder_depth(chain[4]), 5);
    assert!(state.browser.move_folder(chain[1], None, 0));
    assert_eq!(state.browser.folder_depth(chain[1]), 1);
    assert_eq!(state.browser.tabs().len(), 4);
}

#[test]
fn ungrouping_leaves_tabs_and_subfolders_in_place_one_level_up() {
    let (mut state, tabs) = four_tabs();
    let outer = state.browser.create_folder(&tabs[1..3], "Outer").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(outer), "Inner")
        .unwrap();
    assert!(state.browser.move_folder(inner, Some(outer), 1));
    state.ungroup_folder(outer);
    assert_eq!(
        root(&state, TabSection::Regular),
        [
            Node::Tab(tabs[0]),
            Node::Tab(tabs[1]),
            Node::Folder(inner),
            Node::Tab(tabs[2]),
            Node::Tab(tabs[3])
        ]
    );
    assert_eq!(section_ids(&state, TabSection::Regular), tabs);
}

#[test]
fn a_tab_shown_inside_closed_nested_folders_peeks_with_the_headers_above_it() {
    let (mut state, tabs) = four_tabs();
    let outer = state.browser.create_folder(&tabs[1..4], "Outer").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(outer), "Inner")
        .unwrap();
    state.move_tab_into_folder(tabs[3], inner);
    state.browser.activate_tab(tabs[3]);
    state.browser.set_folder_collapsed(inner, true);
    state.browser.set_folder_collapsed(outer, true);
    let shown = |state: &AppState| -> Vec<_> {
        state
            .folder_outline(TabSection::Regular)
            .into_iter()
            .filter(|line| !line.hidden)
            .map(|line| (line.kind, line.depth))
            .collect()
    };
    assert_eq!(
        shown(&state),
        [(LineKind::Tab(tabs[0]), 0), (LineKind::Header(outer), 0)]
    );
    state.browser.activate_tab(tabs[0]);
    state.browser.activate_tab(tabs[3]);
    let peeking = [
        (LineKind::Tab(tabs[0]), 0),
        (LineKind::Header(outer), 0),
        (LineKind::Header(inner), 1),
        (LineKind::Tab(tabs[3]), 2),
    ];
    assert_eq!(shown(&state), peeking);
    // Keyboard order still walks the flat tabs.
    assert_eq!(section_ids(&state, TabSection::Regular), tabs);
    // Opening and closing the inner folder hides the tab there, while the outer folder still
    // lets it through, so the inner header stays.
    state.toggle_folder(inner);
    assert_eq!(shown(&state), peeking);
    state.toggle_folder(inner);
    assert_eq!(shown(&state), &peeking[..3]);
    state.toggle_folder(outer);
    state.toggle_folder(outer);
    assert_eq!(shown(&state), &peeking[..2]);
}

#[test]
fn sorting_by_title_moves_a_split_whole_and_leaves_subfolders_in_their_slots() {
    let (mut state, tabs) = four_tabs();
    for (tab, title) in tabs.iter().zip(["d", "c", "b", "a"]) {
        state.browser.tab_mut(*tab).unwrap().title = title.to_owned();
    }
    let folder = state.browser.create_folder(&tabs, "All").unwrap();
    let sub = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(folder), "Sub")
        .unwrap();
    assert!(state.browser.move_folder(sub, Some(folder), 1));
    state.browser.activate_tab(tabs[1]);
    state.browser.place_split(tabs[1], 0);
    state.browser.place_split(tabs[2], 1);
    state.sort_folder(folder, FolderSort::Title);
    assert_eq!(
        children(&state, folder),
        [
            Node::Tab(tabs[3]),
            Node::Folder(sub),
            Node::Tab(tabs[1]),
            Node::Tab(tabs[2]),
            Node::Tab(tabs[0])
        ],
        "the split sorts by its first pane and keeps its pane order"
    );
}

#[test]
fn nested_and_empty_folders_in_both_sections_survive_a_session_round_trip() {
    let (mut state, tabs) = four_tabs();
    state
        .browser
        .move_tab_to(tabs[0], TabSection::Pinned, 0)
        .unwrap();
    state
        .browser
        .create_empty_folder(TabSection::Pinned, None, "Pins")
        .unwrap();
    let outer = state.browser.create_folder(&tabs[2..3], "Outer").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(outer), "Inner")
        .unwrap();
    assert!(state.browser.move_folder(inner, Some(outer), 0));
    state.browser.set_folder_collapsed(outer, true);
    let shape = |state: &AppState| {
        let names = |nodes: Vec<Node>| -> Vec<String> {
            nodes
                .into_iter()
                .map(|node| match node {
                    Node::Tab(tab) => state.browser.tab(tab).unwrap().url.clone(),
                    Node::Folder(folder) => {
                        let found = state.browser.folder(folder).unwrap();
                        format!("{}{}", found.name, if found.collapsed { "-" } else { "+" })
                    }
                })
                .collect()
        };
        let folder = |name: &str| {
            state
                .browser
                .folders()
                .iter()
                .find(|folder| folder.name == name)
                .map(|folder| names(folder.children.clone()))
        };
        (
            names(root(state, TabSection::Pinned)),
            names(root(state, TabSection::Regular)),
            folder("Outer"),
            folder("Pins"),
        )
    };
    let session = state.session_snapshot();
    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    assert_eq!(shape(&restored), shape(&state));

    // Only pinned tabs come back on a fresh start; the empty pinned folder does too.
    let mut pinned_only = AppState::new(None);
    pinned_only.restore_persistent_tabs(&session);
    assert_eq!(shape(&pinned_only).0, shape(&state).0);
    assert!(
        pinned_only
            .browser
            .section_root(TabSection::Regular)
            .is_empty()
    );
}

#[test]
fn cyclic_or_dangling_folder_parents_restore_at_the_root_without_losing_tabs() {
    let (state, tabs) = four_tabs();
    let mut session = state.session_snapshot();
    let folder = |parent, tabs: Vec<usize>| elaris_session::SessionFolder {
        name: "F".into(),
        collapsed: false,
        tabs,
        parent,
        pinned: Some(false),
        slot: None,
        space: None,
        icon: None,
        color: None,
    };
    session.folders = vec![
        folder(Some(0), vec![0]),
        folder(Some(2), vec![1]),
        folder(Some(1), vec![2]),
        folder(Some(99), vec![]),
    ];
    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    assert_eq!(restored.browser.tabs().len(), tabs.len());
    assert_eq!(restored.browser.folders().len(), 4);
    for folder in restored.browser.folders() {
        assert!(restored.browser.folder_depth(folder.id) <= 2);
    }
}

/// A window with an engine and four loaded pages, the last three in a folder.
fn unload_window() -> (AppState, crate::engine::FakeEngine, [TabId; 4], FolderId) {
    let (mut state, tabs) = four_tabs();
    let (engine, fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    for tab in tabs {
        state.browser.tab_mut(tab).unwrap().engine.pending_load = None;
    }
    let folder = state.browser.create_folder(&tabs[1..], "Work").unwrap();
    fake.commands.try_iter().count();
    (state, fake, tabs, folder)
}

fn decide(state: &mut AppState, fake: &crate::engine::FakeEngine, tab: TabId, approved: bool) {
    fake.updates
        .send(crate::engine::Update::CloseDecision(tab, approved))
        .unwrap();
    let polled = state.browser.poll();
    state.poll_tab_close(&polled, &mut Tx::default());
}

fn unloaded(state: &AppState, tab: TabId) -> bool {
    let tab = state.browser.tab(tab).unwrap();
    tab.asleep || tab.engine.sleep_requested
}

#[test]
fn unload_all_asks_every_page_then_sleeps_the_folder_once_and_closes_it() {
    let (mut state, fake, tabs, folder) = unload_window();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(folder), "Inner")
        .unwrap();
    state.move_tab_into_folder(tabs[3], inner);
    state.browser.tab_mut(tabs[2]).unwrap().asleep = true;
    state.browser.activate_tab(tabs[1]);
    fake.commands.try_iter().count();
    state.unload_folder(folder);
    assert!(
        !unloaded(&state, tabs[1]),
        "nothing sleeps before every page agrees"
    );
    decide(&mut state, &fake, tabs[1], true);
    assert!(!unloaded(&state, tabs[1]));
    decide(&mut state, &fake, tabs[3], true);
    assert!(unloaded(&state, tabs[1]) && unloaded(&state, tabs[3]));
    assert!(!unloaded(&state, tabs[0]));
    assert_eq!(
        state.browser.active_tab().map(|tab| tab.id()),
        Some(tabs[0])
    );
    assert!(state.browser.folder(folder).unwrap().collapsed);
    assert_eq!(state.browser.tabs().len(), 4);
    state.toggle_folder(folder);
    assert!(
        unloaded(&state, tabs[1]),
        "opening the folder wakes nothing"
    );
}

#[test]
fn a_page_that_stays_or_a_changed_folder_cancels_the_whole_unload() {
    let (mut state, fake, tabs, folder) = unload_window();
    state.unload_folder(folder);
    decide(&mut state, &fake, tabs[1], false);
    assert!(tabs[1..].iter().all(|tab| !unloaded(&state, *tab)));
    assert!(!state.browser.folder(folder).unwrap().collapsed);

    state.unload_folder(folder);
    state.move_tab_out_of_folder(tabs[3]);
    decide(&mut state, &fake, tabs[1], true);
    assert!(tabs[1..].iter().all(|tab| !unloaded(&state, *tab)));
}

#[test]
fn unloading_a_folder_that_holds_every_tab_shows_the_blank_page() {
    let (mut state, fake, tabs, folder) = unload_window();
    state.move_tab_into_folder(tabs[0], folder);
    state.browser.activate_tab(tabs[2]);
    state.browser.place_split(tabs[2], 0);
    state.browser.place_split(tabs[3], 1);
    state.unload_folder(folder);
    for tab in [tabs[1], tabs[2], tabs[3], tabs[0]] {
        decide(&mut state, &fake, tab, true);
    }
    assert!(tabs.iter().all(|tab| unloaded(&state, *tab)));
    assert!(state.browser.active_tab().is_none());
    assert_eq!(state.browser.tabs().len(), 4);
    assert!(
        state.browser.splits().any(|split| split.contains(tabs[2])),
        "the split waits parked with its layout"
    );
}

#[test]
fn unloading_moves_off_a_split_that_mixes_folder_and_outside_tabs() {
    let (mut state, fake, tabs, folder) = unload_window();
    let extra = state.browser.open_tab("five.example").unwrap();
    state.browser.tab_mut(extra).unwrap().engine.pending_load = None;
    state.browser.activate_tab(tabs[0]);
    state.browser.place_split(tabs[0], 0);
    state.browser.place_split(tabs[1], 1);
    state.unload_folder(folder);
    for tab in &tabs[1..] {
        decide(&mut state, &fake, *tab, true);
    }
    assert!(!unloaded(&state, tabs[0]), "the outside pane stays awake");
    assert_eq!(
        state.browser.active_tab().map(|tab| tab.id()),
        Some(extra),
        "showing the outside pane would bring back its sleeping neighbour"
    );
}

#[test]
fn folder_links_follow_sidebar_order_through_subfolders() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    let sub = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(folder), "Sub")
        .unwrap();
    assert!(state.browser.move_folder(sub, Some(folder), 0));
    state.browser.move_into_folder(&[tabs[3]], sub);
    state.browser.tab_mut(tabs[3]).unwrap().title = "A [b] *c*".to_owned();
    state.browser.tab_mut(tabs[1]).unwrap().url = "https://two.example/a (1)".to_owned();
    let urls = |state: &AppState| {
        [tabs[3], tabs[1], tabs[2]].map(|tab| state.browser.tab(tab).unwrap().url.clone())
    };
    let [four, two, three] = urls(&state);

    assert_eq!(
        state.folder_links(folder, false).unwrap(),
        format!("{four}\n{two}\n{three}")
    );
    assert_eq!(
        state.folder_links(folder, true).unwrap(),
        format!(
            "- [A \\[b\\] \\*c\\*]({four})\n- [{}](https://two.example/a%20%281%29)\n- [{}]({three})",
            state.browser.tab(tabs[1]).unwrap().label(),
            state.browser.tab(tabs[2]).unwrap().label()
        )
    );
}

#[test]
fn a_folder_without_addresses_has_no_links_to_copy() {
    let (mut state, _) = four_tabs();
    let empty = state
        .browser
        .create_empty_folder(TabSection::Regular, None, "Empty")
        .unwrap();
    assert_eq!(state.folder_links(empty, false), None);
    let blank = state.browser.open_tab("about:blank").unwrap();
    state.browser.move_into_folder(&[blank], empty);
    assert_eq!(state.folder_links(empty, true), None);
}

#[test]
fn duplicating_a_folder_keeps_the_active_tab_and_leaves_copies_unloaded() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    state.browser.activate_tab(tabs[1]);
    state.duplicate_folder(folder, &mut Tx::default());
    let copy = state.browser.folders().last().unwrap().id;
    assert_ne!(copy, folder);
    assert_eq!(
        state.browser.active_tab().map(|tab| tab.id()),
        Some(tabs[1])
    );
    assert!(
        state
            .browser
            .folder_tabs(copy)
            .all(|tab| tab.engine.deferred_load && !tab.engine.opened)
    );
}

#[test]
fn a_folder_moves_to_the_other_section_in_tab_order_but_never_pins_in_a_private_window() {
    let (mut state, tabs) = four_tabs();
    let folder = state.browser.create_folder(&tabs[1..3], "Work").unwrap();
    assert!(
        state
            .browser
            .move_folder_to(folder, TabSection::Pinned, None, 0)
    );
    let order: Vec<_> = state.browser.tabs().iter().map(Tab::id).collect();
    assert_eq!(order, [tabs[1], tabs[2], tabs[0], tabs[3]]);
    assert_eq!(
        state.browser.section_tabs(TabSection::Pinned).count(),
        2,
        "the pinned tabs stay together at the front"
    );

    state.browser.private = true;
    let regular = state
        .browser
        .create_empty_folder(TabSection::Regular, None, "Private")
        .unwrap();
    assert!(
        !state
            .browser
            .move_folder_to(regular, TabSection::Pinned, None, 0)
    );
    assert_eq!(
        state.browser.folder(regular).unwrap().section,
        TabSection::Regular
    );
}

#[test]
fn folder_icons_and_colours_survive_moves_copies_and_a_session_round_trip() {
    use elaris_session::folder_style::{FolderColor, FolderIcon};
    let (mut state, tabs) = four_tabs();
    state
        .browser
        .move_tab_to(tabs[0], TabSection::Pinned, 0)
        .unwrap();
    let pins = state
        .browser
        .create_empty_folder(TabSection::Pinned, None, "Pins")
        .unwrap();
    let outer = state.browser.create_folder(&tabs[2..3], "Outer").unwrap();
    let inner = state
        .browser
        .create_empty_folder(TabSection::Regular, Some(outer), "Inner")
        .unwrap();
    let plain = state
        .browser
        .create_empty_folder(TabSection::Regular, None, "Plain")
        .unwrap();
    assert_eq!(state.browser.folder(plain).unwrap().icon, None);
    assert_eq!(state.browser.folder(plain).unwrap().color, None);

    let revision = state.browser.session_revision();
    state.browser.set_folder_icon(pins, Some(FolderIcon::Star));
    state
        .browser
        .set_folder_color(pins, Some(FolderColor::Yellow));
    state.browser.set_folder_icon(outer, Some(FolderIcon::Work));
    state
        .browser
        .set_folder_color(inner, Some(FolderColor::Teal));
    assert_ne!(state.browser.session_revision(), revision);
    let revision = state.browser.session_revision();
    state.browser.set_folder_icon(outer, Some(FolderIcon::Work));
    assert_eq!(
        state.browser.session_revision(),
        revision,
        "setting the same icon saves nothing"
    );

    // A folder keeps its style when it moves, nests, crosses sections or is copied.
    assert!(
        state
            .browser
            .move_folder_to(inner, TabSection::Pinned, Some(pins), 0)
    );
    assert!(
        state
            .browser
            .move_folder_to(inner, TabSection::Regular, None, 0)
    );
    assert!(state.browser.move_folder(inner, Some(outer), 0));
    let (copy, _) = state.browser.duplicate_folder(outer).unwrap();
    let style = |state: &AppState, name: &str| {
        let folders: Vec<_> = state
            .browser
            .folders()
            .iter()
            .filter(|folder| folder.name == name)
            .map(|folder| (folder.section, folder.icon, folder.color))
            .collect();
        folders
    };
    let copied = state.browser.folder(copy).unwrap();
    assert_eq!((copied.icon, copied.color), (Some(FolderIcon::Work), None));
    let expected = |state: &AppState| {
        (
            style(state, "Pins"),
            style(state, "Outer"),
            style(state, "Inner"),
            style(state, "Plain"),
        )
    };
    assert_eq!(
        expected(&state),
        (
            vec![(
                TabSection::Pinned,
                Some(FolderIcon::Star),
                Some(FolderColor::Yellow)
            )],
            vec![(TabSection::Regular, Some(FolderIcon::Work), None); 2],
            vec![(TabSection::Regular, None, Some(FolderColor::Teal)); 2],
            vec![(TabSection::Regular, None, None)],
        )
    );

    // Through the bytes the session file holds, as a restart reads them.
    let restart = |state: &AppState| {
        let bytes = elaris_session::encode(&[state.session_snapshot()], true).unwrap();
        let mut restored = AppState::new(None);
        restored.restore_session(&elaris_session::decode(&bytes).unwrap().unwrap()[0]);
        restored
    };
    assert_eq!(expected(&restart(&state)), expected(&state));

    // Unset is the reset: the defaults come back and stay after a restart.
    state.browser.set_folder_icon(pins, None);
    state.browser.set_folder_color(pins, None);
    assert_eq!(
        style(&restart(&state), "Pins"),
        [(TabSection::Pinned, None, None)]
    );
}
