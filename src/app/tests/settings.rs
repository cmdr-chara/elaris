// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::omnibox;
use elaris_core::address::SearchEngine;
use elaris_core::settings::{ContentBlockList, DownloadDirectory};
use elaris_ui::Mods;
use std::collections::BTreeSet;

#[test]
fn the_settings_shortcut_reuses_its_existing_native_tab() {
    let mut state = AppState::new(Some("example.com"));
    let website = state.browser.active_tab().unwrap().id();
    let mut tx = Tx::default();
    let event = KeyEvent {
        key: Key::Command(','),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert!(crate::shortcuts::on_key(&mut state, &event, &mut tx));
    let settings = state.browser.active_tab().unwrap().id();
    assert!(state.browser.active_tab().unwrap().is_internal());
    assert_eq!(state.browser.tabs().len(), 2);

    state.activate(website);
    assert!(crate::shortcuts::on_key(&mut state, &event, &mut tx));
    assert_eq!(state.browser.tabs().len(), 2);
    assert_eq!(state.browser.active_tab().unwrap().id(), settings);
}
#[test]
fn settings_navigation_shows_one_category_in_narrow_and_wide_windows() {
    // The narrow window folds the navigation under the title; the wide one keeps it beside.
    for size in [(700.0, 640.0), (1280.0, 800.0)] {
        let state = AppState::new(Some("elaris://settings"));
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            size,
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.frame(0.0);

        let find = |runtime: &elaris_ui::Runtime<AppState>, key: &str| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        };
        assert!(find(&runtime, "settings-general").is_some());
        assert!(find(&runtime, "settings-privacy").is_none());

        let [x, y, width, height] = find(&runtime, "settings-privacy-nav")
            .expect("privacy navigation")
            .rect;
        runtime.pointer_down(x + width / 2.0, y + height / 2.0);
        runtime.pointer_up(x + width / 2.0, y + height / 2.0);
        runtime.frame(0.0);

        assert_eq!(runtime.state.settings_category(), "settings-privacy");
        assert!(find(&runtime, "settings-general").is_none(), "{size:?}");
        let heading = find(&runtime, "settings-privacy").expect("privacy category");
        let scroll = find(&runtime, "settings-scroll").expect("scroll region");
        assert!(
            (0.0..=32.0).contains(&(heading.rect[1] - scroll.rect[1])),
            "heading {:?}, scroll region {:?}",
            heading.rect,
            scroll.rect,
        );
    }
}

#[test]
fn settings_navigation_hover_stays_in_place_while_selection_is_instant() {
    let state = AppState::new(Some("elaris://settings"));
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let rect = |runtime: &elaris_ui::Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.rect)
    };
    let centre = |[x, y, width, height]: [f32; 4]| (x + width / 2.0, y + height / 2.0);
    let first = rect(&runtime, "settings-general-nav").unwrap();
    let privacy = rect(&runtime, "settings-privacy-nav").unwrap();
    let setup = rect(&runtime, "settings-advanced-nav").unwrap();
    let setup_icon = rect(&runtime, "settings-advanced-nav-icon").unwrap();
    let setup_title = rect(&runtime, "settings-advanced-nav-title").unwrap();
    assert!(rect(&runtime, "page-nav-hover").is_none());
    assert_eq!(rect(&runtime, "page-nav-selection").unwrap()[1], first[1]);

    // Hover paints on the row itself instead of using a moving overlay.
    let (x, y) = centre(privacy);
    runtime.pointer_move(x, y);
    runtime.frame(0.0);
    assert!(rect(&runtime, "page-nav-hover").is_none());
    let (x, y) = centre(setup);
    runtime.pointer_move(x, y);
    runtime.frame(0.016);
    assert!(rect(&runtime, "page-nav-hover").is_none());

    // Choosing an item moves the selected-category indicator immediately.
    runtime.pointer_down(x, y);
    runtime.frame(0.016);
    assert!(runtime.state.settings_nav_ripple.is_some());
    let ripple_started = runtime.state.settings_nav_ripple.as_ref().unwrap().started;
    let initial_scale = runtime.state.settings_nav_ripple.as_ref().unwrap().scale;
    runtime.update(|state, tx| {
        state.advance_settings_nav_ripple(
            ripple_started + crate::ui::theme::SETTINGS_NAV_RIPPLE_FADE_START_SECONDS + 0.1,
            tx,
        );
    });
    let ripple = runtime.state.settings_nav_ripple.as_ref().unwrap();
    assert!(ripple.scale > initial_scale, "ripple radius expands");
    assert!(ripple.opacity < 1.0, "ripple fades as it expands");
    assert_eq!(
        rect(&runtime, "settings-advanced-nav-icon").unwrap(),
        setup_icon
    );
    assert_eq!(
        rect(&runtime, "settings-advanced-nav-title").unwrap(),
        setup_title
    );
    runtime.pointer_up(x, y);
    runtime.frame(0.016);
    assert_eq!(rect(&runtime, "page-nav-selection").unwrap()[1], setup[1]);
    assert_eq!(
        rect(&runtime, "settings-advanced-nav-icon").unwrap(),
        setup_icon
    );
    assert_eq!(
        rect(&runtime, "settings-advanced-nav-title").unwrap(),
        setup_title
    );
    let ripple = runtime.state.settings_nav_ripple.as_ref().unwrap();
    let ripple_key = format!("settings-nav-ripple-{}", ripple.id);
    let ripple_rect = rect(&runtime, &ripple_key).unwrap();
    let far_x = ripple.x.max(setup[2] - ripple.x);
    let far_y = ripple.y.max(setup[3] - ripple.y);
    assert!(ripple.radius >= far_x.hypot(far_y));
    assert!(
        (ripple_rect[0] + ripple_rect[2] / 2.0 - (setup[0] + ripple.x)).abs() < 0.1,
        "rect {ripple_rect:?}, setup {setup:?}, point ({}, {})",
        ripple.x,
        ripple.y
    );
    assert!((ripple_rect[1] + ripple_rect[3] / 2.0 - (setup[1] + ripple.y)).abs() < 0.1);

    // Hover continues to use the row surface after selection changes.
    let (x, y) = centre(privacy);
    runtime.pointer_move(x, y);
    runtime.frame(0.016);
    assert!(rect(&runtime, "page-nav-hover").is_none());

    // Leaving the list does not leave a separate hover overlay behind.
    runtime.pointer_move(1.0, 790.0);
    for _ in 0..60 {
        runtime.frame(0.016);
    }
    assert!(rect(&runtime, "page-nav-hover").is_none());
}

#[test]
fn settings_updates_drive_search_download_and_startup_preferences() {
    let mut state = AppState::new(Some("example.com"));
    state.set_search_engine(SearchEngine::Brave);
    state.set_startup(StartupMode::BlankWindow);
    let download_path = PathBuf::from(if cfg!(windows) {
        r"C:\elaris-test-downloads"
    } else {
        "/tmp/elaris-test-downloads"
    });
    state.set_download_directory(DownloadDirectory::Custom(download_path.clone()));

    assert_eq!(state.settings.search_engine, SearchEngine::Brave);
    assert_eq!(state.settings.startup, StartupMode::BlankWindow);
    assert_eq!(state.download_directory(), download_path);

    state.open_omnibox(omnibox::Mode::Current);
    state
        .omnibox
        .input
        .replace_text("browser settings".to_owned());
    state.submit_omnibox();
    assert_eq!(
        active_url(&state),
        "https://search.brave.com/search?q=browser%20settings"
    );
}

#[test]
fn content_blocking_settings_keep_the_enabled_lists() {
    let mut state = AppState::new(Some("example.com"));
    assert!(state.settings.content_blocking.enabled);

    state.set_content_blocking(false);
    state.set_content_blocking(true);
    state.set_content_blocking_list(ContentBlockList::CookieNotices, true);
    state.set_content_blocking_list(ContentBlockList::EasyPrivacy, false);

    assert!(state.settings.content_blocking.enabled);
    assert_eq!(
        state.settings.content_blocking.lists,
        BTreeSet::from([ContentBlockList::EasyList, ContentBlockList::CookieNotices])
    );
}

#[test]
fn internal_pages_open_a_context_menu_with_page_actions() {
    let state = AppState::new(Some("elaris://settings"));
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let labels = |runtime: &elaris_ui::Runtime<AppState>| {
        runtime
            .elements()
            .into_iter()
            .filter(|element| {
                element.role == "menuitem"
                    && !element.exiting
                    && element
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("page-context-menu"))
            })
            .filter_map(|element| element.label)
            .collect::<Vec<_>>()
    };
    // A fixed screen point can land on an editable field as internal pages change size.
    let context_point = |runtime: &elaris_ui::Runtime<AppState>| {
        let [x, y, _, _] = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("viewport"))
            .expect("internal page viewport")
            .rect;
        (x + 12.0, y + 2.0)
    };

    let (x, y) = context_point(&runtime);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    assert!(runtime.state.page_menu.open());
    assert_eq!(
        labels(&runtime),
        [
            "Edit config.toml",
            "Reload config.toml",
            "Copy Page Address",
            "History",
            "Bookmarks",
            "Task Manager",
        ]
    );

    runtime.update(crate::app::open_history);
    for _ in 0..30 {
        runtime.frame(0.016);
    }
    assert!(!runtime.state.page_menu.open());
    let (x, y) = context_point(&runtime);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    let history = labels(&runtime);
    assert_eq!(history[0], "Refresh");
    assert!(history.contains(&"Settings".to_owned()));
    assert!(!history.contains(&"History".to_owned()));
    assert!(history.contains(&"Task Manager".to_owned()));

    runtime.update(crate::app::open_bookmarks);
    for _ in 0..30 {
        runtime.frame(0.016);
    }
    let (x, y) = context_point(&runtime);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    let bookmarks = labels(&runtime);
    assert_eq!(
        &bookmarks[..2],
        ["Edit bookmarks.toml", "Reload bookmarks.toml"]
    );
}

/// The menu highlight lives inside the panel's rows, not in a window overlay placed from last
/// frame's layout, which a native page such as Settings left hidden while a row was hovered.
#[test]
fn menu_highlight_stays_inside_the_panel_over_settings() {
    let state = AppState::new(Some("elaris://settings"));
    let tab = state.browser.active_tab().unwrap().id();
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.poll = Some(crate::app::poll);
    runtime.frame(0.0);
    runtime
        .state
        .open_context_menu(Some(tab), elaris_ui::PointerPress { x: 120.0, y: 160.0 });
    let settle = |runtime: &mut elaris_ui::Runtime<AppState>| {
        for _ in 0..35 {
            runtime.frame(1.0 / 60.0);
        }
    };
    settle(&mut runtime);
    let element = |runtime: &elaris_ui::Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let row = element(&runtime, "sidebar-context-menu-item1").rect;
    runtime.pointer_move(row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
    // Long enough for any poll that reads focus to have taken the highlight away.
    for _ in 0..4 {
        settle(&mut runtime);
    }
    assert!(
        runtime
            .elements()
            .iter()
            .all(|element| element.key.as_deref() != Some("sidebar-context-menu-highlight")),
        "menu hover should paint on its row without a moving overlay"
    );
    assert_eq!(
        runtime.state.context_menu_highlight.as_deref(),
        Some("sidebar-context-menu-item1")
    );
}

#[test]
fn private_site_controls_use_the_view_without_changing_saved_site_settings() {
    use crate::engine::{
        Command, Engine, PrivateForceDarkChange, PrivatePermissionChange, TabUpdate,
    };
    use crate::site_controls::SiteControlPresentation;
    use elaris_core::permissions::{AutoplayPolicy, PermissionKind, PermissionState};
    use elaris_core::settings::SiteForceDark;

    let mut state = AppState::new(Some("https://example.com"));
    state.browser.private = true;
    let origin = "https://example.com";
    let tab = state.browser.active_tab().unwrap().id();
    state
        .browser
        .tab_mut(tab)
        .unwrap()
        .update(TabUpdate::NavigationCommitted(origin.into()));
    let kind = PermissionKind::Microphone;
    state
        .permission_store
        .set(origin, kind, PermissionState::Block);
    state
        .permission_store
        .set_autoplay(origin, Some(AutoplayPolicy::Block));
    state
        .settings
        .site_force_dark
        .insert("example.com".into(), SiteForceDark::ForceOn);
    let saved = state.permission_store.clone();
    let saved_force_dark = state.settings.site_force_dark.clone();
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    fake.commands.try_iter().for_each(drop);

    state.refresh_private_site_permissions();
    let before = SiteControlPresentation::from_state(&state);
    assert!(before.private);
    assert!(!before.permissions_ready);
    assert_eq!(before.autoplay, None);
    assert_eq!(before.force_dark, SiteForceDark::FollowGlobal);

    state.set_site_permission(kind, PermissionState::Allow);
    state.set_site_permission(PermissionKind::Camera, PermissionState::Allow);
    state.set_site_force_dark(SiteForceDark::ForceOff);
    state.set_site_autoplay(Some(AutoplayPolicy::Allow));
    state.reset_site_permissions();
    assert_eq!(state.permission_store, saved);
    assert_eq!(state.settings.site_force_dark, saved_force_dark);
    assert_eq!(
        fake.commands.try_iter().collect::<Vec<_>>(),
        [
            Command::PrivateSitePermissions(tab, origin.into(), PrivatePermissionChange::Read),
            Command::PrivateSiteForceDark(tab, origin.into(), PrivateForceDarkChange::Read),
            Command::PrivateSitePermissions(
                tab,
                origin.into(),
                PrivatePermissionChange::Set(kind, PermissionState::Allow),
            ),
            Command::PrivateSitePermissions(
                tab,
                origin.into(),
                PrivatePermissionChange::Set(PermissionKind::Camera, PermissionState::Allow),
            ),
            Command::PrivateSiteForceDark(
                tab,
                origin.into(),
                PrivateForceDarkChange::Set(SiteForceDark::ForceOff),
            ),
            Command::PrivateSitePermissions(tab, origin.into(), PrivatePermissionChange::Reset),
            Command::PrivateSiteForceDark(
                tab,
                origin.into(),
                PrivateForceDarkChange::Set(SiteForceDark::FollowGlobal),
            ),
        ]
    );

    let mut permissions = [PermissionState::Ask; PermissionKind::ALL.len()];
    permissions[kind.index()] = PermissionState::Allow;
    let view = state.browser.tab_mut(tab).unwrap();
    assert!(!view.update(TabUpdate::PrivateSitePermissions(
        "https://another.example".into(),
        permissions,
    )));
    assert!(view.update(TabUpdate::PrivateSitePermissions(
        origin.into(),
        permissions
    )));
    assert!(!view.update(TabUpdate::PrivateSiteForceDark(
        "https://another.example".into(),
        SiteForceDark::ForceOff,
    )));
    assert!(view.update(TabUpdate::PrivateSiteForceDark(
        origin.into(),
        SiteForceDark::ForceOff,
    )));
    let after = SiteControlPresentation::from_state(&state);
    assert!(after.permissions_ready);
    assert_eq!(after.permissions[kind.index()].1, PermissionState::Allow);
    assert_eq!(after.force_dark, SiteForceDark::ForceOff);

    state.browser.private = false;
    let regular = SiteControlPresentation::from_state(&state);
    assert_eq!(regular.permissions[kind.index()].1, PermissionState::Block);
    assert_eq!(regular.autoplay, Some(AutoplayPolicy::Block));
    assert_eq!(regular.force_dark, SiteForceDark::ForceOn);
}

#[test]
fn site_force_dark_persists_by_host_and_keeps_other_overrides() {
    use crate::engine::{Command, Engine, TabUpdate};
    use elaris_core::settings::SiteForceDark;

    let mut state = AppState::new(Some("https://example.com/path"));
    let origin = "https://example.com";
    let tab = state.browser.active_tab().unwrap().id();
    state
        .browser
        .tab_mut(tab)
        .unwrap()
        .update(TabUpdate::NavigationCommitted(origin.into()));
    state
        .settings
        .site_force_dark
        .insert("other.test".into(), SiteForceDark::ForceOff);
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    fake.commands.try_iter().for_each(drop);

    state.set_site_force_dark(SiteForceDark::ForceOn);
    assert_eq!(
        state.settings.site_force_dark["example.com"],
        SiteForceDark::ForceOn
    );
    assert_eq!(
        fake.commands.try_iter().collect::<Vec<_>>(),
        [Command::SetForceDark(
            false,
            vec![("example.com".into(), true), ("other.test".into(), false)],
        )]
    );

    state.set_site_force_dark(SiteForceDark::FollowGlobal);
    assert!(!state.settings.site_force_dark.contains_key("example.com"));
    assert_eq!(
        state.settings.site_force_dark["other.test"],
        SiteForceDark::ForceOff
    );
}

#[test]
fn the_interface_font_is_applied_once_per_change() {
    let mut runtime = elaris_ui::Runtime::new(
        AppState::new(Some("example.com")),
        crate::ui::view,
        (960.0, 640.0),
        elaris_ui::Env::new(false, 1.0),
    );
    assert!(runtime.update_if(|state, tx| state.sync_font(tx)));
    assert!(!runtime.update_if(|state, tx| state.sync_font(tx)));
    runtime.update(|state, _| state.settings.font = "IBM Plex Sans".to_owned());
    assert!(runtime.update_if(|state, tx| state.sync_font(tx)));
}

#[test]
fn the_font_picker_lists_the_current_font_then_matching_families() {
    let mut state = AppState::new(Some("example.com"));
    state.settings.font = "Geist".to_owned();
    state.installed_fonts = ["Adwaita Sans", "Geist", "IBM Plex Sans", "Inter"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        state.font_choices(),
        ["Geist", "Inter", "Adwaita Sans", "IBM Plex Sans"]
    );
    state.font_search = elaris_ui::TextEdit::new("plex");
    assert_eq!(state.font_choices(), ["Geist", "IBM Plex Sans"]);
}

#[test]
fn the_font_picker_can_browse_past_eighty_families() {
    let mut state = AppState::new(Some("example.com"));
    state.installed_fonts = (0..100).map(|index| format!("Family {index:03}")).collect();

    let choices = state.font_choices();
    assert_eq!(choices.len(), 101);
    assert_eq!(choices.last().map(String::as_str), Some("Family 099"));
}

#[test]
fn a_settings_preview_folds_shut_and_open_under_its_heading() {
    let mut state = AppState::new(Some("elaris://settings"));
    state.show_settings_category("settings-layout");
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 2400.0),
        elaris_ui::Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.frame(1.0);
    let drawn = |runtime: &elaris_ui::Runtime<AppState>, key: &str| {
        runtime.presented(key).map(|(rect, _)| rect)
    };
    let toggle = |runtime: &mut elaris_ui::Runtime<AppState>| {
        let [x, y, w, h] = drawn(runtime, "settings-preview-toggle-Sidebar").expect("toggle");
        runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    };
    let [_, top, _, open_height] =
        drawn(&runtime, "settings-preview-Sidebar").expect("preview starts open");

    toggle(&mut runtime);
    runtime.frame(1.0);
    runtime.frame(1.0);
    assert!(runtime.state.sidebar_preview_shut);
    assert!(drawn(&runtime, "settings-preview-Sidebar").is_none());
    assert_eq!(
        drawn(&runtime, "settings-rows-Sidebar").expect("rows")[1],
        top
    );

    // Opening, the preview grows from under the heading and the rows ride its bottom edge.
    toggle(&mut runtime);
    let mut grew = false;
    for _ in 0..20 {
        runtime.frame(1.0 / 60.0);
        let preview = drawn(&runtime, "settings-preview-Sidebar").expect("preview");
        let rows = drawn(&runtime, "settings-rows-Sidebar").expect("rows");
        assert_eq!(preview[1], top);
        assert!((rows[1] - (preview[1] + preview[3])).abs() < 0.01);
        grew |= preview[3] > 0.5 && preview[3] < open_height - 0.5;
    }
    assert!(grew, "the preview snapped open instead of growing");
    assert!(!runtime.state.sidebar_preview_shut);
    runtime.frame(1.0);
    runtime.frame(1.0);
    let preview = drawn(&runtime, "settings-preview-Sidebar").expect("preview");
    assert!((preview[3] - open_height).abs() < 0.01);
}

#[cfg(elaris_ui = "linux")]
#[test]
fn linux_toolbar_keeps_the_full_top_edge_hover_range() {
    // A collapsed sidebar watches its own edge from the same window-wide pointer handler.
    for collapsed in [false, true] {
        let mut state = AppState::new(Some("elaris://settings"));
        state.titlebar = crate::app::LinuxTitlebar::hover_for_tests();
        state.sidebar.collapsed = collapsed;
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            elaris_ui::Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        assert!(!runtime.state.titlebar.is_visible());

        // This was outside the older six-point reveal strip.
        runtime.pointer_move(800.0, 8.0);
        runtime.frame(0.0);
        assert!(runtime.state.titlebar.is_visible());

        runtime.pointer_move(800.0, 300.0);
        runtime.frame(0.0);
        assert!(!runtime.state.titlebar.is_visible());

        runtime.pointer_move(800.0, 8.0);
        runtime.frame(0.0);
        assert!(runtime.state.titlebar.is_visible());
        runtime.pointer_leave();
        runtime.frame(0.0);
        assert!(!runtime.state.titlebar.is_visible());
    }
}

#[test]
fn escape_closes_the_active_settings_dropdown_once() {
    let mut state = AppState::new(None);
    state.open_dropdown = Some(AppState::FONT_PICKER);
    assert!(crate::ui::components::menu::escape(&mut state));
    assert_eq!(state.open_dropdown, None);
    assert!(!crate::ui::components::menu::escape(&mut state));
}
