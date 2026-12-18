// SPDX-License-Identifier: GPL-3.0-only

//! A two-finger swipe across the sidebar pages between spaces, through the real window.

use elaris_ui::{Env, GesturePhase, Runtime, WheelEvent};

use elaris_session::spaces::SpaceId;

use super::*;

/// A window with two spaces, the first on screen, laid out.
fn window() -> Runtime<AppState> {
    let mut state = AppState::new(Some("elaris://newtab"));
    state.settings.glass_enabled = false;
    let second = state.browser.create_space("Work", None, None).unwrap();
    // Enough tabs for the list to scroll, which is when it contends for the gesture.
    for _ in 0..40 {
        state.browser.open_tab("elaris://history").unwrap();
    }
    state.browser.focus_space(state.browser.spaces().first());
    let _ = second;
    let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
    for _ in 0..10 {
        window.frame(0.016);
    }
    window
}

fn pad(dx: f32, dy: f32, phase: GesturePhase) -> WheelEvent {
    WheelEvent::new(dx, dy)
        .phase(phase)
        .precise(true)
        .at(100.0, 300.0)
}

/// Feeds a gesture of `deltas` over the tab list, one frame apart, without lifting.
fn drag(window: &mut Runtime<AppState>, deltas: &[(f32, f32)]) {
    for (index, &(dx, dy)) in deltas.iter().enumerate() {
        let phase = if index == 0 {
            GesturePhase::Began
        } else {
            GesturePhase::Moved
        };
        window.wheel_event(pad(dx, dy, phase));
        window.frame(0.016);
    }
}

#[test]
fn new_space_indicator_stays_put_across_the_release_threshold() {
    let mut window = window();
    window.update(|state, _| {
        let last = state.browser.spaces().all().last().unwrap().id;
        state.browser.focus_space(last);
    });
    let mut bounds = |delta: f32| {
        window.update(|state, _| {
            let pull = crate::app::space_swipe::NEW_FILL + delta;
            state
                .spaces_ui
                .set_position_for_capture(pull / state.sidebar.width);
        });
        for _ in 0..60 {
            window.frame(0.016);
        }
        window.presented("space-edge-disc").unwrap().0
    };
    let before = bounds(-0.5);
    assert_eq!(bounds(0.5), before);
    assert_eq!(bounds(-0.5), before);
}

#[test]
fn a_sideways_swipe_over_the_tab_list_follows_the_fingers() {
    let mut window = window();
    // Small first deltas, as a real trackpad begins, then a steady pull left.
    drag(
        &mut window,
        &[
            (-1.0, 0.0),
            (-2.0, 0.0),
            (-6.0, 0.0),
            (-20.0, 0.0),
            (-20.0, 0.0),
        ],
    );
    assert!(
        window.state.spaces_ui.position > 0.0,
        "position {}",
        window.state.spaces_ui.position
    );
}

#[test]
fn a_swipe_released_past_half_a_page_switches_space() {
    let mut window = window();
    let first = window.state.browser.active_space();
    // One sample has no flick velocity. At half-speed tracking, this moves the page 60%.
    let travel = window.state.sidebar.width * 1.2;
    drag(&mut window, &[(-travel, 0.0)]);
    assert!(window.state.spaces_ui.position > 0.5);
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    for _ in 0..30 {
        window.frame(0.016);
    }
    assert_ne!(window.state.browser.active_space(), first);
    assert_eq!(window.state.spaces_ui.position, 0.0);
}

#[test]
fn a_vertical_gesture_still_scrolls_the_tab_list() {
    let mut window = window();
    drag(&mut window, &[(0.0, -3.0), (0.0, -10.0), (0.0, -10.0)]);
    assert_eq!(window.state.spaces_ui.position, 0.0);
}

#[test]
fn a_swipe_that_starts_a_little_vertical_still_pages() {
    let mut window = window();
    // Fingers rarely land square: the first deltas lean down before the pull sideways takes over.
    drag(
        &mut window,
        &[
            (-0.5, 1.0),
            (-1.0, 1.5),
            (-8.0, 1.0),
            (-20.0, 1.0),
            (-20.0, 0.5),
        ],
    );
    assert!(
        window.state.spaces_ui.position > 0.0,
        "position {}",
        window.state.spaces_ui.position
    );
}

#[test]
fn the_tab_list_moves_on_screen_with_the_swipe() {
    let mut window = window();
    let key = format!("space-page-{}", window.state.browser.active_space().raw());
    let ([before, ..], _) = window.presented(&key).expect("the tab list's page");
    drag(
        &mut window,
        &[(-1.0, 0.0), (-8.0, 0.0), (-40.0, 0.0), (-40.0, 0.0)],
    );
    for _ in 0..5 {
        window.frame(0.016);
    }
    let ([after, ..], _) = window.presented(&key).expect("the tab list's page");
    assert!(after < before - 1.0, "{before} -> {after}");
}

#[test]
fn the_bottom_row_fits_inside_the_sidebar_with_the_dock_centred() {
    let window = window();
    let ([row_x, _, row_w, _], _) = window
        .presented("sidebar-bottom-controls")
        .expect("the bottom row");
    let width = row_x + row_w;
    let ([x, _, w, _], _) = window
        .presented("sidebar-settings")
        .expect("settings button");
    let ([dock_x, _, dock_w, _], _) = window.presented("space-dock").expect("the dock");
    assert!(x + w <= width, "settings ends at {} of {width}", x + w);
    // The dock sits in the middle of the row, give or take the buttons' uneven sides.
    let off = (dock_x + dock_w / 2.0 - (row_x + row_w / 2.0)).abs();
    assert!(off < 8.0, "the dock is {off} points off centre");
}

/// Where space `id`'s page is drawn, in points from the sidebar's left edge.
fn page_x(window: &Runtime<AppState>, id: SpaceId) -> Option<f32> {
    window
        .presented(&format!("space-page-{}", id.raw()))
        .map(|(rect, _)| rect[0])
}

/// Letting go past half a page carries on from where the fingers were: the pages never jump,
/// and the new one comes to rest in place.
#[test]
fn a_release_carries_on_from_where_the_swipe_let_go() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let home = page_x(&window, first).unwrap();
    drag(
        &mut window,
        &[(-4.0, 0.0), (-90.0, 0.0), (-90.0, 0.0), (-80.0, 0.0)],
    );
    let held = page_x(&window, second).expect("the next page is drawn while swiping");
    std::thread::sleep(std::time::Duration::from_millis(100));
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    let mut previous = held;
    let mut rest = None;
    for index in 0..60 {
        // The trackpad keeps sending the fingers' momentum after the lift.
        if index < 20 {
            window.wheel_event(pad(-6.0, 0.0, GesturePhase::Moved).momentum(true));
        }
        window.frame(0.016);
        let x = page_x(&window, second).expect("the new page stays drawn");
        assert!(
            (x - previous).abs() < 60.0,
            "frame {index}: the page jumped from {previous} to {x}"
        );
        assert!(
            x <= previous + 0.5,
            "frame {index}: it went back, {previous} -> {x}"
        );
        previous = x;
        if (x - home).abs() < 0.5 {
            rest = Some(index);
            break;
        }
    }
    assert_eq!(window.state.browser.active_space(), second);
    assert!(rest.is_some(), "it never came to rest, at {previous}");
    // The page it left is beside it, and does not vanish while it leaves.
    assert!(page_x(&window, first).is_some());
}

/// Letting go before half a page settles back without switching, as one motion.
#[test]
fn a_release_short_of_half_a_page_settles_back() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let home = page_x(&window, first).unwrap();
    drag(&mut window, &[(-4.0, 0.0), (-30.0, 0.0), (-20.0, 0.0)]);
    std::thread::sleep(std::time::Duration::from_millis(100));
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    let mut previous = page_x(&window, first).unwrap();
    for index in 0..60 {
        window.frame(0.016);
        let x = page_x(&window, first).unwrap();
        assert!(x >= previous - 0.5, "frame {index}: {previous} -> {x}");
        previous = x;
    }
    assert!((previous - home).abs() < 0.5, "it rests at {previous}");
    assert_eq!(window.state.browser.active_space(), first);
}

/// A dock click slides the old page out and the new one in, in one motion, never a jump.
#[test]
fn a_dock_click_slides_both_pages_together() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let home = page_x(&window, first).unwrap();
    window.update(|state, tx| state.switch_space(second, tx));
    let gap = |window: &Runtime<AppState>| {
        page_x(window, second).unwrap() - page_x(window, first).unwrap()
    };
    let mut seen = vec![];
    for _ in 0..40 {
        window.frame(0.016);
        seen.push(page_x(&window, second).unwrap());
        // The pages stay a page apart: they move as one surface.
        assert!((gap(&window) - window.state.sidebar.width).abs() < 0.5);
    }
    assert!(
        seen.windows(2).all(|pair| pair[1] <= pair[0] + 0.01),
        "{seen:?}"
    );
    assert!(seen[0] > home + 20.0, "it began at once: {}", seen[0]);
    assert!((seen[39] - home).abs() < 0.5, "it ended at {}", seen[39]);
}

#[test]
fn a_space_searches_with_the_engine_it_chose() {
    use elaris_core::address::SearchEngine;
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let default = window.state.settings.search_engine;
    assert_eq!(window.state.default_search_engine(), default);
    window
        .state
        .browser
        .set_space_search_engine(second, Some(SearchEngine::Brave.config_key(&[]).to_owned()));
    // Only the space that chose it searches with it.
    assert_eq!(window.state.default_search_engine(), default);
    window.update(|state, tx| state.switch_space(second, tx));
    assert_eq!(window.state.default_search_engine(), SearchEngine::Brave);
    window.update(|state, tx| state.switch_space(first, tx));
    assert_eq!(window.state.default_search_engine(), default);
}

#[test]
fn editing_a_space_keeps_the_actions_inside_the_panel() {
    let mut window = window();
    let first = window.state.browser.active_space();
    window.update(|state, tx| state.open_space_editor(Some(first), tx));
    for _ in 0..30 {
        window.frame(0.016);
    }
    let ([left, top, width, height], _) = window.presented("space-editor").unwrap();
    assert!((left + width / 2.0 - 540.0).abs() < 0.5);
    assert!((top + height / 2.0 - 360.0).abs() < 0.5);
    for key in [
        "space-new",
        "space-move--1",
        "space-move-1",
        "space-delete",
        "space-cancel",
        "space-save",
    ] {
        let ([x, y, w, h], _) = window.presented(key).unwrap();
        assert!(x >= left && x + w <= left + width, "{key} outside panel");
        assert!(y >= top && y + h <= top + height, "{key} outside panel");
    }
}

#[test]
fn creating_a_space_from_the_page_keeps_its_name_and_engine() {
    let mut window = window();
    window.update(|state, tx| state.open_space_editor(None, tx));
    window.state.spaces_ui.editor.as_mut().unwrap().name = elaris_ui::TextEdit::new("Reading");
    window.state.spaces_ui.editor.as_mut().unwrap().engine = Some("brave".into());
    window.update(|state, tx| state.save_space_editor(tx));
    let spaces = window.state.browser.spaces();
    let made = spaces.get(window.state.browser.active_space()).unwrap();
    assert_eq!(made.name, "Reading");
    assert_eq!(made.search_engine.as_deref(), Some("brave"));
    assert!(window.state.spaces_ui.editor.is_none());
}

/// A trackpad sends events faster than frames: the last moves and the lift can land in one frame,
/// and the release must still settle on its spring rather than snap.
#[test]
fn a_lift_in_the_same_frame_as_the_last_moves_still_settles() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    drag(&mut window, &[(-4.0, 0.0), (-90.0, 0.0), (-90.0, 0.0)]);
    std::thread::sleep(std::time::Duration::from_millis(100));
    window.wheel_event(pad(-30.0, 0.0, GesturePhase::Moved));
    window.wheel_event(pad(-30.0, 0.0, GesturePhase::Moved));
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    window.frame(0.016);
    let start = page_x(&window, second).unwrap();
    window.frame(0.016);
    let next = page_x(&window, second).unwrap();
    // Neither frame has landed: it is still on its way.
    assert!(start > 30.0 && next > 6.5, "snapped: {start} then {next}");
}

#[test]
fn the_creator_keeps_its_window_tint_as_the_card_lands_in_the_dock() {
    for reduced in [false, true] {
        let mut window = window();
        window.set_system_reduced_motion(reduced);
        window.update(|state, tx| state.open_space_editor(None, tx));
        let draft = window.state.spaces_ui.editor.as_mut().unwrap();
        draft.name = elaris_ui::TextEdit::new("Reading");
        draft.icon = Some("star".into());
        let id = window.state.browser.spaces().next_id().unwrap();
        let tint = format!("space-tint-{}", id.raw());
        let mark = format!("space-mark-{}", id.raw());
        window.frame(1.0);
        let (bounds, opacity) = window.presented(&tint).unwrap();
        assert_eq!(bounds, [0.0, 0.0, 1080.0, 720.0]);
        assert!(opacity > 0.99);
        let start = window.presented("space-creator-card-1").unwrap().0;
        window.update(|state, tx| state.save_space_editor(tx));
        assert_eq!(window.state.browser.active_space(), id);
        let mut path = Vec::new();
        for _ in 0..60 {
            window.frame(0.016);
            let (rect, opacity) = window.presented(&tint).unwrap();
            assert_eq!(rect, bounds);
            assert!(opacity > 0.99);
            path.push(window.presented(&mark).unwrap().0[1]);
        }
        let end = *path.last().unwrap();
        if reduced {
            assert!((path[0] - end).abs() < 0.5, "{path:?}");
        } else {
            assert!(path[0] < (start[1] + end) / 2.0, "{path:?}");
            assert!(path.windows(2).all(|p| p[1] >= p[0] - 0.5), "{path:?}");
        }
    }
}

#[test]
fn space_modal_dismisses_the_dropdown_before_the_editor() {
    let mut window = window();
    let first = window.state.browser.active_space();
    window.update(|state, tx| state.open_space_editor(Some(first), tx));
    window.frame(1.0);
    let ([x, y, w, h], _) = window.presented("space-search-engine-field").unwrap();
    window.pointer_move(x + w / 2.0, y + h / 2.0);
    window.pointer_down(x + w / 2.0, y + h / 2.0);
    window.pointer_up(x + w / 2.0, y + h / 2.0);
    window.frame(1.0);
    assert_eq!(window.state.open_dropdown, Some("space-search-engine"));
    window.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Escape,
        mods: Default::default(),
    });
    window.frame(1.0);
    assert!(window.state.open_dropdown.is_none());
    assert!(window.state.spaces_ui.editor.is_some());
    window.pointer_move(20.0, 100.0);
    window.pointer_down(20.0, 100.0);
    window.pointer_up(20.0, 100.0);
    window.frame(1.0);
    assert!(window.state.spaces_ui.editor.is_none());
}

#[test]
fn the_space_engine_dropdown_sits_above_its_editor_and_dismisses_first() {
    let mut window = window();
    let first = window.state.browser.active_space();
    window.update(|state, tx| state.open_space_editor(Some(first), tx));
    let settle = |window: &mut Runtime<AppState>| {
        for _ in 0..40 {
            window.frame(0.016);
        }
    };
    let click = |window: &mut Runtime<AppState>, (x, y)| {
        window.pointer_move(x, y);
        window.pointer_down(x, y);
        window.pointer_up(x, y);
        settle(window);
    };
    settle(&mut window);

    let trigger = window.find("space-search-engine-field").unwrap();
    click(&mut window, trigger);
    let [left, top, width, height] = window.presented("space-editor").unwrap().0;
    let overlapping_choice = window
        .elements()
        .into_iter()
        .filter_map(|item| Some((item.key?, item.rect)))
        .filter(|(key, _)| {
            key.starts_with("space-search-engine-item") && key != "space-search-engine-item0"
        })
        .find_map(|(key, [x, y, w, h])| {
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            (x > left && x < left + width && y > top && y < top + height).then_some((key, (x, y)))
        })
        .expect("a menu choice overlaps the owning dialog");
    let (x, y) = overlapping_choice.1;
    assert_eq!(
        window
            .element_at_with(x, y, elaris_ui::Pick::new().interactive(true))
            .and_then(|picked| picked.key().map(str::to_owned)),
        Some(overlapping_choice.0),
        "the visible menu row must win over the editor and its backdrop",
    );
    click(&mut window, (x, y));
    assert!(window.state.open_dropdown.is_none());
    assert!(
        window
            .state
            .spaces_ui
            .editor
            .as_ref()
            .unwrap()
            .engine
            .is_some()
    );

    click(&mut window, trigger);
    window.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Escape,
        mods: elaris_ui::Mods::default(),
    });
    settle(&mut window);
    assert!(window.state.open_dropdown.is_none());
    assert!(
        window.state.spaces_ui.editor.is_some(),
        "Escape must close only the child first"
    );

    click(&mut window, trigger);
    click(&mut window, (1000.0, 600.0));
    assert!(window.state.open_dropdown.is_none());
    assert!(
        window.state.spaces_ui.editor.is_some(),
        "outside press must close only the child first"
    );
    click(&mut window, (1000.0, 600.0));
    assert!(window.state.spaces_ui.editor.is_none());
}
