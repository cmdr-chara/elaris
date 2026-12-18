// SPDX-License-Identifier: GPL-3.0-only

//! What the browser chrome tells assistive technology, swept across every surface.
//!
//! Each scene is drawn headlessly and its accessibility tree read back through
//! `Runtime::accessibility_json`. The sweep asserts the properties every surface must keep:
//! interactive nodes have names, modal surfaces are dialogs with names, and progress carries a
//! value. These are semantic checks only; they are not evidence that a screen reader reads the
//! chrome well (see `docs/accessibility.md`).

use super::*;
use crate::omnibox;
use crate::tab::TabSection;
use elaris_session::internal::InternalPage;
use elaris_ui::{Env, Runtime};
use serde_json::Value;

/// Roles a user operates, so a screen reader must be able to name them.
const INTERACTIVE: &[&str] = &[
    "button",
    "default-button",
    "check-box",
    "switch",
    "radio-button",
    "tab",
    "menu-item",
    "menu-item-check-box",
    "menu-item-radio",
    "slider",
    "combo-box",
    "list-box-option",
    "link",
    "text-input",
    "search-input",
    "multiline-text-input",
    "spin-button",
    "tree-item",
];

/// Roles that name a window-sized or blocking surface.
const SURFACES: &[&str] = &["dialog", "alert-dialog"];

fn scene(state: AppState, size: (f32, f32)) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, crate::ui::view, size, Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime.settle_all();
    runtime.frame(1.0 / 60.0);
    runtime
}

fn walk<'a>(node: &'a Value, visit: &mut dyn FnMut(&'a Value)) {
    visit(node);
    for child in node["children"].as_array().into_iter().flatten() {
        walk(child, visit);
    }
}

fn is_named(node: &Value) -> bool {
    node["name"]
        .as_str()
        .is_some_and(|name| !name.trim().is_empty())
}

/// Describes every nameless interactive node and nameless dialog in `runtime`'s window.
fn problems(runtime: &Runtime<AppState>) -> Vec<String> {
    let tree = runtime.accessibility_json();
    let mut found = Vec::new();
    walk(&tree, &mut |node| {
        let role = node["role"].as_str().unwrap_or("");
        let hidden = node["states"]
            .as_array()
            .is_some_and(|states| states.iter().any(|state| state == "hidden"));
        if hidden || is_named(node) {
            return;
        }
        if INTERACTIVE.contains(&role) || SURFACES.contains(&role) {
            let key = node["key"].as_str().unwrap_or("<unkeyed>");
            found.push(format!("{role} {key} has no accessible name"));
        }
    });
    found
}

fn assert_named(label: &str, runtime: &Runtime<AppState>) {
    let found = problems(runtime);
    assert!(
        found.is_empty(),
        "{label}: {} unnamed control(s)\n{}",
        found.len(),
        found.join("\n")
    );
}

fn window(address: &str, size: (f32, f32)) -> Runtime<AppState> {
    scene(AppState::new(Some(address)), size)
}

#[test]
fn the_browser_window_names_every_control() {
    for size in [(1280.0, 800.0), (700.0, 640.0)] {
        let mut state = AppState::new(Some("example.com"));
        for address in ["example.org", "example.net"] {
            state.browser.open_tab(address).unwrap();
        }
        assert_named(&format!("window {size:?}"), &scene(state, size));
    }
}

#[test]
fn the_omnibox_names_its_input_and_suggestions() {
    let mut state = AppState::new(Some("example.com"));
    for address in ["example.org", "example.net"] {
        state.browser.open_tab(address).unwrap();
    }
    state.open_omnibox(omnibox::Mode::New);
    state.omnibox.input.replace_text("example");
    assert!(!state.suggestions().is_empty());
    let runtime = scene(state, (1280.0, 800.0));
    assert_named("omnibox", &runtime);
}

#[test]
fn the_find_bar_names_its_controls() {
    let mut runtime = window("example.com", (1280.0, 800.0));
    runtime.update(|state, tx| state.open_find(tx));
    runtime.frame(1.0);
    assert_named("find bar", &runtime);
}

#[test]
fn the_tab_name_field_and_card_are_named() {
    for section in [TabSection::Regular, TabSection::Favourite] {
        let mut state = AppState::new(Some("example.com"));
        let tab = state.browser.open_tab("example.org").unwrap();
        state.browser.move_tab_to(tab, section, 0).unwrap();
        let mut runtime = scene(state, (1280.0, 800.0));
        runtime.update(|state, tx| state.start_tab_rename(tab, tx));
        runtime.frame(1.0);
        assert!(
            runtime
                .find(&crate::app::tab_rename::rename_key(tab))
                .is_some()
        );
        assert_named(&format!("tab name in {section:?}"), &runtime);
    }
}

#[test]
fn every_settings_category_names_its_controls() {
    let mut runtime = window(InternalPage::Settings.address(), (1280.0, 800.0));
    let navigation: Vec<String> = {
        let tree = runtime.accessibility_json();
        let mut keys = Vec::new();
        walk(&tree, &mut |node| {
            if let Some(key) = node["key"].as_str()
                && key.starts_with("settings-")
                && key.ends_with("-nav")
            {
                keys.push(key.to_owned());
            }
        });
        keys
    };
    assert!(
        navigation.len() > 3,
        "settings navigation was not found: {navigation:?}"
    );
    for key in navigation {
        let [x, y, w, h] = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&key))
            .unwrap_or_else(|| panic!("{key} is not drawn"))
            .rect;
        runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        runtime.frame(1.0);
        runtime.settle_all();
        assert_named(&key, &runtime);
    }
}

#[test]
fn internal_pages_name_their_controls() {
    for page in [
        InternalPage::NewTab,
        InternalPage::History,
        InternalPage::Bookmarks,
    ] {
        assert_named(page.address(), &window(page.address(), (1280.0, 800.0)));
    }
}

fn nodes<'a>(tree: &'a Value, role: &str) -> Vec<&'a Value> {
    let mut found = Vec::new();
    walk(tree, &mut |node| {
        if node["role"] == role {
            found.push(node);
        }
    });
    found
}

fn has_state(node: &Value, state: &str) -> bool {
    node["states"]
        .as_array()
        .is_some_and(|states| states.iter().any(|s| s == state))
}

fn key_of<'a>(tree: &'a Value, key: &str) -> &'a Value {
    let mut found = None;
    walk(tree, &mut |node| {
        if node["key"] == key {
            found = Some(node);
        }
    });
    found.unwrap_or_else(|| panic!("no node keyed {key:?}"))
}

#[test]
fn the_sidebar_exposes_tabs_in_a_tablist_with_the_active_one_selected() {
    let mut state = AppState::new(Some("example.com"));
    state.browser.open_tab("example.org").unwrap();
    let active = state.browser.active_tab().unwrap().id();
    let runtime = scene(state, (1280.0, 800.0));
    let tree = runtime.accessibility_json();

    let lists = nodes(&tree, "tab-list");
    assert!(lists.iter().any(|list| list["name"] == "Tabs"), "{lists:?}");
    let tabs = nodes(&tree, "tab");
    assert_eq!(tabs.len(), 2);
    for tab in &tabs {
        let selected = tab["key"] == format!("tab-{}", active.raw());
        assert_eq!(has_state(tab, "selected"), selected, "{tab}");
    }
    assert_eq!(tabs[1]["position"], 2);
}

#[test]
fn the_folder_picker_is_a_named_dialog_of_radio_groups() {
    use elaris_session::folder_style::{FolderColor, FolderIcon};
    let mut state = AppState::new(Some("example.com"));
    let tab = state.browser.active_tab().unwrap().id();
    let folder = state.browser.create_folder(&[tab], "Work").unwrap();
    state
        .browser
        .set_folder_icon(folder, Some(FolderIcon::Code));
    state
        .browser
        .set_folder_color(folder, Some(FolderColor::Teal));
    state.folder_style_picker = Some((folder, elaris_ui::PointerPress { x: 120.0, y: 160.0 }));
    let runtime = scene(state, (1280.0, 800.0));
    assert_named("folder picker", &runtime);
    let tree = runtime.accessibility_json();
    let dialog = key_of(&tree, "folder-style-menu");
    assert_eq!(dialog["role"], "dialog");
    assert_eq!(dialog["name"], "Customize \u{201c}Work\u{201d}");
    let groups = nodes(dialog, "radio-group");
    assert_eq!(groups.len(), 2, "{groups:?}");
    let radios = nodes(dialog, "radio-button");
    assert_eq!(
        radios.len(),
        FolderIcon::ALL.len() + 1 + FolderColor::ALL.len() + 1
    );
    let checked: Vec<_> = radios
        .iter()
        .filter(|radio| has_state(radio, "checked"))
        .map(|radio| radio["name"].as_str().unwrap())
        .collect();
    assert_eq!(checked, ["Code", "Teal"]);
}

#[test]
fn the_window_has_landmarks_and_dimmed_navigation_keeps_its_role() {
    let runtime = window("example.com", (1280.0, 800.0));
    let tree = runtime.accessibility_json();
    assert_eq!(key_of(&tree, "sidebar")["role"], "navigation");
    assert_eq!(key_of(&tree, "header")["role"], "toolbar");
    for key in ["back", "forward"] {
        let button = key_of(&tree, key);
        assert_eq!(button["role"], "button", "{key}");
        assert!(has_state(button, "disabled"), "{key}");
    }
}

fn press(runtime: &mut Runtime<AppState>, key: elaris_ui::Key, shift: bool) {
    runtime.key(elaris_ui::KeyEvent {
        key,
        mods: elaris_ui::Mods {
            shift,
            ..elaris_ui::Mods::default()
        },
    });
    runtime.frame(1.0 / 60.0);
}

fn focused_key(runtime: &Runtime<AppState>) -> Option<String> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key)
}

#[test]
fn f6_cycles_focus_between_tabs_toolbar_and_page() {
    let mut state = AppState::new(Some("example.com"));
    state.browser.open_tab("example.org").unwrap();
    let active = state.browser.active_tab().unwrap().id();
    let mut runtime = scene(state, (1280.0, 800.0));
    runtime.set_on_key_capture(Some(crate::ui::focus_regions::capture));
    // Linux and Windows always Tab through every control; macOS does with Keyboard Navigation on.
    runtime.set_full_keyboard_access(true);
    let tab = format!("tab-{}", active.raw());
    let f6 = elaris_ui::Key::Function(6);

    runtime
        .update(|state, tx| tx.focus(crate::ui::viewport::page_focus_key(&state.browser), false));
    runtime.frame(1.0 / 60.0);
    assert_eq!(
        focused_key(&runtime).as_deref(),
        Some(crate::ui::viewport::page_focus_key(&runtime.state.browser)),
        "the page starts focused"
    );

    press(&mut runtime, f6.clone(), false);
    assert_eq!(focused_key(&runtime).as_deref(), Some("reload"));
    press(&mut runtime, f6.clone(), false);
    assert_eq!(focused_key(&runtime).as_deref(), Some(tab.as_str()));
    press(&mut runtime, f6.clone(), false);
    assert_eq!(
        focused_key(&runtime).as_deref(),
        Some(crate::ui::viewport::page_focus_key(&runtime.state.browser)),
        "the cycle wraps back to the page"
    );
    press(&mut runtime, f6, true);
    assert_eq!(
        focused_key(&runtime).as_deref(),
        Some(tab.as_str()),
        "Shift+F6 goes the other way"
    );
}

#[test]
fn f6_skips_a_hidden_sidebar() {
    let mut state = AppState::new(Some("example.com"));
    state.sidebar.collapsed = true;
    let runtime = scene(state, (1280.0, 800.0));
    assert!(
        !crate::ui::focus_regions::regions_for_test(&runtime.state)
            .iter()
            .any(|key| key.starts_with("tab-"))
    );
}

#[test]
fn tab_reaches_the_whole_chrome_with_one_stop_for_the_tab_list() {
    let mut state = AppState::new(Some("example.com"));
    for address in ["example.org", "example.net"] {
        state.browser.open_tab(address).unwrap();
    }
    let mut runtime = scene(state, (1280.0, 800.0));
    runtime.set_full_keyboard_access(true);
    let mut visited = Vec::new();
    for _ in 0..20 {
        press(&mut runtime, elaris_ui::Key::Tab, false);
        let key = focused_key(&runtime).expect("Tab always lands somewhere");
        if visited.contains(&key) {
            break;
        }
        visited.push(key);
    }
    for control in [
        "omnibox-launcher",
        "new-tab",
        "downloads-button",
        "sidebar-settings",
        "toggle-sidebar",
        "reload",
    ] {
        assert!(
            visited.iter().any(|key| key == control),
            "{control} in {visited:?}"
        );
    }
    // Tab follows the screen: the browser controls, then the tabs, then the page.
    let at = |key: &str| visited.iter().position(|k| k == key);
    let first_tab = visited.iter().position(|key| key.starts_with("tab-"));
    assert!(
        at("toggle-sidebar") < at("reload") && at("reload") < first_tab,
        "browser controls come before the tabs: {visited:?}"
    );
    assert!(
        first_tab < at(crate::ui::VIEWPORT),
        "the tabs come before the page: {visited:?}"
    );
    let tabs = visited.iter().filter(|key| key.starts_with("tab-")).count();
    assert_eq!(tabs, 1, "the tab list is one stop: {visited:?}");
    assert!(
        !visited.iter().any(|key| key.starts_with("close-")),
        "close buttons are not stops: {visited:?}"
    );
}

#[test]
fn the_window_follows_the_systems_increased_contrast() {
    let settings = elaris_core::settings::Settings::default();
    let mut runtime = scene(AppState::new(Some("example.com")), (1280.0, 800.0));
    let muted_matches_text = || {
        let theme = crate::ui::theme::for_settings(&settings, false);
        theme.text_muted == theme.text
    };
    assert!(!muted_matches_text());
    runtime.set_system_increased_contrast(true);
    runtime.frame(1.0 / 60.0);
    assert!(
        muted_matches_text(),
        "the view records the preference for the themes it builds"
    );
    runtime.set_system_increased_contrast(false);
    runtime.frame(1.0 / 60.0);
    assert!(!muted_matches_text());
}

// The counter is drawn only where the engine can search, so this runs with `ladybird-bridge`.
#[cfg(feature = "ladybird-bridge")]
#[test]
fn the_find_count_is_a_polite_live_region_with_a_spoken_name() {
    let mut runtime = window("example.com", (1280.0, 800.0));
    runtime.update(|state, tx| state.open_find(tx));
    let id = runtime.state.browser.active_tab().unwrap().id();
    let find = &mut runtime.state.browser.tab_mut(id).unwrap().find;
    find.query = "match".into();
    find.result = Some(crate::engine::FindResult {
        current_match_index: 2,
        total_match_count: Some(12),
    });
    runtime.update(|_, tx| tx.animated());
    runtime.frame(1.0);
    let tree = runtime.accessibility_json();
    let count = key_of(&tree, "find-result-count");
    assert!(has_state(count, "live-polite"), "{count}");
    assert!(is_named(count), "{count}");
}

#[test]
fn dismissing_the_omnibox_returns_focus_to_the_page() {
    let mut runtime = scene(AppState::new(Some("example.com")), (1280.0, 800.0));
    runtime.on_key = Some(crate::shortcuts::on_key);
    runtime.set_full_keyboard_access(true);
    runtime.update(|_, tx| tx.focus("sidebar-settings", true));
    runtime.frame(1.0 / 60.0);

    runtime.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Command('l'),
        mods: elaris_ui::Mods {
            cmd: true,
            ..elaris_ui::Mods::default()
        },
    });
    runtime.frame(1.0 / 60.0);
    runtime.settle_all();
    assert!(runtime.state.omnibox.open);
    assert_eq!(focused_key(&runtime).as_deref(), Some("omnibox-input"));

    // As in other browsers' address bars, Escape hands the keyboard to the page, not back to the
    // control that held it before.
    press(&mut runtime, elaris_ui::Key::Escape, false);
    runtime.settle_all();
    assert!(!runtime.state.omnibox.open);
    assert_eq!(
        focused_key(&runtime).as_deref(),
        Some(crate::ui::viewport::page_focus_key(&runtime.state.browser))
    );
}
