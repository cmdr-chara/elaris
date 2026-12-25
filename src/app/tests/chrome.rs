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

#[test]
fn split_picker_excludes_visible_tabs_and_settings_navigation_stays_in_its_pane() {
    let mut state = AppState::new(Some("elaris://settings/privacy"));
    let settings = state.browser.active_tab().unwrap().id();
    let web = state.browser.open_tab("example.org").unwrap();
    let original_url = state.browser.tab(web).unwrap().url.clone();
    state.begin_split_picker(settings, 1);
    let mut window = runtime(state, 2000.0);
    assert!(
        window
            .find(&format!("split-choice-{}", settings.raw()))
            .is_none()
    );
    let [x, y] = center(rect(&window, &format!("split-choice-{}", web.raw())));
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    settle(&mut window);
    assert_eq!(
        window.state.browser.visible_tabs(),
        [Some(web), Some(settings)]
    );
    assert_eq!(window.state.browser.active_tab().unwrap().id(), web);
    assert!(window.find("settings-privacy").is_some());
    let [x, y] = center(rect(&window, "settings-performance-nav"));
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    settle(&mut window);
    assert_eq!(window.state.browser.active_tab().unwrap().id(), settings);
    assert_eq!(window.state.browser.tab(web).unwrap().url, original_url);
    assert_eq!(
        window.state.browser.tab(settings).unwrap().url,
        "elaris://settings/performance"
    );
    assert_eq!(
        window
            .elements()
            .into_iter()
            .filter(|element| element.key.as_deref() == Some("settings-scroll"))
            .count(),
        1
    );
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

/// Resizes the window over a few steps and returns how many times the view ran for it.
fn resize(window: &mut Runtime<AppState>, sizes: &[(f32, f32)]) -> usize {
    window.poll = None;
    // The debug check of live-only handlers commits now and then, which would count here.
    window.check_live_only(false);
    let before = window.stats.rebuilds;
    for &size in sizes {
        window.set_viewport(size, 1.0);
        for _ in 0..4 {
            window.frame(1.0 / 60.0);
        }
        // The browser still learns every size.
        let page = rect(window, "page-layout");
        assert_eq!(window.state.split_rect, page, "at {size:?}");
        assert_eq!(window.state.browser.content_width(), page[2], "at {size:?}");
    }
    let runs = window.stats.rebuilds - before;
    window.check_live_only(true);
    runs as usize
}

const RESIZE_STEPS: [(f32, f32); 3] = [(1100.0, 700.0), (1040.0, 660.0), (1180.0, 720.0)];

#[test]
fn resizing_the_window_over_a_web_page_runs_no_view() {
    use elaris_core::settings::SidebarSide;

    for side in [SidebarSide::Left, SidebarSide::Right] {
        for collapsed in [false, true] {
            let mut state = AppState::new(Some("one.example"));
            state.set_sidebar_side(side);
            state.sidebar.collapsed = collapsed;
            let mut window = runtime(state, 1000.0);
            settle(&mut window);
            let runs = resize(&mut window, &RESIZE_STEPS);
            assert_eq!(runs, 0, "{side:?}, collapsed: {collapsed}");

            // What is on screen is what a fresh view at this size would place.
            let keys: &[&str] = if collapsed {
                &["page-layout", "sidebar-peek-zone"]
            } else {
                &["page-layout", "header", "sidebar", "sidebar-resize"]
            };
            let resized: Vec<_> = keys.iter().map(|key| rect(&window, key)).collect();
            window.update(|_, _| ());
            settle(&mut window);
            let fresh: Vec<_> = keys.iter().map(|key| rect(&window, key)).collect();
            assert_eq!(resized, fresh, "{side:?}, collapsed: {collapsed}");
        }
    }
}

/// A live-only key after an idle quarter second makes a debug build run the view and compare
/// every element with what was on screen. Layout handlers commit there too, but uncompared.
#[test]
#[cfg(debug_assertions)]
fn a_resize_that_skips_the_view_leaves_nothing_stale() {
    use elaris_core::settings::SidebarSide;
    use elaris_ui::{Key, KeyEvent, Mods};

    fn compare(window: &mut Runtime<AppState>) -> usize {
        window.check_live_only(true);
        window.frame(0.5);
        let before = window.stats.rebuilds;
        window.key(KeyEvent {
            key: Key::Function(20),
            mods: Mods::default(),
        });
        window.frame(1.0 / 60.0);
        assert!(window.stats.rebuilds > before, "no comparison ran");
        window.live_only_warnings().len()
    }

    for side in [SidebarSide::Left, SidebarSide::Right] {
        for collapsed in [false, true] {
            let mut state = AppState::new(Some("one.example"));
            state.set_sidebar_side(side);
            state.sidebar.collapsed = collapsed;
            let mut window = runtime(state, 1000.0);
            settle(&mut window);
            assert_eq!(resize(&mut window, &RESIZE_STEPS), 0);

            window.on_key = Some(|_, _, tx| {
                tx.live_only();
                true
            });
            let stale = compare(&mut window);
            assert_eq!(
                stale,
                0,
                "{side:?}, collapsed: {collapsed}: {:#?}",
                window.live_only_warnings()
            );

            // The same comparison does catch a change the view missed.
            window.on_key = Some(|state, _, tx| {
                state.sidebar.collapsed = !state.sidebar.collapsed;
                tx.live_only();
                true
            });
            let stale = compare(&mut window);
            assert_eq!(stale, 1, "{side:?}, collapsed: {collapsed}");
        }
    }
}

#[test]
fn the_right_sidebars_edge_and_header_follow_the_window() {
    use elaris_core::settings::SidebarSide;

    let mut state = AppState::new(Some("one.example"));
    state.set_sidebar_side(SidebarSide::Right);
    let mut window = runtime(state, 1000.0);
    settle(&mut window);

    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    for (width, height) in RESIZE_STEPS {
        resize(&mut window, &[(width, height)]);
        let sidebar = rect(&window, "sidebar");
        assert!(near(sidebar[0] + sidebar[2], width));
        let handle = rect(&window, "sidebar-resize");
        assert!(near(handle[0] + theme::RESIZE_HANDLE / 2.0, sidebar[0]));
        assert!(near(handle[3], height));
        // The default toolbar's buttons keep the Linux row over the sidebar. On macOS it spans the
        // window, whose own controls stay at the left.
        let header = rect(&window, "header");
        let left = if cfg!(elaris_ui = "linux") {
            width - window.state.sidebar.width
        } else {
            0.0
        };
        assert!(
            near(header[0], left) && near(header[0] + header[2], width),
            "header {header:?}, sidebar {sidebar:?}"
        );
    }
}

#[test]
fn resizing_the_window_still_lays_out_split_panes() {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    state.browser.place_split(first, 0);
    state.browser.place_split(second, 1);
    let mut window = runtime(state, 1000.0);
    settle(&mut window);
    assert!(window.state.browser.displayed_split().is_some());

    for size in RESIZE_STEPS {
        assert!(resize(&mut window, &[size]) > 0, "at {size:?}");
        let split = window.state.browser.displayed_split().unwrap();
        let page = window.state.split_rect;
        let divider = rect(&window, "split-divider");
        let [left, _, width, _] = split.pane_rect(page, 0);
        assert!(divider[0] <= left + width + 0.5, "at {size:?}");
        assert!(divider[0] + divider[2] >= left + width - 0.5, "at {size:?}");
    }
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
    // It is the horizontal layout's toolbar, without tabs and with the sidebar's toggle.
    let address = rect(&runtime, "toolbar-address-bar");
    let header = rect(&runtime, "header");
    assert_eq!(header[3], theme::HORIZONTAL_STRIP_HEIGHT);
    assert_eq!(address[3], theme::HORIZONTAL_FIELD_HEIGHT);
    assert!(address[1] >= 0.0 && address[1] + address[3] <= header[3]);
    let page = rect(&runtime, "page-layout");
    assert_eq!(page[1], header[3]);
    assert_eq!(page[..2], crate::ui::viewport::page_origin(&runtime.state));
    assert!(runtime.presented("horizontal-tab-strip").is_none());
    for key in ["toggle-sidebar", "back", "site-controls", "copy-link"] {
        assert!(runtime.presented(key).is_some(), "{key}");
    }
    for key in ["horizontal-extensions", "toolbar-profile", "toolbar-menu"] {
        assert!(rect(&runtime, key)[0] >= address[0] + address[2], "{key}");
    }

    // Showing the sidebar again returns the address bar to it.
    runtime.update(|state, _| state.sidebar.collapsed = false);
    runtime.frame(4.0);
    runtime.frame(5.0);
    assert!(runtime.presented("toolbar-address-bar").is_none());
}

#[test]
fn reload_draws_an_empty_bar_before_advancing_from_a_completed_page() {
    use crate::engine::{Engine, TabUpdate, Update};

    let mut state = AppState::new(Some("one.example"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::Toolbar);
    let id = state.browser.active_tab().unwrap().id();
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let mut window = runtime(state, 960.0);
    let key = format!("address-fill-{id:?}");
    let send = |update| fake.updates.send(Update::Tab(id, update)).unwrap();
    send(TabUpdate::Loading(true));
    window.frame(0.016);
    send(TabUpdate::Loading(false));
    settle(&mut window);
    let full = window.presented(&key).unwrap().0[2];
    assert!(full > 0.0);

    window.update(|state, _| state.browser.reload(id));
    send(TabUpdate::Loading(true));
    send(TabUpdate::Title("One".into()));
    window.frame(0.016);
    assert_eq!(window.presented(&key).unwrap().0[2], 0.0);
    let mut previous = 0.0;
    for _ in 0..5 {
        window.frame(0.1);
        let width = window.presented(&key).unwrap().0[2];
        assert!(width > previous && width < full);
        previous = width;
    }
    send(TabUpdate::Loading(false));
    for _ in 0..15 {
        window.frame(0.1);
        let width = window.presented(&key).unwrap().0[2];
        assert!(width >= previous);
        previous = width;
    }
    assert_eq!(previous, full);
}

#[test]
fn completed_load_retires_the_glow_before_the_next_navigation() {
    use crate::engine::{Engine, TabUpdate, Update};

    let mut state = AppState::new(Some("one.example"));
    state.set_address_bar(elaris_core::settings::AddressBarPosition::Toolbar);
    let id = state.browser.active_tab().unwrap().id();
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let mut window = runtime(state, 960.0);
    let send = |loading| {
        fake.updates
            .send(Update::Tab(id, TabUpdate::Loading(loading)))
            .unwrap()
    };
    let key = format!("address-fill-{id:?}");
    send(true);
    settle(&mut window);
    send(false);
    settle(&mut window);
    let full = window.presented(&key).unwrap().0[2];
    settle(&mut window);
    assert_eq!(
        window
            .state
            .browser
            .active_tab()
            .unwrap()
            .load_progress
            .value,
        0.0
    );
    send(true);
    window.frame(0.016);
    assert_eq!(window.presented(&key).unwrap().0[2], 0.0);
    let mut previous = 0.0;
    for _ in 0..5 {
        window.frame(0.1);
        let width = window.presented(&key).unwrap().0[2];
        assert!(width > previous && width < full);
        previous = width;
    }
    send(false);
    settle(&mut window);
    settle(&mut window);
    assert_eq!(
        window
            .state
            .browser
            .active_tab()
            .unwrap()
            .load_progress
            .value,
        0.0
    );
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
