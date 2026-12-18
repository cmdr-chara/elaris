// SPDX-License-Identifier: GPL-3.0-only

//! What a folder shows in each state, through the rendered sidebar: pinned or regular, top
//! level or nested, with the tab on screen outside it, directly in it or in its subfolder,
//! opened and closed by pointer and by keyboard.

use super::*;
use crate::tab::{FolderId, TabSection};
use crate::ui::folder_icon_open as icon_open;
use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

#[derive(Clone, Copy, Debug)]
enum Active {
    Outside,
    Inside,
    InSubfolder,
}

#[derive(Clone, Copy, Debug)]
enum Input {
    Pointer,
    Keyboard,
}

/// The folder under test, holding `direct`, `other` and a subfolder `sub` holding `deep`, with
/// `outside` at the section's root.
struct Scene {
    folder: FolderId,
    sub: FolderId,
    direct: TabId,
    other: TabId,
    deep: TabId,
    outside: TabId,
}

fn scene(section: TabSection, nested: bool, active: Active) -> (AppState, Scene) {
    let mut state = AppState::new(Some("root.example"));
    let first = state.browser.active_tab().unwrap().id();
    let [outside, direct, other, deep] = ["out.example", "a.example", "b.example", "c.example"]
        .map(|url| state.browser.open_tab(url).unwrap());
    if section == TabSection::Pinned {
        for (index, tab) in [outside, direct, other, deep].into_iter().enumerate() {
            state.browser.move_tab_to(tab, section, index).unwrap();
        }
    }
    let folder = state
        .browser
        .create_folder(&[direct, other], "Work")
        .unwrap();
    let sub = state
        .browser
        .create_empty_folder(section, Some(folder), "Sub")
        .unwrap();
    state.browser.move_into_folder(&[deep], sub);
    if nested {
        let outer = state
            .browser
            .create_empty_folder(section, None, "Outer")
            .unwrap();
        assert!(state.browser.move_folder(folder, Some(outer), 0));
    }
    state.browser.activate_tab(match active {
        Active::Outside => outside,
        Active::Inside => direct,
        Active::InSubfolder => deep,
    });
    assert_ne!(state.browser.active_tab().unwrap().id(), first);
    let scene = Scene {
        folder,
        sub,
        direct,
        other,
        deep,
        outside,
    };
    (state, scene)
}

fn runtime(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    settle(&mut runtime);
    runtime
}

fn settle(runtime: &mut Runtime<AppState>) {
    for _ in 0..60 {
        runtime.frame(1.0 / 60.0);
    }
}

fn shows(runtime: &Runtime<AppState>, key: &str) -> bool {
    runtime
        .elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn focused(runtime: &Runtime<AppState>, key: &str) -> bool {
    runtime
        .elements()
        .iter()
        .any(|element| element.focused && element.key.as_deref() == Some(key))
}

fn tab_key(tab: TabId) -> String {
    format!("tab-{}", tab.raw())
}

fn header_key(folder: FolderId) -> String {
    format!("folder-{}", folder.raw())
}

fn toggle(runtime: &mut Runtime<AppState>, folder: FolderId, input: Input) {
    let header = header_key(folder);
    match input {
        Input::Pointer => {
            let (x, y) = runtime.find(&header).unwrap();
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
        }
        Input::Keyboard => {
            runtime.update(|_, tx| tx.focus(header_key(folder), true));
            runtime.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
        }
    }
    settle(runtime);
}

fn active(runtime: &Runtime<AppState>) -> TabId {
    runtime.state.browser.active_tab().unwrap().id()
}

#[test]
fn every_folder_state_shows_what_it_should_through_open_close_and_peek() {
    for section in [TabSection::Pinned, TabSection::Regular] {
        for nested in [false, true] {
            for placement in [Active::Outside, Active::Inside, Active::InSubfolder] {
                for input in [Input::Pointer, Input::Keyboard] {
                    let case = format!("{section:?} nested={nested} {placement:?} {input:?}");
                    let (state, scene) = scene(section, nested, placement);
                    let on_screen = state.browser.active_tab().unwrap().id();
                    let mut runtime = runtime(state);
                    let rows = [scene.direct, scene.other, scene.deep].map(tab_key);
                    let header = header_key(scene.folder);

                    assert!(icon_open(&runtime, scene.folder), "{case}: starts open");
                    for row in &rows {
                        assert!(shows(&runtime, row), "{case}: {row} shows while open");
                    }

                    toggle(&mut runtime, scene.folder, input);
                    assert!(!icon_open(&runtime, scene.folder), "{case}: the icon shuts");
                    for row in &rows {
                        assert!(!shows(&runtime, row), "{case}: closing hides {row}");
                    }
                    assert!(
                        !shows(&runtime, &header_key(scene.sub)),
                        "{case}: sub hides"
                    );
                    assert!(shows(&runtime, &header), "{case}: the header stays");
                    assert!(
                        shows(&runtime, &tab_key(scene.outside)),
                        "{case}: outside stays"
                    );
                    assert_eq!(active(&runtime), on_screen, "{case}: the page stays");
                    if matches!(input, Input::Keyboard) {
                        assert!(
                            focused(&runtime, &header),
                            "{case}: focus stays on the header"
                        );
                    }

                    // A tab coming on screen inside the closed folder peeks out of it.
                    runtime.update(move |state, _| state.activate(scene.other));
                    settle(&mut runtime);
                    assert!(shows(&runtime, &rows[1]), "{case}: the shown tab peeks");
                    assert!(!shows(&runtime, &rows[0]), "{case}: the rest stay hidden");
                    assert!(
                        icon_open(&runtime, scene.folder),
                        "{case}: peek opens the icon"
                    );
                    runtime.update(move |state, _| state.activate(scene.deep));
                    settle(&mut runtime);
                    assert!(shows(&runtime, &rows[2]), "{case}: a tab deeper in peeks");
                    assert!(icon_open(&runtime, scene.sub));
                    assert!(
                        shows(&runtime, &header_key(scene.sub)),
                        "{case}: with its subfolder's header"
                    );
                    assert!(shows(&runtime, &rows[1]), "{case}: the first peek stays");
                    assert!(
                        runtime
                            .state
                            .browser
                            .folder(scene.folder)
                            .unwrap()
                            .collapsed
                    );

                    toggle(&mut runtime, scene.folder, input);
                    assert!(icon_open(&runtime, scene.folder), "{case}: the icon opens");
                    for row in &rows {
                        assert!(shows(&runtime, row), "{case}: opening shows {row}");
                    }

                    toggle(&mut runtime, scene.folder, input);
                    for row in &rows {
                        assert!(!shows(&runtime, row), "{case}: closing again hides {row}");
                    }
                }
            }
        }
    }
}

#[test]
fn an_empty_folder_opens_and_shuts_by_pointer_and_keyboard() {
    for input in [Input::Pointer, Input::Keyboard] {
        let (mut state, _) = scene(TabSection::Regular, false, Active::Outside);
        let empty = state
            .browser
            .create_empty_folder(TabSection::Regular, None, "Empty")
            .unwrap();
        let mut runtime = runtime(state);
        assert!(icon_open(&runtime, empty), "{input:?}");
        toggle(&mut runtime, empty, input);
        assert!(runtime.state.browser.folder(empty).unwrap().collapsed);
        assert!(!icon_open(&runtime, empty), "{input:?}");
        toggle(&mut runtime, empty, input);
        assert!(!runtime.state.browser.folder(empty).unwrap().collapsed);
        assert!(icon_open(&runtime, empty), "{input:?}");
    }
}

#[test]
fn the_tab_on_screen_stays_in_view_as_it_leaves_or_closes_in_a_closed_folder() {
    for section in [TabSection::Pinned, TabSection::Regular] {
        let (state, scene) = scene(section, false, Active::Outside);
        let mut runtime = runtime(state);
        toggle(&mut runtime, scene.folder, Input::Pointer);
        runtime.update(move |state, _| state.activate(scene.other));
        settle(&mut runtime);

        runtime.update(move |state, _| state.move_tab_out_of_folder(scene.other));
        settle(&mut runtime);
        assert!(!icon_open(&runtime, scene.folder));
        assert!(
            shows(&runtime, &tab_key(scene.other)),
            "{section:?}: moved out"
        );
        for tab in [scene.direct, scene.deep] {
            assert!(
                !shows(&runtime, &tab_key(tab)),
                "{section:?}: the folder stays shut"
            );
        }

        runtime.update(move |state, _| state.move_tab_into_folder(scene.other, scene.folder));
        settle(&mut runtime);
        assert!(icon_open(&runtime, scene.folder));
        assert!(
            shows(&runtime, &tab_key(scene.other)),
            "{section:?}: moved back in"
        );

        runtime.update(move |state, _| {
            state.browser.close_tab(scene.other);
        });
        settle(&mut runtime);
        let next = active(&runtime);
        assert!(
            shows(&runtime, &tab_key(next)),
            "{section:?}: the next tab shows"
        );
    }
}

/// Drags the row keyed `from` by pointer onto the row keyed `onto`, `nudge` points below its
/// middle, frame by frame, and drops it there. A folder shrinks to one slot as its drag starts,
/// so `onto` is found after that. Asserts no tab, folder or drop slot key shows twice on any
/// frame.
fn drag_onto(runtime: &mut Runtime<AppState>, from: &str, onto: &str, nudge: f32) {
    let (x, y) = runtime.find(from).unwrap();
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_move(x, y + 8.0);
    settle(runtime);
    let (_, to) = runtime.find(onto).unwrap();
    let to = to + nudge;
    for step in 1..=20 {
        runtime.pointer_move(x, y + 8.0 + (to - y - 8.0) * step as f32 / 20.0);
        runtime.frame(1.0 / 60.0);
        let mut keys: Vec<_> = runtime
            .elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| {
                [
                    "folder-", "tab-", "Pinned-", "Regular-", "pinned-", "regular-",
                ]
                .iter()
                .any(|prefix| key.starts_with(prefix))
            })
            .collect();
        keys.sort();
        let repeats: Vec<_> = keys.windows(2).filter(|w| w[0] == w[1]).collect();
        assert!(repeats.is_empty(), "step {step} repeats {repeats:?}");
    }
    runtime.pointer_up(x, to);
    settle(runtime);
}

#[test]
fn a_folder_drags_whole_between_pinned_and_regular_tabs() {
    for (from, to) in [
        (TabSection::Regular, TabSection::Pinned),
        (TabSection::Pinned, TabSection::Regular),
    ] {
        let (mut state, scene) = scene(from, false, Active::Outside);
        let target = state.browser.open_tab("target.example").unwrap();
        if to == TabSection::Pinned {
            let count = state.browser.section_tabs(to).count();
            state.browser.move_tab_to(target, to, count).unwrap();
        }
        state.browser.activate_tab(scene.outside);
        let mut runtime = runtime(state);

        drag_onto(
            &mut runtime,
            &header_key(scene.folder),
            &tab_key(target),
            0.0,
        );

        let browser = &runtime.state.browser;
        for folder in [scene.folder, scene.sub] {
            assert_eq!(browser.folder(folder).unwrap().section, to, "{from:?}");
        }
        for tab in [scene.direct, scene.other, scene.deep] {
            let tab = browser.tab(tab).unwrap();
            assert_eq!(tab.section(), to, "{from:?}: the tabs go along");
            assert_eq!(
                tab.pinned_page().is_some(),
                to == TabSection::Pinned,
                "{from:?}: pinning keeps each tab's page, unpinning forgets it"
            );
        }
        assert_eq!(browser.tab(scene.outside).unwrap().section(), from);
        assert!(shows(&runtime, &header_key(scene.folder)), "{from:?}");
    }
}

#[test]
fn a_folder_drops_into_the_pin_spot_of_a_window_with_no_pinned_tabs() {
    let (state, scene) = scene(TabSection::Regular, false, Active::Outside);
    let mut runtime = runtime(state);
    // The spot shows only while dragging, so aim at the top of the regular list above it.
    let (x, y) = runtime.find(&header_key(scene.folder)).unwrap();
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_move(x, y - 30.0);
    runtime.frame(1.0 / 60.0);
    settle(&mut runtime);
    let (_, spot) = runtime.find("pinned-drop-placeholder").unwrap();
    for step in 1..=10 {
        runtime.pointer_move(x, y - 30.0 + (spot - y + 30.0) * step as f32 / 10.0);
        runtime.frame(1.0 / 60.0);
    }
    runtime.pointer_up(x, spot);
    settle(&mut runtime);
    let browser = &runtime.state.browser;
    assert_eq!(
        browser.folder(scene.folder).unwrap().section,
        TabSection::Pinned
    );
    assert!(browser.tab(scene.deep).unwrap().pinned_page().is_some());
}

#[test]
fn a_tab_drags_into_an_open_closed_or_empty_folder_and_back_out() {
    #[derive(Clone, Copy, Debug)]
    enum Into {
        Open,
        Closed,
        Empty,
    }
    for section in [TabSection::Pinned, TabSection::Regular] {
        for into in [Into::Open, Into::Closed, Into::Empty] {
            let case = format!("{section:?} {into:?}");
            let (mut state, scene) = scene(section, false, Active::Outside);
            let target = match into {
                Into::Empty => state
                    .browser
                    .create_empty_folder(section, None, "Empty")
                    .unwrap(),
                _ => scene.folder,
            };
            if matches!(into, Into::Closed) {
                state.browser.set_folder_collapsed(target, true);
            }
            let mut runtime = runtime(state);

            drag_onto(
                &mut runtime,
                &tab_key(scene.outside),
                &header_key(target),
                0.0,
            );
            let browser = &runtime.state.browser;
            assert_eq!(
                browser.tab(scene.outside).unwrap().folder(),
                Some(target),
                "{case}: dropped on the header, the tab goes inside"
            );
            assert_eq!(active(&runtime), scene.outside, "{case}");
            assert!(
                shows(&runtime, &tab_key(scene.outside)),
                "{case}: the tab on screen stays in view"
            );
            assert_eq!(
                browser.folder(target).unwrap().collapsed,
                matches!(into, Into::Closed),
                "{case}: the folder stays as it was"
            );

            // Back out, just above the header, back at the top of the section.
            drag_onto(
                &mut runtime,
                &tab_key(scene.outside),
                &header_key(target),
                -theme_row_quarter(),
            );
            let tab = runtime.state.browser.tab(scene.outside).unwrap();
            assert_eq!(tab.folder(), None, "{case}: dragged back out");
            assert_eq!(tab.section(), section, "{case}");
        }
    }
}

/// Far enough above a header's middle to land before it rather than in it.
fn theme_row_quarter() -> f32 {
    crate::ui::theme::ROW_HEIGHT * 0.4
}

#[test]
fn tabs_and_folders_drag_between_nested_folders() {
    for section in [TabSection::Pinned, TabSection::Regular] {
        let (state, scene) = scene(section, false, Active::Outside);
        let mut runtime = runtime(state);

        drag_onto(
            &mut runtime,
            &tab_key(scene.outside),
            &header_key(scene.sub),
            0.0,
        );
        let browser = &runtime.state.browser;
        assert_eq!(
            browser.tab(scene.outside).unwrap().folder(),
            Some(scene.sub),
            "{section:?}: onto the subfolder's header"
        );

        drag_onto(
            &mut runtime,
            &tab_key(scene.deep),
            &header_key(scene.folder),
            0.0,
        );
        let browser = &runtime.state.browser;
        assert_eq!(
            browser.tab(scene.deep).unwrap().folder(),
            Some(scene.folder),
            "{section:?}: out of the subfolder onto its parent's header"
        );

        drag_onto(
            &mut runtime,
            &header_key(scene.sub),
            &header_key(scene.folder),
            -theme_row_quarter(),
        );
        let browser = &runtime.state.browser;
        let sub = browser.folder(scene.sub).unwrap();
        let parent = browser.parent_of(crate::browser::folders::Node::Folder(scene.sub));
        assert_eq!(parent, None, "{section:?}: the subfolder out to the root");
        assert_eq!(sub.section, section, "{section:?}");
        assert_eq!(
            browser.tab(scene.outside).unwrap().folder(),
            Some(scene.sub),
            "{section:?}: its tab goes with it"
        );
        assert!(shows(&runtime, &header_key(scene.sub)), "{section:?}");

        drag_onto(
            &mut runtime,
            &header_key(scene.sub),
            &header_key(scene.folder),
            0.0,
        );
        let parent = runtime
            .state
            .browser
            .parent_of(crate::browser::folders::Node::Folder(scene.sub));
        assert_eq!(
            parent,
            Some(scene.folder),
            "{section:?}: and back in, onto the header"
        );
    }
}

#[test]
fn a_tab_dropped_into_a_closed_folder_settles_where_it_shows() {
    for peeks in [false, true] {
        let (mut state, scene) = scene(TabSection::Regular, false, Active::Inside);
        let below = state.browser.open_tab("below.example").unwrap();
        if peeks {
            state.browser.activate_tab(below);
        }
        state.browser.set_folder_collapsed(scene.folder, true);
        let mut runtime = runtime(state);

        let (x, y) = runtime.find(&tab_key(below)).unwrap();
        let (_, header) = runtime.find(&header_key(scene.folder)).unwrap();
        runtime.pointer_move(x, y);
        runtime.pointer_down(x, y);
        runtime.frame(1.0 / 60.0);
        runtime.pointer_move(x, y - 8.0);
        settle(&mut runtime);
        for step in 1..=20 {
            runtime.pointer_move(x, y - 8.0 + (header - y + 8.0) * step as f32 / 20.0);
            runtime.frame(1.0 / 60.0);
        }
        // The slot opened above the header pushes it down, so follow it.
        let (_, header) = runtime.find(&header_key(scene.folder)).unwrap();
        runtime.pointer_move(x, header);
        settle(&mut runtime);
        let (_, header) = runtime.find(&header_key(scene.folder)).unwrap();
        runtime.pointer_up(x, header);
        runtime.frame(1.0 / 60.0);
        runtime.frame(1.0 / 60.0);

        assert_eq!(
            runtime.state.browser.tab(below).unwrap().folder(),
            Some(scene.folder)
        );
        // A hidden tab's card rests where it was dropped instead of travelling back to the slot
        // shown before the pointer reached the header; a tab that peeks out lands on its row.
        let visual = runtime.state.tab_drag.visual().expect("the card settles");
        settle(&mut runtime);
        assert!(runtime.state.tab_drag.visual().is_none(), "peeks {peeks}");
        let lands = if peeks {
            runtime.find(&tab_key(below)).unwrap().1
        } else {
            header
        };
        let centre = visual.to[1] + visual.to_size[1] / 2.0;
        assert!(
            (centre - lands).abs() < 1.0,
            "peeks {peeks}: the card settles at {centre}, not {lands}"
        );
    }
}

#[test]
fn holding_a_drag_on_a_closed_header_opens_it_only_after_an_uninterrupted_delay() {
    let (mut state, scene) = scene(TabSection::Regular, false, Active::Inside);
    let below = state.browser.open_tab("below.example").unwrap();
    state.browser.set_folder_collapsed(scene.folder, true);
    let mut runtime = runtime(state);
    runtime.poll = Some(crate::app::poll);
    let closed = |state: &AppState| state.browser.folder(scene.folder).unwrap().collapsed;
    let (x, y) = runtime.find(&tab_key(below)).unwrap();
    let (_, header) = runtime.find(&header_key(scene.folder)).unwrap();
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.016);
    runtime.pointer_move(x, header);
    runtime.frame(0.016);
    assert_eq!(runtime.state.tab_drag.drop_header(), Some(scene.folder));
    runtime.frame(0.30);
    runtime.pointer_move(x + 400.0, header);
    runtime.frame(0.016);
    assert_eq!(runtime.state.tab_drag.drop_header(), None);
    runtime.frame(0.20);
    assert!(closed(&runtime.state));

    let (_, header) = runtime.find(&header_key(scene.folder)).unwrap();
    runtime.pointer_move(x, header);
    runtime.frame(0.016);
    runtime.frame(0.39);
    assert!(closed(&runtime.state));
    runtime.frame(0.02);
    assert!(!closed(&runtime.state));
    assert!(icon_open(&runtime, scene.folder));
    settle(&mut runtime);
    assert!(shows(&runtime, &tab_key(scene.direct)));
    runtime.pointer_up(x, header);
    runtime.frame(0.016);
    assert_eq!(runtime.state.tab_drag.drop_header(), None);
    assert_eq!(
        runtime.state.browser.folder(scene.folder).unwrap().children[0],
        crate::browser::folders::Node::Tab(below)
    );
}

#[test]
fn restoring_a_split_reveals_both_closed_branches() {
    let (mut state, scene) = scene(TabSection::Pinned, false, Active::Inside);
    state.browser.place_split(scene.direct, 0);
    state.browser.place_split(scene.deep, 1);
    state.toggle_folder(scene.sub);
    state.toggle_folder(scene.folder);
    let mut restored = AppState::new(None);
    restored.restore_session(&state.session_snapshot());
    let runtime = runtime(restored);
    let folders = runtime.state.browser.folders();
    assert_eq!(folders.len(), 2);
    for folder in folders {
        assert!(folder.collapsed);
        assert!(icon_open(&runtime, folder.id));
    }
}

#[test]
fn a_background_link_stays_hidden_while_keyboard_navigation_and_undo_reveal_tabs() {
    let (mut state, scene) = scene(TabSection::Regular, false, Active::Inside);
    state.toggle_folder(scene.folder);
    state.browser.insert_popup(scene.direct, 1, false);
    let mut runtime = runtime(state);
    assert!(!icon_open(&runtime, scene.folder));
    runtime.update(|state, tx| {
        crate::shortcuts::dispatch(state, crate::shortcuts::Shortcut::NextTab, tx);
    });
    settle(&mut runtime);
    assert!(icon_open(&runtime, scene.folder));
    runtime.update(move |state, _| {
        state.activate(scene.outside);
        state.close_now(scene.other);
    });
    settle(&mut runtime);
    assert!(!icon_open(&runtime, scene.folder));
    runtime.update(|state, _| {
        state.reopen_recently_closed(0).unwrap();
    });
    settle(&mut runtime);
    assert!(icon_open(&runtime, scene.folder));
}

#[test]
fn the_switcher_and_command_palette_reveal_tabs_without_expanding_the_folder() {
    let (mut state, scene) = scene(TabSection::Regular, false, Active::Inside);
    state.activate(scene.outside);
    state.toggle_folder(scene.folder);
    let mut runtime = runtime(state);
    runtime.update(|_, tx| tx.focus(crate::ui::VIEWPORT, false));
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    runtime.frame(0.0);
    runtime.physical_input(elaris_ui::PhysicalInput::Modifiers(Mods::default()));
    settle(&mut runtime);
    assert_eq!(active(&runtime), scene.direct);
    assert!(icon_open(&runtime, scene.folder));
    runtime.update(move |state, tx| {
        state.browser.set_folder_collapsed(scene.folder, true);
        let next = crate::omnibox::command_suggestions("next tab")
            .into_iter()
            .find(|s| {
                s.action == crate::omnibox::Action::RunCommand(crate::shortcuts::Shortcut::NextTab)
            })
            .unwrap();
        state.choose_suggestion(next, tx);
    });
    settle(&mut runtime);
    assert_eq!(active(&runtime), scene.other);
    assert!(icon_open(&runtime, scene.folder));
    assert!(!shows(&runtime, &tab_key(scene.direct)));
}

#[test]
fn a_right_click_outside_an_open_menu_opens_the_menu_for_what_was_clicked() {
    let (state, scene) = scene(TabSection::Regular, false, Active::Inside);
    let mut runtime = runtime(state);
    let press = |runtime: &mut Runtime<AppState>, key: &str, secondary: bool| {
        let (x, y) = runtime.find(key).unwrap();
        if secondary {
            runtime.secondary_down(x, y);
            runtime.secondary_up(x, y);
        } else {
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
        }
        settle(runtime);
    };
    press(&mut runtime, &header_key(scene.folder), true);
    assert_eq!(runtime.state.context_folder(), Some(scene.folder));

    // A primary press outside only closes the menu: the tab it lands on stays in the background.
    press(&mut runtime, &tab_key(scene.outside), false);
    assert!(runtime.state.context_menu().is_none());
    assert_eq!(active(&runtime), scene.direct);

    press(&mut runtime, &header_key(scene.folder), true);
    press(&mut runtime, &tab_key(scene.outside), true);
    assert_eq!(runtime.state.context_folder(), None);
    assert_eq!(
        runtime.state.context_menu().map(|(tab, _)| tab),
        Some(Some(scene.outside))
    );
}

#[test]
fn a_menu_a_right_click_replaces_appears_at_its_new_place_without_sliding() {
    let (state, scene) = scene(TabSection::Regular, false, Active::Inside);
    let mut runtime = runtime(state);
    let menu = "sidebar-context-menu-menu";
    let right_click = |runtime: &mut Runtime<AppState>, key: &str| {
        let (x, y) = runtime.find(key).unwrap();
        runtime.secondary_down(x, y);
        runtime.secondary_up(x, y);
        runtime.frame(1.0 / 60.0);
        let first = runtime.presented(menu).unwrap();
        let row = runtime.presented("sidebar-context-menu-item1").unwrap().1;
        settle(runtime);
        (first, row, runtime.presented(menu).unwrap().0)
    };
    let ((_, panel), row, _) = right_click(&mut runtime, &header_key(scene.folder));
    assert!(
        row < panel,
        "a fresh menu's rows still fade in after its panel"
    );
    for key in [tab_key(scene.outside), header_key(scene.folder)] {
        let ((first, _), _, settled) = right_click(&mut runtime, &key);
        assert_eq!(
            first, settled,
            "the menu for {key} starts where and as big as it settles"
        );
    }
}
