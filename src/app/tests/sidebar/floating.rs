// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use elaris_core::settings::PageStyle;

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
        [inset, crate::ui::theme::HORIZONTAL_STRIP_HEIGHT],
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
fn a_floating_sidebar_leaves_out_the_buttons_its_toolbar_shows() {
    let mut state = AppState::new(Some("one.example"));
    state.settings.collapsed_toolbar = true;
    state.settings.hide_idle_downloads_button = false;
    state.sidebar.collapsed = true;
    let runtime = peeking_runtime(state);
    let labelled = |label: &str| {
        runtime
            .elements()
            .into_iter()
            .filter(|item| !item.exiting && item.role == "button")
            .filter(|item| item.label.as_deref() == Some(label))
            .count()
    };
    assert_eq!(labelled("Downloads"), 1);
    let panel = element_rect(&runtime, "sidebar-peek").unwrap();
    let settings = element_rect(&runtime, "sidebar-settings").expect("the sidebar keeps Settings");
    assert!(settings[0] >= panel[0] && settings[0] + settings[2] <= panel[0] + panel[2]);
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
fn dragging_the_floating_sidebars_edge_resizes_it_like_the_docked_one() {
    for side in [SidebarSide::Left, SidebarSide::Right] {
        for page_style in [PageStyle::Card, PageStyle::EdgeToEdge] {
            let mut state = AppState::new(Some("one.example"));
            state.settings.sidebar_side = side;
            state.settings.page_style = page_style;
            state.sidebar.collapsed = true;
            let mut runtime = peeking_runtime(state);
            let start = runtime.state.sidebar.width;
            let right = side == SidebarSide::Right;
            // The panel's edge facing the page, and the way that widens it.
            let inner_edge = |[x, _, width, _]: [f32; 4]| if right { x } else { x + width };
            let grow = if right { -1.0 } else { 1.0 };
            let edge = inner_edge(element_rect(&runtime, "sidebar-peek").unwrap());

            runtime.pointer_move(edge, 320.0);
            runtime.pointer_down(edge, 320.0);
            runtime.frame(0.0);
            let dragged = edge + grow * 30.0;
            runtime.pointer_move(dragged, 320.0);
            runtime.frame(0.05);
            assert_eq!(runtime.state.sidebar.width, start + 30.0);
            assert_eq!(
                inner_edge(element_rect(&runtime, "sidebar-peek").unwrap()),
                dragged,
                "the edge stays under the pointer"
            );
            runtime.pointer_up(dragged, 320.0);
            runtime.frame(0.0);

            assert_eq!(runtime.state.sidebar.width, start + 30.0);
            assert_eq!(
                runtime.state.settings.sidebar_width,
                Some((start + 30.0) as u16)
            );
            assert!(runtime.state.sidebar.collapsed);
            assert!(element_rect(&runtime, "sidebar-peek").is_some());
            runtime.update(crate::ui::toggle_sidebar);
            runtime.frame(1.0);
            assert_eq!(
                element_rect(&runtime, "sidebar").unwrap()[2],
                start + 30.0,
                "it docks at the width it floated at"
            );
        }
    }
}

#[test]
fn a_floating_sidebar_stays_while_its_edge_is_dragged_past_its_limit() {
    use crate::ui::theme::SIDEBAR_MAX_WIDTH;

    // Let go or cancelled, over the page or still out of the window.
    for (cancel, outside) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut state = AppState::new(Some("one.example"));
        state.sidebar.collapsed = true;
        let mut runtime = peeking_runtime(state);
        let start = runtime.state.sidebar.width;
        let [x, _, width, _] = element_rect(&runtime, "sidebar-peek").unwrap();
        runtime.pointer_move(x + width, 320.0);
        runtime.pointer_down(x + width, 320.0);
        runtime.frame(0.0);

        // The edge stops following, so the pointer is over the page, then out of the window.
        runtime.pointer_move(800.0, 320.0);
        settle_peek(&mut runtime, 0.0);
        settle_peek(&mut runtime, 1.0);
        assert!(element_rect(&runtime, "sidebar-peek").is_some());
        runtime.pointer_leave();
        settle_peek(&mut runtime, 0.0);
        settle_peek(&mut runtime, 1.0);
        assert!(element_rect(&runtime, "sidebar-peek").is_some());
        assert!(runtime.state.sidebar.width > SIDEBAR_MAX_WIDTH);
        // A release out there comes at the last position in the window.
        if !outside {
            runtime.pointer_move(800.0, 320.0);
        }

        if cancel {
            runtime.cancel_pointer();
        } else {
            runtime.pointer_up(800.0, 320.0);
        }
        // The spring back within the limits doesn't hold it open.
        settle_peek(&mut runtime, 0.0);
        settle_peek(&mut runtime, 0.2);
        assert!(
            element_rect(&runtime, "sidebar-peek").is_none(),
            "it hides once the edge is let go, cancel: {cancel}, outside: {outside}"
        );
        runtime.update_if(crate::ui::settle_sidebar);
        let kept = if cancel { start } else { SIDEBAR_MAX_WIDTH };
        assert_eq!(runtime.state.sidebar.width, kept);
    }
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
