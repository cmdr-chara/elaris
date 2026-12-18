// SPDX-License-Identifier: GPL-3.0-only

//! Draws browser surfaces and reusable components to PNG for visual review.
//!
//! Ignored by default, since it needs a GPU and writes files:
//!
//! ```sh
//! ELARIS_SETTINGS_SHOTS=/some/dir cargo test --locked settings_screenshots -- --ignored
//! ```
//!
//! `./elaris shots` wraps this, adds `--only` and `--baseline`, and compares with a tolerance (see `shot_diff`).

use super::*;
use elaris_ui::render::{Gpu, Offscreen, Renderer, write_png};

/// Device scale of the captures when `ELARIS_SETTINGS_SCALE` is unset.
const DEFAULT_SCALE: f32 = 2.0;
const SIZES: [(&str, (f32, f32)); 3] = [
    ("wide", (1280.0, 860.0)),
    ("narrow", (640.0, 860.0)),
    (
        "min",
        (crate::ui::WINDOW_MIN_SIZE.0, crate::ui::WINDOW_MIN_SIZE.1),
    ),
];

/// Fractional values such as 1.25 or 1.5 exercise text measurement and pixel snapping.
fn capture_scale() -> f32 {
    std::env::var("ELARIS_SETTINGS_SCALE")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|scale: &f32| *scale >= 1.0)
        .unwrap_or(DEFAULT_SCALE)
}
#[test]
#[ignore = "writes screenshots to $ELARIS_SETTINGS_SHOTS"]
fn settings_screenshots() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("ELARIS_SETTINGS_SHOTS").expect("set ELARIS_SETTINGS_SHOTS to a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let only = std::env::var("ELARIS_SETTINGS_ONLY").ok();
    let baseline = std::env::var_os("ELARIS_SHOTS_BASELINE").map(std::path::PathBuf::from);
    if let Some(path) = &baseline {
        assert_ne!(
            path.canonicalize().unwrap(),
            dir.canonicalize().unwrap(),
            "write captures outside the reference directory"
        );
    }
    let mut changes = Vec::new();
    let mut captured = 0;
    let scale = capture_scale();
    let gpu = Gpu::headless();
    for dark in [false, true] {
        for (size_name, size) in SIZES {
            for key in crate::ui::internal::settings_categories().chain([
                "search-results",
                "empty-results",
                "gallery",
                "gallery-hover",
                "gallery-focus",
                "gallery-pages",
                "cheatsheet",
                "tabs",
                "confirm",
                "clear-data",
                "quit",
                "peek",
                "extension-popup",
                "extension-install",
                "library",
                "visits",
                "transfers",
                "private",
                "commands",
                "commands-inline",
                "split",
                "folders",
                "folders-nested",
                "folders-unloaded",
                "folders-panel",
                "folders-search",
                "split-menu",
                "split-drag",
                "split-picker",
                "split-undo",
                "folders-split",
                "tab-name-card",
                "folders-style",
                "page-downloads-empty",
                "page-downloads",
                "library-empty",
                "visits-empty",
                "page-downloads-filtered",
                "page-about",
                "page-processes",
                "page-extensions",
                "page-extensions-empty",
                "page-extensions-install",
                "page-privacy",
                "page-unknown",
                "profiles",
                "profiles-actions",
                "profiles-error",
                "profiles-edit",
                "profiles-new",
                "profiles-menu",
                "profiles-delete",
                "spaces",
                "spaces-new",
                "spaces-edit",
                "spaces-delete",
                "spaces-swipe",
                "spaces-pull",
                "spaces-pull-part",
                "spaces-themed",
                "spaces-themed-swipe",
                "spaces-themed-edit",
            ]) {
                if only.as_deref().is_some_and(|only| !key.contains(only)) {
                    continue;
                }
                let state = fixture(key);
                let mut runtime = elaris_ui::Runtime::new(
                    state,
                    if key.starts_with("gallery") {
                        crate::ui::gallery::view
                    } else {
                        crate::ui::view
                    },
                    size,
                    elaris_ui::Env::new(dark, scale),
                );
                if key.starts_with("profiles") {
                    runtime.frame(0.0);
                    runtime.update(|_, tx| tx.scroll_into_view("profile-2"));
                }
                if key.starts_with("gallery") {
                    runtime.set_system_reduced_motion(true);
                    runtime.frame(0.0);
                    runtime.update(|_, tx| match key {
                        "gallery-focus" => tx.focus(crate::ui::gallery::SECONDARY_BUTTON, true),
                        "gallery-pages" => tx.scroll_into_view("gallery-internal-pages"),
                        _ => tx.focus(crate::ui::gallery::SEARCH, true),
                    });
                }
                // Long enough for the layout to settle after the first measurement.
                for _ in 0..90 {
                    runtime.frame(0.016);
                }
                if key.starts_with("folders-") {
                    open_folder_panel(&mut runtime, key);
                }
                if key == "gallery-hover" {
                    let ([x, y, w, h], _) = runtime
                        .presented(crate::ui::gallery::PRIMARY_BUTTON)
                        .expect("the gallery's primary button");
                    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
                    for _ in 0..30 {
                        runtime.frame(0.016);
                    }
                }
                let (width, height) = (
                    (size.0 * scale).ceil() as u32,
                    (size.1 * scale).ceil() as u32,
                );
                let mut renderer = Renderer::new(&gpu.device, elaris_ui::render::OFFSCREEN_FORMAT);
                let target = Offscreen::new(&gpu.device, width, height);
                renderer.render_runtime_to_offscreen(
                    &gpu.device,
                    &gpu.queue,
                    &target,
                    &mut runtime,
                );
                let theme = if dark { "dark" } else { "light" };
                let name = format!(
                    "{}-{size_name}-{theme}.png",
                    key.trim_start_matches("settings-")
                );
                let output = dir.join(&name);
                write_png(&output, width, height, &target.read(&gpu.device)).unwrap();
                captured += 1;
                if let Some(path) = &baseline {
                    match shot_diff::compare(&path.join(&name), &output, shot_diff::tolerance()) {
                        Ok(None) => {}
                        Ok(Some(difference)) => changes.push(format!(
                            "{name} ({} of {} pixels, up to {} levels; see {})",
                            difference.changed,
                            difference.total,
                            difference.largest,
                            output.with_extension("diff.png").display()
                        )),
                        Err(error) => panic!("cannot compare {name}: {error}"),
                    }
                }
            }
        }
    }
    assert!(captured > 0, "no matching surfaces");
    assert!(changes.is_empty(), "changed screenshots: {changes:?}");
}

fn fixture(key: &'static str) -> AppState {
    let route = match key {
        "library" | "library-empty" => "elaris://bookmarks",
        "visits" | "visits-empty" | "confirm" | "clear-data" => "elaris://history",
        "page-downloads-empty" | "page-downloads" => "elaris://downloads",
        "page-downloads-filtered" => "elaris://downloads?q=report",
        "page-about" => "elaris://about",
        "page-processes" => "elaris://processes",
        "page-extensions" | "page-extensions-empty" | "page-extensions-install" => {
            "elaris://extensions"
        }
        "page-privacy" => "elaris://privacy",
        "page-unknown" => "elaris://nothing-here",
        "peek" | "extension-popup" | "extension-install" => "example.com",
        "private"
        | "transfers"
        | "commands"
        | "commands-inline"
        | "folders"
        | "folders-nested"
        | "folders-unloaded"
        | "folders-panel"
        | "folders-search"
        | "folders-split"
        | "tab-name-card"
        | "folders-style"
        | "spaces"
        | "spaces-new"
        | "spaces-edit"
        | "spaces-delete"
        | "spaces-swipe"
        | "spaces-pull"
        | "spaces-pull-part"
        | "spaces-themed"
        | "spaces-themed-swipe"
        | "spaces-themed-edit" => "elaris://newtab",
        _ => "elaris://settings",
    };
    // Running the whole suite must show the same layout and data as --only. Seeded
    // bookmarks otherwise leak into later captures on this thread.
    let mut state = AppState::new_in(&crate::profiles::ProfileShared::detached(), Some(route));
    // Glass over an empty offscreen target only greys the window.
    state.settings.glass_enabled = false;
    match key {
        "profiles" | "profiles-actions" | "profiles-error" | "profiles-edit" | "profiles-new"
        | "profiles-menu" | "profiles-delete" => {
            state.show_settings_category("settings-general");
            let dir = tempfile::tempdir().unwrap();
            let registry = elaris_core::profiles::ProfileRegistry::open(
                elaris_core::paths::Paths::for_profile_root(dir.path()),
            )
            .unwrap();
            let work = registry.create("Work").unwrap();
            registry.create("Personal").unwrap();
            registry
                .set_appearance(work, Some("green"), Some("star"))
                .unwrap();
            state.profile_directory = registry.list().unwrap();
            if key == "profiles-actions" {
                state.profile_actions_menu = Some(work);
            }
            if key == "profiles-error" {
                state.edit_profile(None);
                state.save_profile();
            }
            if key == "profiles-new" {
                state.edit_profile(None);
            }
            if key == "profiles-edit" {
                state.edit_profile(Some(state.profile_directory[1].clone()));
            }
            if key == "profiles-menu" {
                state.open_context_menu(None, elaris_ui::PointerPress { x: 32.0, y: 120.0 });
                state.open_menu_submenu = Some(("sidebar-context-menu".into(), 1));
            }
            if key == "profiles-delete" {
                state.ask_delete_profile(work);
            }
        }
        "gallery" => state.settings_search.insert("tabs"),
        "cheatsheet" => state.shortcut_cheatsheet_open = true,
        "quit" => state.quit_confirmation = true,
        "extension-install" => {
            let id = state.browser.active_tab().expect("a tab").id();
            state.browser.page_mut(id).expect("the tab").extension_prompt =
                Some(elaris::ladybird::ExtensionPrompt {
                    token: 1,
                    kind: elaris::ladybird::ExtensionPromptKind::Install,
                    message: "Add \u{201c}uBlock Origin\u{201d}?\nVersion 1.77.4\n\nIt can:\n\nWebsites\n\u{2022} Read and change every website you visit, including what you type\n\u{2022} Read and change your local files and other pages\n\nBrowser and data\n\u{2022} See, block, and change what websites load\n\u{2022} Look up the addresses of websites\n\u{2022} See your open tabs\n\u{2022} See the pages you visit\n\u{2022} Change your privacy settings\n\nOther\n\u{2022} Add menu items\n\u{2022} Schedule tasks\n\u{2022} Save its own data\n\u{2022} Save unlimited data\n\nLadybird can\u{2019}t verify this extension. Add it only if you trust its source.".into(),
                });
        }
        "confirm" => state.history_page.confirming = Some(crate::app::HistoryConfirm::Clear),
        "clear-data" => state.open_clear_data(),
        "peek" => {
            state.browser.peek = Some(crate::browser::peek::PeekState {
                extension: None,
                page: crate::tab::Tab::new(
                    crate::tab::TabId::next(),
                    "https://preview.example/".into(),
                ),
                source: state.browser.active_tab().unwrap().id(),
                origin: [120., 100.],
            })
        }
        "extension-popup" => {
            let mut page = crate::tab::Tab::new(crate::tab::TabId::next(), "about:blank".into());
            page.zoom_override = Some(100);
            state.browser.peek = Some(crate::browser::peek::PeekState {
                extension: Some(crate::browser::peek::ExtensionPopup {
                    name: "Example extension".into(),
                    preferred: [320.0, 280.0],
                    bounds: None,
                    ready: true,
                    reveal_at: None,
                }),
                page,
                source: state.browser.active_tab().unwrap().id(),
                origin: [0.0; 2],
            })
        }
        "tabs" => {
            use crate::tab::TabSection;
            let settings = state.browser.active_tab().unwrap().id();
            for (route, section) in [
                ("elaris://history", TabSection::Pinned),
                ("elaris://bookmarks", TabSection::Favourite),
                ("elaris://about", TabSection::Favourite),
            ] {
                let id = state.browser.open_tab(route).unwrap();
                state.browser.move_tab_to(id, section, 0).unwrap();
            }
            state.browser.activate_tab(settings);
        }
        "page-downloads" | "page-downloads-filtered" => {
            seed_downloads(&state);
        }
        "library-empty"
        | "page-downloads-empty"
        | "page-about"
        | "page-privacy"
        | "page-unknown" => (),
        "page-processes" => seed_processes(&mut state),
        "page-extensions" | "page-extensions-install" => seed_extensions(&mut state, key),
        "page-extensions-empty" => state.extensions_page.list = Some(Vec::new()),
        "library" => seed_bookmarks(&mut state),
        "visits" => seed_history(&mut state),
        "visits-empty" => {
            state.history_page.page = Some(elaris_core::history::Page {
                entries: vec![],
                next: None,
                today: String::new(),
                yesterday: String::new(),
                next_midnight: u64::MAX,
            })
        }
        "transfers" => state.downloads_open = true,
        "private" => state.browser.private = true,
        "commands" | "commands-inline" => {
            if key == "commands-inline" {
                state.set_address_bar(elaris_core::settings::AddressBarPosition::Toolbar);
            }
            state.open_omnibox(crate::omnibox::Mode::New);
            state.omnibox.input.insert(">");
            state.omnibox_edited();
            state.omnibox.selection_moved = true;
        }
        "split" => {
            let first = state.browser.active_tab().unwrap().id();
            let second = state.browser.open_tab("elaris://bookmarks").unwrap();
            state.browser.place_split(first, 0);
            state.browser.place_split(second, 1);
        }
        "spaces"
        | "spaces-new"
        | "spaces-edit"
        | "spaces-delete"
        | "spaces-swipe"
        | "spaces-pull"
        | "spaces-pull-part"
        | "spaces-themed"
        | "spaces-themed-swipe"
        | "spaces-themed-edit" => {
            let home = state.browser.spaces().first();
            let work = state
                .browser
                .create_space("Work", Some("blue".into()), Some("folder".into()))
                .unwrap();
            let reading = state
                .browser
                .create_space("Reading", Some("green".into()), None)
                .unwrap();
            state.browser.open_tab("elaris://history").unwrap();
            state.browser.focus_space(work);
            for route in ["elaris://bookmarks", "elaris://downloads", "elaris://about"] {
                state.browser.open_tab(route).unwrap();
            }
            state.browser.focus_space(reading);
            state.browser.open_tab("elaris://settings").unwrap();
            state.browser.focus_space(work);
            let tx = &mut elaris_ui::Tx::default();
            if key.starts_with("spaces-themed") {
                // Three spaces, three looks: one light, one dark gradient, one on the default.
                state.browser.set_space_theme(work, Some("aurora".into()));
                state.browser.set_space_theme(reading, Some("paper".into()));
            }
            match key {
                "spaces-themed-swipe" => state.spaces_ui.set_position_for_capture(0.45),
                "spaces-themed-edit" => state.open_space_editor(Some(work), tx),
                "spaces-new" => {
                    state.open_space_editor(None, tx);
                    state.toggle_space_look();
                }
                "spaces-edit" => state.open_space_editor(Some(work), tx),
                "spaces-delete" => {
                    state.open_space_editor(Some(work), tx);
                    state.ask_delete_space();
                }
                "spaces-swipe" => state.spaces_ui.set_position_for_capture(0.45),
                "spaces-pull" | "spaces-pull-part" => {
                    state.browser.focus_space(reading);
                    let pull = if key == "spaces-pull" { 0.09 } else { 0.05 };
                    state.spaces_ui.set_position_for_capture(pull);
                }
                _ => {}
            }
            let _ = home;
        }
        "folders" => {
            use crate::tab::TabSection;
            // A pinned folder, an open folder, and a collapsed one that still shows its active tab.
            let docs = state.browser.open_tab("elaris://history").unwrap();
            state
                .browser
                .move_tab_to(docs, TabSection::Pinned, 0)
                .unwrap();
            state.browser.create_folder(&[docs], "Docs").unwrap();
            let reading = [
                state.browser.open_tab("elaris://bookmarks").unwrap(),
                state.browser.open_tab("elaris://about").unwrap(),
            ];
            state.browser.create_folder(&reading, "Reading").unwrap();
            let work = [
                state.browser.open_tab("elaris://settings").unwrap(),
                state.browser.open_tab("elaris://downloads").unwrap(),
            ];
            let folder = state.browser.create_folder(&work, "Work").unwrap();
            state.browser.set_folder_collapsed(folder, true);
            state.browser.activate_tab(work[0]);
        }
        "folders-nested" => {
            use crate::tab::TabSection;
            // An empty pinned folder, three levels of regular folders, and an empty one inside.
            state
                .browser
                .create_empty_folder(TabSection::Pinned, None, "Later")
                .unwrap();
            let research = [
                state.browser.open_tab("elaris://bookmarks").unwrap(),
                state.browser.open_tab("elaris://about").unwrap(),
            ];
            let outer = state.browser.create_folder(&research, "Research").unwrap();
            let papers = state
                .browser
                .create_empty_folder(TabSection::Regular, Some(outer), "Papers")
                .unwrap();
            let drafts = state
                .browser
                .create_empty_folder(TabSection::Regular, Some(papers), "Drafts")
                .unwrap();
            let history = state.browser.open_tab("elaris://history").unwrap();
            state.browser.move_into_folder(&[history], drafts);
            state
                .browser
                .create_empty_folder(TabSection::Regular, Some(papers), "Empty")
                .unwrap();
            state.browser.activate_tab(history);
        }
        "folders-unloaded" => {
            // Unload All slept the folder's pages and closed it; opening it again wakes none.
            let pages = [
                state.browser.open_tab("https://mail.example.org/").unwrap(),
                state.browser.open_tab("https://news.example.com/").unwrap(),
                state.browser.open_tab("https://docs.example.net/").unwrap(),
            ];
            for tab in pages {
                let found = state.browser.tab_mut(tab).unwrap();
                found.asleep = true;
                found.title = found
                    .url
                    .trim_start_matches("https://")
                    .trim_end_matches('/')
                    .into();
            }
            state.browser.create_folder(&pages, "Inbox").unwrap();
            let newtab = state.browser.tabs()[0].id();
            state.browser.activate_tab(newtab);
        }
        "folders-panel" | "folders-search" => {
            // A closed folder with five pages, two of them asleep, used in this order.
            let pages = [
                ("https://docs.example.net/guide", "Getting started guide"),
                ("https://mail.example.org/inbox", "Inbox"),
                ("https://news.example.com/", "Morning news"),
                ("https://docs.example.net/api", "API reference"),
                ("https://board.example.io/sprint", "Sprint board"),
            ]
            .map(|(url, title)| {
                let tab = state.browser.open_tab(url).unwrap();
                state.browser.tab_mut(tab).unwrap().title = title.into();
                tab
            });
            for tab in [pages[2], pages[3]] {
                state.browser.tab_mut(tab).unwrap().asleep = true;
            }
            let folder = state.browser.create_folder(&pages, "Research").unwrap();
            state.browser.set_folder_collapsed(folder, true);
            for tab in [pages[3], pages[2], pages[4], pages[0], pages[1]] {
                state.browser.activate_tab(tab);
            }
            let newtab = state.browser.tabs()[0].id();
            state.browser.activate_tab(newtab);
        }
        "split-menu" | "split-drag" | "split-undo" => {
            use crate::browser::split::{PaneDrop, Split};
            let first = state.browser.active_tab().unwrap().id();
            let second = state.browser.open_tab("elaris://bookmarks").unwrap();
            let third = state.browser.open_tab("elaris://history").unwrap();
            state.set_split_view_limit(3);
            state.browser.split = Split::of(&[first, second, third], 0.5);
            state.browser.activate_tab(second);
            match key {
                "split-menu" => state.pane_menu = Some(second),
                "split-drag" => {
                    state.pane_drag = Some(crate::ui::viewport::PaneDrag {
                        from: 2,
                        tab: third,
                        target: Some((0, PaneDrop::Before)),
                        onto: Some(first),
                    });
                    state.pane_drag_card.set([300.0, 500.0]);
                }
                _ => {
                    let toast = crate::toast::Toast::new("Removed from split")
                        .icon(&crate::ui::icons::SPLIT_VIEW)
                        .action("Undo", |_, _| {});
                    state.toasts.show(&mut elaris_ui::Tx::default(), toast);
                }
            }
        }
        "folders-split" => {
            use crate::browser::split::{MAX_PANES, Split};
            use crate::tab::TabSection;
            // A three-pane split with a row below, inside a subfolder, beside an empty folder.
            let tabs = [
                state.browser.open_tab("elaris://bookmarks").unwrap(),
                state.browser.open_tab("elaris://history").unwrap(),
                state.browser.open_tab("elaris://about").unwrap(),
            ];
            let outer = state.browser.create_folder(&tabs, "Project").unwrap();
            let inner = state
                .browser
                .create_empty_folder(TabSection::Regular, Some(outer), "Side by side")
                .unwrap();
            state.browser.move_into_folder(&tabs, inner);
            state
                .browser
                .create_empty_folder(TabSection::Regular, None, "Later")
                .unwrap();
            state.set_split_view_limit(3);
            let mut split = Split::of(&tabs, 0.5).unwrap();
            let mut rows = [0; MAX_PANES];
            rows[2] = 1;
            split.rows = Some(rows);
            state.browser.split = Some(split);
            state.browser.activate_tab(tabs[1]);
        }
        "tab-name-card" => {
            // A favourite shows only its icon, so its name field opens in a card under it.
            let tab = state.browser.open_tab("elaris://history").unwrap();
            state
                .browser
                .move_tab_to(tab, crate::tab::TabSection::Favourite, 0)
                .unwrap();
            state.start_tab_rename(tab, &mut elaris_ui::Tx::default());
        }
        "folders-style" => {
            use crate::tab::TabSection;
            use elaris_session::folder_style::{FolderColor, FolderIcon};
            // Each mix of icon and colour, nested, with the picker open on the coloured folder.
            let mail = state.browser.open_tab("elaris://history").unwrap();
            state
                .browser
                .move_tab_to(mail, TabSection::Pinned, 0)
                .unwrap();
            let pinned = state.browser.create_folder(&[mail], "Inbox").unwrap();
            state
                .browser
                .set_folder_icon(pinned, Some(FolderIcon::Home));
            let work = [
                state.browser.open_tab("elaris://bookmarks").unwrap(),
                state.browser.open_tab("elaris://about").unwrap(),
            ];
            let outer = state.browser.create_folder(&work, "Work").unwrap();
            state.browser.set_folder_icon(outer, Some(FolderIcon::Work));
            state
                .browser
                .set_folder_color(outer, Some(FolderColor::Blue));
            let dev = state
                .browser
                .create_empty_folder(TabSection::Regular, Some(outer), "Dev")
                .unwrap();
            state.browser.set_folder_color(dev, Some(FolderColor::Teal));
            state
                .browser
                .create_empty_folder(TabSection::Regular, None, "Later")
                .unwrap();
            state.folder_style_picker = Some((dev, elaris_ui::PointerPress { x: 140.0, y: 160.0 }));
        }
        "split-picker" => {
            let first = state.browser.active_tab().unwrap().id();
            state.browser.open_tab("elaris://bookmarks").unwrap();
            state.browser.open_tab("elaris://history").unwrap();
            state.browser.activate_tab(first);
            state.begin_split_picker(first, 1);
        }
        "search-results" => state.settings_search.text = "tab".into(),
        "empty-results" => state.settings_search.text = "zzzz".into(),
        _ => state.show_settings_category(key),
    }
    state
}

/// Transfers in every state, with long names and a failure, as the Downloads page meets them.
fn seed_downloads(state: &AppState) {
    use elaris_core::downloads::{Download, DownloadId, Request, Status};
    const MB: u64 = 1 << 20;
    for (name, status, done, total, error) in [
        (
            "Quarterly report 2026 — final draft for the board meeting (v3).pdf",
            Status::Completed,
            4 * MB,
            Some(4 * MB),
            None,
        ),
        (
            "elaris-0.1.0-alpha.7-macos-arm64.dmg",
            Status::Downloading,
            61 * MB,
            Some(148 * MB),
            None,
        ),
        (
            "dataset-export.csv",
            Status::Downloading,
            12 * MB,
            None,
            None,
        ),
        (
            "holiday-photos.zip",
            Status::Paused,
            310 * MB,
            Some(900 * MB),
            None,
        ),
        (
            "invoice-2026-11.pdf",
            Status::Failed,
            0,
            Some(MB / 2),
            Some("The server closed the connection."),
        ),
        (
            "notes.txt",
            Status::Completed,
            3 * 1024,
            Some(3 * 1024),
            None,
        ),
        (
            "screenshot-2026-12-13.png",
            Status::Completed,
            2 * MB,
            Some(2 * MB),
            None,
        ),
    ] {
        let url = format!("https://files.example.com/{name}");
        let mut download = Download::pending(
            DownloadId::next().unwrap(),
            &Request::new(&url),
            url.clone(),
        );
        download.filename = name.into();
        download.status = status;
        download.bytes_downloaded = done;
        download.total_bytes = total;
        download.error = error.map(str::to_owned);
        download.destination = Some(format!("/Users/me/Downloads/{name}").into());
        state.browser.seed_download(download);
    }
}

fn seed_bookmarks(state: &mut AppState) {
    use elaris_core::bookmarks::BookmarkId;
    state
        .change_bookmarks(|bookmarks| {
            let work = bookmarks.add_folder(BookmarkId::BAR, "Work", 0)?;
            for (index, (title, url)) in [
                ("Linear — Elaris", "https://linear.app/elaris"),
                ("GitHub — elarisbrowser/elaris", "https://github.com/elarisbrowser/elaris"),
                ("Design review notes", "https://docs.example.com/design-review"),
            ]
            .into_iter()
            .enumerate()
            {
                bookmarks.add_link(work, title, url, index as u64)?;
            }
            for (index, (title, url)) in [
                ("The Rust Programming Language", "https://doc.rust-lang.org/book/"),
                ("Ladybird Browser", "https://ladybird.org"),
                ("A very long bookmark title that keeps going to check that truncation behaves in a narrow window", "https://example.com/a/very/long/path/that/also/keeps/going"),
                ("MDN Web Docs", "https://developer.mozilla.org"),
            ]
            .into_iter()
            .enumerate()
            {
                bookmarks.add_link(BookmarkId::BAR, title, url, index as u64)?;
            }
            Ok(())
        })
        .unwrap();
}

/// A browser process, two sites (one shared by two tabs) and a spare, as the engine reports them.
fn seed_extensions(state: &mut AppState, key: &str) {
    use elaris::ladybird::{ExtensionPermissions, ExtensionPrompt, ExtensionPromptKind};
    let extension = |id: &str, name: &str, version: &str| elaris::ladybird::InstalledExtension {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        enabled: true,
        loaded: true,
        update_pending: false,
        removal_pending: false,
        has_options: true,
        permissions: Some(vec![
            ExtensionPermissions {
                heading: "Websites".into(),
                lines: vec!["Read and change every website you visit".into()],
            },
            ExtensionPermissions {
                heading: "Browser and data".into(),
                lines: vec!["See your open tabs".into(), "Save its own data".into()],
            },
        ]),
    };
    let mut disabled = extension("notes@example.com", "Page Notes", "0.9.2");
    disabled.enabled = false;
    disabled.loaded = false;
    let mut stuck = extension(
        "theme@example.com",
        "Dark Reader With A Very Long Name That Keeps Going",
        "4.9.118",
    );
    stuck.update_pending = true;
    stuck.has_options = false;
    stuck.permissions = None;
    state.extensions_page.list = Some(vec![
        extension(
            "bitwarden@example.com",
            "Bitwarden Password Manager",
            "2026.11.1",
        ),
        disabled,
        stuck,
    ]);
    state
        .extensions_page
        .expanded
        .insert("bitwarden@example.com".into());
    if key == "page-extensions-install" {
        let id = state.browser.active_tab().expect("a tab").id();
        state.browser.page_mut(id).expect("the tab").extension_prompt = Some(ExtensionPrompt {
            token: 1,
            kind: ExtensionPromptKind::Install,
            message: "Add \u{201c}Page Notes\u{201d}?\nVersion 0.9.2\n\nIt can:\n\nWebsites\n\u{2022} Read and change every website you visit\n\nOther\n\u{2022} Save its own data\n\nLadybird can\u{2019}t verify this extension. Add it only if you trust its source.".into(),
        });
    }
}

fn seed_processes(state: &mut AppState) {
    use elaris_core::processes::{Overview, Process, ProcessTab};
    let process = |id: u64, kind: &str, site: &str, cpu: f64, mib: u64| Process {
        id,
        pid: 4000 + id as i64,
        kind: kind.into(),
        private: false,
        title: None,
        site: site.into(),
        owner: None,
        cpu,
        memory: mib * 1024 * 1024,
        spare: false,
        tabs: Vec::new(),
        frames: Vec::new(),
        contexts: Vec::new(),
    };
    let tab = state.browser.active_tab().unwrap().id();
    let mut mail = process(2, "WebContent", "mail.example.com", 3.2, 412);
    mail.tabs = vec![ProcessTab {
        view: tab.raw(),
        title: "Inbox (3) — Mail".into(),
    }];
    let mut spare = process(5, "WebContent", "", 0.0, 38);
    spare.spare = true;
    state.task_manager.overview = Some(Overview::new(vec![
        process(1, "Browser", "", 1.4, 186),
        process(3, "WebContent", "doc.rust-lang.org", 0.4, 96),
        process(4, "RequestServer", "", 0.1, 44),
        mail,
        spare,
    ]));
}

fn seed_history(state: &mut AppState) {
    use elaris_core::history::{Entry, Page, PageEntry};
    let entries = [
        (
            "2026-12-13",
            "14:32",
            "Elaris — a fast, private browser",
            "https://elaris.example/",
        ),
        (
            "2026-12-13",
            "13:05",
            "The Rust Programming Language",
            "https://doc.rust-lang.org/book/",
        ),
        (
            "2026-12-13",
            "09:12",
            "Inbox (3) — Mail",
            "https://mail.example.com/u/0/#inbox",
        ),
        (
            "2026-12-12",
            "21:48",
            "Weather in Edinburgh this week",
            "https://weather.example.com/edinburgh",
        ),
        (
            "2026-12-12",
            "17:20",
            "How to pack a suitcase — a very long article title that should truncate cleanly",
            "https://blog.example.org/packing",
        ),
        (
            "2026-12-07",
            "11:02",
            "Ladybird Browser",
            "https://ladybird.org",
        ),
    ];
    state.history_page.page = Some(Page {
        entries: entries
            .into_iter()
            .enumerate()
            .map(|(index, (date, time, title, url))| PageEntry {
                entry: Entry {
                    url: url.into(),
                    title: title.into(),
                    last_visited: 1_800_000_000_000_000 - index as i64 * 3_600_000_000,
                    visit_count: 1 + index as u64,
                },
                date: date.into(),
                time: time.into(),
            })
            .collect(),
        next: None,
        today: "2026-12-13".into(),
        yesterday: "2026-12-12".into(),
        next_midnight: u64::MAX,
    });
}

/// Opens the "Research" folder's panel by resting the pointer on it, then for the search shot
/// clicks its field and types a query.
fn open_folder_panel(runtime: &mut elaris_ui::Runtime<AppState>, key: &str) {
    let Some(folder) = runtime
        .state
        .browser
        .folders()
        .iter()
        .find(|folder| folder.name == "Research")
        .map(|folder| folder.id)
    else {
        return;
    };
    let ([x, y, w, h], _) = runtime
        .presented(&format!("folder-{}", folder.raw()))
        .unwrap();
    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
    settle_folder_panel(runtime);
    if key == "folders-search"
        && let Some(([x, y, w, h], _)) = runtime.presented("folder-panel-input")
    {
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        runtime.pointer_move(x, y);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.016);
        runtime.key(elaris_ui::KeyEvent {
            key: elaris_ui::Key::Text("docs".into()),
            mods: elaris_ui::Mods::default(),
        });
        settle_folder_panel(runtime);
    }
}

fn settle_folder_panel(runtime: &mut elaris_ui::Runtime<AppState>) {
    for _ in 0..60 {
        runtime.frame(0.016);
        // Only the panel's poll: the app's would open the new tab's address field.
        runtime.update(|state, tx| {
            crate::ui::poll_folder_panel(state, tx.clock(), tx);
        });
    }
}
