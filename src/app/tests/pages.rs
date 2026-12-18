// SPDX-License-Identifier: GPL-3.0-only

//! Internal pages as tabs: deep links, session restore, and the filter a page keeps in its route.

use super::*;

fn address(state: &AppState) -> String {
    state.browser.active_tab().unwrap().url.clone()
}

#[test]
fn a_deep_link_survives_session_restore_with_its_section_and_filter() {
    let mut state = AppState::new(Some("elaris://settings/privacy"));
    state
        .browser
        .open_tab("elaris://downloads?q=report")
        .unwrap();
    assert_eq!(state.settings_category(), "settings-privacy");
    let saved = state.session_snapshot();

    let mut restored = AppState::new(None);
    restored.restore_session(&saved);
    let addresses: Vec<_> = restored
        .browser
        .tabs()
        .iter()
        .map(|tab| tab.url.as_str())
        .collect();
    assert!(addresses.contains(&"elaris://settings/privacy"));
    assert!(addresses.contains(&"elaris://downloads?q=report"));
    let settings = restored
        .browser
        .tabs()
        .iter()
        .find(|tab| tab.url == "elaris://settings/privacy")
        .map(crate::tab::Tab::id)
        .unwrap();
    restored.browser.activate_tab(settings);
    assert_eq!(restored.settings_category(), "settings-privacy");
}

#[test]
fn each_settings_tab_keeps_its_own_category() {
    let mut state = AppState::new(Some("elaris://settings/appearance"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("elaris://settings/about").unwrap();
    state.browser.activate_tab(second);
    assert_eq!(state.settings_category(), "settings-about");
    state.browser.activate_tab(first);
    assert_eq!(state.settings_category(), "settings-appearance");

    state.show_settings_category("settings-sites");
    assert_eq!(address(&state), "elaris://settings/sites");
    state.browser.go_back(first);
    assert_eq!(address(&state), "elaris://settings/appearance");
}

#[test]
fn the_downloads_filter_follows_the_route_both_ways() {
    let state = AppState::new(Some("elaris://downloads"));
    let tab = state.browser.active_tab().unwrap().id();
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (900.0, 600.0),
        elaris_ui::Env::default(),
    );
    runtime.frame(0.0);
    runtime.update(|state, tx| {
        state
            .downloads_page
            .input
            .replace_text("annual report".to_owned());
        state.downloads_filter_changed(tx);
    });
    assert_eq!(
        address(&runtime.state),
        "elaris://downloads?q=annual%20report"
    );

    // Typing edits the page in place: Back leaves it rather than undoing keystrokes.
    assert!(!runtime.state.browser.active_tab().unwrap().can_go_back);

    // A route change from elsewhere, such as a deep link, reaches the field.
    let route =
        elaris_session::internal::InternalRoute::parse("elaris://downloads?q=photo").unwrap();
    runtime.state.browser.navigate_internal(tab, route).unwrap();
    runtime.state.sync_downloads_filter();
    assert_eq!(runtime.state.downloads_page.input.text, "photo");
    runtime.state.browser.go_back(tab);
    runtime.state.sync_downloads_filter();
    assert_eq!(runtime.state.downloads_page.input.text, "annual report");
}

/// Opens each internal page and times its first frame, a steady frame and a scrolling-free
/// re-render, with large downloads and bookmarks collections. Run with:
///
/// ```sh
/// cargo test --locked --release internal_page_timing -- --ignored --nocapture
/// ```
#[test]
#[ignore = "manual internal page timing; see docs/benchmarks/internal-pages.md"]
fn internal_page_timing() {
    use std::time::Instant;
    const LARGE: usize = 5_000;
    let median = |mut samples: Vec<std::time::Duration>| {
        samples.sort();
        samples[samples.len() / 2]
    };
    eprintln!(
        "{:<22}{:>12}{:>12}{:>12}",
        "page", "first", "steady", "after +1"
    );
    for (page, large) in [
        ("elaris://newtab", false),
        ("elaris://settings", false),
        ("elaris://history", false),
        ("elaris://about", false),
        ("elaris://processes", false),
        ("elaris://downloads", false),
        ("elaris://downloads", true),
        ("elaris://bookmarks", false),
        ("elaris://bookmarks", true),
    ] {
        let mut state = AppState::new(Some(page));
        if large {
            let tab = state.browser.active_tab().unwrap().id();
            if page.ends_with("downloads") {
                for index in 0..LARGE {
                    state
                        .browser
                        .add_saved_file(tab, Ok(format!("/tmp/file-{index}.bin").into()));
                }
            } else {
                state
                    .change_bookmarks(|bookmarks| {
                        for index in 0..LARGE {
                            bookmarks.add_link(
                                elaris_core::bookmarks::BookmarkId::BAR,
                                &format!("Link {index}"),
                                &format!("https://example.com/{index}"),
                                index as u64,
                            )?;
                        }
                        Ok(())
                    })
                    .unwrap();
            }
        }
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 860.0),
            elaris_ui::Env::default(),
        );
        let start = Instant::now();
        runtime.frame(0.0);
        let first = start.elapsed();
        let mut clock = 0.0;
        for _ in 0..30 {
            clock += 0.016;
            runtime.frame(clock);
        }
        let steady = median(
            (0..40)
                .map(|_| {
                    clock += 0.016;
                    let start = Instant::now();
                    runtime.frame(clock);
                    start.elapsed()
                })
                .collect(),
        );
        // A change that rebuilds the view: a new background tab.
        let changed = median(
            (0..10)
                .map(|_| {
                    runtime.update(|state, _| {
                        state.browser.open_tab("elaris://about").unwrap();
                    });
                    clock += 0.016;
                    let start = Instant::now();
                    runtime.frame(clock);
                    start.elapsed()
                })
                .collect(),
        );
        let name = format!(
            "{}{}",
            page.trim_start_matches("elaris://"),
            if large { " (5k)" } else { "" }
        );
        eprintln!("{name:<22}{first:>12.2?}{steady:>12.2?}{changed:>12.2?}");
    }
}

fn mounted_download_rows(runtime: &elaris_ui::Runtime<AppState>) -> Vec<String> {
    runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| {
            key.strip_prefix("download-")
                .is_some_and(|id| id.chars().all(|c| c.is_ascii_digit()))
        })
        .collect()
}

#[test]
fn thousands_of_downloads_mount_only_a_window_of_rows_and_scroll_to_the_rest() {
    let state = AppState::new(Some("elaris://downloads"));
    let tab = state.browser.active_tab().unwrap().id();
    for index in 0..3_000 {
        state
            .browser
            .add_saved_file(tab, Ok(format!("/tmp/file-{index}.bin").into()));
    }
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (900.0, 600.0),
        elaris_ui::Env::default(),
    );
    for frame in 0..40 {
        runtime.frame(f64::from(frame) * 0.016);
    }
    let first = mounted_download_rows(&runtime);
    assert!(
        !first.is_empty() && first.len() < 100,
        "{} rows",
        first.len()
    );

    // The newest file is first; scroll to an older one far down the list.
    assert!(runtime.state.downloads_page.len() > 3_000);
    runtime.update(|_, tx| tx.scroll_to_instant(crate::ui::DOWNLOADS_SCROLL, 0.0, 1.0e6));
    for frame in 40..80 {
        runtime.frame(f64::from(frame) * 0.016);
    }
    let last = mounted_download_rows(&runtime);
    assert!(last.len() < 100);
    assert_ne!(first, last, "scrolling mounts different rows");
}

#[test]
fn thousands_of_bookmarks_mount_a_window_of_rows_and_the_open_menu_stays_anchored() {
    let mut state = AppState::new(Some("elaris://bookmarks"));
    state
        .change_bookmarks(|bookmarks| {
            for index in 0..3_000u64 {
                bookmarks.add_link(
                    elaris_core::bookmarks::BookmarkId::BAR,
                    &format!("Link {index}"),
                    &format!("https://example.com/{index}"),
                    index,
                )?;
            }
            Ok(())
        })
        .unwrap();
    let first = state.bookmarks().roots()[0].children()[0].id;
    state.bookmarks.row_menu = Some(first);
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (900.0, 600.0),
        elaris_ui::Env::default(),
    );
    for frame in 0..40 {
        runtime.frame(f64::from(frame) * 0.016);
    }
    let rows = |runtime: &elaris_ui::Runtime<AppState>| {
        runtime
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with("bookmarks-row-"))
            .count()
    };
    assert!(
        rows(&runtime) > 0 && rows(&runtime) < 100,
        "{}",
        rows(&runtime)
    );
    assert!(
        runtime
            .presented(&format!("bookmarks-menu-{}", first.get()))
            .is_some()
            || runtime
                .presented(&format!("bookmarks-more-{}", first.get()))
                .is_some(),
        "the open row's menu or its button is on screen"
    );
}

#[test]
fn compact_toolbar_replaces_the_previous_pane_on_the_first_frame() {
    use elaris_core::settings::{AddressBarPosition, CompactToolbarStyle};
    use elaris_ui::{Env, Runtime};

    for style in CompactToolbarStyle::ALL {
        let mut state = AppState::new(Some("https://example.org"));
        state.set_address_bar(AddressBarPosition::CompactToolbar);
        state.set_compact_toolbar_style(style);
        let first = state.browser.active_tab().unwrap().id();
        let second = state.browser.open_tab("https://example.com").unwrap();
        let internal = state.browser.open_tab("elaris://settings").unwrap();
        state.browser.activate_tab(first);
        let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        window.frame(0.0);
        window.frame(1.0);
        for target in [second, internal, first] {
            window.update(|state, tx| {
                state.browser.activate_tab(target);
                tx.animated();
            });
            window.frame(0.016);
            let panes: Vec<_> = window
                .elements()
                .into_iter()
                .filter_map(|element| element.key)
                .filter(|key| key.starts_with("web-pane-"))
                .collect();
            let key = format!("web-pane-{}", target.raw());
            assert_eq!(panes, [key.as_str()], "{style:?}");
            assert_eq!(window.presented(&key).unwrap().1, 1.0, "{style:?}");
        }
    }
}
