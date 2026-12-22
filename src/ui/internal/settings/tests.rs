// SPDX-License-Identifier: GPL-3.0-only

use elaris_core::permissions::{PermissionKind, PermissionState};
use elaris_core::settings::{AddressBarPosition, LayoutPresetId, NewTabPosition, SidebarSide};
use elaris_ui::{Env, Runtime};

use super::search::search;
use super::{CATEGORIES, KEYBOARD_CATEGORY};
use crate::app::AppState;

fn runtime(state: AppState) -> Runtime<AppState> {
    runtime_sized(state, (1280.0, 860.0))
}

fn runtime_sized(state: AppState, size: (f32, f32)) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, crate::ui::view, size, Env::new(false, 1.0));
    for _ in 0..30 {
        runtime.frame(0.016);
    }
    runtime
}

fn settings_state(category: &'static str) -> AppState {
    let mut state = AppState::new(Some("elaris://settings"));
    state.show_settings_category(category);
    state
}

#[test]
fn spacing_between_layout_previews_stays_even_when_selection_changes() {
    for width in [640.0, 1001.0, 1280.0] {
        let mut ui = runtime_sized(settings_state("settings-layout"), (width, 1200.0));
        let keys = NewTabPosition::ALL.map(|p| format!("new-tab-button-{}", p.config_key()));
        for key in &keys {
            click(&mut ui, key);
            let tiles = keys.each_ref().map(|key| rect(&ui, key).unwrap());
            for pair in tiles.windows(2) {
                let [x, y, w, h] = pair[0];
                let [nx, ny, nw, nh] = pair[1];
                assert!(
                    w > 0.0 && (w - nw).abs() <= 1.0 && y == ny && h == nh,
                    "{pair:?}"
                );
                assert!(
                    (nx - x - w - crate::ui::theme::CUSTOMIZE_TILE_GAP).abs() <= 1.0,
                    "{pair:?}"
                );
            }
        }
    }
}

#[test]
fn settings_switch_fallback_tracks_live_state_and_keeps_the_native_frame() {
    let mut ui = runtime(settings_state("settings-general"));
    let key = "page-switch-0-confirm-quit";
    let frame = rect(&ui, key).unwrap();
    assert_eq!([frame[2], frame[3]], [44.0, 20.0]);
    let before = ui.state.settings.confirm_quit;
    click(&mut ui, key);
    assert_eq!(ui.state.settings.confirm_quit, !before);
    assert_eq!(rect(&ui, key), Some(frame));
    click(&mut ui, key);
    assert_eq!(ui.state.settings.confirm_quit, before);
}

#[test]
fn spacing_aligns_switches_and_dialog_actions() {
    use crate::ui::theme::ACTION_HEIGHT;
    use elaris_ui::tok::space;

    for width in [640.0, 1280.0] {
        let mut ui = runtime_sized(settings_state("settings-general"), (width, 1200.0));
        let mut trailing = None;
        for key in [
            "setting-confirm-quit",
            "setting-feedback-button",
            "setting-hide-idle-downloads",
        ] {
            let [x, y, w, h] = rect(&ui, key).unwrap();
            let [sx, sy, sw, sh] = ui
                .elements()
                .into_iter()
                .find(|e| {
                    e.key.as_deref() == Some("control")
                        && !e.exiting
                        && (y..y + h).contains(&e.rect[1])
                })
                .unwrap_or_else(|| panic!("no switch in {key}"))
                .rect;
            assert!((sx + sw - x - w).abs() <= 1.0, "{key}");
            assert!((sy + sh / 2.0 - y - h / 2.0).abs() <= 1.0, "{key}");
            assert!((sx - *trailing.get_or_insert(sx)).abs() <= 1.0, "{key}");
        }
        ui.update(|state, _| state.edit_profile(None));
        for _ in 0..30 {
            ui.frame(0.016);
        }
        let [x, y, w, h] = rect(&ui, "profile-cancel").unwrap();
        let [sx, sy, sw, sh] = rect(&ui, "profile-save").unwrap();
        let [left, _, width, _] = rect(&ui, "profile-editor").unwrap();
        assert!(x >= left && sx + sw <= left + width + 1.0);
        assert_eq!((y, h, sh), (sy, ACTION_HEIGHT, ACTION_HEIGHT));
        assert!((sx - x - w - space::S2).abs() <= 1.0);
    }
}

fn keys(runtime: &Runtime<AppState>) -> Vec<String> {
    runtime
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.key)
        .collect()
}

fn rect(runtime: &Runtime<AppState>, key: &str) -> Option<[f32; 4]> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .map(|element| element.rect)
}

fn click(runtime: &mut Runtime<AppState>, key: &str) {
    let [x, y, width, height] = rect(runtime, key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    for _ in 0..10 {
        runtime.frame(0.016);
    }
}

/// The page and the registry that search reads must agree: every entry the page should show is
/// there, and every row the page builds from an entry is registered. Each variant flips settings
/// that show or hide rows.
#[test]
fn every_visible_entry_has_its_row_and_every_row_its_entry() {
    let state = settings_state("settings-general");
    let defaults = state.settings.clone();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 860.0),
        Env::new(false, 1.0),
    );
    for category in CATEGORIES {
        let mut check = |name: &str, vary: fn(&mut AppState)| {
            runtime.update(|state, tx| {
                state.settings.clone_from(&defaults);
                vary(state);
                state.select_settings_category(category.nav.key, tx);
            });
            runtime.frame(0.016);
            assert_eq!(runtime.state.settings_category(), category.nav.key);
            let shown = keys(&runtime);
            for entry in category.entries {
                let present = shown.contains(&entry.key());
                assert_eq!(
                    present,
                    (entry.visible)(&runtime.state),
                    "{name}: {} in {}",
                    entry.id,
                    category.nav.title,
                );
            }
            for key in shown.iter().filter(|key| key.starts_with("setting-")) {
                if matches!(key.as_str(), "setting-copy" | "setting-highlight") {
                    continue;
                }
                assert!(
                    category.entries.iter().any(|entry| entry.key() == *key),
                    "{name}: {key} on {} has no entry",
                    category.nav.title,
                );
            }
        };
        check("default", |_| {});
        match category.nav.key {
            "settings-appearance" => check("grain on, glass off", |state| {
                state.settings.grain_enabled = true;
                state.settings.glass_enabled = false;
            }),
            "settings-performance" => check("memory saver off", |state| {
                state.settings.memory_saver = elaris_memory_saver::MemorySaver::Off;
            }),
            _ => {}
        }
    }
}

#[test]
fn entry_ids_are_unique_across_pages() {
    let mut seen = std::collections::BTreeSet::new();
    for category in CATEGORIES {
        for entry in category.entries {
            assert!(seen.insert(entry.id), "duplicate entry id {}", entry.id);
        }
    }
}

#[test]
fn search_finds_titles_keywords_and_shortcuts_and_skips_hidden_rows() {
    let state = AppState::new(None);
    let first = |query: &str| search(query, &state, CATEGORIES).into_iter().next();

    let cookies = first("cookies").expect("cookies");
    assert_eq!(cookies.category, "settings-privacy");
    let zoom = first("zoom").expect("zoom");
    assert_eq!(zoom.target, "setting-page-zoom");
    let shortcut = first("reopen closed tab").expect("a shortcut");
    assert_eq!(shortcut.category, KEYBOARD_CATEGORY);
    assert!(shortcut.target.starts_with("shortcut-"));
    assert!(first("zzzz-no-such-setting").is_none());

    // Grain's strength has no row while grain is off, so it can't be a result.
    let hits = search("grain intensity", &state, CATEGORIES);
    assert!(
        hits.iter()
            .all(|hit| hit.target != "setting-grain-intensity")
    );
    let mut grainy = AppState::new(None);
    grainy.settings.grain_enabled = true;
    let hits = search("grain intensity", &grainy, CATEGORIES);
    assert_eq!(hits[0].target, "setting-grain-intensity");
}

#[test]
fn choosing_a_result_opens_its_page_highlights_the_row_and_the_highlight_ends() {
    let mut runtime = runtime(settings_state("settings-general"));
    runtime.update(|state: &mut AppState, _| {
        state.settings_search.text = "autoplay".to_owned();
    });
    for _ in 0..5 {
        runtime.frame(0.016);
    }
    assert!(rect(&runtime, "settings-search-results").is_some());
    click(&mut runtime, "result-setting-autoplay");

    assert_eq!(runtime.state.settings_category(), "settings-sites");
    assert!(runtime.state.settings_search.text.is_empty());
    assert!(rect(&runtime, "setting-autoplay").is_some());
    assert!(keys(&runtime).contains(&"setting-highlight".to_owned()));

    // The app's poll ends the highlight once its time is up; this runtime has no poll.
    runtime.update(|state: &mut AppState, tx| {
        assert!(
            !state.settle_settings_highlight(0.0, tx),
            "not before its time"
        );
        assert!(state.settle_settings_highlight(tx.clock() + 60.0, tx));
    });
    for _ in 0..30 {
        runtime.frame(0.016);
    }
    assert!(runtime.state.settings_highlight.is_none());
    assert!(!keys(&runtime).contains(&"setting-highlight".to_owned()));
}

#[test]
fn clearing_an_empty_result_returns_to_the_page_and_refocuses_search() {
    for width in [640.0, 1280.0] {
        let mut state = settings_state("settings-privacy");
        state.settings_search.text = "qqqqzz".into();
        state.shortcut_filter.text = "tab".into();
        let mut ui = runtime_sized(state, (width, 860.0));
        assert!(rect(&ui, "settings-search-empty").is_some());
        click(&mut ui, "settings-empty-clear");
        assert!(ui.state.settings_search.text.is_empty());
        assert_eq!(ui.state.shortcut_filter.text, "tab");
        assert!(rect(&ui, "settings-privacy").is_some());
        assert!(ui.elements().iter().any(|element| {
            element.key.as_deref() == Some(super::shell::SEARCH_FIELD) && element.focused
        }));
    }
}

#[test]
fn clearing_a_category_filter_leaves_the_other_filters_alone() {
    let mut state = settings_state(KEYBOARD_CATEGORY);
    state.site_filter.text = "example.com".into();
    state.shortcut_filter.text = "zzzz-no-match".into();
    let mut ui = runtime(state);
    click(&mut ui, "shortcut-filter-clear");
    assert!(ui.state.shortcut_filter.text.is_empty());
    assert_eq!(ui.state.site_filter.text, "example.com");
    click(&mut ui, "settings-sites-nav");
    click(&mut ui, "site-filter-clear");
    assert!(ui.state.site_filter.text.is_empty());
    assert!(ui.state.settings_search.text.is_empty());
}

#[test]
fn custom_engine_fields_reflow_without_losing_the_address_column() {
    for (width, stacked) in [(640.0, true), (1280.0, false)] {
        let ui = runtime_sized(settings_state("settings-search"), (width, 1800.0));
        let [x, y, w, _] = rect(&ui, "search-engine-name").unwrap();
        let [kx, ky, kw, _] = rect(&ui, "search-engine-keyword").unwrap();
        let [ax, ay, aw, _] = rect(&ui, "search-engine-url").unwrap();
        assert!(ay > ky && (ax - x).abs() < 1.0);
        if stacked {
            assert!(ky > y && (kx - x).abs() < 1.0 && (kw - aw).abs() < 1.0);
        } else {
            assert!((ky - y).abs() < 1.0 && kx > x + w && (kw - w).abs() < 1.0);
            assert!((kx + kw - ax - aw).abs() < 1.0);
        }
    }
}

#[test]
fn the_layout_selector_applies_a_preset_and_marks_a_custom_arrangement() {
    // Tall enough that the address bar row is on screen.
    let mut runtime = runtime_sized(settings_state("settings-layout"), (1280.0, 2400.0));
    assert_eq!(
        runtime.state.layout_preset(),
        Some(LayoutPresetId::Vertical)
    );
    click(&mut runtime, "browser-layout-compact-toolbar");
    assert_eq!(
        runtime.state.layout_preset(),
        Some(LayoutPresetId::CompactToolbar)
    );
    assert!(runtime.state.compact_toolbar());

    // A hand-made combination matches no preset, so none is marked.
    click(&mut runtime, "address-bar-toolbar");
    assert_eq!(runtime.state.layout_preset(), None);
    assert!(rect(&runtime, "setting-browser-layout").is_some());
}

#[test]
fn appearance_keeps_the_page_style_and_leaves_the_layout_to_tabs_and_sidebar() {
    let runtime = runtime(settings_state("settings-appearance"));
    let shown = keys(&runtime);
    assert!(shown.contains(&"setting-page-style".to_owned()));
    assert!(!shown.contains(&"setting-browser-layout".to_owned()));
    let hit = search("compact", &runtime.state, CATEGORIES)
        .into_iter()
        .next()
        .expect("the layout presets");
    assert_eq!(
        (hit.category, hit.target.as_str()),
        ("settings-layout", "setting-browser-layout")
    );
}

/// Presses a picture's drawing rather than its label: the whole picture picks the option.
fn press_sketch(runtime: &mut Runtime<AppState>, option: &str) {
    let [ox, oy, ow, oh] = rect(runtime, option).unwrap_or_else(|| panic!("no {option}"));
    let [x, y, width, height] = runtime
        .elements()
        .into_iter()
        .filter(|element| element.key.as_deref() == Some("sketch") && !element.exiting)
        .map(|element| element.rect)
        .find(|[x, y, _, _]| *x >= ox && *x < ox + ow && *y >= oy && *y < oy + oh)
        .unwrap_or_else(|| panic!("no drawing in {option}"));
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    for _ in 0..10 {
        runtime.frame(0.016);
    }
}

#[test]
fn pressing_a_tabs_and_sidebar_drawing_picks_its_option() {
    let mut state = settings_state("settings-layout");
    state.settings.new_tab_position = NewTabPosition::Top;
    state.settings.split_all_titles = true;
    // Tall enough that every row is on screen.
    let mut runtime = runtime_sized(state, (1280.0, 2400.0));

    press_sketch(&mut runtime, "new-tab-button-bottom");
    assert_eq!(
        runtime.state.settings.new_tab_position,
        NewTabPosition::Bottom
    );
    press_sketch(&mut runtime, "sidebar-position-right");
    assert_eq!(runtime.state.settings.sidebar_side, SidebarSide::Right);
    press_sketch(&mut runtime, "split-all-titles-focused-title-only");
    assert!(!runtime.state.settings.split_all_titles);
}

#[test]
fn arrow_keys_pick_the_next_picture() {
    let mut runtime = runtime_sized(settings_state("settings-layout"), (1280.0, 2400.0));
    click(&mut runtime, "new-tab-button-top");
    let focused = runtime
        .elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key);
    assert_eq!(focused.as_deref(), Some("new-tab-button-top"));
    runtime.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Right,
        mods: elaris_ui::Mods::default(),
    });
    runtime.frame(0.016);
    assert_eq!(
        runtime.state.settings.new_tab_position,
        NewTabPosition::Bottom
    );
}

#[test]
fn split_limit_switch_and_address_choices_stay_separate() {
    let mut runtime = runtime_sized(settings_state("settings-layout"), (1280.0, 2400.0));

    // The limit is a 2, 3, 4 switch, not a picture.
    let [rx, ry, rw, rh] = rect(&runtime, "setting-split-view-limit").expect("limit row");
    let [x, y, width, height] = runtime
        .elements()
        .into_iter()
        .filter(|element| element.key.as_deref() == Some("segment1") && !element.exiting)
        .map(|element| element.rect)
        .find(|[x, y, _, _]| *x >= rx && *x < rx + rw && *y >= ry && *y < ry + rh)
        .expect("the 3 segment");
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.016);
    assert_eq!(runtime.state.settings.split_view_limit, 3);

    // Where the address bar sits and what a hidden sidebar leaves are two choices.
    let kept = runtime.state.settings.collapsed_toolbar;
    click(&mut runtime, "address-bar-toolbar");
    assert_eq!(
        runtime.state.settings.address_bar,
        AddressBarPosition::Toolbar
    );
    assert_eq!(runtime.state.settings.collapsed_toolbar, kept);
    click(&mut runtime, "address-bar-sidebar");
    click(&mut runtime, "hidden-sidebar-fill-window");
    assert!(!runtime.state.settings.collapsed_toolbar);
    assert_eq!(
        runtime.state.settings.address_bar,
        AddressBarPosition::Sidebar
    );
}

#[test]
fn resetting_a_site_clears_its_permissions_zoom_and_dark_mode_only() {
    let mut state = AppState::new(None);
    state.permission_store.set(
        "https://example.com",
        PermissionKind::Camera,
        PermissionState::Allow,
    );
    state.permission_store.set(
        "https://other.test",
        PermissionKind::Camera,
        PermissionState::Block,
    );
    state
        .settings
        .site_zoom
        .insert("https://example.com".into(), 125);
    state.settings.site_force_dark.insert(
        "example.com".into(),
        elaris_core::settings::SiteForceDark::ForceOn,
    );

    state.reset_site_exceptions("example.com");

    let remaining: Vec<_> = state
        .site_exceptions()
        .into_iter()
        .map(|site| site.host)
        .collect();
    assert_eq!(remaining, ["other.test"]);
}

#[test]
fn resetting_settings_closes_the_confirmation() {
    let mut state = AppState::new(None);
    state.settings_reset_confirm = true;
    state.reset_settings();
    assert!(!state.settings_reset_confirm);
}

#[test]
#[ignore = "manual settings search timing"]
fn settings_search_timing() {
    let state = settings_state("settings-general");
    let queries = [
        "z",
        "zoom",
        "clear data",
        "shortcut",
        "reopen closed tab",
        "zzzz",
    ];
    let start = std::time::Instant::now();
    for query in queries.into_iter().cycle().take(6000) {
        std::hint::black_box(search(query, &state, CATEGORIES));
    }
    eprintln!("Mean settings query time {:?}", start.elapsed() / 6000);
}

#[test]
fn category_navigation_leaves_search_and_preserves_filters() {
    let mut state = settings_state("settings-general");
    state.settings_search.text = "zoom".into();
    state.shortcut_filter.text = "tab".into();
    let mut runtime = runtime(state);
    assert!(rect(&runtime, "page-nav-selection").is_none());
    click(&mut runtime, "settings-appearance-nav");
    assert!(runtime.state.settings_search.text.is_empty());
    assert_eq!(runtime.state.shortcut_filter.text, "tab");
    assert!(rect(&runtime, "setting-page-style").is_some());
}

#[test]
fn clearing_search_returns_to_the_original_page() {
    let mut state = settings_state("settings-layout");
    state.settings_search.text = "zzz".into();
    let mut runtime = runtime(state);
    click(&mut runtime, "settings-clear-search");
    assert!(rect(&runtime, "settings-layout").is_some());
    assert!(rect(&runtime, "settings-clear-search").is_none());
}

#[test]
fn rapid_category_changes_settle_on_the_last_choice() {
    for reduced in [true, false] {
        let mut state = settings_state("settings-general");
        state.settings.reduce_motion = reduced;
        let mut runtime = runtime(state);
        for key in [
            "settings-privacy-nav",
            "settings-about-nav",
            "settings-search-nav",
        ] {
            let [x, y, w, h] = rect(&runtime, key).unwrap();
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            runtime.pointer_move(x, y);
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
            runtime.frame(1.0 / 120.0);
        }
        if !reduced {
            for _ in 0..60 {
                runtime.frame(1.0 / 120.0);
            }
        }
        assert_eq!(runtime.state.settings_category(), "settings-search");
        let highlight = rect(&runtime, "page-nav-selection").unwrap();
        let selected = rect(&runtime, "settings-search-nav").unwrap();
        assert!((highlight[1] - selected[1]).abs() < 1.0);
    }
}

#[test]
fn every_category_has_a_route_section_and_back() {
    let sections = elaris_session::internal::InternalPage::Settings.sections();
    let categories: Vec<_> = super::settings_categories().collect();
    assert_eq!(categories.len(), sections.len());
    for key in categories {
        let route = super::route_for(key);
        assert_eq!(route.section(), key.strip_prefix("settings-"), "{key}");
        assert_eq!(super::category_for(route.section()), key);
    }
    assert_eq!(super::category_for(None), "settings-general");
}

#[test]
fn close_previous_window_is_only_offered_for_new_windows() {
    use elaris_core::settings::ProfileSwitchMode;
    let mut ui = runtime(settings_state("settings-general"));
    let key = "setting-close-previous-window".to_owned();
    assert!(!keys(&ui).contains(&key));
    ui.update(|state, _| state.set_profile_switch_mode(ProfileSwitchMode::NewWindow));
    ui.frame(0.1);
    assert!(keys(&ui).contains(&key));
    assert!(!ui.state.settings.close_previous_window);
}

#[test]
fn profile_controls_and_their_search_hit_are_always_present() {
    let runtime = runtime(settings_state("settings-general"));
    assert!(keys(&runtime).contains(&"setting-profiles".to_owned()));
    let state = settings_state("settings-general");
    assert!(
        search("profiles", &state, CATEGORIES)
            .iter()
            .any(|hit| hit.title == "Profiles")
    );
}

/// The profiles a registry holds, as a window reads them: the default and one more.
fn two_profiles() -> (tempfile::TempDir, Vec<elaris_core::profiles::ProfileInfo>) {
    let dir = tempfile::tempdir().unwrap();
    let registry = elaris_core::profiles::ProfileRegistry::open(
        elaris_core::paths::Paths::for_profile_root(dir.path()),
    )
    .unwrap();
    registry.create("Work").unwrap();
    let listed = registry.list().unwrap();
    (dir, listed)
}

#[test]
fn opening_the_editor_reveals_only_the_selected_profiles_choices() {
    let (_dir, listed) = two_profiles();
    let other = listed[1].id.raw();
    let mut state = settings_state("settings-general");
    state.profile_directory = listed;
    state.edit_profile(Some(state.profile_directory[1].clone()));
    let open = keys(&runtime(state));
    assert!(open.contains(&format!("profile-{other}")));
    assert!(open.contains(&format!("profile-{other}-colour-green")));
    assert!(open.contains(&format!("profile-{other}-icon-star")));
    assert!(!open.contains(&"profile-1-icon-star".to_owned()));
    assert!(
        !open.contains(&"profile-delete-confirm".to_owned()),
        "nothing is asked until Delete is pressed"
    );
}

#[test]
fn profile_switching_is_in_the_sidebar_context_menu() {
    let (_dir, listed) = two_profiles();
    let mut state = settings_state("settings-general");
    state.profile_directory = listed;
    state.open_context_menu(None, elaris_ui::PointerPress { x: 32.0, y: 120.0 });
    state.open_menu_submenu = Some(("sidebar-context-menu".into(), 1));
    let ui = runtime(state);
    assert!(!keys(&ui).contains(&"profile-switcher".to_owned()));
    for title in ["Switch Profile", "Default", "Work", "New Profile…"] {
        assert!(
            ui.elements()
                .iter()
                .any(|e| e.label.as_deref() == Some(title)),
            "{title}"
        );
    }
}

#[test]
#[ignore = "binds the process-wide profile host, run alone"]
fn profile_editor_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let host =
        crate::profiles::host(elaris_core::paths::Paths::for_profile_root(dir.path())).unwrap();
    for dark in [false, true] {
        let mut state = settings_state("settings-general");
        state.sync_profile_directory();
        let mut ui = Runtime::new(state, crate::ui::view, (1280.0, 860.0), Env::new(dark, 1.0));
        for _ in 0..30 {
            ui.frame(0.016);
        }
        if dark {
            ui.update(|state, _| {
                state.open_context_menu(None, elaris_ui::PointerPress { x: 32.0, y: 120.0 });
                state.open_menu_submenu = Some(("sidebar-context-menu".into(), 1));
            });
            for _ in 0..30 {
                ui.frame(0.016);
            }
            click(&mut ui, "sidebar-context-menu-submenu1-item2");
        } else {
            click(&mut ui, "profile-create");
        }
        click(&mut ui, "profile-save");
        assert!(
            ui.state.profile_error.is_some(),
            "dark={dark}, anchor={:?}",
            ui.state.profile_editor
        );
        click(&mut ui, "profile-name");
        ui.paste("Work");
        click(&mut ui, "profile-badge-picker");
        click(&mut ui, "profile-1-colour-green");
        click(&mut ui, "profile-1-icon-star");
        click(&mut ui, "profile-save");
        let work = host.list().unwrap().pop().unwrap();
        assert_eq!(work.name, "Work");
        assert_eq!(work.icon.as_deref(), Some("star"));
        assert_eq!(work.color.as_deref(), Some("green"));
        let id = work.id.raw();
        let actions = format!("profile-actions-{id}");
        click(&mut ui, &actions);
        click(&mut ui, &format!("{actions}-menu-item0"));
        assert_eq!(ui.state.profile_name.text, "Work");
        ui.key(elaris_ui::KeyEvent {
            key: elaris_ui::Key::Command('a'),
            mods: elaris_ui::Mods {
                cmd: true,
                ctrl: !cfg!(target_os = "macos"),
                ..Default::default()
            },
        });
        ui.frame(0.016);
        ui.paste("Studio");
        ui.frame(0.016);
        assert_eq!(ui.state.profile_name.text, "Studio");
        click(&mut ui, &format!("profile-{id}-icon-camera"));
        click(&mut ui, "profile-save");
        let edited = host.list().unwrap().pop().unwrap();
        assert_eq!(edited.name, "Studio");
        assert_eq!(edited.icon.as_deref(), Some("camera"));
        click(&mut ui, &actions);
        click(&mut ui, &format!("{actions}-menu-item2"));
        assert_eq!(host.list().unwrap().len(), 2);
        click(&mut ui, "profile-delete");
        assert_eq!(host.list().unwrap().len(), 1);
    }
}
