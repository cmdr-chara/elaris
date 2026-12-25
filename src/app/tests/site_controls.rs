// SPDX-License-Identifier: GPL-3.0-only

//! The site controls panel both platforms host, driven through Rune.

use super::*;
use crate::engine::TabUpdate;
use crate::site_controls::{SiteControlPresentation, SiteControlsPage};
use crate::ui::site_permissions::{Panel, content};
use elaris_core::permissions::{AutoplayPolicy, PermissionKind, PermissionState};
use elaris_core::settings::SiteForceDark;
use elaris_ui::{Cx, El, Env, Runtime};

const ORIGIN: &str = "https://example.com";

/// The panel alone, on the page the state is on, applying edits to the state as the Rune popover does.
fn panel(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let site = SiteControlPresentation::from_state(state);
    let theme = crate::ui::theme::for_settings(&state.settings, false);
    let page = content(
        cx,
        &Panel {
            site: &site,
            page: state.site_controls_page.clone(),
            done: None,
            theme: &theme,
            reduced: true,
        },
        |state: &mut AppState, event, tx| {
            let site = SiteControlPresentation::from_state(state);
            state.apply_site_control(event, &site, tx);
        },
    );
    // Sized by its content, as the popover's root is.
    elaris_ui::row().w_full().h_full().items_start().child(
        elaris_ui::col()
            .key("measured")
            .w(crate::ui::site_control_style::WIDTH - 2.0 * crate::ui::site_control_style::PADDING)
            .child(page),
    )
}

fn open() -> Runtime<AppState> {
    runtime(AppState::new(Some(ORIGIN)))
}

#[test]
fn footer_spacing_keeps_site_identity_aligned_with_permissions() {
    use crate::ui::site_control_style as design;

    let ui = open();
    let rect = |key| ui.presented(key).unwrap().0;
    let [x, y, w, h] = rect("site-security-chip");
    let [mx, my, mw, mh] = rect("site-controls-overflow");
    let [left, _, width, _] = rect("site-permission-camera");
    assert_eq!(x, left);
    assert_eq!(mx + mw, left + width);
    assert_eq!(mx - x - w, design::ACTION_GAP);
    assert_eq!(y + h / 2.0, my + mh / 2.0);
    let elements = ui.elements();
    for label in ["example.com", "Connection is secure"] {
        let line = elements
            .iter()
            .find(|e| e.text.as_deref() == Some(label))
            .unwrap();
        assert!(!line.text_cut);
        assert_eq!(
            line.rect[0],
            left + design::ROW_ICON_WELL + design::ICON_GAP
        );
    }
}

fn commit_navigation(state: &mut AppState) {
    if let Some(tab) = state.browser.active_tab().map(|tab| tab.id()) {
        state
            .browser
            .tab_mut(tab)
            .unwrap()
            .update(TabUpdate::NavigationCommitted(ORIGIN.into()));
    }
}

fn runtime(mut state: AppState) -> Runtime<AppState> {
    commit_navigation(&mut state);
    let mut runtime = Runtime::new(state, panel, (300.0, 600.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime
}

fn press(runtime: &mut Runtime<AppState>, key: &str) {
    let [x, y, width, height] = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
        .rect;
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    runtime.frame(1.0);
}

#[test]
fn pressing_a_permission_cycles_default_allow_block() {
    let mut runtime = open();
    let camera = |runtime: &Runtime<AppState>| {
        runtime
            .state
            .permission_store
            .state(ORIGIN, PermissionKind::Camera)
    };
    for expected in [
        PermissionState::Allow,
        PermissionState::Block,
        PermissionState::Ask,
    ] {
        press(&mut runtime, "site-permission-camera");
        assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Main);
        assert_eq!(camera(&runtime), expected);
    }
}

#[test]
fn pressing_autoplay_cycles_default_then_each_policy() {
    let mut runtime = open();
    for expected in [Some(AutoplayPolicy::ALL[0]), Some(AutoplayPolicy::ALL[1])] {
        press(&mut runtime, "site-autoplay");
        assert_eq!(runtime.state.permission_store.autoplay(ORIGIN), expected);
    }
}

#[test]
fn site_force_dark_cycles_global_on_off() {
    let mut runtime = open();
    press(&mut runtime, "site-force-dark");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Main);
    assert_eq!(
        runtime.state.settings.site_force_dark["example.com"],
        SiteForceDark::ForceOn
    );
    press(&mut runtime, "site-force-dark");
    assert_eq!(
        runtime.state.settings.site_force_dark["example.com"],
        SiteForceDark::ForceOff
    );

    press(&mut runtime, "site-controls-overflow");
    press(&mut runtime, "site-more-action-1");
    assert!(
        !runtime
            .state
            .settings
            .site_force_dark
            .contains_key("example.com")
    );
}

#[test]
fn the_security_and_more_pages_lead_back_and_close() {
    let mut runtime = open();
    press(&mut runtime, "site-security-chip");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Security);
    press(&mut runtime, "site-controls-back");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Main);

    press(&mut runtime, "site-controls-overflow");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::More);
    runtime.update(|state, _| state.site_permissions_open = true);
    press(&mut runtime, "site-controls-close");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Main);
    assert!(!runtime.state.site_permissions_open);
}

#[test]
fn shields_opens_for_the_committed_site_and_ignores_edits_after_a_tab_switch() {
    use crate::shields::Action;
    use crate::site_controls::SiteControlEvent;

    let mut runtime = open();
    press(&mut runtime, "site-shields");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Shields);
    assert!(runtime.presented("site-shields-status").is_some());
    press(&mut runtime, "site-controls-back");
    assert_eq!(runtime.state.site_controls_page, SiteControlsPage::Main);
    let site = SiteControlPresentation::from_state(&runtime.state);
    runtime.update(|state, tx| {
        let other = state.browser.open_tab(ORIGIN).unwrap();
        state.browser.activate_tab(other);
        commit_navigation(state);
        state.site_permissions_open = true;
        state.apply_site_control(SiteControlEvent::Shields(Action::Settings), &site, tx);
        assert!(state.site_permissions_open);
        assert_eq!(state.browser.active_tab().unwrap().id(), other);
    });
}

#[test]
fn shields_switch_changes_protection_without_opening_details() {
    let mut ui = open();
    press(&mut ui, "site-shields-site");
    assert_eq!(ui.state.site_controls_page, SiteControlsPage::Main);
    assert_eq!(ui.state.shields_policy().exceptions, ["example.com"]);
    press(&mut ui, "site-shields-site");
    assert!(ui.state.shields_policy().exceptions.is_empty());
    ui.update(|state, tx| state.apply_shields(crate::shields::Action::TogglePause, tx));
    ui.frame(1.0);
    press(&mut ui, "site-shields-session");
    assert!(!ui.state.site_shields().unwrap().paused);
    assert!(ui.state.shields_policy().exceptions.is_empty());
}

#[test]
fn shields_temporary_pause_is_not_a_saved_exception() {
    use crate::shields::Action;
    let mut ui = open();
    ui.update(|state, tx| {
        state.apply_shields(Action::TogglePause, tx);
        assert!(state.site_shields().unwrap().paused);
        assert!(state.settings.content_blocking.disabled_sites.is_empty());
        assert!(!state.shared.shields.paused(true, "example.com"));
        state.apply_shields(Action::TogglePause, tx);
        assert!(!state.site_shields().unwrap().paused);
        state.apply_shields(Action::ToggleSite, tx);
        assert!(state.site_shields().unwrap().excluded);
        assert_eq!(state.shields_policy().exceptions, ["example.com"]);
        state.remove_shields_exception("example.com");
        assert!(state.shields_policy().exceptions.is_empty());
    });
}

#[test]
fn shields_only_shows_available_counts_and_keeps_logs_out_of_private_windows() {
    use crate::shields::Site;
    use crate::ui::site_control_style as design;

    let mut site = SiteControlPresentation::from_state(&open().state);
    site.shields = Some(Site {
        enabled: true,
        aggressive: true,
        logging: true,
        log: vec!["metrics.example.org · 3".into()],
        ..Default::default()
    });
    let mut panel = Runtime::new(
        site,
        |site, cx| {
            let theme = crate::ui::theme::palette(false, false, 100);
            let panel = Panel {
                site,
                page: SiteControlsPage::Shields,
                done: None,
                theme: &theme,
                reduced: true,
            };
            elaris_ui::row().w_full().h_full().items_start().child(
                elaris_ui::col()
                    .key("body")
                    .w(design::WIDTH - 2.0 * design::PADDING)
                    .child(content(
                        cx,
                        &panel,
                        |_: &mut SiteControlPresentation, _, _| {},
                    )),
            )
        },
        (300.0, 600.0),
        Env::new(false, 1.0),
    );
    let check = |panel: &mut Runtime<SiteControlPresentation>, expected: &str| {
        panel.frame(0.0);
        panel.frame(1.0);
        let elements = panel.elements();
        assert!(
            elements
                .iter()
                .any(|e| e.text.as_deref() == Some(expected) && !e.text_cut)
        );
        assert_eq!(
            panel.presented("body").unwrap().0[3] + 2.0 * design::PADDING,
            crate::ui::site_permissions::size(&panel.state, SiteControlsPage::Shields).1
        );
    };
    check(&mut panel, "Count unavailable");
    assert!(panel.presented("site-shields-hosts").is_some());
    assert!(
        panel
            .elements()
            .iter()
            .any(|e| { e.key.as_deref() == Some("site-shields-pick") && !e.focusable })
    );
    panel.update(|site, _| {
        site.private = true;
        site.shields.as_mut().unwrap().blocked = Some(0);
    });
    check(&mut panel, "0 requests blocked");
    assert!(panel.presented("site-shields-pause").is_some());
    for key in [
        "site-shields-site",
        "site-shields-log",
        "site-shields-hosts",
    ] {
        assert!(panel.presented(key).is_none());
    }
    panel.update(|site, _| site.shields.as_mut().unwrap().paused = true);
    check(&mut panel, "Paused until restart");
    panel.update(|site, _| site.shields.as_mut().unwrap().enabled = false);
    check(&mut panel, "Off for all sites");
}

#[test]
fn panel_uses_icon_only_actions_with_accessible_names_and_keeps_the_origin_readable() {
    let origin = "https://www.example.com:8443";
    let mut runtime = open();
    runtime.update(move |state, _| {
        let tab = state.browser.active_tab().unwrap().id();
        state
            .browser
            .tab_mut(tab)
            .unwrap()
            .update(TabUpdate::NavigationCommitted(format!(
                "{origin}/page?not-in-origin"
            )));
    });
    runtime.frame(1.0);
    let elements = runtime.elements();
    for (index, action) in crate::site_controls::SiteControlAction::ALL
        .into_iter()
        .enumerate()
    {
        let key = format!("site-action-{index}");
        let button = elements
            .iter()
            .find(|element| element.key.as_deref() == Some(&key))
            .unwrap();
        assert_eq!(button.label.as_deref(), Some(action.label()));
        assert_eq!(button.help.as_deref(), Some(action.label()));
        assert!(button.focusable && button.role == "button");
        assert!(button.rect[2] >= 44.0 && button.rect[3] >= 32.0);
        let subtree = format!("{}/", button.path);
        assert!(
            !elements
                .iter()
                .any(|element| element.path.starts_with(&subtree) && element.text.is_some())
        );
    }
    for key in [
        "site-security-chip",
        "site-permission-camera",
        "site-controls-overflow",
    ] {
        assert!(
            elements.iter().any(|element| {
                element.key.as_deref() == Some(key) && element.focusable && element.role == "button"
            }),
            "{key} is not keyboard reachable"
        );
    }
    let connection = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("site-security-chip"))
        .unwrap();
    assert_eq!(connection.help.as_deref(), Some(origin));
    assert_eq!(
        connection.label.as_deref(),
        Some("https://www.example.com:8443, Connection is secure")
    );
    assert!(elements.iter().any(|element| {
        element.text.as_deref() == Some("www.example.com:8443") && !element.text_cut
    }));

    press(&mut runtime, "site-security-chip");
    assert!(
        runtime
            .elements()
            .iter()
            .any(|element| { element.text.as_deref() == Some(origin) && !element.text_cut })
    );
}

#[test]
fn the_icon_only_copy_action_can_be_activated_from_the_keyboard() {
    let mut runtime = open();
    let copy = crate::site_controls::SiteControlAction::CopyUrl;
    runtime.update(move |_, tx| tx.focus(format!("site-action-{}", copy as usize), true));
    runtime.frame(0.0);
    // Like an AppKit button, the focused tile activates with Space.
    runtime.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Text(" ".into()),
        mods: elaris_ui::Mods::default(),
    });
    runtime.frame(0.016);
    assert_eq!(
        runtime.state.site_action_done.map(|(action, _)| action),
        Some(copy)
    );
}

#[test]
fn every_page_is_as_tall_as_the_native_popover_is_told() {
    use crate::site_controls::SiteControlsPage::*;
    let mut private = AppState::new(Some(ORIGIN));
    private.browser.private = true;
    let blank = AppState::new(None);
    // A page with no site has only the main page to show.
    let sites = [
        ("a site", AppState::new(Some(ORIGIN)), true),
        ("a private site", private, true),
        ("no site", blank, false),
    ];
    for (name, state, pages) in sites {
        let mut runtime = runtime(state);
        let initial = SiteControlPresentation::from_state(&runtime.state);
        if initial.origin.is_none() {
            assert!(runtime.presented("site-control-actions").is_some());
            assert!(runtime.presented("site-controls-heading").is_none());
            assert!(runtime.presented("site-security-chip").is_none());
            assert!(runtime.presented("site-shields").is_none());
        }
        let all = [Main, Security, Shields, More];
        for page in all.iter().take(if pages { all.len() } else { 1 }) {
            let selected = page.clone();
            runtime.update(move |state, _| state.site_controls_page = selected);
            runtime.frame(0.0);
            runtime.frame(1.0);
            let site = SiteControlPresentation::from_state(&runtime.state);
            let shown = runtime
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some("measured"))
                .expect("the page")
                .rect[3];
            assert_eq!(
                shown,
                crate::ui::site_permissions::size(&site, page.clone()).1
                    - 2.0 * crate::ui::site_control_style::PADDING,
                "{name}, {page:?}"
            );
        }
    }
}

#[cfg(not(elaris_ui = "macos"))]
#[test]
fn site_controls_fit_below_the_button_in_each_address_bar() {
    use elaris_core::settings::{AddressBarPosition, LAYOUT_PRESETS, LayoutPresetId, SidebarSide};

    let check = |mut state: AppState, (width, height)| {
        commit_navigation(&mut state);
        let mut window = Runtime::new(
            state,
            crate::ui::view,
            (width, height),
            Env::new(false, 1.0),
        );
        window.set_system_reduced_motion(true);
        window.frame(0.0);
        window.frame(1.0);
        let ([x, y, w, h], _) = window.presented("omnibox-launcher").unwrap();
        window.pointer_move(x + w / 2.0, y + h / 2.0);
        window.frame(0.016);
        window.frame(0.016);
        press(&mut window, "site-controls");
        let rect = |key| {
            window
                .presented(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0
        };
        let [bx, by, bw, bh] = rect("site-controls");
        let [ax, ay, aw, ah] = rect("site-controls-arrow");
        let [x, y, w, h] = rect("site-controls-popover");
        assert!(
            x >= 0.0 && x + w <= width && y >= by + bh && y + h <= height,
            "panel {x} {y} {w} {h}, window {width} {height}"
        );
        assert!((ax + aw / 2.0 - bx - bw / 2.0).abs() < 1.0);
        assert!(ax >= x && ax + aw <= x + w && ay <= by + bh && ay + ah >= y);
        if height == crate::ui::WINDOW_MIN_SIZE.1 {
            window.wheel(x + w / 2.0, y + h / 2.0, -500.0);
            window.frame(1.0);
            let ([_, top, _, height], _) = window.presented("site-controls-footer").unwrap();
            assert!(top >= y && top + height <= y + h);
        }
    };

    for size in [(1080.0, 720.0), crate::ui::WINDOW_MIN_SIZE] {
        for side in [SidebarSide::Right, SidebarSide::Left] {
            for position in [AddressBarPosition::Sidebar, AddressBarPosition::Toolbar] {
                let mut state = AppState::new(Some(ORIGIN));
                state.set_layout_preset(LayoutPresetId::Vertical);
                state.set_sidebar_side(side);
                state.set_address_bar(position);
                check(state, size);
            }
        }
        for preset in LAYOUT_PRESETS {
            let mut state = AppState::new(Some(ORIGIN));
            state.set_layout_preset(preset.id);
            check(state, size);
        }
    }
}

#[cfg(not(elaris_ui = "macos"))]
#[test]
#[ignore = "renders the Linux popover to $ELARIS_SITE_CONTROL_SHOTS"]
fn site_control_screenshots() {
    use elaris_ui::render::{Gpu, Offscreen, Renderer, write_png};

    let dir = std::path::PathBuf::from(
        std::env::var_os("ELARIS_SITE_CONTROL_SHOTS").expect("set ELARIS_SITE_CONTROL_SHOTS"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let gpu = Gpu::headless();
    let size = (760.0, 560.0);
    let (width, height) = (size.0 as u32, size.1 as u32);
    for dark in [false, true] {
        for (case, url, page) in [
            (
                "site",
                "https://www.example.org:8443/work",
                SiteControlsPage::Main,
            ),
            (
                "security",
                "http://dev.example.org:8080/test",
                SiteControlsPage::Security,
            ),
            ("private", "https://example.com", SiteControlsPage::Main),
            ("internal", "elaris://newtab", SiteControlsPage::Main),
        ] {
            let mut state =
                AppState::new_in(&crate::profiles::ProfileShared::detached(), Some(url));
            state.settings.glass_enabled = false;
            state.browser.private = case == "private";
            let id = state.browser.active_tab().unwrap().id();
            let tab = state.browser.tab_mut(id).unwrap();
            tab.update(TabUpdate::NavigationCommitted(url.into()));
            if state.browser.private {
                state.browser.tab_mut(id).unwrap().private_site_permissions =
                    Some(PermissionKind::ALL.map(|_| PermissionState::Ask));
            } else if let Some(origin) = elaris_core::permissions::PermissionStore::origin(url) {
                state
                    .permission_store
                    .set(&origin, PermissionKind::Camera, PermissionState::Allow);
                state.permission_store.set(
                    &origin,
                    PermissionKind::Notifications,
                    PermissionState::Block,
                );
            }
            let mut window = Runtime::new(state, crate::ui::view, size, Env::new(dark, 1.0));
            window.set_system_reduced_motion(true);
            window.frame(0.0);
            window.frame(1.0);
            let ([x, y, w, h], _) = window.presented("omnibox-launcher").unwrap();
            window.pointer_move(x + w / 2.0, y + h / 2.0);
            window.frame(0.016);
            window.frame(0.016);
            press(&mut window, "site-controls");
            window.update(move |state, _| state.site_controls_page = page);
            window.frame(0.016);
            window.frame(1.0);
            assert!(
                window.presented("site-controls-popover").is_some(),
                "{case}"
            );

            let mut renderer = Renderer::new(&gpu.device, elaris_ui::render::OFFSCREEN_FORMAT);
            let target = Offscreen::new(&gpu.device, width, height);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut window);
            let output = dir.join(format!(
                "{case}-{}.png",
                if dark { "dark" } else { "light" }
            ));
            write_png(&output, width, height, &target.read(&gpu.device)).unwrap();
        }
    }
}

fn extension_site(count: u64) -> AppState {
    let mut state = AppState::new(Some(ORIGIN));
    let id = state.browser.active_tab().unwrap().id();
    let tab = state.browser.tab_mut(id).unwrap();
    tab.update(TabUpdate::Extension(None));
    for serial in 1..=count {
        tab.update(TabUpdate::Extension(Some(
            elaris::ladybird::ExtensionButton {
                serial,
                id: format!("example-{serial}"),
                name: format!("Example {serial}"),
                enabled: true,
                icon: None,
            },
        )));
    }
    state
}

#[test]
fn extensions_wrap_and_open_the_manager_only_in_the_owning_session() {
    let mut panel = runtime(extension_site(5));
    let rect = |key| panel.presented(key).unwrap().0;
    assert!(rect("site-extensions-add")[1] > rect("extension-5")[1]);
    let site = SiteControlPresentation::from_state(&panel.state);
    assert_eq!(
        rect("measured")[3],
        crate::ui::site_permissions::size(&site, SiteControlsPage::Main).1
            - 2.0 * crate::ui::site_control_style::PADDING
    );
    press(&mut panel, "site-extensions-add");
    assert_eq!(
        panel.state.browser.active_tab().unwrap().internal,
        Some(elaris_session::internal::InternalRoute::Page(
            elaris_session::internal::InternalPage::Extensions
        ))
    );

    let mut private = extension_site(1);
    private.browser.private = true;
    assert!(runtime(private).presented("site-extensions-add").is_none());
    assert!(open().presented("site-extensions-add").is_none());
}

#[test]
fn a_native_page_shows_the_extensions_of_a_website_tab() {
    let mut state = extension_site(2);
    let page = state.browser.open_tab("elaris://extensions").unwrap();
    state.browser.activate_tab(page);
    let site = SiteControlPresentation::from_state(&state);
    assert_eq!(site.extensions.as_ref().map(Vec::len), Some(2));
    assert_eq!(site.tab, Some(page));
}

#[test]
fn a_window_of_native_pages_lists_the_installed_extensions() {
    let mut state = AppState::new(Some("elaris://settings"));
    let (engine, _fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    state.extensions_page.list = Some(vec![installed("Alpha", true), installed("Beta", false)]);

    let site = SiteControlPresentation::from_state(&state);
    let buttons = site.extensions.expect("the extensions stay listed");
    assert_eq!(buttons.len(), 1);
    assert_eq!(buttons[0].name, "Alpha");
    assert!(!buttons[0].enabled);
}

fn installed(name: &str, enabled: bool) -> elaris::ladybird::InstalledExtension {
    elaris::ladybird::InstalledExtension {
        id: name.to_lowercase(),
        name: name.into(),
        version: "1".into(),
        enabled,
        loaded: enabled,
        update_pending: false,
        removal_pending: false,
        has_options: false,
        private_browsing_allowed: false,
        private_browsing_refused: false,
        load_error: None,
        can_review: false,
        permissions: None,
    }
}

#[test]
fn installed_extensions_without_a_web_tab_pin_by_id() {
    let mut state = AppState::new(Some("elaris://settings"));
    let (engine, _fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    state.extensions_page.list = Some(vec![installed("Alpha", true), installed("Bravo", true)]);
    let mut panel = runtime(state);
    let [x, y, w, h] = panel.presented("extension-installed-1").unwrap().0;
    panel.secondary_down(x + w / 2.0, y + h / 2.0);
    panel.secondary_up(x + w / 2.0, y + h / 2.0);
    panel.frame(1.0);
    assert!(panel.presented("extension-menu-1").is_none());
    press(&mut panel, "extension-menu-0");
    assert!(
        panel
            .state
            .settings
            .pinned_extensions
            .in_address_bar("bravo")
    );
    assert!(!panel.state.is_extension_pinned("alpha"));
}

#[test]
fn extension_menu_pins_and_unpins_the_selected_address_button() {
    let mut panel = runtime(extension_site(2));
    for pinned in [true, false] {
        let [x, y, w, h] = panel.presented("extension-2").unwrap().0;
        panel.secondary_down(x + w / 2.0, y + h / 2.0);
        panel.secondary_up(x + w / 2.0, y + h / 2.0);
        panel.frame(1.0);
        assert!(panel.presented("extension-menu-1").is_some());
        press(&mut panel, "extension-menu-0");
        assert_eq!(panel.state.site_controls_page, SiteControlsPage::Main);
        assert_eq!(
            panel
                .state
                .settings
                .pinned_extensions
                .in_address_bar("example-2"),
            pinned
        );
        assert!(!panel.state.is_extension_pinned("example-1"));
    }
}

#[test]
fn removing_an_extension_from_site_controls_clears_only_its_pin() {
    check_site_removal(false);
}

#[test]
fn closing_the_site_tab_before_the_removal_reply_still_clears_the_pin() {
    check_site_removal(true);
}

fn check_site_removal(close_tab: bool) {
    use crate::engine::{Command, Engine, Update, ViewCommand};
    use crate::site_controls::SiteControlEvent;
    use elaris::ladybird::{ExtensionCommand, ExtensionList, ExtensionManagement};

    let root = tempfile::tempdir().unwrap();
    let paths = storage::Paths::for_profile_root(root.path());
    let store = std::sync::Arc::new(Storage::open(paths.clone()).unwrap());
    let mut state = extension_site(1);
    state.storage = Some(store.clone());
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    commit_navigation(&mut state);
    state.set_tab_layout(elaris_core::settings::TabLayout::Horizontal);
    state.set_toolbar_pin("example-1", "Example 1", true);
    state.set_toolbar_pin("other", "Other", true);
    let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
    window.poll = Some(crate::app::poll);
    settle(&mut window);
    let pin = "toolbar-pinned-extension-example-1";
    assert!(window.find(pin).is_some());

    window.update(|state, tx| {
        let site = SiteControlPresentation::from_state(state);
        state.apply_site_control(SiteControlEvent::RemoveExtension(1), &site, tx);
    });
    assert!(window.state.is_extension_pinned("example-1"));
    let mut commands = fake.commands.try_iter();
    let tab = commands
        .find_map(|command| match command {
            Command::View(tab, ViewCommand::Extension(ExtensionCommand::Remove(1))) => Some(tab),
            _ => None,
        })
        .expect("remove the selected extension");
    fake.updates
        .send(Update::Tab(tab, TabUpdate::Extension(None)))
        .unwrap();
    for command in commands {
        if let Command::Extensions(id, generation, target, ExtensionManagement::List) = command {
            let list = ExtensionList {
                extensions: vec![installed("Other", false)],
                prompt: None,
            };
            fake.updates
                .send(Update::Extensions(id, generation, target, Ok(list)))
                .unwrap();
        }
    }
    // A second window can pin a new install after the engine took this snapshot.
    let mut second = AppState::new_in(&window.state.shared, Some(ORIGIN));
    second.set_toolbar_pin("new", "New", true);
    if close_tab {
        window
            .state
            .browser
            .open_tab("https://example.org")
            .unwrap();
        window.state.browser.close_tab(tab);
    }
    window.frame(0.016);
    assert!(window.find(pin).is_none());
    assert!(window.find("toolbar-pinned-extension-other").is_some());
    assert!(window.find("toolbar-pinned-extension-new").is_some());
    settle(&mut window);
    assert!(window.presented(pin).is_none());
    store.flush_on_close().unwrap();
    let saved = elaris_core::config::load_or_create(&paths.config_file).unwrap();
    assert!(!saved.settings.pinned_extensions.is_pinned("example-1"));
    assert!(saved.settings.pinned_extensions.is_pinned("other"));
    assert!(saved.settings.pinned_extensions.is_pinned("new"));
}

#[test]
fn address_pin_precedes_copy_link_and_follows_the_other_controls() {
    use elaris_core::settings::AddressBarPosition;
    for position in [
        AddressBarPosition::Sidebar,
        AddressBarPosition::Toolbar,
        AddressBarPosition::CompactToolbar,
    ] {
        let mut state = extension_site(1);
        commit_navigation(&mut state);
        state.set_address_bar(position);
        state.set_address_pin("example-1", "Example 1", true);
        let mut window = Runtime::new(
            state,
            crate::ui::view,
            (1080.0, 720.0),
            Env::new(false, 1.0),
        );
        window.set_system_reduced_motion(true);
        window.frame(0.0);
        window.frame(1.0);
        let pin = "toolbar-pinned-extension-example-1";
        assert_eq!(
            window.presented(pin).is_some(),
            window.presented("copy-link").is_some(),
            "{position:?}"
        );
        let [x, y, w, h] = window.presented("omnibox-launcher").unwrap().0;
        window.pointer_move(x + w / 2.0, y + h / 2.0);
        window.frame(0.016);
        window.frame(1.0);
        let [x, _, width, _] = window.presented(pin).unwrap().0;
        assert!(
            x + width <= window.presented("copy-link").unwrap().0[0],
            "{position:?}"
        );
        press(&mut window, pin);
        assert!(!window.state.omnibox.open);
        window.pointer_move(700.0, 500.0);
        window.frame(0.016);
        window.frame(1.0);
        assert_eq!(
            window.presented(pin).is_some(),
            position == AddressBarPosition::Toolbar,
            "{position:?}"
        );
    }
}

#[test]
fn internal_page_keeps_the_dimmed_pin_after_the_website_closes() {
    let mut state = extension_site(1);
    let website = state.browser.active_tab().unwrap().id();
    let icon = elaris_ui::Pixels::from_rgba(1, 1, vec![196, 30, 42, 255]);
    let buttons = state
        .browser
        .tab_mut(website)
        .unwrap()
        .extensions
        .as_mut()
        .unwrap();
    std::sync::Arc::get_mut(&mut buttons[0]).unwrap().icon = Some(icon.clone());
    state.set_address_pin("example-1", "Example 1", true);
    let settings = state.browser.open_tab("elaris://settings").unwrap();
    state.browser.activate_tab(settings);
    state.browser.close_tab(website);
    assert_eq!(
        state
            .pinned_extension_icon("example-1")
            .unwrap()
            .signature(),
        icon.signature()
    );
    assert!(state.pinned_extension_target(0).is_none());
    state.settings.glass_enabled = false;
    let mut window = Runtime::new(
        state,
        crate::ui::view,
        (1080.0, 720.0),
        Env::new(false, 1.0),
    );
    window.set_system_reduced_motion(true);
    window.frame(0.0);
    window.frame(1.0);
    let [x, y, w, h] = window.presented("omnibox-launcher").unwrap().0;
    window.pointer_move(x + w / 2.0, y + h / 2.0);
    for _ in 0..24 {
        window.frame(0.016);
    }
    let key = "toolbar-pinned-extension-example-1";
    let pin = window
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap();
    assert!(!pin.focusable);
    assert!((0.5..0.9).contains(&pin.opacity), "{pin:?}");
    press(&mut window, key);
    assert_eq!(window.state.browser.active_tab().unwrap().id(), settings);
    assert!(!window.state.omnibox.open);
}

#[test]
fn extension_menu_keeps_the_selected_load_when_buttons_change() {
    let mut panel = runtime(extension_site(2));
    panel.state.site_permissions_open = true;
    let [x, y, w, h] = panel.presented("extension-2").unwrap().0;
    panel.secondary_down(x + w / 2.0, y + h / 2.0);
    panel.secondary_up(x + w / 2.0, y + h / 2.0);
    panel.frame(1.0);
    assert_eq!(
        panel.state.site_controls_page,
        SiteControlsPage::Extension(2)
    );
    let id = panel.state.browser.active_tab().unwrap().id();
    panel
        .state
        .browser
        .tab_mut(id)
        .unwrap()
        .update(TabUpdate::Extension(None));
    press(&mut panel, "extension-menu-0");
    assert!(panel.state.site_permissions_open);
    assert_eq!(panel.state.site_controls_page, SiteControlsPage::Main);
}

#[test]
fn moving_a_tab_between_spaces_keeps_its_extension_actions() {
    let mut state = extension_site(1);
    let tab = state.browser.active_tab().unwrap().id();
    let work = state.browser.create_space("Work", None, None).unwrap();
    assert!(state.browser.move_tab_to_space(tab, work));
    state.browser.focus_space(work);
    state.browser.activate_tab(tab);
    let panel = runtime(state);
    assert!(panel.presented("extension-1").is_some());
}
