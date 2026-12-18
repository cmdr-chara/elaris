// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::{Env, Runtime};

use super::*;
use elaris_core::settings::{Toolbar, ToolbarArea, ToolbarItem};

fn runtime(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime.frame(1.0);
    runtime
}

fn rect(runtime: &Runtime<AppState>, key: &str) -> Option<[f32; 4]> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .map(|element| element.rect)
}

fn center(runtime: &Runtime<AppState>, key: &str) -> [f32; 2] {
    let [x, y, w, h] = rect(runtime, key).unwrap_or_else(|| panic!("{key} is drawn"));
    [x + w / 2.0, y + h / 2.0]
}

fn drag(runtime: &mut Runtime<AppState>, from: [f32; 2], to: [f32; 2]) {
    runtime.pointer_move(from[0], from[1]);
    runtime.pointer_down(from[0], from[1]);
    runtime.pointer_move(from[0] + 20.0, from[1] + 20.0);
    runtime.frame(1.1);
    runtime.pointer_move(to[0], to[1]);
    runtime.frame(1.2);
    runtime.pointer_up(to[0], to[1]);
    runtime.frame(1.3);
    runtime.frame(2.0);
}

#[test]
fn the_sidebar_shows_each_area_in_the_order_the_settings_keep() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    let x = |runtime: &Runtime<AppState>, key| rect(runtime, key).map(|r| r[0]);
    assert!(x(&runtime, "back").unwrap() < x(&runtime, "reload").unwrap());
    // The end area is the sidebar's bottom row.
    let back = rect(&runtime, "back").unwrap();
    let settings = rect(&runtime, "sidebar-settings").unwrap();
    assert!(settings[1] > back[1] + 100.0);

    runtime.update(|state, _| {
        state.settings.toolbar = Toolbar {
            start: vec![ToolbarItem::Reload, ToolbarItem::Back],
            end: vec![ToolbarItem::Settings, ToolbarItem::History],
        }
    });
    runtime.frame(2.0);
    assert!(x(&runtime, "forward").is_none());
    assert!(x(&runtime, "downloads-button").is_none());
    assert!(x(&runtime, "reload").unwrap() < x(&runtime, "back").unwrap());
    assert!(x(&runtime, "sidebar-settings").unwrap() < x(&runtime, "toolbar-history").unwrap());
}

#[test]
fn each_sidebar_row_spaces_its_buttons_and_takes_the_sidebar_toggle() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    let rect = |runtime: &Runtime<AppState>, key| {
        rect(runtime, key).unwrap_or_else(|| panic!("{key} is drawn"))
    };
    // By default the toggle leads the top row and a spacer pushes navigation to the far end.
    let toggle = rect(&runtime, "toggle-sidebar");
    let back = rect(&runtime, "back");
    assert_eq!(toggle[1], back[1]);
    assert!(back[0] - toggle[0] > 100.0);

    runtime.update(|state, _| {
        state.settings.toolbar = Toolbar {
            start: vec![ToolbarItem::Back, ToolbarItem::Forward],
            end: vec![
                ToolbarItem::Settings,
                ToolbarItem::Spacer,
                ToolbarItem::History,
                ToolbarItem::SidebarToggle,
            ],
        }
    });
    runtime.frame(2.0);
    // The toggle moved to the bottom row's far end, past the spacer.
    let settings = rect(&runtime, "sidebar-settings");
    let toggle = rect(&runtime, "toggle-sidebar");
    assert_eq!(toggle[1], settings[1]);
    assert!(rect(&runtime, "toolbar-history")[0] - settings[0] > 100.0);
    assert!(toggle[0] > rect(&runtime, "toolbar-history")[0]);

    // Hidden, the sidebar still leaves its toggle atop the window, beside Back.
    runtime.update(crate::ui::toggle_sidebar);
    runtime.frame(3.0);
    runtime.frame(4.0);
    assert!(runtime.state.sidebar.collapsed);
    let top = rect(&runtime, "back")[1];
    assert!(runtime.elements().into_iter().any(|element| {
        element.key.as_deref() == Some("toggle-sidebar") && element.rect[1] == top
    }));
}

#[test]
fn two_spacers_center_the_buttons_between_them() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    runtime.update(|state, _| {
        state.settings.toolbar.end = vec![
            ToolbarItem::Settings,
            ToolbarItem::Spacer,
            ToolbarItem::History,
            ToolbarItem::Spacer,
            ToolbarItem::Downloads,
        ];
    });
    runtime.frame(2.0);
    let [row, _] = center(&runtime, "toolbar-end");
    let [history, _] = center(&runtime, "toolbar-history");
    assert!((history - row).abs() < 0.5, "{history} centers in {row}");
}

#[test]
fn dropping_on_the_middle_of_a_spacer_centers_a_button() {
    use ToolbarItem::*;
    let mut window = runtime(AppState::new(Some("one.example")));
    window.update(|state, tx| {
        state.settings.toolbar.end = vec![Downloads, Bookmarks, Spacer, Settings];
        state.open_toolbar_customize(tx);
    });
    window.frame(1.0);
    let tile = center(&window, "toolbar-tile-history");
    let gap = center(&window, "toolbar-spacer-end-2");
    drag(&mut window, tile, gap);
    assert_eq!(
        window.state.settings.toolbar.end,
        [Downloads, Bookmarks, Spacer, History, Spacer, Settings]
    );
    window.update(|state, tx| state.close_toolbar_customize(tx));
    window.frame(1.0);
    let row = center(&window, "toolbar-end")[0];
    let button = center(&window, "toolbar-history")[0];
    assert!((row - button).abs() < 0.5, "{row} != {button}");
}

#[test]
fn a_customized_spacer_fills_the_gap_it_makes() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    runtime.update(|state, tx| {
        state.settings.toolbar.end = vec![
            ToolbarItem::Downloads,
            ToolbarItem::Spacer,
            ToolbarItem::Settings,
        ];
        state.open_toolbar_customize(tx);
    });
    runtime.frame(1.0);
    let [downloads, _, size, _] = rect(&runtime, "toolbar-downloads").unwrap();
    let [spacer, _, width, _] = rect(&runtime, "toolbar-spacer-end-1").unwrap();
    let [settings, ..] = rect(&runtime, "toolbar-settings").unwrap();
    assert!((spacer - (downloads + size + crate::ui::theme::NAV_GAP)).abs() < 0.5);
    assert!((spacer + width + crate::ui::theme::NAV_GAP - settings).abs() < 0.5);
}

#[test]
fn a_sidebar_row_takes_spacers_while_it_has_room() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    let buttons = [
        ToolbarItem::Settings,
        ToolbarItem::History,
        ToolbarItem::Downloads,
        ToolbarItem::Bookmarks,
        ToolbarItem::NewTab,
        ToolbarItem::Reload,
    ];
    runtime.update(|state, tx| {
        state.settings.toolbar = Toolbar {
            start: Vec::new(),
            end: buttons.to_vec(),
        };
        state.open_toolbar_customize(tx);
    });
    runtime.frame(1.0);
    let fits = |runtime: &Runtime<AppState>| {
        let [x, _, w, _] = rect(runtime, "toolbar-end").unwrap();
        let [last, _, size, _] = rect(runtime, "toolbar-reload").unwrap();
        last + size <= x + w + 0.5
    };

    // A spacer onto the left half of each button after the first.
    for item in &buttons[1..] {
        let tile = center(&runtime, "toolbar-tile-spacer");
        let [x, y, _, h] = rect(&runtime, &format!("toolbar-{}", item.config_key())).unwrap();
        drag(&mut runtime, tile, [x + 2.0, y + h / 2.0]);
    }
    let spacers = runtime
        .state
        .settings
        .toolbar
        .area(ToolbarArea::End)
        .iter()
        .filter(|&&item| item == ToolbarItem::Spacer)
        .count();
    assert!(
        (1..buttons.len() - 1).contains(&spacers),
        "{spacers} spacers"
    );
    assert!(fits(&runtime));

    // Nor can the sidebar narrow past the room its row needs.
    let [edge, _] = center(&runtime, "sidebar-resize");
    runtime.pointer_move(edge, 300.0);
    runtime.pointer_down(edge, 300.0);
    runtime.pointer_move(edge - 20.0, 300.0);
    runtime.frame(3.0);
    runtime.pointer_move(edge - 150.0, 300.0);
    runtime.frame(3.1);
    runtime.pointer_up(edge - 150.0, 300.0);
    for frame in 0..60 {
        runtime.frame(3.2 + f64::from(frame) * 0.05);
        runtime.update_if(crate::ui::settle_sidebar);
    }
    assert!(runtime.state.sidebar.width < crate::ui::theme::SIDEBAR_WIDTH);
    assert!(fits(&runtime));
}

#[test]
fn customize_toolbar_drags_buttons_on_and_off_the_toolbar() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    runtime.frame(1.0);
    assert!(rect(&runtime, "toolbar-workbench").is_some());

    // Onto the left half of Back: History goes in before it.
    let tile = center(&runtime, "toolbar-tile-history");
    let [x, y, _, h] = rect(&runtime, "toolbar-back").unwrap();
    drag(&mut runtime, tile, [x + 2.0, y + h / 2.0]);
    assert_eq!(
        runtime.state.settings.toolbar.area(ToolbarArea::Start),
        [
            ToolbarItem::SidebarToggle,
            ToolbarItem::Spacer,
            ToolbarItem::History,
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload
        ]
    );

    // Back onto the workbench takes it off.
    let button = center(&runtime, "toolbar-history");
    let tile = center(&runtime, "toolbar-tile-new_tab");
    drag(&mut runtime, button, tile);
    assert!(
        !runtime
            .state
            .settings
            .toolbar
            .contains(ToolbarItem::History)
    );

    runtime.update(|state, tx| state.close_toolbar_customize(tx));
    runtime.frame(3.0);
    assert!(rect(&runtime, "toolbar-workbench").is_none());
    assert!(rect(&runtime, "toolbar-history").is_none());
}

#[test]
fn the_drag_ghost_sticks_to_the_pointer() {
    let mut runtime = runtime(AppState::new(Some("one.example")));
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    runtime.frame(1.0);

    let [x, y] = center(&runtime, "toolbar-tile-history");
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.pointer_move(x + 20.0, y + 20.0);
    runtime.frame(1.1);
    // One frame after a long jump, the ghost is already under the pointer.
    runtime.pointer_move(x - 300.0, y - 200.0);
    runtime.frame(1.116);
    let [gx, gy] = center(&runtime, "toolbar-drag-ghost");
    assert!((gx - (x - 300.0)).abs() < 1.0 && (gy - (y - 200.0)).abs() < 1.0);
    runtime.pointer_up(x - 300.0, y - 200.0);
}

/// Every button but the sidebar toggle in the bottom row, too many for the narrowest sidebar.
fn crowded() -> Toolbar {
    Toolbar {
        start: vec![ToolbarItem::SidebarToggle],
        end: vec![
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::NewTab,
            ToolbarItem::Downloads,
            ToolbarItem::Bookmarks,
            ToolbarItem::History,
            ToolbarItem::Settings,
        ],
    }
}

#[test]
fn customizing_shows_a_hidden_sidebar_without_remembering_it() {
    let mut state = AppState::new(Some("one.example"));
    state.sidebar.collapsed = true;
    state.settings.sidebar_collapsed = true;
    let mut runtime = runtime(state);
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    assert!(!runtime.state.sidebar.collapsed);
    assert!(runtime.state.settings.sidebar_collapsed);
    // Opening it again keeps what it has to put back.
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    runtime.update(|state, tx| state.close_toolbar_customize(tx));
    assert!(runtime.state.sidebar.collapsed);
    assert!(runtime.state.settings.sidebar_collapsed);

    // The user's own toggle while customizing is remembered and stays.
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    runtime.update(crate::ui::toggle_sidebar);
    runtime.update(crate::ui::toggle_sidebar);
    runtime.update(|state, tx| state.close_toolbar_customize(tx));
    assert!(!runtime.state.sidebar.collapsed);
    assert!(!runtime.state.settings.sidebar_collapsed);
}

#[test]
fn a_narrow_sidebar_widens_for_its_buttons() {
    let mut state = AppState::new(Some("one.example"));
    state.settings.sidebar_width = Some(crate::ui::theme::SIDEBAR_MIN_WIDTH as u16);
    state.sidebar = crate::ui::SidebarState::remembered(&state.settings);
    let narrow = state.sidebar.width;
    let mut runtime = runtime(state);
    // The default buttons fit, so the width stays.
    assert!(!runtime.update_if(crate::ui::widen_sidebar));
    assert_eq!(runtime.state.sidebar.width, narrow);

    runtime.update(|state, _| state.settings.toolbar = crowded());
    runtime.frame(2.0);
    assert!(runtime.update_if(crate::ui::widen_sidebar));
    runtime.frame(3.0);
    let [x, _, w, _] = rect(&runtime, "toolbar-end").unwrap();
    let [last, _, size, _] = rect(&runtime, "sidebar-settings").unwrap();
    assert!(last + size <= x + w + 0.5);
    assert!(!runtime.update_if(crate::ui::widen_sidebar));
    assert_eq!(
        runtime.state.settings.sidebar_width,
        Some(narrow as u16),
        "the chosen width is kept for a toolbar it fits"
    );
}

#[test]
fn a_hidden_downloads_button_does_not_hold_the_sidebar_width() {
    let min_width = |hide| {
        let mut state = AppState::new(Some("one.example"));
        state.settings.toolbar = crowded();
        state.settings.hide_idle_downloads_button = hide;
        let mut runtime = runtime(state);
        runtime.update_if(crate::ui::widen_sidebar);
        runtime.frame(2.0);
        crate::ui::toolbar::sidebar_min_width(&runtime.state)
    };
    assert!(min_width(true) < min_width(false));
}

#[test]
fn customizing_keeps_a_row_of_spacers_in_the_widest_sidebar() {
    use ToolbarItem::*;
    let mut state = AppState::new(Some("one.example"));
    state.settings.toolbar = Toolbar {
        start: vec![SidebarToggle],
        end: vec![
            Back, Spacer, Forward, Spacer, Reload, Spacer, NewTab, Spacer, Downloads, Spacer,
            History, Spacer, Settings,
        ],
    };
    let mut runtime = runtime(state);
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    runtime.frame(2.0);
    runtime.update_if(crate::ui::widen_sidebar);
    runtime.frame(3.0);
    runtime.frame(4.0);
    let [x, _, w, _] = rect(&runtime, "toolbar-end").unwrap();
    let [last, _, size, _] = rect(&runtime, "toolbar-settings").unwrap();
    assert!(last + size <= x + w + 0.5, "{last} + {size} > {x} + {w}");
}

#[test]
fn a_top_row_outside_the_sidebar_does_not_hold_its_width() {
    let mut state = AppState::new(Some("one.example"));
    state.settings.address_bar = elaris_core::settings::AddressBarPosition::Toolbar;
    let toolbar = crowded();
    state.settings.toolbar = Toolbar {
        start: toolbar.end,
        end: toolbar.start,
    };
    let mut runtime = runtime(state);
    runtime.update_if(crate::ui::widen_sidebar);
    let min = crate::ui::theme::SIDEBAR_MIN_WIDTH;
    assert!(crate::ui::toolbar::sidebar_min_width(&runtime.state) > min);
    runtime.update(|state, _| state.set_sidebar_side(elaris_core::settings::SidebarSide::Right));
    runtime.frame(2.0);
    runtime.frame(3.0);
    assert_eq!(crate::ui::toolbar::sidebar_min_width(&runtime.state), min);
}

#[test]
fn the_floating_sidebar_keeps_a_toggle_the_toolbar_lacks() {
    for end in [ToolbarItem::Settings, ToolbarItem::SidebarToggle] {
        let mut state = AppState::new(Some("one.example"));
        state.settings.collapsed_toolbar = false;
        state.sidebar.collapsed = true;
        state.settings.toolbar = Toolbar {
            start: vec![ToolbarItem::Back],
            end: vec![end],
        };
        let mut runtime = runtime(state);
        runtime.pointer_move(2.0, 320.0);
        runtime.frame(1.0);
        runtime.frame(1.0);
        let [x, y, w, h] = rect(&runtime, "sidebar-peek").expect("the sidebar floats in");
        let shown = runtime
            .elements()
            .into_iter()
            .filter(|element| element.key.as_deref() == Some("toggle-sidebar"))
            .filter(|element| {
                let [left, top, ..] = element.rect;
                (x..x + w).contains(&left) && (y..y + h).contains(&top)
            })
            .count();
        assert_eq!(shown, 1, "with {end:?} in the bottom row");
    }
}

#[test]
fn a_short_window_scrolls_to_every_workbench_button() {
    let mut runtime = Runtime::new(
        AppState::new(Some("one.example")),
        crate::ui::view,
        crate::ui::theme::WINDOW_MIN_SIZE,
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(|state, tx| state.open_toolbar_customize(tx));
    runtime.frame(1.0);
    let height = crate::ui::theme::WINDOW_MIN_SIZE.1;
    let bottom = |runtime: &Runtime<AppState>| {
        let [_, y, _, h] = rect(runtime, "toolbar-tile-spacer").unwrap();
        y + h
    };
    assert!(bottom(&runtime) > height);
    let [x, y] = center(&runtime, "toolbar-tile-back");
    runtime.pointer_move(x, y);
    runtime.wheel(x, y, -2000.0);
    runtime.frame(1.0);
    runtime.frame(1.0);
    assert!(bottom(&runtime) <= height);

    let tile = center(&runtime, "toolbar-tile-spacer");
    let [x, y, _, h] = rect(&runtime, "toolbar-forward").unwrap();
    drag(&mut runtime, tile, [x + 2.0, y + h / 2.0]);
    assert_eq!(
        runtime.state.settings.toolbar.start[2..5],
        [ToolbarItem::Back, ToolbarItem::Spacer, ToolbarItem::Forward]
    );
}

#[test]
fn a_row_with_more_spacers_than_room_keeps_every_button_in_view() {
    use ToolbarItem::*;
    let mut state = AppState::new(Some("one.example"));
    state.settings.toolbar = Toolbar {
        start: Vec::new(),
        end: vec![
            Spacer,
            SidebarToggle,
            Spacer,
            Back,
            Spacer,
            Forward,
            Spacer,
            Reload,
            Spacer,
            NewTab,
            Spacer,
            Downloads,
            Spacer,
            Bookmarks,
            Spacer,
            History,
            Spacer,
            Settings,
            Spacer,
        ],
    };
    let mut runtime = runtime(state);
    for customize in [false, true] {
        if customize {
            runtime.update(|state, tx| state.open_toolbar_customize(tx));
        }
        runtime.frame(2.0);
        runtime.update_if(crate::ui::widen_sidebar);
        runtime.frame(3.0);
        runtime.frame(4.0);
        let settings = if customize {
            "toolbar-settings"
        } else {
            "sidebar-settings"
        };
        let [x, _, w, _] = rect(&runtime, "toolbar-end").unwrap();
        let [last, _, size, _] = rect(&runtime, settings).unwrap();
        assert!(last + size <= x + w + 0.5, "{last} + {size} > {x} + {w}");
        let min = crate::ui::toolbar::sidebar_min_width(&runtime.state);
        assert!(min < crate::ui::theme::SIDEBAR_MAX_WIDTH, "{min}");
    }
}

#[test]
fn a_button_dragged_from_another_window_is_not_placed() {
    use ToolbarItem::*;
    let customizing = || {
        let mut state = AppState::new(Some("one.example"));
        state.settings.toolbar = Toolbar {
            start: vec![SidebarToggle],
            end: vec![Back, Forward, Settings],
        };
        let mut runtime = runtime(state);
        runtime.update(|state, tx| state.open_toolbar_customize(tx));
        runtime.frame(2.0);
        runtime.frame(3.0);
        runtime
    };
    let mut a = customizing();
    let mut b = customizing();
    let [x, y] = center(&a, "toolbar-back");
    a.pointer_move(x, y);
    a.pointer_down(x, y);
    a.pointer_move(x + 20.0, y + 20.0);
    a.frame(3.1);
    a.pointer_leave();
    a.frame(3.2);
    let [x, y] = center(&b, "toolbar-settings");
    b.pointer_move(x + 4.0, y);
    b.frame(3.3);
    b.pointer_up(x + 4.0, y);
    b.frame(3.4);
    a.frame(3.5);
    assert_eq!(b.state.settings.toolbar.end, [Back, Forward, Settings]);
    assert_eq!(a.state.settings.toolbar.end, [Back, Forward, Settings]);
}

#[test]
fn compact_toolbar_shares_the_page_width_and_keeps_navigation_inside_the_field() {
    let mut state = AppState::new(Some("https://example.org"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::CompactToolbar);
    let mut window = runtime(state);
    let [x, y, width, height] = rect(&window, "compact-toolbar-background").unwrap();
    let page = rect(&window, "page-layout").unwrap();
    let field = rect(&window, "toolbar-address-bar").unwrap();
    assert_eq!(page[0], x);
    assert_eq!(page[1], y + height);
    assert_eq!(page[2], width);
    assert!(page[3] > 0.0);
    assert_eq!(
        crate::ui::viewport::page_origin(&window.state),
        [x, page[1]]
    );
    assert!(field[1] >= y && field[1] + field[3] <= page[1]);
    #[cfg(not(elaris_ui = "linux"))]
    assert!(
        (field[0] + field[2] / 2.0 - x - width / 2.0).abs() <= 1.0,
        "{field:?} {page:?}"
    );
    for key in ["back", "forward", "reload"] {
        let [cx, cy] = center(&window, key);
        assert!(cx > field[0] && cx < field[0] + field[2]);
        assert!(cy > field[1] && cy < field[1] + field[3]);
    }
    let [cx, cy] = center(&window, "omnibox-launcher");
    window.pointer_down(cx, cy);
    window.pointer_up(cx, cy);
    window.frame(0.016);
    assert!(window.state.omnibox.open);
    assert!(rect(&window, "omnibox-panel").is_some());
    assert!(rect(&window, "address-suggestions").is_none());
    let input = rect(&window, "omnibox-input").unwrap();
    assert!(input[1] > field[1] + field[3]);
    assert_eq!(rect(&window, "toolbar-address-bar").unwrap(), field);
    // Typing during the reveal must replace the selected URL immediately.
    window.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Text("x".into()),
        mods: Default::default(),
    });
    window.frame(0.016);
    assert_eq!(window.state.omnibox.input.text, "x");
    window.pointer_down(5.0, 300.0);
    window.pointer_up(5.0, 300.0);
    window.frame(0.5);
    assert!(!window.state.omnibox.open);
    assert_eq!(rect(&window, "toolbar-address-bar").unwrap(), field);
}

#[test]
fn internal_pages_always_float_the_compact_toolbar_over_a_band_above_the_page() {
    let mut state = AppState::new(Some("elaris://settings"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::CompactToolbar);
    let window = runtime(state);
    assert_eq!(
        window.state.settings.compact_toolbar_style,
        elaris_core::settings::CompactToolbarStyle::Docked
    );
    assert!(rect(&window, "compact-toolbar-fill").is_none());
    assert!(rect(&window, "compact-toolbar-panel").is_some());
    let band = rect(&window, "compact-toolbar-band").unwrap();
    let page = rect(&window, "page-layout").unwrap();
    assert_eq!(band[1] + band[3], page[1]);
}

#[test]
fn compact_toolbar_reveals_address_actions_and_keeps_the_bookmark_anchor() {
    let mut state = AppState::new(Some("https://example.org"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::CompactToolbar);
    let mut window = runtime(state);
    assert!(rect(&window, "omnibox-buttons").is_none());
    let [x, y] = center(&window, "toolbar-address-bar");
    window.pointer_move(x, y);
    window.frame(0.5);
    for key in ["bookmark-star", "copy-link", "site-controls", "reload"] {
        assert!(rect(&window, key).is_some(), "{key}");
    }
    let [x, y] = center(&window, "bookmark-star");
    window.pointer_move(x, y);
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    window.frame(0.5);
    assert!(window.state.bookmarks.editor.is_some());
    assert!(!window.state.omnibox.open);
    window.pointer_move(x, y + 100.0);
    window.frame(0.5);
    assert!(rect(&window, "bookmark-star").is_some());
}

fn floating_runtime() -> Runtime<AppState> {
    let mut state = AppState::new(Some("https://example.org"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::CompactToolbar);
    state.set_compact_toolbar_style(elaris_core::settings::CompactToolbarStyle::Floating);
    runtime(state)
}

#[test]
fn floating_toolbar_keeps_the_page_still_across_empty_spaces() {
    let mut window = floating_runtime();
    window.frame(1.0);
    let page = window.presented("page-layout").unwrap().0;
    let first = window.state.browser.active_space();
    let empty = window
        .state
        .browser
        .create_space("Empty", None, None)
        .unwrap();
    for space in [empty, first] {
        window.update(|state, tx| state.switch_space(space, tx));
        for _ in 0..40 {
            window.frame(0.016);
            assert_eq!(window.presented("page-layout").unwrap().0, page);
        }
    }
}

#[test]
fn floating_toolbar_reveals_address_actions_without_moving_the_page() {
    for reduced in [false, true] {
        let mut window = floating_runtime();
        window.set_system_reduced_motion(reduced);
        window.frame(1.0);
        let page = rect(&window, "page-layout").unwrap();
        assert!(rect(&window, "omnibox-buttons").is_none());

        let [x, y] = center(&window, "toolbar-address-bar");
        window.pointer_move(x, y);
        window.frame(1.0);
        for key in ["bookmark-star", "copy-link", "site-controls"] {
            assert!(
                rect(&window, key).is_some(),
                "{key}, reduced motion: {reduced}"
            );
        }
        assert_eq!(rect(&window, "page-layout").unwrap(), page);

        window.pointer_move(x, y + 200.0);
        window.frame(1.0);
        assert!(rect(&window, "omnibox-buttons").is_none());
        assert_eq!(rect(&window, "page-layout").unwrap(), page);
    }
}

#[test]
fn switching_between_vertical_and_floating_keeps_the_page_visible_at_full_size() {
    use elaris_core::settings::LayoutPresetId;
    let mut window = floating_runtime();
    let key = format!(
        "web-pane-{}",
        window.state.browser.active_tab().unwrap().id().raw()
    );
    let page = rect(&window, &key).unwrap();
    for preset in [LayoutPresetId::Vertical, LayoutPresetId::CompactToolbar] {
        window.update(|state, tx| {
            state.set_layout_preset(preset);
            tx.instant();
        });
        window.frame(0.016);
        assert_eq!(window.presented(&key), Some((page, 1.0)));
        assert_eq!(window.state.split_rect, page);
    }
}

fn scroll(window: &mut Runtime<AppState>, dy: f32) {
    let page = rect(window, "page-layout").unwrap();
    window.wheel_event(
        elaris_ui::WheelEvent::new(0.0, dy).at(page[0] + 20.0, page[1] + page[3] / 2.0),
    );
    window.frame(2.0);
    window.frame(3.0);
}

#[test]
fn floating_toolbar_shrinks_while_scrolling_down_and_returns_on_hover_or_scroll_up() {
    let mut window = floating_runtime();
    let width = |window: &Runtime<AppState>| rect(window, "toolbar-address-bar").unwrap()[2];
    let page = rect(&window, "page-layout").unwrap();
    let wide = width(&window);
    let rules = &crate::ui::theme::TOOLBAR_SCROLL;
    assert!(rect(&window, "compact-toolbar-panel").is_none());
    assert!(rect(&window, "compact-toolbar-fill").is_none());

    // A nudge changes nothing; a real scroll down shrinks the field without resizing the page.
    scroll(&mut window, -rules.shrink_after / 2.0);
    assert_eq!(width(&window), wide);
    scroll(&mut window, -rules.shrink_after);
    let shrunk = rect(&window, "page-layout").unwrap();
    assert_eq!(width(&window), crate::ui::theme::COMPACT_PILL_WIDTH);
    let pill = rect(&window, "toolbar-address-bar").unwrap();
    assert_eq!(pill[3], crate::ui::theme::COMPACT_PILL_HEIGHT);
    assert_eq!(shrunk, page);

    // A wavering scroll right after a change holds the toolbar still.
    scroll(&mut window, rules.return_after * 2.0);
    assert_eq!(width(&window), crate::ui::theme::COMPACT_PILL_WIDTH);
    // Scrolling up brings the field back over the page without moving the page again.
    std::thread::sleep(rules.hold);
    scroll(&mut window, rules.return_after);
    assert_eq!(width(&window), wide);
    assert_eq!(rect(&window, "page-layout").unwrap(), shrunk);

    std::thread::sleep(rules.hold);
    scroll(&mut window, -rules.shrink_after * 2.0);
    assert_eq!(width(&window), crate::ui::theme::COMPACT_PILL_WIDTH);
    let [x, y] = center(&window, "toolbar-address-bar");
    window.pointer_move(x, y);
    window.frame(4.0);
    window.frame(5.0);
    assert_eq!(width(&window), wide);
    window.pointer_move(x, y + 300.0);
    window.frame(6.0);
    window.frame(7.0);
    assert_eq!(width(&window), crate::ui::theme::COMPACT_PILL_WIDTH);
}

#[test]
fn toolbar_fold_follows_the_scroll_direction_holds_and_resets_at_the_top() {
    use std::time::{Duration, Instant};
    let rules = &crate::ui::theme::TOOLBAR_SCROLL;
    let start = Instant::now();
    let later = start + rules.hold;
    let mut fold = crate::tab::ToolbarFold::default();
    assert!(!fold.shrunk);
    assert!(!fold.scrolled(-rules.shrink_after / 2.0, rules, start));
    assert!(fold.scrolled(-rules.shrink_after, rules, start));
    assert!(fold.shrunk);
    // A bounce straight after the change, or a short way back, leaves it shrunk.
    assert!(!fold.scrolled(
        rules.return_after * 2.0,
        rules,
        start + Duration::from_millis(1)
    ));
    assert!(!fold.scrolled(-rules.shrink_after, rules, later));
    assert!(!fold.scrolled(rules.return_after / 2.0, rules, later));
    // The page keeps its place under the toolbar when it returns.
    assert!(fold.scrolled(rules.return_after, rules, later));
    assert!(!fold.shrunk);
    fold.hovered = true;
    fold.reset();
    assert!(!fold.shrunk && fold.hovered);
}

#[test]
fn docked_toolbar_never_floats_over_the_page() {
    let mut state = AppState::new(Some("https://example.org"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::CompactToolbar);
    let mut window = runtime(state);
    let page = rect(&window, "page-layout").unwrap();
    scroll(
        &mut window,
        -crate::ui::theme::TOOLBAR_SCROLL.shrink_after * 4.0,
    );
    assert_eq!(rect(&window, "page-layout").unwrap(), page);
    assert!(rect(&window, "compact-toolbar-fill").is_some());
    assert!(rect(&window, "compact-toolbar-panel").is_none());
}

#[test]
fn hovering_the_pill_scales_it_up_instead_of_snapping() {
    let mut window = floating_runtime();
    let rules = &crate::ui::theme::TOOLBAR_SCROLL;
    scroll(&mut window, -rules.shrink_after * 2.0);
    let width = |window: &Runtime<AppState>| window.presented("toolbar-address-bar").unwrap().0[2];
    let [x, y] = center(&window, "toolbar-address-bar");
    let address_center = |window: &Runtime<AppState>| {
        let [x, y, w, h] = window.presented("compact-address").unwrap().0;
        [x + w / 2.0, y + h / 2.0]
    };
    let [cx, cy] = address_center(&window);
    let assert_anchored = |window: &Runtime<AppState>| {
        let [x, y] = address_center(window);
        assert!((x - cx).abs() < 0.1 && (y - cy).abs() < 0.1, "{x}, {y}");
    };
    window.pointer_move(x, y);
    window.frame(0.04);
    assert_anchored(&window);
    let midway = width(&window);
    assert!(
        midway > crate::ui::theme::COMPACT_PILL_WIDTH
            && midway < crate::ui::theme::COMPACT_TOOLBAR_WIDTH,
        "{midway}"
    );
    window.frame(2.0);
    assert_anchored(&window);
    assert_eq!(width(&window), crate::ui::theme::COMPACT_TOOLBAR_WIDTH);
}
