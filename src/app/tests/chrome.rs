// SPDX-License-Identifier: GPL-3.0-only

//! The window's chrome around the page: the sidebar, the toolbar and the split grid.

use elaris_ui::{Env, Runtime};

use super::*;
use crate::ui::theme;

fn runtime(state: AppState, width: f32) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, crate::ui::view, (width, 640.0), Env::new(false, 1.0));
    runtime.poll = Some(crate::app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0);
    runtime
}

fn rect(runtime: &Runtime<AppState>, key: &str) -> [f32; 4] {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
        .rect
}

fn center([x, y, width, height]: [f32; 4]) -> [f32; 2] {
    [x + width / 2.0, y + height / 2.0]
}

fn settle(runtime: &mut Runtime<AppState>) {
    for _ in 0..35 {
        runtime.frame(1.0 / 60.0);
    }
}

#[test]
fn settings_remains_scrollable_inside_a_multi_pane_grid() {
    let mut state = AppState::new(Some("elaris://settings"));
    let settings = state.browser.active_tab().unwrap().id();
    let tabs = [
        state.browser.open_tab("one.example").unwrap(),
        state.browser.open_tab("two.example").unwrap(),
        state.browser.open_tab("three.example").unwrap(),
    ];
    state.browser.split_view_limit = 4;
    state.browser.place_split(settings, 0);
    state.browser.place_split(tabs[0], 1);
    assert_eq!(state.browser.visible_tabs().len(), 2);
    state.browser.activate_tab(settings);

    let mut runtime = runtime(state, 1000.0);
    assert!(runtime.presented("add-split-pane").is_some());
    let [x, y, width, height] = rect(&runtime, "add-split-pane");
    runtime.pointer_down(x + width / 2.0, y + height / 2.0);
    runtime.pointer_up(x + width / 2.0, y + height / 2.0);
    runtime.frame(0.01);
    assert_eq!(runtime.state.browser.visible_tabs().len(), 3);
    assert!(runtime.find("add-split-pane").is_none());
    runtime.update(|state, _| state.browser.place_split(tabs[1], 2));
    runtime.frame(0.01);
    let [x, y, width, height] = rect(&runtime, "add-split-pane");
    runtime.pointer_down(x + width / 2.0, y + height / 2.0);
    runtime.pointer_up(x + width / 2.0, y + height / 2.0);
    runtime.frame(0.01);
    assert_eq!(runtime.state.browser.visible_tabs().len(), 4);
    runtime.update(|state, _| state.browser.place_split(tabs[2], 3));
    runtime.frame(0.01);
    let settings_scroll = rect(&runtime, "settings-scroll");
    assert!(rect(&runtime, "split-grid-row-1")[3] > 0.0);
    for tab in [settings, tabs[0], tabs[1], tabs[2]] {
        assert!(rect(&runtime, &format!("web-pane-{}", tab.raw()))[3] > 0.0);
    }
    assert!(
        settings_scroll[3] > 0.0,
        "settings scroll region has no height: {settings_scroll:?}; viewport={:?}, grid={:?}, row={:?}, pane={:?}, page={:?}",
        rect(&runtime, "viewport-container"),
        rect(&runtime, "split-grid"),
        rect(&runtime, "split-grid-row-0"),
        rect(&runtime, &format!("web-pane-{}", settings.raw())),
        rect(&runtime, "page-layout"),
    );
}

#[test]
fn right_clicking_reload_opens_its_three_action_menu() {
    let mut window = runtime(AppState::new(Some("example.com")), 960.0);
    let tab = window.state.browser.active_tab().unwrap().id();
    let [x, y, width, height] = rect(&window, "reload");
    let [x, y] = center([x, y, width, height]);

    window.secondary_down(x, y);
    window.secondary_up(x, y);
    window.frame(0.01);

    assert_eq!(window.state.reload_menu.map(|(id, _)| id), Some(tab));
    for index in 0..3 {
        assert!(
            window
                .presented(&format!("reload-menu-item{index}"))
                .is_some(),
            "missing reload menu item {index}"
        );
    }
}

#[test]
fn sidebar_moves_to_the_right_edge_and_back() {
    use elaris_core::settings::SidebarSide;

    let mut window = runtime(AppState::new(Some("one.example")), 960.0);
    window.update(|state, _| state.set_sidebar_side(SidebarSide::Right));
    settle(&mut window);
    let sidebar = rect(&window, "sidebar");
    let page = rect(&window, "viewport-container");
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    assert!(near(sidebar[0] + sidebar[2], 960.0));
    assert!(near(page[0], 0.0));
    assert!(page[0] + page[2] <= sidebar[0] + 0.5);
    assert!(near(
        rect(&window, "sidebar-resize")[0] + theme::RESIZE_HANDLE / 2.0,
        sidebar[0]
    ));

    window.update(|state, _| state.set_sidebar_side(SidebarSide::Left));
    settle(&mut window);
    assert!(near(rect(&window, "sidebar")[0], 0.0));
}

#[test]
fn the_sidebar_layout_can_hold_its_address_bar_in_a_toolbar() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::Toolbar);
    let mut runtime = runtime(state, 1000.0);
    // The only launcher is the toolbar's, past the sidebar.
    let sidebar_width = runtime.state.sidebar.width;
    assert!(rect(&runtime, "omnibox-launcher")[0] >= sidebar_width);
    let address = rect(&runtime, "toolbar-address-bar");
    assert!(address[0] >= sidebar_width);
    assert!(address[1] + address[3] <= theme::HEADER_HEIGHT);

    // Hiding the sidebar keeps the address bar in the toolbar.
    runtime.update(|state, _| state.sidebar.collapsed = true);
    runtime.frame(2.0);
    runtime.frame(3.0);
    assert!(runtime.presented("toolbar-address-bar").is_some());
}

#[test]
fn hiding_the_sidebar_moves_its_address_bar_into_the_toolbar() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.settings.collapsed_toolbar = true;
    let mut runtime = runtime(state, 1000.0);
    // With the sidebar open, its launcher holds the address.
    assert!(runtime.presented("toolbar-address-bar").is_none());
    assert!(rect(&runtime, "omnibox-launcher")[0] < runtime.state.sidebar.width);

    runtime.update(|state, _| state.sidebar.collapsed = true);
    runtime.frame(2.0);
    runtime.frame(3.0);
    let address = rect(&runtime, "toolbar-address-bar");
    assert!(address[1] + address[3] <= theme::HEADER_HEIGHT);
    assert!(runtime.presented("site-controls").is_some());
    assert!(runtime.presented("copy-link").is_some());

    // Showing the sidebar again returns the address bar to it.
    runtime.update(|state, _| state.sidebar.collapsed = false);
    runtime.frame(4.0);
    runtime.frame(5.0);
    assert!(runtime.presented("toolbar-address-bar").is_none());
}

#[test]
fn the_load_bar_grows_from_empty_and_glides_between_milestones() {
    let state = AppState::new(Some("one.example"));
    let id = state.browser.active_tab().unwrap().id();
    let mut window = runtime(state, 960.0);
    window.update(|state, _| {
        state.set_address_bar(elaris_core::settings::AddressBarPosition::Toolbar);
    });
    window.frame(1.0);
    let key = format!("address-fill-{id:?}");
    let mut widths = Vec::new();
    let mut step = |window: &mut Runtime<AppState>| {
        window.frame(1.0 / 10.0);
        widths.push(window.presented(&key).expect("load bar").0[2]);
    };
    let load = |update| {
        move |state: &mut AppState, _: &mut elaris_ui::Tx| {
            state.browser.tab_mut(id).unwrap().update(update);
        }
    };

    // Page updates arrive during the poll, after it releases any bar drawn empty.
    window.update(load(crate::engine::TabUpdate::Loading(true)));
    window.poll = None;
    step(&mut window);
    window.poll = Some(crate::app::poll);
    for _ in 0..5 {
        step(&mut window);
    }
    window.update(load(crate::engine::TabUpdate::Title("One".into())));
    for _ in 0..5 {
        step(&mut window);
    }

    assert_eq!(widths[0], 0.0);
    assert!(
        widths.windows(2).all(|pair| pair[1] > pair[0]),
        "{widths:?}"
    );
    assert!(
        widths.windows(2).all(|pair| pair[1] - pair[0] < 80.0),
        "{widths:?}"
    );
}
