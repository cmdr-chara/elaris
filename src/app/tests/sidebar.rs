// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use elaris_core::settings::SidebarSide;
use elaris_ui::Mods;

mod close_motion;

#[test]
fn layout_submenu_stays_open_across_parent_rows_until_the_pointer_turns_away() {
    use elaris_ui::{Env, PointerPress, Runtime};

    // At the right window edge the submenu opens to the left.
    for x in [40.0, 920.0] {
        let mut state = AppState::new(Some("one.example"));
        state.open_context_menu(None, PointerPress { x, y: 80.0 });
        let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        settle(&mut window);
        let row = |window: &Runtime<AppState>, label: &str| {
            window
                .elements()
                .into_iter()
                .find(|item| !item.exiting && item.label.as_deref() == Some(label))
                .unwrap()
                .rect
        };
        let [left, top, width, height] = row(&window, "Browser Layout");
        let (x, y) = (left + width / 2.0, top + height / 2.0);
        window.pointer_move(x, y);
        settle(&mut window);
        let [edge, top, width, height] = row(&window, "Compact toolbar");
        let end = if edge > x {
            edge + 2.0
        } else {
            edge + width - 2.0
        };
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            window.pointer_move(x + (end - x) * t, y + (top + height / 2.0 - y) * t);
            window.frame(1.0 / 60.0);
            assert!(window.state.open_menu_submenu.is_some(), "step {step}");
        }
        settle(&mut window);
        assert!(window.state.open_menu_submenu.is_some());
        window.pointer_move(x, y + 3.0 * height);
        settle(&mut window);
        assert!(window.state.open_menu_submenu.is_none());
    }
}

#[test]
fn favourite_tiles_fill_each_responsive_row() {
    use elaris_ui::{Env, Runtime};

    for favourite_count in 0..=9 {
        let mut candidate = AppState::new(Some("one.example"));
        let mut candidate_ids = vec![candidate.browser.active_tab().unwrap().id()];
        for index in 1..9 {
            candidate_ids.push(
                candidate
                    .browser
                    .open_tab(&format!("tab-{index}.example"))
                    .unwrap(),
            );
        }
        for (index, id) in candidate_ids
            .iter()
            .take(favourite_count)
            .copied()
            .enumerate()
        {
            candidate
                .browser
                .move_tab_to(id, TabSection::Favourite, index)
                .unwrap();
        }
        let mut runtime = Runtime::new(
            candidate,
            crate::ui::view,
            (960.0, 640.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);

        let elements = runtime.elements();
        if favourite_count == 0 {
            assert!(
                !elements
                    .iter()
                    .any(|element| element.key.as_deref() == Some("favourites-grid"))
            );
            continue;
        }
        let grid = elements
            .iter()
            .find(|element| element.key.as_deref() == Some("favourites-grid"))
            .expect("the favourites grid is visible")
            .rect;
        let tiles: Vec<_> = candidate_ids
            .iter()
            .take(favourite_count)
            .map(|id| {
                elements
                    .iter()
                    .find(|element| {
                        element.key.as_deref() == Some(&format!("favourite-{}", id.raw()))
                    })
                    .expect("each favourite has a tile")
                    .rect
            })
            .collect();

        for (row_index, row) in tiles.chunks(4).enumerate() {
            let row_count = row.len();
            let gap = if row_count > 1 {
                row[1][0] - row[0][0] - row[0][2]
            } else {
                0.0
            };
            let expected_width = (grid[2] - gap * (row_count - 1) as f32) / row_count as f32;
            assert!((row[0][0] - grid[0]).abs() < 0.1);
            assert!(
                (row[0][1]
                    - (grid[1]
                        + row_index as f32 * (48.0 + if row_count > 1 { gap } else { 8.0 })))
                .abs()
                    < 0.1
            );
            for (column, tile) in row.iter().enumerate() {
                assert!((tile[2] - expected_width).abs() < 0.1);
                assert_eq!(tile[3], 48.0);
                if column > 0 {
                    assert!((tile[0] - row[column - 1][0] - expected_width - gap).abs() < 0.1);
                }
            }
            let last = row.last().unwrap();
            assert!((last[0] + last[2] - (grid[0] + grid[2])).abs() < 0.1);
        }
    }

    // The same count reflows against the narrower sidebar's actual content width.
    let mut narrow = AppState::new(Some("one.example"));
    narrow.sidebar.width = 220.0;
    let mut narrow_ids = vec![narrow.browser.active_tab().unwrap().id()];
    for index in 1..4 {
        narrow_ids.push(
            narrow
                .browser
                .open_tab(&format!("narrow-{index}.example"))
                .unwrap(),
        );
    }
    for (index, id) in narrow_ids.iter().copied().enumerate() {
        narrow
            .browser
            .move_tab_to(id, TabSection::Favourite, index)
            .unwrap();
    }
    let mut runtime = Runtime::new(
        narrow,
        crate::ui::view,
        (960.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let elements = runtime.elements();
    let grid = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("favourites-grid"))
        .unwrap()
        .rect;
    let tile = elements
        .iter()
        .find(|element| {
            element.key.as_deref() == Some(&format!("favourite-{}", narrow_ids[0].raw()))
        })
        .unwrap()
        .rect;
    let next = elements
        .iter()
        .find(|element| {
            element.key.as_deref() == Some(&format!("favourite-{}", narrow_ids[1].raw()))
        })
        .unwrap()
        .rect;
    let gap = next[0] - tile[0] - tile[2];
    assert!((tile[2] - (grid[2] - 3.0 * gap) / 4.0).abs() < 0.1);
}
#[test]
fn adding_a_favourite_animates_existing_tile_and_favicon_during_preview() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let favourite = state.browser.active_tab().unwrap().id();
    let regular = state.browser.open_tab("two.example").unwrap();
    state
        .browser
        .move_tab_to(favourite, TabSection::Favourite, 0)
        .unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    let element = |runtime: &Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap()
    };
    let favourite_tile = format!("favourite-{}", favourite.raw());
    let initial_tile = element(&runtime, &favourite_tile);
    let initial_icon = element(&runtime, &format!("favourite-icon-{}", favourite.raw()));
    let regular_row = element(&runtime, &format!("tab-{}", regular.raw()));
    let grid = element(&runtime, "favourites-grid").rect;
    let pointer = [
        regular_row.rect[0] + 24.0,
        regular_row.rect[1] + regular_row.rect[3] / 2.0,
    ];
    runtime.pointer_move(pointer[0], pointer[1]);
    runtime.pointer_down(pointer[0], pointer[1]);
    runtime.frame(0.0);

    let destination = [grid[0] + grid[2] * 0.75, grid[1] + grid[3] / 2.0];
    runtime.pointer_move(destination[0], destination[1]);
    runtime.frame(1.0 / 60.0);

    assert!(runtime.state.tab_drag.is_dragging());
    assert_eq!(
        runtime.state.browser.tab(regular).unwrap().section(),
        TabSection::Regular
    );
    let preview = element(&runtime, &favourite_tile);
    let preview_icon = element(&runtime, &format!("favourite-icon-{}", favourite.raw()));
    assert!(preview.target[2] < initial_tile.rect[2] * 0.75);
    assert!(
        preview.rect[2] < initial_tile.rect[2] && preview.rect[2] > preview.target[2],
        "the existing tile eases to its new width during the drag: {:?} -> {:?}",
        preview.rect,
        preview.target
    );
    assert!(
        preview_icon.target[0] < initial_icon.rect[0]
            && preview_icon.rect[0] < initial_icon.rect[0]
            && preview_icon.rect[0] > preview_icon.target[0],
        "the favicon follows the tile's live horizontal layout motion: {:?} -> {:?}",
        preview_icon.rect,
        preview_icon.target
    );
    assert_eq!(
        runtime.state.browser.active_tab().map(Tab::id),
        Some(favourite),
        "dragging a background tab must not activate it"
    );
}

#[test]
fn activating_an_internal_tab_does_not_snap_sidebar_animations() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let web = state.browser.active_tab().unwrap().id();
    let internal = state.browser.open_tab("elaris://settings").unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    let tab_key = format!("tab-{}", internal.raw());
    let row = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&tab_key))
        .expect("internal tab is shown in the sidebar")
        .rect;
    let point = (row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
    runtime.pointer_move(point.0, point.1);
    runtime.frame(0.0);
    let old_close_key = format!("close-{}", web.raw());
    let old_close = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&old_close_key))
        .expect("the active web tab's close button is visible");
    assert_eq!(old_close.opacity, 1.0);

    runtime.pointer_down(point.0, point.1);
    runtime.pointer_up(point.0, point.1);
    runtime.frame(1.0 / 60.0);

    assert_eq!(
        runtime.state.browser.active_tab().map(Tab::id),
        Some(internal)
    );
    let close = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&old_close_key))
        .expect("the previous active tab's close button remains in the sidebar");
    assert!(
        close.opacity > 0.0 && close.opacity < 1.0,
        "the previous tab's close button should fade out after the internal tab is activated, got {}",
        close.opacity
    );
}

#[test]
fn opening_an_internal_page_from_an_app_update_animates_its_sidebar_row() {
    use elaris_ui::{App, AppSpec, Env};

    let mut runtime = App::new(AppSpec::new(
        "Elaris test",
        (960.0, 640.0),
        || AppState::new(Some("one.example")),
        crate::ui::view,
    ))
    .headless_runtime((960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    runtime.update(crate::app::open_settings);
    runtime.frame(1.0 / 60.0);

    let internal = runtime.state.browser.active_tab().unwrap();
    assert!(internal.is_internal());
    let row = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&format!("tab-{}", internal.id().raw())))
        .expect("the new internal tab appears in the sidebar");
    assert!(
        row.in_growing_row,
        "the new internal tab should still be entering after one frame"
    );
}

#[test]
fn favourite_morph_keeps_the_dragged_favicon_moving_inside_the_tile() {
    use elaris_ui::{Env, Runtime};

    let state = AppState::new(Some("one.example"));
    let tab = state.browser.active_tab().unwrap().id();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let rect = |runtime: &Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let row = rect(&runtime, &format!("tab-{}", tab.raw()));
    let scroll = rect(&runtime, "tabs-scroll");
    let (x, y) = (row[0] + 24.0, row[1] + row[3] / 2.0);
    let destination_y = scroll[1] - 20.0;
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x, destination_y);
    runtime.frame(1.0 / 60.0);
    assert!(runtime.state.tab_drag.is_dragging());

    let tracking_point = [x + 40.0, destination_y + 4.0];
    runtime.pointer_move(tracking_point[0], tracking_point[1]);
    runtime.frame(1.0 / 60.0);
    let live_visual = rect(&runtime, "tab-drag-visual");
    assert!((live_visual[0] - (tracking_point[0] - 24.0)).abs() < 0.1);
    assert!((live_visual[1] - (tracking_point[1] - 17.0)).abs() < 0.1);

    runtime.pointer_up(tracking_point[0], tracking_point[1]);
    for _ in 0..5 {
        runtime.frame(1.0 / 60.0);
    }
    assert_eq!(
        runtime.state.browser.tab(tab).map(Tab::section),
        Some(TabSection::Favourite)
    );

    let visual = rect(&runtime, "tab-drag-visual");
    let icon = rect(&runtime, "drag-tab-icon");
    assert!(
        icon[0] + icon[2] / 2.0 > visual[0] + visual[2] / 3.0,
        "the favicon moves toward the tile center during the morph: icon {icon:?}, visual {visual:?}"
    );

    for step in [0.007, 0.014, 0.005, 0.022].into_iter().cycle().take(80) {
        runtime.frame(step);
    }
    assert!(runtime.state.tab_drag.visual().is_none());
    assert!(element_rect(&runtime, &format!("favourite-{}", tab.raw())).is_some());
}
#[test]
fn a_tab_dropped_in_a_later_space_stays_in_the_sidebar_as_it_settles() {
    use elaris_ui::{Env, Runtime};

    for side in [SidebarSide::Left, SidebarSide::Right] {
        let mut state = AppState::new(Some("one.example"));
        state.settings.sidebar_side = side;
        let work = state.browser.create_space("Work", None, None).unwrap();
        state.browser.focus_space(work);
        let first = state.browser.open_tab("two.example").unwrap();
        let second = state.browser.open_tab("three.example").unwrap();
        let third = state.browser.open_tab("four.example").unwrap();
        let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        settle(&mut window);
        let row = |id: TabId| window.presented(&format!("tab-{}", id.raw())).unwrap().0;
        let [left, top, _, height] = row(second);
        let [_, bottom, _, _] = row(third);
        let x = left + 24.0;
        let y = top + height / 2.0;
        let drop_y = bottom + height / 2.0 + 5.0;

        window.pointer_move(x, y);
        window.pointer_down(x, y);
        window.frame(0.0);
        window.pointer_move(x, drop_y);
        window.frame(1.0 / 60.0);
        assert!(window.state.tab_drag.is_dragging());
        window.pointer_up(x, drop_y);
        let mut saw_card = false;
        for _ in 0..60 {
            window.frame(1.0 / 60.0);
            if let Some(([card_x, ..], _)) = window.presented("tab-drag-visual") {
                saw_card = true;
                assert!(
                    (card_x - left).abs() < 1.0,
                    "{side:?} card moved from {left} to {card_x}"
                );
            }
        }
        assert_eq!(
            window
                .state
                .browser
                .space_tabs()
                .map(Tab::id)
                .collect::<Vec<_>>(),
            [first, third, second]
        );
        assert!(saw_card && window.state.tab_drag.visual().is_none());
    }
}

#[test]
fn tab_reorder_survives_polling_with_tabs_in_another_space() {
    use elaris_ui::{Env, Runtime, Tx};

    let mut state = AppState::new(Some("home.example"));
    let home_tab = state.browser.active_tab().unwrap().id();
    let work = state.browser.create_space("Work", None, None).unwrap();
    state.browser.focus_space(work);
    let first = state.browser.open_tab("first.example").unwrap();
    let second = state.browser.open_tab("second.example").unwrap();
    let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    settle(&mut window);
    let row = |id: TabId| window.presented(&format!("tab-{}", id.raw())).unwrap().0;
    let [left, top, _, height] = row(first);
    let x = left + 24.0;
    let y = top + height / 2.0;
    let drop_y = row(second)[1] + height / 2.0 + 5.0;
    window.pointer_move(x, y);
    window.pointer_down(x, y);
    window.frame(0.0);
    window.pointer_move(x, drop_y);
    window.frame(1.0 / 60.0);
    assert!(window.state.tab_drag.is_dragging());
    crate::app::poll(&mut window.state, 1.0, &mut Tx::default());
    assert!(window.state.tab_drag.is_dragging());
    window.pointer_up(x, drop_y);
    settle(&mut window);
    let browser = &window.state.browser;
    assert_eq!(
        browser.space_tabs().map(Tab::id).collect::<Vec<_>>(),
        [second, first]
    );
    assert!(browser.tab(home_tab).is_some());
}

#[test]
fn dragging_a_background_tab_reorders_live_without_activating_it() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    let rect = |runtime: &Runtime<AppState>, id: TabId| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&format!("tab-{}", id.raw())))
            .unwrap()
            .rect
    };
    let before_first_y = rect(&runtime, first)[1];
    let second_rect = rect(&runtime, second);
    let third_rect = rect(&runtime, third);
    let before_order = [first, second, third];
    let pointer_x = second_rect[0] + 24.0;
    let pointer_y = second_rect[1] + second_rect[3] / 2.0;
    runtime.pointer_move(pointer_x, pointer_y);
    runtime.pointer_down(pointer_x, pointer_y);
    runtime.frame(0.0);
    runtime.pointer_move(pointer_x, third_rect[1] + third_rect[3] / 2.0 + 5.0);
    runtime.frame(1.0 / 60.0);

    assert!(runtime.state.tab_drag.is_dragging());
    assert_eq!(
        runtime
            .state
            .browser
            .tabs()
            .iter()
            .map(Tab::id)
            .collect::<Vec<_>>(),
        before_order,
        "the browser order stays committed until release"
    );
    // The spot to pin into grows in above the list, so rows are measured from the first tab.
    let first_rect = rect(&runtime, first);
    let third_mid_y = rect(&runtime, third)[1] - first_rect[1];
    assert!(
        third_mid_y < third_rect[1] - before_first_y
            && third_mid_y > second_rect[1] - before_first_y,
        "the neighbouring row starts moving into the preview slot"
    );

    let release_y = third_rect[1] + third_rect[3] / 2.0 + 5.0;
    let dragged_visual = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("tab-drag-visual"))
        .expect("drag overlay is visible");
    assert!(
        (dragged_visual.rect[0] - second_rect[0]).abs() < 0.1,
        "drag visual x {} differs from row x {}",
        dragged_visual.rect[0],
        second_rect[0]
    );
    assert!(
        (dragged_visual.rect[1] - (release_y - second_rect[3] / 2.0)).abs() < 0.1,
        "drag visual y {} differs from expected row y {}",
        dragged_visual.rect[1],
        release_y - second_rect[3] / 2.0
    );
    runtime.pointer_up(pointer_x, release_y);
    runtime.frame(1.0 / 60.0);

    assert_eq!(
        runtime
            .state
            .browser
            .tabs()
            .iter()
            .map(Tab::id)
            .collect::<Vec<_>>(),
        [first, third, second]
    );
    assert_eq!(runtime.state.browser.active_tab().map(Tab::id), Some(first));
    assert!(
        runtime.state.tab_drag.visual().is_some(),
        "the drop is still settling"
    );
}
#[test]
fn dragging_a_tab_in_a_window_without_pinned_tabs_offers_a_spot_to_pin_it() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let spot = "pinned-drop-placeholder";
    assert!(element_rect(&runtime, spot).is_none());

    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", third.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x, y + 12.0);
    runtime.frame(1.0 / 60.0);
    runtime.frame(2.0 / 60.0);
    assert!(element_rect(&runtime, spot).is_some());
    let growing = element_rect(&runtime, "pinned-section").unwrap()[3];
    assert!(
        growing < crate::ui::theme::ROW_HEIGHT,
        "the spot's space opens smoothly rather than at once: {growing}"
    );
    for frame in 3..60 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    let [sx, sy, sw, sh] = element_rect(&runtime, spot).unwrap();
    assert_eq!(sh, crate::ui::theme::ROW_HEIGHT);

    let [x, y] = [sx + sw / 2.0, sy + sh / 2.0];
    runtime.pointer_move(x, y);
    runtime.frame(61.0 / 60.0);
    runtime.pointer_up(x, y);
    for frame in 62..120 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    assert_eq!(
        runtime.state.browser.tab(third).map(Tab::section),
        Some(TabSection::Pinned)
    );
    assert!(element_rect(&runtime, spot).is_none());
}

#[test]
fn an_empty_pinned_section_stays_hidden_until_a_tab_is_pinned() {
    use elaris_ui::{Env, Runtime};

    let state = AppState::new(Some("one.example"));
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    assert!(element_rect(&runtime, "pinned-section").is_none());
}

#[test]
fn sidebar_player_controls_only_the_background_tab() {
    use crate::engine::{Command, Engine, TabUpdate, ViewCommand};
    use elaris::engine_api::{Playback, PlaybackAction};
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("radio.example"));
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let source = state.browser.active_tab().unwrap().id();
    let track = Playback {
        title: "A very long title for a small sidebar".into(),
        playing: true,
        previous: true,
        next: true,
        elapsed: Some(10.0),
        duration: Some(120.0),
        ..Default::default()
    };
    state
        .browser
        .tab_mut(source)
        .unwrap()
        .update(TabUpdate::Playback(Some(track)));
    assert!(state.browser.background_player().is_none());
    let active = state.browser.open_tab("notes.example").unwrap();
    state.activate(active);
    state.sidebar.width = crate::ui::theme::SIDEBAR_MIN_WIDTH;
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    settle(&mut runtime);
    let [_, y, _, h] = element_rect(&runtime, "sidebar-player").unwrap();
    assert!(y + h <= element_rect(&runtime, "sidebar-bottom-controls").unwrap()[1]);
    for (key, action) in [
        ("player-pause", PlaybackAction::Pause),
        ("player-next", PlaybackAction::Next),
        ("player-previous", PlaybackAction::Previous),
        (
            &format!("player-seek-{}", source.raw()),
            PlaybackAction::Seek(60.0),
        ),
    ] {
        click(&mut runtime, key);
        assert!(
            fake.commands
                .try_iter()
                .any(|command| command == Command::View(source, ViewCommand::Playback(action)))
        );
        assert_eq!(runtime.state.browser.active_tab().unwrap().id(), active);
    }
    runtime.update(|state, _| {
        state
            .browser
            .tab_mut(source)
            .unwrap()
            .update(TabUpdate::Playback(Some(Playback::default())));
    });
    settle(&mut runtime);
    assert!(element_rect(&runtime, "player-next").is_none());
    assert!(element_rect(&runtime, &format!("player-seek-{}", source.raw())).is_none());
    click(&mut runtime, "player-play");
    assert!(fake.commands.try_iter().any(
        |command| command == Command::View(source, ViewCommand::Playback(PlaybackAction::Play))
    ));
    click(&mut runtime, "player-source");
    assert_eq!(runtime.state.browser.active_tab().unwrap().id(), source);
    assert!(element_rect(&runtime, "sidebar-player").is_none());
}

#[test]
fn a_tab_click_without_drag_still_selects_the_tab() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    let row = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&format!("tab-{}", second.raw())))
        .unwrap()
        .rect;
    let (x, y) = (row[0] + 24.0, row[1] + row[3] / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);

    assert_eq!(
        runtime.state.browser.active_tab().map(Tab::id),
        Some(second)
    );
    assert_eq!(
        runtime
            .state
            .browser
            .tabs()
            .iter()
            .map(Tab::id)
            .collect::<Vec<_>>(),
        [first, second],
        "clicking leaves tab order unchanged"
    );
    assert!(!runtime.state.tab_drag.is_dragging());
}
#[test]
fn escape_cancels_a_live_tab_preview_without_persisting_an_order_change() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let row = |runtime: &Runtime<AppState>, id: TabId| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&format!("tab-{}", id.raw())))
            .unwrap()
            .rect
    };
    let second_rect = row(&runtime, second);
    let third_rect = row(&runtime, third);
    let (x, y) = (second_rect[0] + 24.0, second_rect[1] + second_rect[3] / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x, third_rect[1] + third_rect[3] / 2.0 + 5.0);
    runtime.frame(1.0 / 60.0);
    assert!(runtime.state.tab_drag.is_dragging());

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);

    assert_eq!(
        runtime
            .state
            .browser
            .tabs()
            .iter()
            .map(Tab::id)
            .collect::<Vec<_>>(),
        [first, second, third]
    );
    assert!(!runtime.state.tab_drag.is_dragging());
    assert!(
        runtime.state.tab_drag.visual().is_some(),
        "cancellation settles the shared visual back to its source"
    );
}

#[test]
fn new_tab_at_top_lands_below_the_button_and_pushes_tabs_down() {
    use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

    let mut state = AppState::new(Some("one.example"));
    state.settings.new_tab_position = elaris_core::settings::NewTabPosition::Top;
    let first = state.browser.active_tab().unwrap().id();
    state.browser.open_tab("two.example").unwrap();
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
    }
    let rect = |runtime: &Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let first_row = format!("tab-{}", first.raw());
    let button = rect(&runtime, "new-tab");
    let start_y = rect(&runtime, &first_row)[1];
    assert!(
        start_y >= button[1] + button[3],
        "tabs start below the button"
    );

    runtime.update(crate::app::new_tab);
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Text("three.example".into()),
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);

    let new_tab = runtime.state.browser.active_tab().unwrap().id();
    assert_eq!(
        runtime
            .state
            .browser
            .section_tabs(TabSection::Regular)
            .next()
            .map(Tab::id),
        Some(new_tab),
        "the new tab leads the regular list"
    );
    let moving_y = rect(&runtime, &first_row)[1];
    assert!(
        moving_y > start_y,
        "existing tabs start moving down on the first frame: {start_y} -> {moving_y}"
    );

    for _ in 0..60 {
        runtime.frame(1.0 / 60.0);
    }
    let button = rect(&runtime, "new-tab");
    let new_row = rect(&runtime, &format!("tab-{}", new_tab.raw()));
    assert!(
        (new_row[1] - (button[1] + button[3] + crate::ui::theme::TAB_GAP)).abs() < 0.5,
        "the new tab sits directly below the button: {new_row:?} vs {button:?}"
    );
    assert!(
        rect(&runtime, &first_row)[1] > moving_y,
        "the existing tab settles below the new one"
    );
}

#[test]
fn new_tab_button_can_be_hidden_from_the_vertical_sidebar() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    state.settings.new_tab_position = elaris_core::settings::NewTabPosition::None;
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
    }

    let elements = runtime.elements();
    assert!(
        elements
            .iter()
            .all(|element| element.key.as_deref() != Some("new-tab")),
        "the new-tab button is hidden"
    );
    assert!(
        elements.iter().any(|element| element
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("tab-"))),
        "the tab remains visible"
    );
}

#[test]
fn split_markers_show_on_a_split_whose_tabs_sit_apart() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let favourite = state.browser.active_tab().unwrap().id();
    let regular = state.browser.open_tab("two.example").unwrap();
    let other = state.browser.open_tab("three.example").unwrap();
    state
        .browser
        .move_tab_to(favourite, TabSection::Favourite, 0)
        .unwrap();
    state.activate(favourite);
    state.place_split_tab(regular, 1);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let marker = |id: crate::tab::TabId| format!("split-tab-marker-{}", id.raw());
    let shown = |runtime: &Runtime<AppState>, key: &str| {
        runtime.elements().iter().any(|element| {
            element.key.as_deref().is_some_and(|shown| {
                shown == key
                    || shown
                        .strip_prefix(key)
                        .is_some_and(|id| id.starts_with('-'))
            })
        })
    };
    assert!(!shown(&runtime, "split-tab-group"));
    assert!(shown(&runtime, &marker(favourite)));
    assert!(shown(&runtime, &marker(regular)));
    assert!(!shown(&runtime, &marker(other)));

    runtime.update(|state, _| {
        state
            .browser
            .move_tab_to(favourite, TabSection::Regular, 0)
            .unwrap();
    });
    runtime.frame(1.0);
    assert!(shown(&runtime, "split-tab-group"));
    assert!(!shown(&runtime, &marker(favourite)));
    assert!(!shown(&runtime, &marker(regular)));
}

fn element_rect(runtime: &elaris_ui::Runtime<AppState>, key: &str) -> Option<[f32; 4]> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .map(|element| element.rect)
}

/// Runs the frame hook's peek timer, as `poll` does, `seconds` after the last frame.
fn settle_peek(runtime: &mut elaris_ui::Runtime<AppState>, seconds: f64) {
    runtime.frame(seconds);
    runtime.update_if(|state, tx| crate::ui::settle_sidebar_peek(state, tx.clock(), tx));
    // Long enough for a leaving sidebar to finish its exit.
    runtime.frame(0.0);
    runtime.frame(1.0);
    runtime.frame(0.0);
}

fn peeking_runtime(state: AppState) -> elaris_ui::Runtime<AppState> {
    let edge = if state.sidebar_on_right() { 958.0 } else { 2.0 };
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.pointer_move(edge, 320.0);
    runtime.frame(1.0);
    runtime.frame(1.0);
    runtime
}

#[test]
fn floating_sidebar_stays_open_only_across_its_window_edge() {
    for side in [SidebarSide::Left, SidebarSide::Right] {
        let mut state = AppState::new(Some("one.example"));
        state.settings.sidebar_side = side;
        state.sidebar.collapsed = true;
        let mut runtime = peeking_runtime(state);

        let edge = if side == SidebarSide::Right {
            959.0
        } else {
            1.0
        };
        runtime.pointer_move(edge, 320.0);
        runtime.frame(0.0);
        runtime.pointer_leave();
        settle_peek(&mut runtime, 0.0);
        settle_peek(&mut runtime, 0.2);
        assert!(element_rect(&runtime, "sidebar-peek").is_some());

        runtime.pointer_move(480.0, 320.0);
        settle_peek(&mut runtime, 0.0);
        settle_peek(&mut runtime, 0.2);
        assert!(element_rect(&runtime, "sidebar-peek").is_none());
    }
}

#[test]
fn where_the_pointer_opens_the_floating_sidebar_decides_whether_leaving_keeps_it() {
    for (point, stays) in [([2.0, 320.0], true), ([4.0, 639.0], false)] {
        let mut state = AppState::new(Some("one.example"));
        state.sidebar.collapsed = true;
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.pointer_move(point[0], point[1]);
        runtime.frame(1.0);
        runtime.frame(1.0);
        runtime.pointer_leave();
        settle_peek(&mut runtime, 0.0);
        settle_peek(&mut runtime, 0.2);
        assert_eq!(element_rect(&runtime, "sidebar-peek").is_some(), stays);
    }
}

#[test]
fn floating_sidebar_closes_when_the_pointer_crosses_the_page_and_leaves_before_a_frame() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    runtime.pointer_move(1.0, 320.0);
    runtime.frame(0.0);

    runtime.pointer_move(480.0, 320.0);
    runtime.pointer_leave();
    settle_peek(&mut runtime, 0.0);
    settle_peek(&mut runtime, 0.2);
    assert!(element_rect(&runtime, "sidebar-peek").is_none());
}

#[test]
fn a_tab_name_field_keeps_the_floating_sidebar_open_until_it_closes() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    runtime.update(|state, tx| {
        let tab = state.browser.active_tab().unwrap().id();
        state.start_tab_rename(tab, tx);
    });
    runtime.pointer_move(480.0, 320.0);
    settle_peek(&mut runtime, 0.0);
    settle_peek(&mut runtime, 0.2);
    assert!(element_rect(&runtime, "sidebar-peek").is_some());

    runtime.update(|state, _| state.cancel_tab_rename());
    settle_peek(&mut runtime, 0.0);
    settle_peek(&mut runtime, 0.2);
    assert!(element_rect(&runtime, "sidebar-peek").is_none());
}

#[test]
fn floating_sidebar_closes_on_focus_loss_or_leaving_away_from_its_edge() {
    for lose_focus in [false, true] {
        let mut state = AppState::new(Some("one.example"));
        state.sidebar.collapsed = true;
        let mut runtime = peeking_runtime(state);
        if !lose_focus {
            runtime.pointer_move(4.0, 639.0);
            runtime.frame(0.0);
        }
        runtime.pointer_leave();
        settle_peek(&mut runtime, 0.0);
        if lose_focus {
            runtime.update(|state, _| state.browser.set_window_focus(false));
            settle_peek(&mut runtime, 0.0);
        }
        settle_peek(&mut runtime, 0.2);
        assert!(element_rect(&runtime, "sidebar-peek").is_none());
    }
}

#[test]
fn a_collapsed_sidebar_floats_over_the_page_while_the_pointer_is_on_its_edge() {
    let mut state = AppState::new(Some("one.example"));
    state.settings.collapsed_toolbar = true;
    state.sidebar.collapsed = true;
    let tab = state.browser.active_tab().unwrap().id();
    let row = format!("tab-{}", tab.raw());
    let mut runtime = peeking_runtime(state);

    let panel = element_rect(&runtime, "sidebar-peek").expect("the sidebar floats in");
    assert!(element_rect(&runtime, "sidebar-peek-header").is_none());
    let inset = runtime.state.page_inset();
    assert_eq!(
        [panel[0], panel[1]],
        [inset, crate::ui::theme::HEADER_HEIGHT],
        "the floating sidebar starts directly below the visible toolbar"
    );
    let body = element_rect(&runtime, "sidebar-body").unwrap();
    assert_eq!(body[1] - panel[1], crate::ui::theme::SIDEBAR_PAGE_PADDING);
    let row_rect = element_rect(&runtime, &row).expect("its tabs float with it");
    assert!(row_rect[0] >= panel[0] && row_rect[0] + row_rect[2] <= panel[0] + panel[2]);

    runtime.pointer_move(800.0, 320.0);
    runtime.frame(0.05);
    runtime.update_if(|state, tx| crate::ui::settle_sidebar_peek(state, tx.clock(), tx));
    runtime.frame(0.0);
    assert!(
        element_rect(&runtime, "sidebar-peek").is_some(),
        "a slip off its edge keeps it"
    );
    settle_peek(&mut runtime, 0.2);
    assert!(element_rect(&runtime, "sidebar-peek").is_none());
    assert!(element_rect(&runtime, "sidebar-peek-zone").is_some());
}

#[test]
fn a_floating_sidebar_stays_while_something_it_opened_is_open() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    runtime.update(|state, _| state.downloads_open = true);
    runtime.pointer_move(800.0, 320.0);
    settle_peek(&mut runtime, 1.0);
    settle_peek(&mut runtime, 1.0);
    assert!(element_rect(&runtime, "sidebar-peek").is_some());

    runtime.update(|state, _| state.downloads_open = false);
    settle_peek(&mut runtime, 0.0);
    settle_peek(&mut runtime, 0.2);
    assert!(element_rect(&runtime, "sidebar-peek").is_none());
}

#[test]
fn clicking_a_floating_sidebar_snaps_it_into_the_open_sidebar() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    state.settings.collapsed_toolbar = false;
    let mut runtime = peeking_runtime(state);
    assert!(element_rect(&runtime, "sidebar-peek").is_some());
    let toggle = element_rect(&runtime, "toggle-sidebar").expect("the floating toggle is shown");
    let (x, y) = (toggle[0] + toggle[2] / 2.0, toggle[1] + toggle[3] / 2.0);

    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);

    assert!(!runtime.state.sidebar.collapsed);
    assert!(element_rect(&runtime, "sidebar-peek").is_none());
    let target_y = crate::ui::theme::HEADER_HEIGHT;
    let opened = runtime
        .presented("sidebar-surface")
        .expect("the pinned surface is presented")
        .0;
    assert_eq!(opened[1], target_y, "the pinned surface opens in place");
    let sidebar_width = runtime
        .presented("sidebar")
        .expect("the sidebar is presented")
        .0[2];
    assert_eq!(
        sidebar_width, runtime.state.sidebar.width,
        "the sidebar opens fully"
    );

    runtime.frame(0.1);
    let settled = runtime
        .presented("sidebar-surface")
        .expect("the pinned surface remains presented")
        .0;
    assert_eq!(settled[1], target_y, "the sidebar does not keep moving");
}

#[test]
fn a_floating_sidebar_takes_no_split_drop() {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    state.activate(first);
    state.place_split_tab(second, 1);
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    let panel = element_rect(&runtime, "sidebar-peek").unwrap();
    let on_panel = [panel[0] + panel[2] - 4.0, 320.0];
    assert_eq!(
        crate::ui::viewport::drop_preview(&runtime.state, third, false, on_panel),
        None
    );

    runtime.pointer_move(800.0, 320.0);
    settle_peek(&mut runtime, 0.0);
    settle_peek(&mut runtime, 0.2);
    assert_eq!(
        crate::ui::viewport::drop_preview(&runtime.state, third, false, on_panel),
        Some(crate::ui::viewport::DropPreview::Side(0)),
        "the same point takes the drop once the sidebar leaves"
    );
}

#[test]
fn a_hidden_sidebar_can_take_the_toolbar_along() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    state.settings.collapsed_toolbar = false;
    assert!(state.toolbar_hidden() && !state.toolbar_address_bar());
    let runtime = peeking_runtime(state);

    let panel = element_rect(&runtime, "sidebar-peek").expect("the sidebar floats in");
    let inset = runtime.state.page_inset();
    assert_eq!(
        [panel[0], panel[1], panel[3]],
        [inset, inset, 640.0 - 2.0 * inset]
    );
    assert!(
        element_rect(&runtime, "header").is_none(),
        "no toolbar over the page"
    );
    for key in ["sidebar-peek-header", "toggle-sidebar", "omnibox-launcher"] {
        let rect = element_rect(&runtime, key).unwrap_or_else(|| panic!("{key} floats in"));
        assert!(rect[0] >= panel[0] && rect[0] + rect[2] <= panel[0] + panel[2]);
    }
}

#[cfg(elaris_ui = "macos")]
#[test]
fn a_floating_toolbar_reserves_the_native_traffic_light_slot() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    state.settings.collapsed_toolbar = false;
    let mut runtime = peeking_runtime(state);
    let inset = crate::ui::theme::traffic_lights_origin().0
        + crate::ui::theme::TrafficLights::current().width();
    runtime.set_titlebar_inset(inset);
    for _ in 0..35 {
        runtime.frame(1.0 / 60.0);
    }

    let controls = element_rect(&runtime, "window-controls").expect("traffic-light placeholders");
    let (_, native_y) = crate::ui::theme::native_titlebar(
        crate::ui::theme::HEADER_HEIGHT,
        runtime.state.page_inset(),
    )
    .traffic_lights_origin()
    .expect("the macOS titlebar places its traffic lights");
    assert_eq!(
        controls[1],
        native_y,
        "traffic-light placeholders {controls:?}, header {:?}",
        element_rect(&runtime, "sidebar-peek-header")
    );
    let toggle = element_rect(&runtime, "toggle-sidebar").expect("the sidebar toggle");
    assert!(toggle[0] >= controls[0] + controls[2] + crate::ui::theme::NAV_GAP);
}

#[test]
fn new_windows_open_the_sidebar_as_it_was_last_left() {
    use elaris_ui::{Env, Runtime};

    let state = AppState::new(Some("one.example"));
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let handle = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("sidebar-resize"))
        .unwrap()
        .rect;
    let (x, y) = (handle[0] + handle[2] / 2.0, handle[1] + handle[3] / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 40.0, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_up(x + 40.0, y);
    runtime.frame(2.0 / 60.0);
    runtime.update(crate::ui::toggle_sidebar);

    let settings = &runtime.state.settings;
    assert_eq!(settings.sidebar_width, Some(300));
    assert!(settings.sidebar_collapsed);
    let sidebar = crate::ui::SidebarState::remembered(settings);
    assert_eq!(sidebar.width, 300.0);
    assert!(sidebar.collapsed);
}

#[test]
fn the_gap_beside_the_page_matches_the_gap_below_it() {
    for side in [SidebarSide::Left, SidebarSide::Right] {
        let mut state = AppState::new(Some("one.example"));
        state.settings.sidebar_side = side;
        let tab = state.browser.active_tab().unwrap().id();
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.frame(1.0);
        let page = element_rect(&runtime, &format!("web-pane-{}", tab.raw())).expect("page");
        let row = element_rect(&runtime, &format!("tab-{}", tab.raw())).expect("tab row");
        let below = 640.0 - (page[1] + page[3]);
        let beside = match side {
            SidebarSide::Left => page[0] - (row[0] + row[2]),
            SidebarSide::Right => row[0] - (page[0] + page[2]),
        };
        assert!(
            (beside - below).abs() < 0.5,
            "{side:?}: beside {beside}, below {below}"
        );
    }
}

#[test]
fn downloads_open_in_the_omnibox_panel_and_give_way_to_it() {
    let mut runtime = elaris_ui::Runtime::new(
        AppState::new(Some("one.example")),
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    assert!(element_rect(&runtime, "downloads-panel").is_none());
    assert!(element_rect(&runtime, "downloads-strip").is_none());

    runtime.update(|state, _| state.downloads_open = true);
    runtime.frame(1.0);
    let panel = element_rect(&runtime, "downloads-panel").expect("downloads panel");
    assert_eq!(panel[1], crate::ui::theme::OMNIBOX_TOP_OFFSET);
    assert!(element_rect(&runtime, "downloads-empty").is_some());
    assert_eq!(
        runtime
            .elements()
            .iter()
            .filter(|element| element.key.as_deref() == Some("downloads-panel"))
            .count(),
        1,
        "the panel content is mounted once"
    );

    runtime.update(|state, _| state.open_omnibox(crate::omnibox::Mode::New));
    runtime.frame(2.0);
    assert!(!runtime.state.downloads_open);
    assert!(element_rect(&runtime, "downloads-panel").is_none());
    assert!(element_rect(&runtime, "omnibox-panel").is_some());
}

#[test]
fn downloads_panel_escape_dismisses_and_preserves_history() {
    use elaris_ui::{Key, KeyEvent, Mods};

    let state = AppState::new(Some("one.example"));
    let tab = state.browser.active_tab().unwrap().id();
    state
        .browser
        .add_saved_file(tab, Ok(std::path::PathBuf::from("/tmp/one.png")));
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(crate::ui::toggle_downloads);
    runtime.frame(1.0);
    let row = format!(
        "download-row-{}",
        runtime.state.browser.downloads()[0].id.get()
    );
    assert!(element_rect(&runtime, &row).is_some());

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(2.0);
    assert!(!runtime.state.downloads_open);
    assert_eq!(runtime.state.browser.downloads().len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn sidebar_glass_scales_with_the_pressed_launcher() {
    let mut state = AppState::new(Some("elaris://settings/appearance"));
    state.settings.glass_enabled = false;
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.set_system_reduced_transparency(false);
    runtime.frame(0.0);
    runtime.frame(1.0);
    let key = "omnibox-launcher";
    let [x, y, w, h] = runtime.presented(key).unwrap().0;
    let width = runtime.capture_subtree_pixels(key).unwrap().size().0;
    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    for _ in 0..30 {
        runtime.frame(1.0 / 120.0);
    }
    let pressed = runtime.capture_subtree_pixels(key).unwrap().size().0;
    assert!(pressed < width, "glass stayed at {pressed}/{width}");
    assert!((pressed as f32 - w * crate::ui::theme::PRESS_SCALE).abs() < 2.0);
}

#[cfg(target_os = "macos")]
#[test]
fn disabling_window_glass_keeps_the_address_and_downloads_glass() {
    let mut state = AppState::new(Some("elaris://settings/appearance"));
    state.settings.glass_enabled = true;
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.set_system_reduced_transparency(false);
    runtime.frame(0.0);
    runtime.update(|state, _| state.settings.glass_enabled = false);
    runtime.frame(1.0);
    runtime.frame(1.0);
    assert!(runtime.system_materials().is_empty());
    let address = runtime.capture_subtree_pixels("omnibox-launcher").unwrap();
    assert_eq!(address.rgba()[address.size().0 as usize / 2 * 4 + 3], 0);
    runtime.update(|state, _| state.downloads_open = true);
    runtime.frame(1.0);
    runtime.frame(1.0);
    let panel = element_rect(&runtime, "downloads-panel").unwrap();
    let materials = runtime.system_materials();
    assert_eq!(materials.len(), 1, "{materials:?}");
    assert_eq!(materials[0].material, elaris_ui::SystemMaterial::Glass);
    assert!((materials[0].rect[2] - panel[2]).abs() < 0.5);
    runtime.set_system_reduced_transparency(true);
    runtime.frame(1.0);
    let address = runtime.capture_subtree_pixels("omnibox-launcher").unwrap();
    assert!(address.rgba()[address.size().0 as usize / 2 * 4 + 3] > 0);
    assert!(runtime.system_materials().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn sidebar_address_uses_native_glass_unless_transparency_is_reduced() {
    fn runtime(
        reduced_transparency: bool,
        collapsed_sidebar: bool,
        reveal_peek: bool,
        toolbar_address_bar: bool,
    ) -> elaris_ui::Runtime<AppState> {
        let mut state = AppState::new(Some("one.example"));
        state.settings.glass_enabled = true;
        state.settings.collapsed_toolbar = false;
        if toolbar_address_bar {
            state.settings.address_bar = elaris_core::settings::AddressBarPosition::Toolbar;
        }
        state.sidebar.collapsed = collapsed_sidebar;
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.set_system_reduced_transparency(reduced_transparency);
        runtime.frame(0.0);
        if collapsed_sidebar && reveal_peek {
            runtime.pointer_move(2.0, 320.0);
        }
        runtime.frame(1.0);
        runtime.frame(1.0);
        runtime
    }

    let glass = runtime(false, false, false, false);
    let address = element_rect(&glass, "omnibox-launcher").expect("sidebar address");
    assert!(glass.system_materials().iter().any(|material| {
        material.material == elaris_ui::SystemMaterial::Glass && material.rect == address
    }));

    let mut peeking = runtime(false, true, true, false);
    let sidebar_peek_alpha = peeking
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("sidebar-peek"))
        .expect("floating sidebar panel")
        .fill
        .a;
    let address = element_rect(&peeking, "omnibox-launcher").expect("floating sidebar address");
    let panel = element_rect(&peeking, "sidebar-peek").expect("floating sidebar panel");
    assert!(
        peeking.system_materials().iter().any(|material| {
            material.material == elaris_ui::SystemMaterial::Glass && material.rect == panel
        }),
        "floating sidebar uses a native Liquid Glass host"
    );
    assert!(
        !peeking.system_materials().iter().any(|material| {
            material.material == elaris_ui::SystemMaterial::Glass && material.rect == address
        }),
        "the peek panel owns the native material"
    );
    peeking.pointer_move(800.0, 320.0);
    peeking.frame(0.0);
    peeking.frame(0.2);
    peeking.update_if(|state, tx| crate::ui::settle_sidebar_peek(state, tx.clock(), tx));
    peeking.frame(0.0);
    assert!(
        peeking.system_materials().iter().any(|material| {
            material.material == elaris_ui::SystemMaterial::Glass
                && material.rect == element_rect(&peeking, "sidebar-peek").expect("closing peek")
        }),
        "native glass stays mounted while the peek slides closed"
    );
    peeking.frame(1.0);
    peeking.frame(0.0);
    assert!(element_rect(&peeking, "sidebar-peek").is_none());
    assert!(
        !peeking
            .system_materials()
            .iter()
            .any(|material| { material.material == elaris_ui::SystemMaterial::Glass }),
        "native glass is released once the peek has fully closed"
    );

    let toolbar_peek = runtime(false, true, true, true);
    let toolbar_peek_alpha = toolbar_peek
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("sidebar-peek"))
        .expect("floating sidebar panel with toolbar address")
        .fill
        .a;
    assert!(
        toolbar_peek_alpha > sidebar_peek_alpha,
        "peek tint stays opaque when the toolbar owns the address bar: {toolbar_peek_alpha} vs {sidebar_peek_alpha}"
    );

    let closed = runtime(false, true, false, false);
    assert!(element_rect(&closed, "sidebar-peek").is_none());

    let reduced = runtime(true, false, false, false);
    assert!(element_rect(&reduced, "sidebar-address-glass").is_none());
    let address = element_rect(&reduced, "omnibox-launcher").expect("sidebar address");
    assert!(!reduced.system_materials().iter().any(|material| {
        material.material == elaris_ui::SystemMaterial::Glass && material.rect == address
    }));
}

#[test]
fn glass_panels_yield_to_a_higher_dialog_and_recover_after_dismissal() {
    for key in ["omnibox-panel", "downloads-panel"] {
        let mut state = AppState::new(Some("one.example"));
        state.settings.glass_enabled = true;
        if key == "downloads-panel" {
            state.downloads_open = true;
        } else {
            state.open_omnibox(crate::omnibox::Mode::New);
        }
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.set_system_reduced_transparency(false);
        for (frame, covered) in [false, true, false].into_iter().enumerate() {
            runtime.update(|state, _| state.quit_confirmation = covered);
            runtime.frame(frame as f64);
            let panel = element_rect(&runtime, key).expect("mounted panel");
            assert!(panel[2] > 0.0 && panel[3] > 0.0, "{key} must stay mounted");
            let glass = runtime.system_materials().iter().any(|material| {
                material.material == elaris_ui::SystemMaterial::Glass
                    && (material.rect[2] - panel[2]).abs() < 0.5
            });
            assert_eq!(
                glass,
                cfg!(target_os = "macos") && !covered,
                "{key} on frame {frame}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn downloads_reduced_scrim_still_dismisses_and_respects_reduced_transparency() {
    fn runtime(reduced_transparency: bool) -> elaris_ui::Runtime<AppState> {
        let mut state = AppState::new(Some("one.example"));
        state.settings.glass_enabled = true;
        state.downloads_open = true;
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.set_system_reduced_transparency(reduced_transparency);
        runtime.frame(0.0);
        runtime
    }

    let hosted_path = runtime(false);
    let panel = element_rect(&hosted_path, "downloads-panel").expect("panel");
    assert!(
        hosted_path.system_materials().iter().any(|material| {
            material.material == elaris_ui::SystemMaterial::Glass
                && (material.rect[2] - panel[2]).abs() < 0.5
        }),
        "native glass mode keeps the panel's themed material as its parent-pass fallback"
    );
    assert!(element_rect(&hosted_path, "downloads-scrim").is_some());

    let fallback_path = runtime(true);
    let panel = element_rect(&fallback_path, "downloads-panel").expect("panel");
    assert!(
        !fallback_path.system_materials().iter().any(|material| {
            material.material == elaris_ui::SystemMaterial::Glass
                && (material.rect[2] - panel[2]).abs() < 0.5
        }),
        "reduced transparency uses the opaque themed panel without a native material"
    );

    let mut dismiss = hosted_path;
    dismiss.pointer_down(480.0, 620.0);
    dismiss.pointer_up(480.0, 620.0);
    dismiss.frame(1.0);
    assert!(
        !dismiss.state.downloads_open,
        "outside dismissal does not depend on scrim opacity"
    );
}

#[test]
fn arrow_keys_move_the_downloads_selection() {
    use elaris_ui::{Key, KeyEvent, Mods};

    let state = AppState::new(Some("one.example"));
    let tab = state.browser.active_tab().unwrap().id();
    for name in ["one.png", "two.png"] {
        state
            .browser
            .add_saved_file(tab, Ok(std::path::PathBuf::from(format!("/tmp/{name}"))));
    }
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(crate::ui::toggle_downloads);
    runtime.frame(1.0);
    assert_eq!(runtime.state.downloads_shelf.selected_index(), Some(0));
    assert!(
        runtime.presented("downloads-highlight").is_none(),
        "selection paints on the row without a moving overlay"
    );

    runtime.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    runtime.frame(2.0);
    assert_eq!(runtime.state.downloads_shelf.selected_index(), Some(1));
    assert!(runtime.presented("downloads-highlight").is_none());

    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(3.0);
    assert!(
        !runtime.state.downloads_open,
        "Return opens the selected file and closes the panel"
    );
}

#[test]
fn the_downloads_shelf_waits_for_the_pointer_to_reach_it() {
    let state = AppState::new(Some("one.example"));
    let tab = state.browser.active_tab().unwrap().id();
    state
        .browser
        .add_saved_file(tab, Ok(std::path::PathBuf::from("/tmp/one.png")));
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let [x, y, width, height] = element_rect(&runtime, "downloads-button").unwrap();
    runtime.pointer_move(x + width / 2.0, y + height / 2.0);
    runtime.frame(1.0);
    let [sx, sy, sw, sh] = element_rect(&runtime, "downloads-strip").expect("hover shows it");

    // Crossing the gap above the button keeps it.
    runtime.pointer_move(x + width / 2.0, y - 2.0);
    runtime.frame(1.1);
    assert!(element_rect(&runtime, "downloads-strip").is_some());

    runtime.pointer_move(sx + sw / 2.0, sy + sh / 2.0);
    runtime.frame(3.0);
    runtime.update_if(|state, tx| crate::ui::settle_downloads_shelf(state, tx.clock(), tx));
    runtime.frame(3.0);
    assert!(
        element_rect(&runtime, "downloads-strip").is_some(),
        "the shelf stays while the pointer is on it"
    );

    runtime.pointer_move(sx + sw / 2.0, 20.0);
    runtime.frame(4.0);
    runtime.frame(5.0);
    assert!(element_rect(&runtime, "downloads-strip").is_none());
}

#[test]
fn downloads_can_reenter_during_exit_with_either_motion_preference() {
    for reduced in [false, true] {
        let mut state = AppState::new(Some("one.example"));
        state.set_reduce_motion(reduced);
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.update(crate::ui::toggle_downloads);
        runtime.frame(0.011);
        runtime.update(crate::ui::toggle_downloads);
        runtime.frame(0.007);
        runtime.update(crate::ui::toggle_downloads);
        runtime.frame(0.023);
        runtime.frame(1.0);
        assert!(runtime.state.downloads_open);
        assert_eq!(
            runtime
                .elements()
                .iter()
                .filter(|element| { element.key.as_deref() == Some("downloads-panel") })
                .count(),
            1,
        );
        runtime.update(crate::ui::toggle_downloads);
        runtime.frame(1.0);
        assert!(element_rect(&runtime, "downloads-panel").is_none());
    }
}

#[test]
fn sidebar_reverses_toward_its_remembered_width() {
    for reduced in [false, true] {
        let mut state = AppState::new(Some("one.example"));
        state.set_reduce_motion(reduced);
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        let expanded = element_rect(&runtime, "sidebar").unwrap()[2];
        runtime.update(crate::ui::toggle_sidebar);
        runtime.frame(0.025);
        let closing = element_rect(&runtime, "sidebar").unwrap()[2];
        assert!(closing < expanded);
        if !reduced {
            assert!(closing > 0.0);
        }
        runtime.update(crate::ui::toggle_sidebar);
        runtime.frame(0.0);
        let reversed = element_rect(&runtime, "sidebar").unwrap()[2];
        if !reduced {
            assert!((reversed - closing).abs() < 0.5);
        }
        runtime.frame(1.0);
        assert!(!runtime.state.sidebar.collapsed);
        assert!((element_rect(&runtime, "sidebar").unwrap()[2] - expanded).abs() < 0.5);
    }
}

#[test]
fn resize_release_starts_at_the_dragged_width_and_a_new_drag_can_cancel_it() {
    use crate::ui::theme::SIDEBAR_MAX_WIDTH;
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    state.sidebar.width = SIDEBAR_MAX_WIDTH - 10.0;
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let x = runtime.state.sidebar.width;
    let y = 120.0;
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 40.0, y);
    runtime.frame(0.024);
    let released = runtime.state.sidebar.width;
    assert!(released > SIDEBAR_MAX_WIDTH);
    runtime.pointer_up(x + 40.0, y);
    runtime.frame(0.0);
    assert_eq!(runtime.state.sidebar.width, released);

    runtime.frame(0.070);
    runtime.update_if(crate::ui::settle_sidebar);
    let current = runtime.state.sidebar.width;
    assert_ne!(current, released);
    runtime.frame(0.0);
    runtime.pointer_move(current, y);
    runtime.pointer_down(current, y);
    runtime.frame(0.0);
    runtime.pointer_move(current - 100.0, y);
    runtime.frame(0.019);
    assert!(runtime.state.sidebar.width < SIDEBAR_MAX_WIDTH);
    runtime.cancel_pointer();
    runtime.frame(0.0);
    assert_eq!(runtime.state.sidebar.width, current.min(SIDEBAR_MAX_WIDTH));
    runtime.frame(1.0);
    assert!(!runtime.update_if(crate::ui::settle_sidebar));
}

#[test]
fn favourite_morph_reverses_and_removes_the_overlay_under_both_motion_preferences() {
    use elaris_ui::{Env, Runtime};

    for reduced in [false, true] {
        let mut state = AppState::new(Some("one.example"));
        state.set_reduce_motion(reduced);
        let tab = state.browser.active_tab().unwrap().id();
        let mut runtime =
            Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        runtime
            .update(|state, tx| state.move_tab_to_section_animated(tab, TabSection::Favourite, tx));
        runtime.frame(0.011);
        runtime.frame(0.007);
        runtime
            .update(|state, tx| state.move_tab_to_section_animated(tab, TabSection::Regular, tx));
        for dt in [0.004, 0.019, 0.006, 0.012].into_iter().cycle().take(90) {
            runtime.frame(dt);
        }
        assert_eq!(
            runtime.state.browser.tab(tab).unwrap().section(),
            TabSection::Regular
        );
        assert!(runtime.state.tab_drag.visual().is_none());
        assert!(element_rect(&runtime, &format!("tab-{}", tab.raw())).is_some());
        assert!(element_rect(&runtime, "tab-drag-visual").is_none());
    }
}

/// Drags the split pair by its first tab onto the pinned section, or onto its drop spot.
fn drag_split_pair_to_pinned(with_pinned: bool) -> Vec<Option<TabSection>> {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let pinned = state.browser.open_tab("pinned.example").unwrap();
    if with_pinned {
        state
            .browser
            .move_tab_to(pinned, TabSection::Pinned, 0)
            .unwrap();
    }
    state.activate(first);
    state.place_split_tab(second, 1);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    assert!(element_rect(&runtime, &format!("split-tab-group-{}", first.raw())).is_some());

    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", first.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    for frame in 1..60 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    let target = if with_pinned {
        format!("tab-{}", pinned.raw())
    } else {
        "pinned-drop-placeholder".to_owned()
    };
    let [tx, ty, tw, th] = element_rect(&runtime, &target).unwrap();
    let [x, y] = [tx + tw / 2.0, ty + th / 2.0];
    runtime.pointer_move(x, y);
    for frame in 60..90 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    runtime.pointer_up(x, y);
    for frame in 90..160 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    [first, second]
        .iter()
        .map(|id| runtime.state.browser.tab(*id).map(Tab::section))
        .collect()
}

#[test]
fn dragging_a_split_pair_onto_pinned_tabs_pins_both() {
    assert_eq!(
        drag_split_pair_to_pinned(true),
        vec![Some(TabSection::Pinned); 2]
    );
}

#[test]
fn dragging_a_split_pair_onto_the_pin_spot_pins_both() {
    assert_eq!(
        drag_split_pair_to_pinned(false),
        vec![Some(TabSection::Pinned); 2]
    );
}

#[test]
fn a_split_that_breaks_up_mid_drag_drops_nothing() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    state.browser.split_view_limit = 3;
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    state.activate(first);
    state.place_split_tab(second, 1);
    assert!(state.browser.add_split_pane(false));
    state.place_split_tab(third, 2);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", first.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    for frame in 1..60 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    let [tx, ty, tw, th] = element_rect(&runtime, "pinned-drop-placeholder").unwrap();
    let [x, y] = [tx + tw / 2.0, ty + th / 2.0];
    runtime.pointer_move(x, y);
    for frame in 60..90 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    // A config reload lowers the pane limit while the card is held: the third tab leaves.
    runtime.state.browser.set_split_view_limit(2);
    runtime.pointer_up(x, y);
    for frame in 90..160 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    for id in [first, second, third] {
        assert_eq!(
            runtime.state.browser.tab(id).map(Tab::section),
            Some(TabSection::Regular)
        );
    }
}

#[test]
fn a_split_pair_that_loses_a_tab_mid_drag_drops_nothing() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    state.activate(first);
    state.place_split_tab(second, 1);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);

    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", first.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    for frame in 1..60 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    let [tx, ty, tw, th] = element_rect(&runtime, "pinned-drop-placeholder").unwrap();
    let [x, y] = [tx + tw / 2.0, ty + th / 2.0];
    runtime.pointer_move(x, y);
    for frame in 60..90 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    // The split ends while the card is held, so the held row draws again as a lone tab.
    runtime.state.browser.remove_from_split(second);
    for frame in 90..100 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    runtime.pointer_up(x, y);
    for frame in 100..170 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    for id in [first, second] {
        assert_eq!(
            runtime.state.browser.tab(id).map(Tab::section),
            Some(TabSection::Regular)
        );
    }
}

/// Presses one tab of an A | B split (0 is A, 1 is B), drags the pair by (60, 40) and returns
/// the runtime with the pointer still held, plus both tab ids and where the press began.
fn hold_split_pair_drag(pressed: usize) -> (elaris_ui::Runtime<AppState>, [TabId; 2], [f32; 2]) {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    state.browser.open_tab("three.example").unwrap();
    state.activate(first);
    state.place_split_tab(second, 1);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let press = [first, second][pressed];
    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", press.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    runtime.frame(0.016);
    runtime.pointer_move(x + 60.0, y + 40.0);
    runtime.frame(0.032);
    (runtime, [first, second], [x, y])
}

#[test]
fn a_dragged_split_pair_sticks_to_the_pointer() {
    let (mut runtime, _, _) = hold_split_pair_drag(0);
    let held = element_rect(&runtime, "tab-drag-visual").unwrap();
    runtime.frame(0.5);
    assert_eq!(element_rect(&runtime, "tab-drag-visual"), Some(held));
}

#[test]
fn a_split_pair_stays_hidden_while_its_card_lands() {
    let (mut runtime, [first, second], [x, y]) = hold_split_pair_drag(0);
    runtime.pointer_move(x, y);
    runtime.frame(0.05);
    runtime.pointer_up(x, y);
    runtime.frame(0.07);
    assert!(element_rect(&runtime, "tab-drag-visual").is_some());
    let opacity = |key: String| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()) && !element.exiting)
            .map(|element| element.opacity)
    };
    assert_eq!(
        opacity(format!("split-tab-group-{}", first.raw())),
        Some(0.0)
    );
    assert_eq!(opacity(format!("tab-{}", second.raw())), Some(0.0));
}

#[test]
fn a_split_pair_lands_on_its_whole_row() {
    let (mut runtime, [first, _], [x, y]) = hold_split_pair_drag(0);
    runtime.pointer_move(x, y);
    runtime.frame(0.05);
    runtime.pointer_up(x, y);
    let mut widths = Vec::new();
    for frame in 0..40 {
        runtime.frame(0.07 + f64::from(frame) / 60.0);
        widths.extend(element_rect(&runtime, "tab-drag-visual").map(|rect| rect[2]));
    }
    let row = element_rect(&runtime, &format!("split-tab-group-{}", first.raw())).unwrap();
    assert!(!widths.is_empty());
    assert!(
        widths.iter().all(|width| (width - row[2]).abs() < 0.5),
        "the card keeps the row's width {} while it lands: {widths:?}",
        row[2]
    );
}

#[test]
fn a_dragged_split_pair_keeps_its_order() {
    for pressed in [0, 1] {
        let (runtime, [first, second], _) = hold_split_pair_drag(pressed);
        let layer = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("tab-drag-visual"))
            .unwrap()
            .path;
        let mut labels: Vec<_> = runtime
            .elements()
            .into_iter()
            .filter(|element| element.path.starts_with(&layer) && element.text.is_some())
            .map(|element| (element.rect[0], element.text.unwrap()))
            .collect();
        labels.sort_by(|a, b| a.0.total_cmp(&b.0));
        let label = |id: TabId| runtime.state.browser.tab(id).unwrap().label().to_owned();
        assert_eq!(
            labels.into_iter().map(|(_, text)| text).collect::<Vec<_>>(),
            vec![label(first), label(second)],
            "pressing tab {pressed} keeps A | B"
        );
    }
}

/// The floating sidebar closes while the docked one draws the tab list again, and a dragged pair's
/// card must not be drawn by both: the UI would rename the second copy `#dupN`.
#[test]
fn dragging_a_split_pair_out_of_the_floating_sidebar_draws_one_card() {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    state.browser.open_tab("three.example").unwrap();
    state.activate(first);
    state.place_split_tab(second, 1);
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", first.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    let layers = |runtime: &elaris_ui::Runtime<AppState>| -> Vec<_> {
        runtime
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with("tab-drag-layer-"))
            .collect()
    };
    let steps = |runtime: &mut elaris_ui::Runtime<AppState>, frames: usize| {
        for _ in 0..frames {
            runtime.frame(1.0 / 60.0);
            runtime.update_if(|state, tx| crate::ui::settle_sidebar_peek(state, tx.clock(), tx));
            let layers = layers(runtime);
            assert!(layers.len() <= 1, "{layers:?}");
        }
    };
    runtime.pointer_move(x + 30.0, y + 60.0);
    steps(&mut runtime, 30);
    runtime.pointer_move(700.0, 320.0);
    steps(&mut runtime, 30);
    let held = layers(&runtime);
    assert_eq!(held.len(), 1, "the held pair draws its card: {held:?}");
    runtime.pointer_up(700.0, 320.0);
    runtime.frame(1.0 / 60.0);
    assert!(
        layers(&runtime).is_empty(),
        "the card must leave the page on release"
    );
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(first), Some(second)]
    );
    assert!(runtime.state.browser.parked_splits.is_empty());
    steps(&mut runtime, 90);
}

#[test]
fn a_split_row_over_the_page_lights_the_whole_page() {
    use crate::ui::viewport::DropPreview;
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("a.example"));
    let a = state.browser.active_tab().unwrap().id();
    let b = state.browser.open_tab("b.example").unwrap();
    let c = state.browser.open_tab("c.example").unwrap();
    state.activate(a);
    state.place_split_tab(b, 1);
    state.activate(c);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", a.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    runtime.frame(0.016);
    // The right half, where a single tab would light only the right pane.
    runtime.pointer_move(800.0, 320.0);
    runtime.frame(0.032);
    assert_eq!(runtime.state.split_preview, Some(DropPreview::Page));
    let page = element_rect(&runtime, "page-layout").unwrap();
    let preview = element_rect(&runtime, "page-drop-preview").unwrap();
    assert_eq!(preview, page);
    assert!(element_rect(&runtime, "empty-web-pane-1").is_none());
}

#[test]
fn dropping_a_split_row_on_the_page_shows_that_split() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("a.example"));
    let a = state.browser.active_tab().unwrap().id();
    let b = state.browser.open_tab("b.example").unwrap();
    let c = state.browser.open_tab("c.example").unwrap();
    let d = state.browser.open_tab("d.example").unwrap();
    state.activate(a);
    state.place_split_tab(b, 1);
    state.activate(c);
    state.place_split_tab(d, 1);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", a.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    runtime.frame(0.016);
    let page = [700.0, 320.0];
    runtime.pointer_move(page[0], page[1]);
    runtime.frame(0.032);
    runtime.pointer_up(page[0], page[1]);
    // Inspect the release frame: advancing until motion settles would miss the ghost card.
    runtime.frame(0.048);
    assert!(element_rect(&runtime, "tab-drag-visual").is_none());
    let browser = &runtime.state.browser;
    let tabs = |split: &crate::browser::split::Split| split.tabs().collect::<Vec<_>>();
    assert_eq!(browser.split.as_ref().map(tabs), Some(vec![a, b]));
    assert_eq!(
        browser.parked_splits.iter().map(tabs).collect::<Vec<_>>(),
        [vec![c, d]]
    );
    assert_eq!(browser.active_tab().unwrap().id(), a);
}

#[test]
fn dropping_a_split_row_on_an_open_picker_shows_the_whole_split() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("a.example"));
    let a = state.browser.active_tab().unwrap().id();
    let b = state.browser.open_tab("b.example").unwrap();
    let c = state.browser.open_tab("c.example").unwrap();
    state.activate(b);
    state.place_split_tab(c, 1);
    state.activate(a);
    state.browser.begin_split(a, 0);
    assert_eq!(state.browser.split.unwrap().panes(), [Some(a), None]);
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", b.raw())).unwrap();
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    runtime.frame(0.016);
    let page = [700.0, 320.0];
    runtime.pointer_move(page[0], page[1]);
    runtime.frame(0.032);
    assert_eq!(
        runtime.state.split_preview,
        Some(crate::ui::viewport::DropPreview::Page)
    );
    runtime.pointer_up(page[0], page[1]);
    for frame in 3..60 {
        runtime.frame(f64::from(frame) / 60.0);
    }
    let browser = &runtime.state.browser;
    assert_eq!(browser.split.unwrap().panes(), [Some(b), Some(c)]);
    assert!(browser.parked_splits.is_empty());
    assert_eq!(browser.active_tab().unwrap().id(), b);
}

/// A window whose first `panes` tabs form one split, with one more tab outside it.
fn split_runtime(
    panes: usize,
    all_titles: bool,
) -> (elaris_ui::Runtime<AppState>, Vec<TabId>, TabId) {
    let mut state = AppState::new(Some("pane-0.example"));
    let mut tabs = vec![state.browser.active_tab().unwrap().id()];
    for index in 1..panes {
        tabs.push(
            state
                .browser
                .open_tab(&format!("pane-{index}.example"))
                .unwrap(),
        );
    }
    let other = state.browser.open_tab("other.example").unwrap();
    state.browser.split_view_limit = 4;
    state.settings.split_all_titles = all_titles;
    state.activate(tabs[0]);
    state.place_split_tab(tabs[1], 1);
    for (cell, tab) in tabs.iter().enumerate().skip(2) {
        assert!(state.browser.add_split_pane(false));
        state.browser.place_split(*tab, cell);
    }
    state.activate(tabs[0]);
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    settle(&mut runtime);
    (runtime, tabs, other)
}

fn settle(runtime: &mut elaris_ui::Runtime<AppState>) {
    runtime.frame(0.0);
    runtime.frame(1.0);
    runtime.frame(0.0);
}

/// Whether the pane row for `id` shows its title, not just its icon.
fn titled(runtime: &elaris_ui::Runtime<AppState>, id: TabId) -> bool {
    let label = runtime.state.browser.tab(id).unwrap().label().to_owned();
    let [x, y, w, h] = element_rect(runtime, &format!("tab-{}", id.raw())).unwrap();
    runtime.elements().iter().any(|element| {
        let [ex, ey, ..] = element.rect;
        element.text.as_deref() == Some(label.as_str())
            && element.opacity > 0.5
            && ex >= x
            && ex < x + w
            && ey >= y
            && ey < y + h
    })
}

fn click(runtime: &mut elaris_ui::Runtime<AppState>, key: &str) {
    let [x, y, w, h] = element_rect(runtime, key).unwrap_or_else(|| panic!("no {key}"));
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    settle(runtime);
}

#[test]
fn each_split_title_setting_folds_the_sidebar_row() {
    let titles = |runtime: &elaris_ui::Runtime<AppState>, tabs: &[TabId]| {
        tabs.iter()
            .map(|id| titled(runtime, *id))
            .collect::<Vec<_>>()
    };
    let (mut runtime, tabs, other) = split_runtime(2, false);
    assert_eq!(titles(&runtime, &tabs), [true, false]);
    // A folded pane keeps its icon where the row's padding puts it.
    let folded = element_rect(&runtime, &format!("tab-{}", tabs[1].raw())).unwrap();
    assert_eq!(folded[2], crate::ui::theme::SPLIT_FOLDED_PANE);
    runtime.update(|state, _| state.activate(other));
    settle(&mut runtime);
    // Off screen it keeps the focused pane's title, so the row never sits empty.
    assert_eq!(titles(&runtime, &tabs), [true, false]);

    // With every title it folds only by width in the sidebar, on screen or off.
    let (mut runtime, tabs, other) = split_runtime(2, true);
    assert_eq!(titles(&runtime, &tabs), [true, true]);
    runtime.update(|state, _| state.activate(other));
    settle(&mut runtime);
    assert_eq!(titles(&runtime, &tabs), [true, true]);
    let (mut runtime, tabs, other) = split_runtime(3, true);
    assert_eq!(titles(&runtime, &tabs), [true, false, false]);
    runtime.update(|state, _| state.activate(other));
    settle(&mut runtime);
    assert_eq!(titles(&runtime, &tabs), [true, false, false]);
}

#[test]
fn three_and_four_pane_splits_draw_every_pane_in_one_row() {
    for panes in [3, 4] {
        let (runtime, tabs, _) = split_runtime(panes, true);
        let group = element_rect(&runtime, &crate::ui::split_tabs::group_key(tabs[0])).unwrap();
        let mut left = group[0];
        for id in &tabs {
            let [x, y, w, h] = element_rect(&runtime, &format!("tab-{}", id.raw())).unwrap();
            assert!(x >= left && w > 0.0, "pane {id:?} of {panes} out of order");
            assert!(y >= group[1] && y + h <= group[1] + group[3]);
            left = x + w;
        }
        assert!(left <= group[0] + group[2]);
    }
}

#[test]
fn clicking_a_split_segment_shows_that_pane() {
    let (mut runtime, tabs, other) = split_runtime(3, false);
    runtime.update(|state, _| state.activate(other));
    settle(&mut runtime);
    click(&mut runtime, &format!("tab-{}", tabs[2].raw()));
    assert_eq!(runtime.state.browser.active_tab().unwrap().id(), tabs[2]);
}

#[test]
fn a_favourite_split_is_one_tile_whose_icons_show_each_pane() {
    let (mut runtime, tabs, other) = split_runtime(3, true);
    runtime.update(|state, _| {
        for id in &tabs {
            state
                .browser
                .move_tab_to(*id, TabSection::Favourite, 0)
                .unwrap();
        }
        state.activate(other);
    });
    settle(&mut runtime);
    let tile = element_rect(&runtime, &crate::ui::split_tabs::group_key(tabs[0]))
        .expect("the split shows as one tile");
    for id in &tabs {
        let [x, y, w, h] = element_rect(&runtime, &format!("favourite-{}", id.raw())).unwrap();
        assert!(
            x >= tile[0] && x + w <= tile[0] + tile[2],
            "pane {id:?} sits in the tile"
        );
        assert!(y >= tile[1] && y + h <= tile[1] + tile[3]);
    }
    click(&mut runtime, &format!("favourite-{}", tabs[2].raw()));
    assert_eq!(runtime.state.browser.active_tab().unwrap().id(), tabs[2]);
}

#[test]
fn the_back_badge_on_a_folded_pinned_pane_goes_back() {
    let (mut runtime, tabs, _) = split_runtime(2, false);
    runtime.update(|state, _| {
        for id in &tabs {
            state
                .browser
                .move_tab_to(*id, TabSection::Pinned, 0)
                .unwrap();
        }
        state.browser.tab_mut(tabs[1]).unwrap().url = "https://deep.example/page".to_owned();
    });
    settle(&mut runtime);
    assert!(
        runtime
            .state
            .browser
            .tab(tabs[1])
            .unwrap()
            .left_pinned_page()
    );
    click(&mut runtime, &format!("pinned-back-{}", tabs[1].raw()));
    assert!(
        !runtime
            .state
            .browser
            .tab(tabs[1])
            .unwrap()
            .left_pinned_page()
    );
}

#[test]
fn dragging_a_split_carries_a_card_with_every_pane() {
    let (mut runtime, tabs, _) = split_runtime(3, true);
    let [x, y, _, h] = element_rect(&runtime, &format!("tab-{}", tabs[1].raw())).unwrap();
    let (x, y) = (x + 8.0, y + h / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x, y + 3.0 * crate::ui::theme::ROW_HEIGHT);
    runtime.frame(1.0 / 60.0);

    assert!(runtime.state.tab_drag.is_dragging());
    let card = element_rect(&runtime, "tab-drag-visual").expect("the split is dragged as a card");
    for index in 0..tabs.len() {
        let pane = element_rect(&runtime, &format!("tab-drag-pane-{index}")).unwrap();
        assert!(pane[0] >= card[0] && pane[0] + pane[2] <= card[0] + card[2] + 0.5);
    }
    assert!(element_rect(&runtime, "tab-drag-pane-3").is_none());
    runtime.pointer_up(x, y + 3.0 * crate::ui::theme::ROW_HEIGHT);
    settle(&mut runtime);
}

#[test]
fn a_split_in_a_folder_folds_by_the_room_its_indented_row_has() {
    use crate::ui::theme;
    let (mut runtime, tabs, _) = split_runtime(2, true);
    runtime.update(|state, _| {
        state.browser.create_folder(&tabs, "Work").unwrap();
    });
    let group = crate::ui::split_tabs::group_key(tabs[0]);
    let mut folded_widths = 0;
    for width in (200..=280).step_by(4) {
        runtime.update(|state, _| state.sidebar.width = width as f32);
        settle(&mut runtime);
        let row = element_rect(&runtime, &group).unwrap();
        let room = (row[2] - 2.0 * theme::SPLIT_INSET - theme::SPLIT_PANE_GAP) / 2.0;
        let folded = !titled(&runtime, tabs[1]);
        assert_eq!(folded, room < theme::SPLIT_FOLD_WIDTH, "sidebar {width}");
        folded_widths += usize::from(folded);
    }
    assert!(folded_widths > 0);
}

#[test]
fn a_pinned_row_unloads_first_then_closes_for_good_and_goes_back_only_when_away() {
    let mut state = AppState::new(Some("https://home.example/"));
    let pinned = state.browser.active_tab().unwrap().id();
    let favourite = state.browser.open_tab("https://mail.example/").unwrap();
    let regular = state.browser.open_tab("https://regular.example/").unwrap();
    state
        .browser
        .move_tab_to(pinned, TabSection::Pinned, 0)
        .unwrap();
    state
        .browser
        .move_tab_to(favourite, TabSection::Favourite, 0)
        .unwrap();
    state.activate(pinned);
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    settle(&mut runtime);
    let close = format!("close-{}", pinned.raw());
    let back = format!("pinned-back-{}", pinned.raw());
    let label = |runtime: &elaris_ui::Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .and_then(|element| element.label)
    };
    let go = |runtime: &mut elaris_ui::Runtime<AppState>, url: &'static str| {
        runtime.update(move |state, _| state.browser.tab_mut(pinned).unwrap().url = url.into());
        settle(runtime);
    };

    // On its pinned page, a fragment included: a "-" and no back arrow.
    go(&mut runtime, "https://home.example/#inbox");
    assert_eq!(label(&runtime, &close).as_deref(), Some("Hibernate tab"));
    assert!(element_rect(&runtime, &back).is_none());

    // Away, the "-" still unloads by the setting, and the back arrow sits left of it.
    go(&mut runtime, "https://www.google.com/search?q=astra");
    runtime.update(move |state, _| {
        state.browser.tab_mut(favourite).unwrap().url = "https://login.example/".into();
    });
    settle(&mut runtime);
    assert_eq!(
        label(&runtime, &close).as_deref(),
        Some("Reset and hibernate tab")
    );
    let [back_x, ..] = element_rect(&runtime, &back).unwrap();
    assert!(back_x < element_rect(&runtime, &close).unwrap()[0]);
    assert!(
        element_rect(&runtime, &format!("pinned-back-{}", favourite.raw())).is_none(),
        "favourites never show a back arrow"
    );
    click(&mut runtime, &close);
    let tab = runtime
        .state
        .browser
        .tab(pinned)
        .expect("the - never closes");
    assert!(tab.asleep && !tab.left_pinned_page());
    assert_ne!(runtime.state.browser.active_tab().unwrap().id(), pinned);

    // Hibernated, the button closes it for good, wherever it is, without resetting it first.
    assert_eq!(label(&runtime, &close).as_deref(), Some("Close tab"));
    go(&mut runtime, "https://www.google.com/search?q=astra");
    assert!(element_rect(&runtime, &back).is_some());
    assert_eq!(label(&runtime, &close).as_deref(), Some("Close tab"));
    click(&mut runtime, &close);
    assert!(
        runtime.state.browser.tab(pinned).is_none(),
        "closed for good"
    );
    assert_eq!(
        runtime.state.recently_closed.last().unwrap().url,
        "https://www.google.com/search?q=astra"
    );
    assert!(runtime.state.browser.tab(regular).is_some());
}

#[test]
fn a_pinned_row_shows_a_dash_only_when_its_close_setting_does_something() {
    use elaris_core::settings::PinnedClose;

    let mut state = AppState::new(Some("https://home.example/"));
    let pinned = state.browser.active_tab().unwrap().id();
    let regular = state.browser.open_tab("https://regular.example/").unwrap();
    state
        .browser
        .move_tab_to(pinned, TabSection::Pinned, 0)
        .unwrap();
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    let close = format!("close-{}", pinned.raw());
    let back = format!("pinned-back-{}", pinned.raw());
    // The close button's label and whether the back arrow shows, by setting, shown tab and URL.
    let mut view = |behaviour, shown, url: &'static str| {
        runtime.update(move |state, _| {
            state.settings.pinned_close = behaviour;
            state.browser.tab_mut(pinned).unwrap().url = url.into();
            state.activate(if shown { pinned } else { regular });
        });
        settle(&mut runtime);
        let label = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(close.as_str()))
            .and_then(|element| element.label);
        (label, element_rect(&runtime, &back).is_some())
    };
    let home = "https://home.example/";
    let away = "https://away.example/";
    let some = |label: &str| Some(label.to_owned());

    assert_eq!(
        view(PinnedClose::SleepSwitch, false, home),
        (some("Hibernate tab"), false)
    );
    assert_eq!(
        view(PinnedClose::SleepSwitch, false, away),
        (some("Hibernate tab"), true)
    );
    assert_eq!(
        view(PinnedClose::ResetSwitch, true, home),
        (some("Switch away"), false)
    );
    assert_eq!(
        view(PinnedClose::ResetSwitch, true, away),
        (some("Reset and switch away"), true)
    );
    assert_eq!(view(PinnedClose::ResetSwitch, false, away), (None, true));
    assert_eq!(
        view(PinnedClose::Switch, true, away),
        (some("Switch away"), true)
    );
    assert_eq!(view(PinnedClose::Switch, false, home), (None, false));
    assert_eq!(view(PinnedClose::Reset, true, home), (None, false));
    assert_eq!(view(PinnedClose::Reset, true, away), (None, true));
    assert_eq!(
        view(PinnedClose::Close, true, home),
        (some("Close tab"), false)
    );
    assert_eq!(
        view(PinnedClose::Close, true, away),
        (some("Close tab"), true)
    );
}

fn press_center(runtime: &mut elaris_ui::Runtime<AppState>, key: &str) {
    let [x, y, w, h] = element_rect(runtime, key).unwrap_or_else(|| panic!("{key} shows"));
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    runtime.pointer_move(x, y);
    runtime.frame(0.0);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.frame(0.5);
}

#[test]
fn a_floating_sidebar_reveals_and_runs_its_address_buttons() {
    // A hidden toolbar floats the address with the sidebar; a kept one holds it in the toolbar.
    for kept_toolbar in [false, true] {
        for side in [SidebarSide::Left, SidebarSide::Right] {
            for button in ["bookmark-star", "copy-link", "site-controls"] {
                let mut state = AppState::new(Some("https://one.example/"));
                state.settings.sidebar_side = side;
                state.settings.collapsed_toolbar = kept_toolbar;
                state.settings.reduce_motion = true;
                state.sidebar.collapsed = true;
                assert_eq!(state.toolbar_address_bar(), kept_toolbar);
                assert_eq!(state.toolbar_hidden(), !kept_toolbar);
                let mut runtime = peeking_runtime(state);
                let case = format!("{button} kept_toolbar={kept_toolbar} {side:?}");
                assert!(element_rect(&runtime, "sidebar-peek").is_some(), "{case}");
                for key in ["bookmark-star", "copy-link", "site-controls"] {
                    assert!(element_rect(&runtime, key).is_some(), "{key}: {case}");
                }

                press_center(&mut runtime, button);
                let state = &runtime.state;
                match button {
                    "bookmark-star" => assert!(state.bookmarks.editor.is_some(), "{case}"),
                    "copy-link" => assert_eq!(
                        state
                            .toasts
                            .shown
                            .last()
                            .map(|shown| shown.toast.message.as_str()),
                        Some("Copied address"),
                        "{case}"
                    ),
                    _ => assert!(state.site_permissions_open, "{case}"),
                }
                assert!(element_rect(&runtime, button).is_some(), "{case}");
            }
        }
    }
}

#[test]
fn a_floating_sidebar_hides_its_address_buttons_once_the_pointer_leaves() {
    let mut state = AppState::new(Some("https://one.example/"));
    state.settings.collapsed_toolbar = false;
    state.settings.reduce_motion = true;
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    assert!(element_rect(&runtime, "copy-link").is_some());

    // Still floating during its keep delay, but no longer under the pointer.
    runtime.pointer_move(800.0, 320.0);
    runtime.frame(0.05);
    assert!(element_rect(&runtime, "sidebar-peek").is_some());
    assert!(element_rect(&runtime, "copy-link").is_none());
}

#[test]
fn site_controls_keep_a_floating_sidebars_buttons_for_their_popover() {
    let mut state = AppState::new(Some("https://one.example/"));
    state.settings.collapsed_toolbar = false;
    state.settings.reduce_motion = true;
    state.sidebar.collapsed = true;
    let mut runtime = peeking_runtime(state);
    press_center(&mut runtime, "site-controls");
    assert!(runtime.state.site_permissions_open);

    runtime.pointer_move(800.0, 320.0);
    settle_peek(&mut runtime, 1.0);
    assert!(element_rect(&runtime, "sidebar-peek").is_some());
    assert!(element_rect(&runtime, "site-controls").is_some());
}

#[test]
fn middle_clicking_a_tab_opened_from_the_sidebar_new_tab_button_closes_it() {
    use elaris_ui::{Env, Key, KeyEvent, PointerButton, Runtime};

    let state = AppState::new(Some("one.example"));
    let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    settle(&mut window);
    click(&mut window, "new-tab");
    assert_eq!(window.state.browser.tabs().len(), 1);
    assert!(element_rect(&window, "omnibox-panel").is_some());

    window.key(KeyEvent {
        key: Key::Text("two.example".into()),
        mods: Mods::default(),
    });
    settle(&mut window);
    window.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut window);
    let opened = window.state.browser.active_tab().unwrap().id();
    assert_eq!(window.state.browser.tabs().len(), 2);
    assert!(element_rect(&window, "omnibox-panel").is_none());

    click(&mut window, "new-tab");
    assert_eq!(window.state.browser.tabs().len(), 2);
    assert!(element_rect(&window, "omnibox-panel").is_some());

    let [x, y, w, h] = element_rect(&window, &format!("tab-{}", opened.raw())).unwrap();
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    window.pointer_move(x, y);
    window.button_down(x, y, PointerButton::Middle);
    window.button_up(x, y, PointerButton::Middle);
    settle(&mut window);
    assert!(window.state.browser.tab(opened).is_none());
}

#[test]
fn clicking_another_tab_while_the_omnibox_is_open_switches_to_it_and_closes_the_omnibox() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    settle(&mut window);
    click(&mut window, "new-tab");
    assert_eq!(window.state.browser.tabs().len(), 2);
    assert_eq!(window.state.browser.active_tab().unwrap().id(), first);
    assert!(element_rect(&window, "omnibox-panel").is_some());

    click(&mut window, &format!("tab-{}", second.raw()));
    assert_eq!(window.state.browser.active_tab().unwrap().id(), second);
    assert!(element_rect(&window, "omnibox-panel").is_none());
}

#[test]
fn clear_tabs_moves_to_the_divider_when_the_space_heading_is_hidden() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.width = crate::ui::theme::SIDEBAR_MIN_WIDTH;
    state.settings.show_space_name = true;
    let mut window = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::default(),
    );
    settle(&mut window);
    let [x, y, w, h] = element_rect(&window, "clear-tabs").unwrap();
    let [menu_x, menu_y, _, menu_h] = element_rect(&window, "space-actions").unwrap();
    assert!(x + w <= menu_x);
    assert!((y + h / 2.0 - menu_y - menu_h / 2.0).abs() < 1.0);

    window.update(|state, _| state.set_show_space_name(false));
    settle(&mut window);
    let [_, top, _, height] = element_rect(&window, "tabs-divider-content").unwrap();
    let [_, y, _, h] = element_rect(&window, "clear-tabs").unwrap();
    assert!(y >= top && y + h <= top + height);
    click(&mut window, "clear-tabs");
    settle(&mut window);
    assert!(element_rect(&window, "clear-tabs").is_none());
}

#[test]
fn space_heading_precedes_favourites_and_new_tab_follows_regular_tabs() {
    for side in SidebarSide::ALL {
        let mut state = AppState::new(Some("one.example"));
        state.settings.sidebar_side = side;
        state.sidebar.width = crate::ui::theme::SIDEBAR_MIN_WIDTH;
        let favourite = state.browser.active_tab().unwrap().id();
        state
            .browser
            .move_tab_to(favourite, TabSection::Favourite, 0)
            .unwrap();
        let tab = state.browser.open_tab("two.example").unwrap();
        let mut window = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (960.0, 640.0),
            elaris_ui::Env::default(),
        );
        settle(&mut window);
        let top = |key: &str| element_rect(&window, key).unwrap()[1];
        assert!(top("space-actions") < top("favourites-grid"));
        assert!(top("favourites-grid") < top(&format!("tab-{}", tab.raw())));
        assert!(top(&format!("tab-{}", tab.raw())) < top("new-tab"));
    }
}

#[test]
fn space_heading_opens_actions_and_can_be_hidden() {
    let mut state = AppState::new(Some("one.example"));
    let work = state.browser.create_space("Work", None, None).unwrap();
    state.browser.focus_space(work);
    let mut window = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::default(),
    );
    settle(&mut window);
    let key = format!("space-heading-{}", work.raw());
    assert!(element_rect(&window, &key).is_some());
    click(&mut window, "space-actions");
    assert!(
        window
            .elements()
            .iter()
            .any(|item| item.label.as_deref() == Some("Edit Space…"))
    );
    window.update(|state, _| state.set_show_space_name(false));
    settle(&mut window);
    assert!(!window.state.spaces_ui.menu_open);
    assert!(element_rect(&window, &key).is_none());
    assert!(element_rect(&window, "space-actions").is_none());
}

#[test]
fn zoom_hud_in_a_collapsed_sidebar_window_does_not_hold_the_sidebar_open() {
    let mut state = AppState::new(Some("https://example.org"));
    state.sidebar.collapsed = true;
    state.settings.collapsed_toolbar = false;
    let id = state.browser.active_tab().unwrap().id();
    state.zoom_menu = Some((id, crate::ui::ZoomAnchor::Hud));
    let mut runtime = peeking_runtime(state);
    assert!(element_rect(&runtime, "zoom-hud").is_some());
    runtime.pointer_move(800.0, 320.0);
    settle_peek(&mut runtime, 0.0);
    settle_peek(&mut runtime, 0.5);
    assert!(element_rect(&runtime, "sidebar-peek").is_none());
    assert!(element_rect(&runtime, "page-zoom-in").is_some());
}
