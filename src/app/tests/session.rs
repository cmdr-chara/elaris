// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::omnibox;
use crate::storage::{Paths, Storage};
use elaris_session::SessionTab;
use elaris_ui::Mods;
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_STORAGE_STRESS: AtomicU64 = AtomicU64::new(1);

#[test]
fn session_snapshots_share_unchanged_tabs_without_mutating_queued_saves() {
    let mut state = AppState::new(Some("https://first.example/"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("https://second.example/").unwrap();
    let saved = state.session_snapshot();
    let queued = saved.clone();
    assert!(Arc::ptr_eq(&saved.tabs, &queued.tabs));
    state.last_saved_session = Some(saved.clone());

    state.browser.tab_mut(first).unwrap().title = "Changed".into();
    let updated = state.session_snapshot();
    assert!(!Arc::ptr_eq(&saved.tabs[0], &updated.tabs[0]));
    assert!(Arc::ptr_eq(&saved.tabs[1], &updated.tabs[1]));
    assert_ne!(queued.tabs[0].title, "Changed");
    assert_eq!(updated.tabs[0].title, "Changed");

    state.last_saved_session = Some(updated.clone());
    state.browser.activate_tab(second);
    let selected = state.session_snapshot();
    assert_ne!(selected.active_tab, updated.active_tab);
    for (previous, current) in updated.tabs.iter().zip(selected.tabs.iter()) {
        assert!(Arc::ptr_eq(previous, current));
    }
}

#[test]
fn restored_sessions_keep_internal_pages_in_their_tab_positions() {
    let mut state = AppState::new(None);
    let session = Session::new(
        vec![
            SessionTab {
                url: "https://one.example/".into(),
                title: "One".into(),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            },
            SessionTab {
                url: "elaris://settings".into(),
                title: "Settings".into(),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            },
            SessionTab {
                url: "https://three.example/".into(),
                title: "Three".into(),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            },
        ],
        1,
    );
    state.restore_session(&session);
    assert_eq!(state.browser.tabs().len(), 3);
    assert_eq!(state.browser.active_tab().unwrap().url, "elaris://settings");
    assert!(state.browser.active_tab().unwrap().is_internal());
    assert!(state.browser.tabs()[0].engine.deferred_load);
    assert!(state.browser.tabs()[2].engine.deferred_load);
}

#[test]
fn concurrent_window_churn_keeps_the_final_session_snapshot_complete() {
    const WINDOWS: usize = 6;
    const UPDATES_PER_WINDOW: usize = 64;

    let id = NEXT_STORAGE_STRESS.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "elaris-window-session-stress-{}-{id}",
        std::process::id()
    ));
    let paths = Paths {
        application_dir: root.clone(),
        profile_dir: root.join("profile"),
        history_file: root.join("history.sqlite"),
        session_file: root.join("session.json"),
        download_history_file: root.join("downloads.json"),
        bookmarks_file: root.join("bookmarks.toml"),
        passport_file: root.join("passport.json"),
        config_file: root.join("config.toml"),
    };
    let storage = Arc::new(Storage::open(paths.clone()).expect("open isolated storage"));
    let registry = Arc::new(Mutex::new(BTreeMap::new()));

    let workers: Vec<_> = (0..WINDOWS)
        .map(|window| {
            let storage = Arc::clone(&storage);
            let registry = Arc::clone(&registry);
            std::thread::spawn(move || {
                let window_id = 20_000 + window as u64;
                let destination_id = 20_000 + ((window + 1) % WINDOWS) as u64;
                for update in 0..UPDATES_PER_WINDOW {
                    let mut sessions = registry.lock().expect("session registry poisoned");
                    let mut source = sessions
                        .remove(&window_id)
                        .unwrap_or_else(|| Session::new(Vec::new(), 0));
                    Arc::make_mut(&mut source.tabs).push(Arc::new(SessionTab {
                        url: format!("https://window-{window}-update-{update}.example/"),
                        title: format!("Window {window} update {update}"),
                        custom_title: None,
                        pinned_page: None,
                        favicon: None,
                    }));
                    let destination = sessions
                        .entry(destination_id)
                        .or_insert_with(|| Session::new(Vec::new(), 0));
                    Arc::make_mut(&mut destination.tabs)
                        .push(Arc::make_mut(&mut source.tabs).remove(0));
                    if update % 11 == 0 {
                        Arc::make_mut(&mut destination.tabs)
                            .append(Arc::make_mut(&mut source.tabs));
                    } else {
                        sessions.insert(window_id, source);
                    }
                    storage
                        .save_sessions_for_launch(sessions.values().cloned().collect(), true)
                        .unwrap();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("window persistence worker completes");
    }

    let expected: Vec<_> = {
        let current = registry.lock().expect("session registry poisoned");
        storage
            .save_sessions_for_launch(current.values().cloned().collect(), true)
            .unwrap();
        current.values().cloned().collect()
    };
    storage
        .commit_merged_session(expected.clone())
        .expect("acknowledge final multi-window snapshot");
    storage
        .flush_on_close()
        .expect("drain all window snapshots");

    let restore_storage = Storage::open(paths.clone()).expect("reopen window snapshot");
    let restored = restore_storage
        .take_sessions()
        .expect("restore window snapshot");
    assert_eq!(restored, expected);
    let urls: Vec<_> = restored
        .iter()
        .flat_map(|session| session.tabs.iter().map(|tab| tab.url.as_str()))
        .collect();
    assert_eq!(urls.len(), WINDOWS * UPDATES_PER_WINDOW);
    assert_eq!(
        urls.iter().copied().collect::<HashSet<_>>().len(),
        urls.len()
    );

    let metrics = storage.queue_metrics();
    assert_eq!(metrics.queued, 0);
    assert!(metrics.peak_queued > 0);
    assert!(metrics.session_writes > 0);
    assert!(!metrics.worst_session_latency.is_zero());
    println!(
        "headless window churn: peak_queue={} session_writes={} worst_save_ms={:.2}",
        metrics.peak_queued,
        metrics.session_writes,
        metrics.worst_session_latency.as_secs_f64() * 1000.0,
    );

    drop(storage);
    drop(restore_storage);
    std::fs::remove_dir_all(root).expect("remove isolated stress profile");
}

#[test]
fn quitting_with_a_window_open_restores_its_tabs() {
    let _registry = super::session_registry_guard();
    fn storage_paths(label: &str) -> (std::path::PathBuf, Paths) {
        let id = NEXT_STORAGE_STRESS.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "elaris-session-lifecycle-{label}-{}-{id}",
            std::process::id()
        ));
        let paths = Paths {
            application_dir: root.clone(),
            profile_dir: root.join("profile"),
            history_file: root.join("history.sqlite"),
            session_file: root.join("session.json"),
            download_history_file: root.join("downloads.json"),
            bookmarks_file: root.join("bookmarks.toml"),
            passport_file: root.join("passport.json"),
            config_file: root.join("config.toml"),
        };
        (root, paths)
    }

    fn state_with_tabs(storage: &Arc<Storage>) -> (AppState, Session) {
        let mut state = AppState::new(Some("https://first.example/"));
        state.storage = Some(Arc::clone(storage));
        let first = state.browser.active_tab().expect("first tab exists").id();
        state
            .browser
            .open_tab("https://second.example/")
            .expect("open second tab");
        state
            .browser
            .open_tab("https://third.example/")
            .expect("open third tab");
        state.activate(first);
        let expected = state.session_snapshot();
        (state, expected)
    }

    let (normal_root, normal_paths) = storage_paths("quit");
    let normal_storage = Arc::new(Storage::open(normal_paths.clone()).expect("open storage"));
    let (mut normal_state, expected) = state_with_tabs(&normal_storage);
    crate::app::shut_down(&mut normal_state, &mut Tx::default());
    forget_registered(normal_state.window_id);
    drop(normal_state);
    drop(normal_storage);

    let restored_storage = Storage::open(normal_paths).expect("reopen storage after quit");
    assert_eq!(restored_storage.take_sessions(), Some(vec![expected]));
    drop(restored_storage);
    std::fs::remove_dir_all(normal_root).expect("remove normal quit profile");
}

fn closed_window_storage(label: &str) -> (std::path::PathBuf, Paths, Arc<Storage>) {
    let id = NEXT_STORAGE_STRESS.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "elaris-closed-poll-{label}-{}-{id}",
        std::process::id()
    ));
    let paths = Paths {
        application_dir: root.clone(),
        profile_dir: root.join("profile"),
        history_file: root.join("history.sqlite"),
        session_file: root.join("session.json"),
        download_history_file: root.join("downloads.json"),
        bookmarks_file: root.join("bookmarks.toml"),
        passport_file: root.join("passport.json"),
        config_file: root.join("config.toml"),
    };
    let storage = Arc::new(Storage::open(paths.clone()).expect("open storage"));
    (root, paths, storage)
}

fn window_with_tabs(storage: &Arc<Storage>, prefix: &str) -> AppState {
    let mut state = AppState::new(Some(&format!("https://{prefix}-a.example/")));
    state.storage = Some(Arc::clone(storage));
    state
        .browser
        .open_tab(&format!("https://{prefix}-b.example/"))
        .expect("open second tab");
    state.persist_session_if_changed();
    state
}

/// Drops a window's registry entry without writing, so one test's windows never reach the next.
fn forget_registered(id: u64) {
    crate::profiles::ProfileShared::for_test_window()
        .sessions()
        .remove(id);
}

fn restored_urls(paths: &Paths) -> (bool, Vec<String>) {
    let raw = std::fs::read_to_string(&paths.session_file).expect("read session file");
    let file: serde_json::Value = serde_json::from_str(&raw).expect("parse session file");
    let urls = file["windows"]
        .as_array()
        .expect("windows array")
        .iter()
        .flat_map(|window| window["tabs"].as_array().expect("tabs array"))
        .map(|tab| tab["url"].as_str().expect("tab url").to_owned())
        .collect();
    (file["restore_on_launch"] == true, urls)
}

fn registry_has(id: u64) -> bool {
    registered_session_is_empty(id).is_some()
}

fn registered_session_is_empty(id: u64) -> Option<bool> {
    crate::profiles::ProfileShared::for_test_window()
        .sessions()
        .get(id)
        .map(|session| session.tabs.is_empty())
}

fn assert_no_zero_tab_window(file: &serde_json::Value, raw: &str) {
    let windows = file["windows"].as_array().expect("windows array");
    assert!(
        windows
            .iter()
            .all(|w| !w["tabs"].as_array().expect("tabs array").is_empty()),
        "{raw}"
    );
}

/// Registers `id` as an open window, the way `queue_browser_window` does for a real one.
fn register_test_window(id: u64) {
    let app = elaris_ui::App::new(crate::app_spec(AppState::new_window, false))
        .init(AppState::new_window);
    let window = elaris_ui::open_window(elaris_ui::WindowSpec::from_app(
        format!("session-test-{id}"),
        app,
    ));
    crate::app::register_window(id, window);
}

#[test]
fn polling_a_closed_final_window_does_not_overwrite_the_closed_session() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("final");
    let mut state = window_with_tabs(&storage, "final-poll");
    crate::app::window_closed(&mut state, &mut Tx::default());
    // A hidden macOS host keeps polling after close, so the poll path runs on a closed window.
    state.persist_session_if_changed();
    storage.flush_on_close().expect("flush session writes");

    assert_ne!(registered_session_is_empty(state.window_id), Some(true));
    let raw = std::fs::read_to_string(&paths.session_file).expect("read session file");
    let file: serde_json::Value = serde_json::from_str(&raw).expect("parse session file");
    // The closed window's real tabs restore; it is never saved as an empty window.
    assert_eq!(file["restore_on_launch"], true, "{raw}");
    assert_no_zero_tab_window(&file, &raw);
    assert!(raw.contains("final-poll-a.example"), "{raw}");
    assert!(raw.contains("final-poll-b.example"), "{raw}");

    forget_registered(state.window_id);
    drop(state);
    drop(storage);
    std::fs::remove_dir_all(root).expect("remove closed poll profile");
}

#[test]
fn closing_the_final_window_then_quitting_restores_it() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("restore-a");
    let mut a = window_with_tabs(&storage, "restore-a");
    // Linux runs on_close before quitting() is true, then the app shuts down.
    crate::app::window_closed(&mut a, &mut Tx::default());
    storage.flush_on_close().expect("flush after close");
    assert!(restored_urls(&paths).0, "the close write already restores");
    crate::app::shut_down(&mut a, &mut Tx::default());
    storage.flush_on_close().expect("flush session writes");
    drop(storage);

    let reopened = Storage::open(paths.clone()).expect("reopen storage");
    let sessions = reopened.take_sessions().expect("restore_on_launch is true");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].tabs.len(), 2);
    let mut restored = AppState::new(None);
    restored.settings.set_startup(StartupMode::BlankWindow);
    restored.open_start_page(None, sessions.first());
    assert!(restored.browser.tabs().is_empty());
    restored.settings.set_startup(StartupMode::RestoreSession);
    restored.open_start_page(None, sessions.first());
    assert_eq!(restored.session_snapshot(), sessions[0]);
    drop(reopened);
    let (restore, urls) = restored_urls(&paths);
    assert!(restore);
    assert!(urls.contains(&"https://restore-a-a.example/".to_owned()));
    assert!(urls.contains(&"https://restore-a-b.example/".to_owned()));

    forget_registered(a.window_id);
    drop((a, restored));
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn a_later_window_with_tabs_replaces_the_last_closed_window() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("replace");
    let mut a = window_with_tabs(&storage, "replace-a");
    crate::app::window_closed(&mut a, &mut Tx::default());
    assert!(registry_has(a.window_id));
    let mut b = AppState::new_window();
    b.storage = Some(Arc::clone(&storage));
    b.persist_session();
    assert!(
        registry_has(a.window_id),
        "B's placeholder keeps the closed A"
    );
    let tab = b.browser.active_tab().unwrap().id();
    b.browser.navigate(tab, "replace-b.example").unwrap();
    b.persist_session();
    assert!(
        !registry_has(a.window_id),
        "B's real page evicts the closed A"
    );

    crate::app::shut_down(&mut b, &mut Tx::default());
    drop(storage);
    let (restore, urls) = restored_urls(&paths);
    assert!(restore);
    assert!(urls.iter().any(|url| url.contains("replace-b")), "{urls:?}");
    assert!(
        !urls.iter().any(|url| url.contains("replace-a")),
        "{urls:?}"
    );

    forget_registered(b.window_id);
    drop((a, b));
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn a_later_window_without_tabs_does_not_evict_the_last_closed_window() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("keep");
    let mut a = window_with_tabs(&storage, "keep-a");
    crate::app::window_closed(&mut a, &mut Tx::default());
    storage.flush_on_close().expect("flush after close");
    assert!(restored_urls(&paths).0, "closing A leaves restore on");
    let mut b = AppState::new(None);
    b.storage = Some(Arc::clone(&storage));
    assert!(b.browser.tabs().is_empty());
    b.persist_session();
    assert!(registry_has(a.window_id), "a tabless window keeps A");
    crate::app::shut_down(&mut b, &mut Tx::default());
    drop(storage);

    let raw = std::fs::read_to_string(&paths.session_file).expect("read session file");
    let file: serde_json::Value = serde_json::from_str(&raw).expect("parse session file");
    assert_eq!(file["restore_on_launch"], true, "{raw}");
    assert_no_zero_tab_window(&file, &raw);
    assert!(raw.contains("keep-a-a.example"), "{raw}");

    forget_registered(a.window_id);
    forget_registered(b.window_id);
    drop((a, b));
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn a_transfer_save_with_tabs_evicts_the_last_closed_window() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("transfer");
    let mut a = window_with_tabs(&storage, "transfer-a");
    crate::app::window_closed(&mut a, &mut Tx::default());
    assert!(registry_has(a.window_id));

    // B's first save with tabs arrives through a transfer, not store_window_session.
    let mut b = AppState::new(Some("https://transfer-b.example/"));
    b.storage = Some(Arc::clone(&storage));
    b.persist_transfer(u64::MAX, &Session::new(Vec::new(), 0))
        .expect("persist transfer");
    assert!(
        !registry_has(a.window_id),
        "the transfer evicts the closed A"
    );
    storage.flush_on_close().expect("flush");
    let (restore, urls) = restored_urls(&paths);
    assert!(restore);
    assert!(
        !urls.iter().any(|url| url.contains("transfer-a")),
        "{urls:?}"
    );
    assert!(
        urls.iter().any(|url| url.contains("transfer-b")),
        "{urls:?}"
    );

    forget_registered(b.window_id);
    drop((a, b, storage));
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn a_blank_final_window_leaves_the_closed_window_tracked() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("blank-final");
    let mut a = window_with_tabs(&storage, "blank-a");
    crate::app::window_closed(&mut a, &mut Tx::default());
    // The Dock opens a tabless B, which stores a blank snapshot and is closed as the final window.
    let mut b = AppState::new(None);
    b.storage = Some(Arc::clone(&storage));
    assert!(b.browser.tabs().is_empty());
    b.persist_session();
    crate::app::window_closed(&mut b, &mut Tx::default());
    assert!(registry_has(a.window_id), "closing a blank B keeps A");
    assert!(!registry_has(b.window_id), "the blank B is not kept");
    storage.flush_on_close().expect("flush session writes");
    let (restore, urls) = restored_urls(&paths);
    assert!(restore);
    assert_eq!(
        urls,
        ["https://blank-a-a.example/", "https://blank-a-b.example/"],
        "after the blank B closes, the file holds only A"
    );

    let mut c = window_with_tabs(&storage, "blank-c");
    crate::app::shut_down(&mut c, &mut Tx::default());
    drop(storage);
    let raw = std::fs::read_to_string(&paths.session_file).expect("read session file");
    let file: serde_json::Value = serde_json::from_str(&raw).expect("parse session file");
    assert_eq!(file["restore_on_launch"], true, "{raw}");
    assert_no_zero_tab_window(&file, &raw);
    assert!(raw.contains("blank-c-a.example"), "{raw}");
    assert!(!raw.contains("blank-a"), "A was replaced by C: {raw}");

    forget_registered(c.window_id);
    drop((a, b, c));
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn an_automatic_blank_tab_does_not_evict_the_last_closed_window() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("auto-blank");
    let mut a = window_with_tabs(&storage, "auto-blank-a");
    crate::app::window_closed(&mut a, &mut Tx::default());
    let mut b = AppState::new_window();
    b.storage = Some(Arc::clone(&storage));
    let blank = b.session_snapshot();
    assert_eq!(
        blank.tabs[0].url,
        elaris_session::internal::InternalPage::NewTab.address()
    );
    assert!(!blank.has_restorable_tabs());
    let mut pinned_blank = blank.clone();
    pinned_blank.pinned.push(0);
    assert!(pinned_blank.has_restorable_tabs());
    let mut favourite_blank = blank.clone();
    favourite_blank.favourites.push(0);
    assert!(favourite_blank.has_restorable_tabs());
    let empty = Session::new(
        vec![SessionTab {
            url: String::new(),
            title: String::new(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    assert!(!empty.has_restorable_tabs());
    b.persist_session();
    assert!(registry_has(a.window_id), "a blank tab keeps A");
    b.persist_transfer(u64::MAX, &blank)
        .expect("persist transfer");
    assert!(registry_has(a.window_id), "a blank transfer keeps A");
    assert!(
        !registry_has(b.window_id),
        "a blank destination is not restored beside A"
    );
    assert!(
        !registry_has(u64::MAX),
        "a blank source is not restored beside A"
    );
    crate::app::shut_down(&mut b, &mut Tx::default());
    drop(storage);

    let (restore, urls) = restored_urls(&paths);
    assert!(restore);
    assert!(
        urls.iter().any(|url| url.contains("auto-blank-a-a")),
        "{urls:?}"
    );
    assert!(
        urls.iter().any(|url| url.contains("auto-blank-a-b")),
        "{urls:?}"
    );

    forget_registered(a.window_id);
    forget_registered(b.window_id);
    drop((a, b));
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn a_final_window_holding_only_a_blank_tab_is_not_kept() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("blank-tab-final");
    let b = AppState::new(None);
    let blank = Session::new(
        vec![SessionTab {
            url: "about:blank".to_owned(),
            title: String::new(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    crate::app::store_window_session(&b.shared, b.window_id, blank, &storage);
    assert!(
        registry_has(b.window_id),
        "with no closed window, a blank window is saved"
    );
    crate::app::save_closed_final_session(&b.shared, b.window_id, &storage);
    assert!(
        !registry_has(b.window_id),
        "a final window holding only a blank tab is not kept as the last closed window"
    );
    storage.flush_on_close().expect("flush session writes");
    drop(storage);

    let (_, urls) = restored_urls(&paths);
    assert!(urls.is_empty(), "{urls:?}");

    forget_registered(b.window_id);
    std::fs::remove_dir_all(root).expect("remove profile");
}

#[test]
fn polling_a_closed_window_keeps_it_out_of_a_multi_window_session() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("multi");
    let mut kept = window_with_tabs(&storage, "kept-poll");
    let mut closed = window_with_tabs(&storage, "closed-poll");
    register_test_window(kept.window_id);
    register_test_window(closed.window_id);
    crate::app::window_closed(&mut closed, &mut Tx::default());
    assert_eq!(
        registered_session_is_empty(closed.window_id),
        None,
        "closing one of several windows removes its session"
    );
    closed.persist_session_if_changed();
    kept.persist_session();
    storage.flush_on_close().expect("flush session writes");

    assert_eq!(registered_session_is_empty(closed.window_id), None);
    let raw = std::fs::read_to_string(&paths.session_file).expect("read session file");
    let file: serde_json::Value = serde_json::from_str(&raw).expect("parse session file");
    let urls: Vec<&str> = file["windows"]
        .as_array()
        .expect("windows array")
        .iter()
        .flat_map(|window| window["tabs"].as_array().expect("tabs array"))
        .map(|tab| tab["url"].as_str().expect("tab url"))
        .collect();
    assert!(urls.contains(&"https://kept-poll-a.example/"), "{raw}");
    assert!(urls.contains(&"https://kept-poll-b.example/"), "{raw}");
    assert!(!urls.iter().any(|url| url.contains("closed-poll")), "{raw}");
    assert_eq!(file["restore_on_launch"], true, "{raw}");
    assert_no_zero_tab_window(&file, &raw);

    crate::app::unregister_window(kept.window_id);
    crate::app::remove_window_session(&kept.shared, kept.window_id, &storage);
    drop(kept);
    drop(closed);
    drop(storage);
    std::fs::remove_dir_all(root).expect("remove closed poll profile");
}

#[test]
fn split_session_restores_placement_ratio_and_focused_tab() {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    state
        .browser
        .move_tab_to(third, TabSection::Favourite, 0)
        .unwrap();
    state.browser.place_split(second, 0);
    state.browser.set_viewport([1008.0, 600.0]);
    state.browser.resize_split(0, 625.0);
    state.activate(first);

    let json = serde_json::to_string(&state.session_snapshot()).unwrap();
    let session: Session = serde_json::from_str(&json).unwrap();
    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    let split = restored.browser.split.unwrap();
    let left = restored.browser.tab(split.panes[0].unwrap()).unwrap();
    let right = restored.browser.tab(split.panes[1].unwrap()).unwrap();
    assert_eq!(left.url, "https://two.example");
    assert_eq!(right.url, "https://one.example");
    assert_eq!(split.dividers[0], 0.625);
    assert_eq!(restored.browser.focused_side(), 1);
    assert_eq!(restored.session_snapshot(), session);
}

#[test]
fn split_session_keeps_its_group_when_a_nonmember_tab_is_active() {
    let mut state = AppState::new(Some("one.example"));
    let left = state.browser.active_tab().unwrap().id();
    let right = state.browser.open_tab("two.example").unwrap();
    let other = state.browser.open_tab("three.example").unwrap();
    state.browser.place_split(left, 0);
    state.browser.place_split(right, 1);
    state.activate(other);

    let session = state.session_snapshot();
    let mut restored = AppState::new(None);
    restored.restore_session(&session);

    let restored_other = restored.browser.active_tab().unwrap().id();
    assert_ne!(restored_other, other);
    assert_eq!(
        restored.browser.tab(restored_other).unwrap().url,
        "https://three.example"
    );
    let split = restored.browser.split.unwrap();
    let left = split.panes[0].unwrap();
    let right = split.panes[1].unwrap();
    assert_eq!(
        restored.browser.tab(left).unwrap().url,
        "https://one.example"
    );
    assert_eq!(
        restored.browser.tab(right).unwrap().url,
        "https://two.example"
    );
    restored.activate(right);
    assert_eq!(restored.browser.visible_tabs(), [Some(left), Some(right)]);
}

#[test]
fn every_split_and_a_blank_page_survive_a_restart() {
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    let four = state.browser.open_tab("four.example").unwrap();
    state.browser.place_split(one, 0);
    state.browser.place_split(two, 1);
    state.activate(three);
    state.browser.place_split(four, 1);
    state.browser.show_no_tab();

    let session = state.session_snapshot();
    assert!(session.blank);
    assert_eq!(session.parked_splits.len(), 2);
    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    assert_eq!(restored.browser.active_tab().map(|tab| tab.id()), None);

    let url = |state: &AppState, id: TabId| state.browser.tab(id).unwrap().url.clone();
    for pair in [
        ["https://one.example", "https://two.example"],
        ["https://three.example", "https://four.example"],
    ] {
        let tab = restored
            .browser
            .tabs()
            .iter()
            .find(|tab| tab.url == pair[0])
            .unwrap()
            .id();
        restored.activate(tab);
        let shown: Vec<_> = restored
            .browser
            .visible_tabs()
            .into_iter()
            .flatten()
            .map(|id| url(&restored, id))
            .collect();
        assert_eq!(shown, pair);
    }
}

#[test]
fn a_split_arranged_by_hand_keeps_its_rows_across_a_restart() {
    use crate::browser::split::{PaneDrop, Split};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    state.browser.split = Split::of(&[one, two, three], 0.5);
    state.activate(one);
    assert!(state.browser.move_pane(2, 0, PaneDrop::Above));

    let session = state.session_snapshot();
    assert_eq!(session.split.as_ref().unwrap().rows, [1, 2]);
    let mut restored = AppState::new(None);
    restored.browser.split_view_limit = 3;
    restored.restore_session(&session);
    let split = restored.browser.split.unwrap();
    assert_eq!(split.row_ranges(), [0..1, 1..3]);
    let urls: Vec<_> = split
        .tabs()
        .map(|id| restored.browser.tab(id).unwrap().url.clone())
        .collect();
    assert_eq!(
        urls,
        [
            "https://three.example",
            "https://one.example",
            "https://two.example"
        ]
    );
}

#[test]
fn split_picker_can_cancel_and_select_an_existing_tab_by_keyboard() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    state
        .browser
        .move_tab_to(third, TabSection::Favourite, 0)
        .unwrap();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1000.0, 640.0),
        Env::new(false, 1.0),
    );
    let open = |state: &mut AppState, tx: &mut Tx| {
        state.begin_split_picker(first, 1);
        tx.focus(crate::ui::viewport::PICKER, false);
    };
    let key = |runtime: &mut Runtime<AppState>, key| {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
    };

    runtime.frame(0.0);
    runtime.update(open);
    runtime.frame(1.0 / 60.0);
    key(&mut runtime, Key::Escape);
    runtime.frame(2.0 / 60.0);
    assert!(runtime.state.browser.split.is_none());
    assert_eq!(runtime.state.browser.tabs().len(), 3);

    runtime.update(open);
    runtime.frame(3.0 / 60.0);
    runtime.frame(4.0 / 60.0);
    key(&mut runtime, Key::Down);
    runtime.frame(5.0 / 60.0);
    key(&mut runtime, Key::Enter);
    runtime.frame(6.0 / 60.0);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(second), Some(first)]
    );
    assert_eq!(runtime.state.browser.focused_side(), 0);
    assert_eq!(runtime.state.browser.tabs().len(), 3);
}
#[test]
fn dragging_the_current_tab_splits_it_with_the_last_used_tab_and_escape_cancels_a_preview() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let tab = state.browser.active_tab().unwrap().id();
    let other = state.browser.open_tab("two.example").unwrap();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.on_key = Some(crate::shortcuts::on_key);
    runtime.frame(0.0);
    let tab_key = format!("tab-{}", tab.raw());
    let [sx, sy, _, sh] = runtime
        .elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some(&tab_key))
        .unwrap()
        .rect;
    let start = [sx + 24.0, sy + sh / 2.0];
    let [x, y, w, h] = runtime
        .elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some(VIEWPORT))
        .unwrap()
        .rect;
    let target = [x + w * 0.75, y + h / 2.0];

    runtime.pointer_move(start[0], start[1]);
    runtime.pointer_down(start[0], start[1]);
    runtime.frame(0.0);
    runtime.pointer_move(target[0], target[1]);
    runtime.frame(1.0 / 60.0);
    assert_eq!(
        runtime.state.split_preview,
        Some(crate::ui::viewport::DropPreview::Side(1))
    );
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.pointer_up(target[0], target[1]);
    runtime.frame(2.0 / 60.0);
    assert_eq!(runtime.state.split_preview, None);
    assert!(runtime.state.browser.split.is_none());

    for dt in [0.006, 0.013, 0.019, 0.008].into_iter().cycle().take(100) {
        runtime.frame(dt);
    }
    assert!(runtime.state.tab_drag.visual().is_none());
    let [sx, sy, _, sh] = runtime.presented(&tab_key).unwrap().0;
    let start = [sx + 24.0, sy + sh / 2.0];
    runtime.pointer_move(start[0], start[1]);
    runtime.pointer_down(start[0], start[1]);
    runtime.frame(1.0);
    runtime.pointer_move(target[0], target[1]);
    runtime.frame(1.0 + 1.0 / 60.0);
    runtime.pointer_up(target[0], target[1]);
    runtime.frame(1.0 + 2.0 / 60.0);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(other), Some(tab)]
    );
    assert!(!runtime.state.has_split_picker());
    assert_eq!(runtime.state.browser.tabs().len(), 2);
}
#[test]
fn sidebar_drag_retargets_the_preview_and_commits_without_reordering() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.on_key = Some(crate::shortcuts::on_key);
    runtime.frame(0.0);
    let node = |runtime: &Runtime<AppState>, key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap()
    };
    let [x, y, _, h] = node(&runtime, &format!("tab-{}", second.raw())).rect;
    let start = [x + 24.0, y + h / 2.0];
    let [x, y, w, h] = node(&runtime, VIEWPORT).rect;
    let left = [x + w * 0.25, y + h / 2.0];
    let right = [x + w * 0.75, y + h / 2.0];

    runtime.pointer_move(start[0], start[1]);
    runtime.pointer_down(start[0], start[1]);
    runtime.frame(0.0);
    runtime.pointer_move(left[0], left[1]);
    runtime.frame(1.0 / 60.0);
    assert_eq!(
        runtime.state.split_preview,
        Some(crate::ui::viewport::DropPreview::Side(0))
    );
    assert!(runtime.state.browser.split.is_none());
    let source = node(&runtime, &format!("web-pane-{}", first.raw()));
    assert!(
        source.target[2] < source.rect[2] && source.rect[2] < w,
        "{:?} -> {:?}",
        source.rect,
        source.target
    );

    runtime.pointer_move(right[0], right[1]);
    runtime.frame(2.0 / 60.0);
    assert_eq!(
        runtime.state.split_preview,
        Some(crate::ui::viewport::DropPreview::Side(1))
    );
    runtime.pointer_up(right[0], right[1]);
    runtime.frame(3.0 / 60.0);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(first), Some(second)]
    );
    assert_eq!(runtime.state.browser.focused_side(), 1);
    assert_eq!(runtime.state.split_preview, None);
    assert_eq!(runtime.state.browser.tabs()[1].id(), second);

    runtime.set_system_reduced_motion(true);
    let [divider_x, divider_y, _, _] = node(&runtime, "split-divider").target;
    let pointer = [divider_x + 4.0, divider_y + 50.0];
    let distance = node(&runtime, VIEWPORT).target[2] - 300.0;
    runtime.frame(4.0 / 60.0);
    runtime.pointer_down(pointer[0], pointer[1]);
    runtime.pointer_move(pointer[0] - distance, pointer[1]);
    runtime.frame(5.0 / 60.0);
    runtime.pointer_up(pointer[0] - distance, pointer[1]);
    runtime.frame(6.0 / 60.0);
    assert!((node(&runtime, VIEWPORT).rect[2] - 300.0).abs() < 1.0);
    let [right_x, right_y, _, _] = node(&runtime, "right-page-viewport").rect;
    runtime.pointer_down(right_x + 10.0, right_y + 10.0);
    runtime.pointer_up(right_x + 10.0, right_y + 10.0);
    runtime.frame(7.0 / 60.0);
    assert_eq!(runtime.state.browser.focused_side(), 1);
    let [left_x, left_y, _, _] = node(&runtime, VIEWPORT).rect;
    runtime.pointer_down(left_x + 10.0, left_y + 10.0);
    runtime.pointer_up(left_x + 10.0, left_y + 10.0);
    runtime.frame(8.0 / 60.0);
    assert_eq!(runtime.state.browser.focused_side(), 0);
}
#[test]
fn session_restoration_keeps_tab_order_and_active_tab() {
    let mut state = AppState::new(None);
    let session = Session::new(
        vec![
            SessionTab {
                url: "https://one.example/".into(),
                title: "One".into(),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            },
            SessionTab {
                url: "https://two.example/".into(),
                title: "Two".into(),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            },
            SessionTab {
                url: "https://three.example/".into(),
                title: "Three".into(),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            },
        ],
        1,
    );

    state.restore_session(&session);

    let tabs = state.browser.tabs();
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs[0].url, "https://one.example/");
    assert_eq!(tabs[1].url, "https://two.example/");
    assert_eq!(tabs[2].url, "https://three.example/");
    assert_eq!(
        state.browser.active_tab().unwrap().url,
        "https://two.example/"
    );
    assert_eq!(
        state.browser.recent_tabs(),
        [tabs[1].id(), tabs[0].id(), tabs[2].id()]
    );
    state.browser.activate_tab(tabs[1].id());
    let tabs = state.browser.tabs();
    assert_eq!(
        state.browser.recent_tabs(),
        [tabs[1].id(), tabs[0].id(), tabs[2].id()]
    );
    assert!(tabs[0].engine.deferred_load);
    assert!(!tabs[1].engine.deferred_load);
    assert!(tabs[2].engine.deferred_load);
}
#[test]
fn restoring_an_empty_session_does_not_create_a_blank_tab() {
    let mut state = AppState::new(None);
    state.restore_session(&Session::new(Vec::new(), 0));
    assert!(state.browser.tabs().is_empty());
    assert!(!state.omnibox.open);
}
#[test]
fn a_window_with_no_active_tab_snapshots_and_restores_blank() {
    let mut state = AppState::new(Some("one.example"));
    state.browser.open_tab("two.example").unwrap();
    state.browser.show_no_tab();
    let session = state.session_snapshot();
    assert!(session.blank);
    assert_eq!(session.tabs.len(), 2);
    assert!(
        serde_json::to_string(&session)
            .unwrap()
            .contains("\"blank\":true"),
        "blank is written only when the window shows no tab"
    );

    let shown = AppState::new(Some("one.example")).session_snapshot();
    assert!(!shown.blank);
    assert!(
        !serde_json::to_string(&shown).unwrap().contains("blank"),
        "a shown window writes no blank flag"
    );

    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    assert_eq!(restored.browser.tabs().len(), 2);
    assert!(restored.browser.active_tab().is_none());
    assert!(
        restored
            .browser
            .tabs()
            .iter()
            .all(|tab| tab.engine.deferred_load),
        "a blank window restores every tab deferred"
    );
    assert_eq!(restored.session_snapshot(), session);
}
#[test]
fn unsent_omnibox_text_is_not_part_of_the_session() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    state
        .omnibox
        .input
        .replace_text("typed but not submitted".to_owned());
    assert!(state.session_snapshot().tabs.is_empty());
}
#[test]
fn session_snapshot_keeps_order_and_active_index() {
    let mut state = AppState::new(Some("one.example"));
    state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    state.activate(third);

    let session = state.session_snapshot();

    assert_eq!(session.tabs[0].url, "https://one.example");
    assert_eq!(session.tabs[1].url, "https://two.example");
    assert_eq!(session.tabs[2].url, "https://three.example");
    assert_eq!(session.active_tab, 2);
}
#[test]
fn a_committed_reorder_is_saved_in_order_without_changing_the_active_tab() {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    state.activate(second);

    state
        .commit_tab_move(first, TabSection::Regular, 2)
        .unwrap();

    assert_eq!(
        state.browser.tabs().iter().map(Tab::id).collect::<Vec<_>>(),
        [second, third, first]
    );
    assert_eq!(state.browser.active_tab().map(Tab::id), Some(second));
    let session = state.session_snapshot();
    assert_eq!(
        session
            .tabs
            .iter()
            .map(|tab| tab.url.as_str())
            .collect::<Vec<_>>(),
        [
            "https://two.example",
            "https://three.example",
            "https://one.example"
        ]
    );
    assert_eq!(session.active_tab, 0);
}

#[test]
fn a_saved_split_over_the_pane_limit_restores_its_last_panes_as_normal_tabs() {
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    state.set_split_view_limit(3);
    state.browser.place_split(one, 0);
    state.browser.place_split(two, 1);
    state.browser.place_split(three, 2);
    state.activate(two);
    let session = state.session_snapshot();
    assert_eq!(session.split.as_ref().unwrap().additional, [2]);

    let mut restored = AppState::new(None);
    restored.set_split_view_limit(2);
    restored.restore_session(&session);
    let url = |id: TabId| restored.browser.tab(id).unwrap().url.clone();
    let split = restored.browser.split.unwrap();
    assert_eq!(
        split.tabs().map(url).collect::<Vec<_>>(),
        ["https://one.example", "https://two.example"]
    );
    assert_eq!(restored.browser.tabs().len(), 3);
    assert_eq!(restored.browser.tabs()[2].url, "https://three.example");
    assert!(
        restored
            .session_snapshot()
            .split
            .unwrap()
            .additional
            .is_empty()
    );
}

#[test]
fn an_open_add_pane_picker_keeps_the_split_in_the_session() {
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    state.set_split_view_limit(3);
    state.browser.place_split(one, 0);
    state.browser.place_split(two, 1);
    assert!(state.browser.add_split_pane(false));

    let split = state.session_snapshot().split.unwrap();
    assert_eq!((split.left, split.right), (0, 1));
    assert!(split.additional.is_empty());
}

#[test]
fn dragging_the_second_divider_resizes_only_the_last_two_panes() {
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    state.set_split_view_limit(3);
    state.browser.place_split(one, 0);
    state.browser.place_split(two, 1);
    state.browser.place_split(three, 2);
    assert!(
        state
            .browser
            .move_pane(2, 1, crate::browser::split::PaneDrop::After)
    );
    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    let widths = |runtime: &Runtime<AppState>| {
        [one, two, three].map(|id| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(&format!("web-pane-{}", id.raw())))
                .unwrap()
                .rect[2]
        })
    };
    let before = widths(&runtime);
    let [x, y, w, h] = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("split-grid-divider-1"))
        .unwrap()
        .rect;
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    let revision = runtime.state.browser.session_revision();
    runtime.pointer_down(x, y);
    runtime.pointer_move(x + 60.0, y);
    runtime.frame(2.0 / 60.0);
    runtime.pointer_up(x + 60.0, y);
    runtime.frame(3.0 / 60.0);
    let after = widths(&runtime);
    assert_eq!(before[0], after[0]);
    assert!((after[1] - before[1] - 60.0).abs() <= 1.0);
    assert!((before[2] - after[2] - 60.0).abs() <= 1.0);
    assert_ne!(runtime.state.browser.session_revision(), revision);
}

#[test]
fn dragging_a_pane_by_its_grip_rearranges_the_split_and_escape_cancels() {
    use crate::browser::split::Split;
    use elaris_ui::{Env, Key, KeyEvent, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    let four = state.browser.open_tab("four.example").unwrap();
    state.set_split_view_limit(4);
    state.browser.split = Split::of(&[one, two, three, four], 0.5);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let pane = |runtime: &Runtime<AppState>, id: crate::tab::TabId| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&format!("web-pane-{}", id.raw())))
            .unwrap()
            .rect
    };
    let split = |runtime: &Runtime<AppState>| runtime.state.browser.split.unwrap();
    assert_eq!(split(&runtime).row_ranges(), [0..2, 2..4]);

    // A press beside the grip still reaches the page.
    let [x, y, _, _] = pane(&runtime, two);
    runtime.pointer_move(x + 20.0, y + 15.0);
    runtime.pointer_down(x + 20.0, y + 15.0);
    runtime.pointer_up(x + 20.0, y + 15.0);
    runtime.frame(0.5 / 60.0);
    assert_eq!(
        runtime.state.browser.active_tab().map(|tab| tab.id()),
        Some(two)
    );
    assert_eq!(runtime.state.pane_drag, None);

    // The grip shows once the pointer nears the top of pane three, and drags it beside two.
    let [x, y, w, _] = pane(&runtime, three);
    let grip = [x + w / 2.0, y + 15.0];
    runtime.pointer_move(grip[0], grip[1]);
    runtime.frame(1.0 / 60.0);
    assert_eq!(runtime.state.pane_grip, Some(2));
    runtime.pointer_down(grip[0], grip[1]);
    runtime.frame(2.0 / 60.0);
    let [x, y, w, h] = pane(&runtime, two);
    let edge = [x + w - 8.0, y + h / 2.0];
    runtime.pointer_move(edge[0], edge[1]);
    runtime.frame(3.0 / 60.0);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((1, crate::browser::split::PaneDrop::After))
    );
    runtime.pointer_up(edge[0], edge[1]);
    runtime.frame(4.0 / 60.0);
    assert_eq!(runtime.state.pane_drag, None);
    assert_eq!(split(&runtime).row_ranges(), [0..3, 3..4]);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(one), Some(two), Some(three), Some(four)]
    );

    // Escape puts a pane back where it was.
    for step in 5..60 {
        runtime.frame(f64::from(step) / 60.0);
    }
    let [x, y, w, _] = pane(&runtime, four);
    let grip = [x + w / 2.0, y + 15.0];
    runtime.pointer_move(grip[0], grip[1]);
    runtime.frame(1.0);
    runtime.pointer_down(grip[0], grip[1]);
    runtime.frame(1.0 + 1.0 / 60.0);
    let [x, y, w, h] = pane(&runtime, one);
    let middle = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(middle[0], middle[1]);
    runtime.frame(1.0 + 2.0 / 60.0);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((0, crate::browser::split::PaneDrop::Swap))
    );
    let swap = format!(
        "Swap with {}",
        runtime.state.browser.tab(one).unwrap().label()
    );
    assert!(
        runtime
            .elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(swap.as_str()))
    );
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.pointer_up(middle[0], middle[1]);
    runtime.frame(1.0 + 3.0 / 60.0);
    assert_eq!(runtime.state.pane_drag, None);
    assert_eq!(split(&runtime).row_ranges(), [0..3, 3..4]);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(one), Some(two), Some(three), Some(four)]
    );
}

#[test]
fn a_dragged_pane_never_shows_the_tab_that_slides_into_its_place() {
    use crate::browser::split::Split;
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    state.set_split_view_limit(3);
    state.browser.split = Split::of(&[one, two, three], 0.5);
    state.browser.activate_tab(two);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let [x, y, w, h] = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&format!("web-pane-{}", two.raw())))
        .unwrap()
        .rect;
    let grip = [x + w / 2.0, y + 15.0];
    runtime.pointer_move(grip[0], grip[1]);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_down(grip[0], grip[1]);
    runtime.frame(2.0 / 60.0);
    runtime.pointer_move(grip[0] + 20.0, y + h / 2.0);
    runtime.frame(3.0 / 60.0);
    assert!(runtime.state.pane_drag.is_some());

    // Closing the pane before it shifts two into its slot and three into two's.
    runtime.state.browser.close_tab(one);
    runtime.invalidate();
    let label = runtime.state.browser.tab(three).unwrap().label().to_owned();
    for frame in 4..8 {
        runtime.frame(f64::from(frame) / 60.0);
        let card = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("pane-drag-card"));
        let shows_three = card.is_some_and(|card| {
            runtime.elements().into_iter().any(|element| {
                element.path.starts_with(&card.path) && element.text.as_deref() == Some(&label)
            })
        });
        assert!(!shows_three, "the card shows three in frame {frame}");
        assert!(
            runtime.elements().iter().all(
                |element| element.exiting || element.key.as_deref() != Some("pane-drag-source")
            ),
            "the preview dims three's pane in frame {frame}"
        );
    }
}

#[test]
fn stacked_split_rows_fill_the_split_height() {
    use crate::browser::split::Split;
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    state.set_split_view_limit(3);
    let mut split = Split::of(&[one, two, three], 0.5).unwrap();
    split.rows = Some(std::array::from_fn(|index| index as u8));
    state.browser.split = Some(split);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    // Some heights give whole-pixel rows whose shares of the total sum to just under one.
    for height in 200..260 {
        runtime.set_viewport((1040.0, height as f32), 1.0);
        for _ in 0..4 {
            runtime.frame(0.0);
        }
        let split = runtime.state.browser.split.unwrap();
        let elements = runtime.elements();
        let (drawn, expected) = (0..3).fold((0.0, 0.0), |(drawn, expected), row| {
            let key = format!("split-grid-row-{row}");
            let rect = elements
                .iter()
                .find(|element| element.key.as_deref() == Some(&key))
                .unwrap()
                .rect;
            (
                drawn + rect[3],
                expected + split.pane_rect(runtime.state.split_rect, row)[3],
            )
        });
        assert!(
            (drawn - expected).abs() < 0.5,
            "the rows fill {drawn} of {expected} points in a {height} window"
        );
    }
}

#[test]
fn keyboard_focus_follows_the_page_a_swap_moves() {
    use crate::browser::split::Split;
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    state.browser.split = Split::of(&[one, two], 0.5);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let pane = |runtime: &Runtime<AppState>, id: TabId| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&format!("web-pane-{}", id.raw())))
            .unwrap()
            .rect
    };
    let focused = |runtime: &Runtime<AppState>| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    };

    let [x, y, w, _] = pane(&runtime, one);
    runtime.pointer_move(x + 20.0, y + 15.0);
    runtime.pointer_down(x + 20.0, y + 15.0);
    runtime.pointer_up(x + 20.0, y + 15.0);
    runtime.frame(1.0 / 60.0);
    assert_eq!(
        focused(&runtime).as_deref(),
        Some(crate::ui::viewport::focus_key(&runtime.state.browser))
    );
    let grip = [x + w / 2.0, y + 15.0];
    runtime.pointer_move(grip[0], grip[1]);
    runtime.frame(2.0 / 60.0);
    runtime.pointer_down(grip[0], grip[1]);
    runtime.frame(3.0 / 60.0);
    let [x, y, w, h] = pane(&runtime, two);
    let middle = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(middle[0], middle[1]);
    runtime.frame(4.0 / 60.0);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((1, crate::browser::split::PaneDrop::Swap))
    );
    runtime.pointer_up(middle[0], middle[1]);
    runtime.frame(5.0 / 60.0);
    assert_eq!(runtime.state.browser.visible_tabs(), [Some(two), Some(one)]);
    assert_eq!(runtime.state.browser.active_tab().unwrap().id(), one);
    assert_eq!(
        focused(&runtime).as_deref(),
        Some(crate::ui::viewport::focus_key(&runtime.state.browser))
    );
}

#[test]
fn a_pane_drop_lands_only_on_the_split_and_layout_it_was_aimed_at() {
    use crate::browser::split::Split;
    use elaris_ui::{Env, Runtime};

    let start = |runtime: &mut Runtime<AppState>, from: TabId, onto: TabId, fraction: f32| {
        let rect = |runtime: &Runtime<AppState>, id: TabId| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(&format!("web-pane-{}", id.raw())))
                .unwrap()
                .rect
        };
        let [x, y, w, _] = rect(runtime, from);
        let grip = [x + w / 2.0, y + 15.0];
        runtime.pointer_move(grip[0], grip[1]);
        runtime.frame(1.0 / 60.0);
        runtime.pointer_down(grip[0], grip[1]);
        runtime.frame(2.0 / 60.0);
        let [x, y, w, h] = rect(runtime, onto);
        let point = [x + w * fraction, y + h / 2.0];
        runtime.pointer_move(point[0], point[1]);
        runtime.frame(3.0 / 60.0);
        point
    };

    // Another split comes on screen mid-drag: the drop must not rearrange it.
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    let four = state.browser.open_tab("four.example").unwrap();
    state.browser.split = Split::of(&[three, four], 0.5);
    state.browser.activate_tab(three);
    state.browser.park_split();
    state.browser.split = Split::of(&[one, two], 0.5);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let point = start(&mut runtime, one, two, 0.5);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((1, crate::browser::split::PaneDrop::Swap))
    );
    runtime.state.browser.activate_tab(three);
    runtime.frame(4.0 / 60.0);
    runtime.pointer_up(point[0], point[1]);
    runtime.frame(5.0 / 60.0);
    assert_eq!(runtime.state.pane_drag, None);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(three), Some(four)]
    );

    // The window shrinks mid-drag, so the pointer no longer means the drop the preview showed.
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    state.browser.split = Split::of(&[one, two], 0.5);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let point = start(&mut runtime, two, one, 0.2);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((0, crate::browser::split::PaneDrop::Before))
    );
    runtime.set_viewport((760.0, 640.0), 1.0);
    runtime.frame(4.0 / 60.0);
    runtime.pointer_up(point[0], point[1]);
    runtime.frame(5.0 / 60.0);
    assert_eq!(runtime.state.pane_drag, None);
    assert_eq!(runtime.state.browser.visible_tabs(), [Some(one), Some(two)]);

    // The target pane closes mid-drag and the next tab slides into its slot under the pointer.
    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    let four = state.browser.open_tab("four.example").unwrap();
    state.set_split_view_limit(4);
    state.browser.split = Split::of(&[one, two, three, four], 0.5);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let point = start(&mut runtime, one, two, 0.5);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((1, crate::browser::split::PaneDrop::Swap))
    );
    runtime.state.browser.close_tab(two);
    runtime.frame(4.0 / 60.0);
    runtime.pointer_up(point[0], point[1]);
    runtime.frame(5.0 / 60.0);
    assert_eq!(runtime.state.pane_drag, None);
    assert_eq!(
        runtime.state.browser.visible_tabs(),
        [Some(one), Some(three), Some(four)]
    );
}

#[test]
fn a_pane_drop_is_dropped_when_the_split_shrinks_before_release() {
    use crate::browser::split::Split;
    use elaris_ui::{Env, Runtime};

    let mut state = AppState::new(Some("one.example"));
    let one = state.browser.active_tab().unwrap().id();
    let two = state.browser.open_tab("two.example").unwrap();
    let three = state.browser.open_tab("three.example").unwrap();
    state.set_split_view_limit(3);
    state.browser.split = Split::of(&[one, two, three], 0.5);
    state.browser.activate_tab(one);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1040.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let rect = |runtime: &Runtime<AppState>, id: TabId| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&format!("web-pane-{}", id.raw())))
            .unwrap()
            .rect
    };
    let [x, y, w, _] = rect(&runtime, three);
    let grip = [x + w / 2.0, y + 15.0];
    runtime.pointer_move(grip[0], grip[1]);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_down(grip[0], grip[1]);
    runtime.frame(2.0 / 60.0);
    let [x, y, w, h] = rect(&runtime, one);
    let point = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(point[0], point[1]);
    runtime.frame(3.0 / 60.0);
    assert_eq!(
        runtime.state.pane_drag.and_then(|drag| drag.target),
        Some((0, crate::browser::split::PaneDrop::Swap))
    );

    // A config reload trims the split, and the release runs before the view rebuilds.
    runtime.state.set_split_view_limit(2);
    runtime.pointer_up(point[0], point[1]);
    runtime.frame(4.0 / 60.0);
    assert_eq!(runtime.state.pane_drag, None);
    assert_eq!(runtime.state.browser.visible_tabs(), [Some(one), Some(two)]);
}

#[test]
fn a_parked_split_saves_and_restores_every_member() {
    let mut state = AppState::new(Some("one.example"));
    state.browser.split_view_limit = 4;
    let one = state.browser.active_tab().unwrap().id();
    state.browser.begin_split(one, 0);
    for (side, url) in ["two.example", "three.example", "four.example"]
        .into_iter()
        .enumerate()
    {
        let tab = state.browser.open_tab(url).unwrap();
        state.browser.place_split(tab, side + 1);
    }
    let other = state.browser.open_tab("five.example").unwrap();
    state.activate(other);
    state.browser.park_split();

    let session = state.session_snapshot();
    assert_eq!(session.parked_splits.len(), 1);
    assert_eq!(session.parked_splits[0].additional.len(), 2);
    let mut restored = AppState::new(None);
    restored.browser.split_view_limit = 4;
    restored.restore_session(&session);
    assert_eq!(restored.browser.parked_splits[0].tabs().count(), 4);
}

#[test]
fn closing_the_last_window_of_a_profile_keeps_its_tabs_while_another_profile_is_open() {
    let _registry = super::session_registry_guard();
    let root = tempfile::tempdir().unwrap();
    let profiles = crate::profiles::Profiles::open(Paths::for_profile_root(root.path())).unwrap();
    let work = profiles.create("Work").unwrap();
    let services = profiles.services(work).unwrap();
    let mut window = AppState::new_in(services.shared(), Some("https://work.example/"));
    window.storage = Some(Arc::clone(services.storage()));
    window._profile = Some(Arc::clone(&services));
    crate::app::registry::note_window_profile(window.window_id, work);
    let other = AppState::new(None);
    register_test_window(window.window_id);
    register_test_window(other.window_id);

    crate::app::window_closed(&mut window, &mut Tx::default());
    crate::app::unregister_window(other.window_id);
    services.storage().flush_on_close().unwrap();

    let (restore, urls) = restored_urls(services.paths());
    assert!(restore);
    assert_eq!(urls, ["https://work.example/"]);
}

#[test]
fn a_private_window_does_not_stop_the_last_normal_window_from_restoring() {
    let _registry = super::session_registry_guard();
    let (root, paths, storage) = closed_window_storage("private-remains");
    let mut normal = window_with_tabs(&storage, "private-remains");
    let mut private = AppState::new_private_window_with_url("https://secret.example/");
    private.storage = Some(Arc::clone(&storage));
    register_test_window(normal.window_id);
    register_test_window(private.window_id);

    crate::app::window_closed(&mut normal, &mut Tx::default());
    storage.flush_on_close().expect("flush session writes");
    let (restore, urls) = restored_urls(&paths);
    assert!(restore);
    assert!(urls.contains(&"https://private-remains-a.example/".to_owned()));
    assert!(urls.contains(&"https://private-remains-b.example/".to_owned()));
    let after_normal = std::fs::read_to_string(&paths.session_file).expect("read session file");
    let writes = storage.queue_metrics().session_writes;

    crate::app::window_closed(&mut private, &mut Tx::default());
    storage.flush_on_close().expect("flush session writes");
    assert_eq!(
        storage.queue_metrics().session_writes,
        writes,
        "closing a private window writes no session"
    );
    let after_private = std::fs::read_to_string(&paths.session_file).expect("read session file");
    assert_eq!(after_private, after_normal);
    assert!(!after_private.contains("secret.example"));

    forget_registered(normal.window_id);
    drop(storage);
    drop((normal, private));
    std::fs::remove_dir_all(root).expect("remove profile");
}

fn folder_state() -> (AppState, Vec<crate::tab::TabId>) {
    let mut state = AppState::new(Some("zero.example"));
    let mut tabs = vec![state.browser.active_tab().unwrap().id()];
    for index in 1..5 {
        tabs.push(state.browser.open_tab(&format!("{index}.example")).unwrap());
    }
    state
        .browser
        .move_tab_to(tabs[0], TabSection::Pinned, 0)
        .unwrap();
    state
        .browser
        .move_tab_to(tabs[1], TabSection::Pinned, 1)
        .unwrap();
    let pinned = state.browser.create_folder(&tabs[..2], "Pins").unwrap();
    state.browser.set_folder_collapsed(pinned, true);
    state.browser.create_folder(&tabs[3..5], "Work").unwrap();
    (state, tabs)
}

#[test]
fn a_restored_tab_on_screen_peeks_out_of_its_closed_folder() {
    let (mut state, tabs) = folder_state();
    state.browser.activate_tab(tabs[0]);
    let mut restored = AppState::new(None);
    restored.restore_session(&state.session_snapshot());
    let active = restored.browser.active_tab().unwrap().id();
    let hidden: Vec<bool> = restored
        .folder_outline(TabSection::Pinned)
        .into_iter()
        .filter(|line| matches!(line.kind, crate::browser::folders::LineKind::Tab(_)))
        .map(|line| line.hidden)
        .collect();
    assert_eq!(restored.browser.tabs()[0].id(), active);
    assert_eq!(hidden, [false, true]);
}

fn folder_names(state: &AppState) -> Vec<(String, bool, Vec<usize>)> {
    state
        .browser
        .folders()
        .iter()
        .map(|folder| {
            let members = state
                .browser
                .tabs()
                .iter()
                .enumerate()
                .filter(|(_, tab)| tab.folder() == Some(folder.id))
                .map(|(index, _)| index)
                .collect();
            (folder.name.clone(), folder.collapsed, members)
        })
        .collect()
}

#[test]
fn tab_folders_survive_a_restart() {
    let (state, _) = folder_state();
    let session = state.session_snapshot();
    let json = serde_json::to_string(&session).unwrap();
    let loaded: Session = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded, session);

    let mut restored = AppState::new(None);
    restored.restore_session(&loaded);
    assert_eq!(
        folder_names(&restored),
        [
            ("Pins".to_owned(), true, vec![0, 1]),
            ("Work".to_owned(), false, vec![3, 4]),
        ]
    );
    assert_eq!(restored.session_snapshot().folders, session.folders);

    let mut persistent = AppState::new(None);
    persistent.restore_persistent_tabs(&loaded);
    assert_eq!(
        folder_names(&persistent),
        [("Pins".to_owned(), true, vec![0, 1])],
        "a folder whose tabs were all skipped is not restored"
    );
}

#[test]
fn sessions_without_folders_write_and_read_none() {
    let state = AppState::new(Some("one.example"));
    let json = serde_json::to_string(&state.session_snapshot()).unwrap();
    assert!(!json.contains("folders"));
    let loaded: Session = serde_json::from_str(&json).unwrap();
    assert!(loaded.folders.is_empty());
}

#[test]
fn corrupt_folder_metadata_is_dropped_and_the_tabs_restore() {
    let (state, _) = folder_state();
    let mut json: serde_json::Value = serde_json::to_value(state.session_snapshot()).unwrap();
    json["folders"] = serde_json::json!([{ "name": 4, "tabs": "none" }]);
    let loaded: Session = serde_json::from_value(json).unwrap();
    assert!(loaded.folders.is_empty());

    let mut restored = AppState::new(None);
    restored.restore_session(&loaded);
    assert_eq!(restored.browser.tabs().len(), 5);
    assert!(restored.browser.folders().is_empty());
}

#[test]
fn restoring_folders_skips_positions_it_cannot_use() {
    let (state, _) = folder_state();
    let mut session = state.session_snapshot();
    session.folders = vec![
        elaris_session::SessionFolder {
            name: "Mixed".into(),
            collapsed: false,
            // A pin, an index past the end, and a regular tab.
            tabs: vec![1, 99, 2],
            parent: None,
            pinned: None,
            slot: None,
            space: None,
            icon: None,
            color: None,
        },
        elaris_session::SessionFolder {
            name: "Late".into(),
            collapsed: false,
            tabs: vec![2, 3],
            parent: None,
            pinned: None,
            slot: None,
            space: None,
            icon: None,
            color: None,
        },
        elaris_session::SessionFolder {
            name: "  ".into(),
            collapsed: false,
            tabs: vec![99],
            parent: None,
            pinned: None,
            slot: None,
            space: None,
            icon: None,
            color: None,
        },
    ];
    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    assert_eq!(restored.browser.tabs().len(), 5);
    assert_eq!(
        folder_names(&restored),
        [
            ("Mixed".to_owned(), false, vec![1]),
            ("Late".to_owned(), false, vec![3]),
        ],
        "a folder keeps its first run in one section, and a tab stays in the first folder naming it"
    );
}

#[test]
fn a_final_window_holding_only_empty_folders_survives_a_restart() {
    for section in [TabSection::Regular, TabSection::Pinned] {
        let _registry = super::session_registry_guard();
        let (root, paths, storage) = closed_window_storage("empty-folders");
        let mut a = AppState::new_window();
        a.storage = Some(Arc::clone(&storage));
        a.browser
            .create_empty_folder(section, None, "Later")
            .expect("empty folder");
        let session = a.session_snapshot();
        assert!(session.has_restorable_tabs(), "{section:?}");
        a.persist_session_if_changed();
        crate::app::window_closed(&mut a, &mut Tx::default());
        assert!(registry_has(a.window_id), "{section:?}");
        crate::app::shut_down(&mut a, &mut Tx::default());
        storage.flush_on_close().expect("flush session writes");
        drop(storage);

        let reopened = Storage::open(paths.clone()).expect("reopen storage");
        let sessions = reopened.take_sessions().expect("restore_on_launch is true");
        assert_eq!(sessions, std::slice::from_ref(&session), "{section:?}");
        let mut restored = AppState::new(None);
        restored.restore_session(&sessions[0]);
        assert_eq!(restored.session_snapshot().folders, session.folders);
        let mut persistent = AppState::new(None);
        persistent.restore_persistent_tabs(&sessions[0]);
        assert_eq!(
            persistent.browser.folders().len(),
            usize::from(section == TabSection::Pinned),
            "only a pinned folder comes back with the persistent tabs"
        );
        drop(reopened);

        forget_registered(a.window_id);
        drop((a, restored, persistent));
        std::fs::remove_dir_all(root).expect("remove profile");
    }
}

#[test]
fn an_empty_folder_makes_a_blank_session_restorable() {
    let mut state = AppState::new_window();
    assert!(!state.session_snapshot().has_restorable_tabs());
    state
        .browser
        .create_empty_folder(TabSection::Regular, None, "Later")
        .unwrap();
    assert!(state.session_snapshot().has_restorable_tabs());
}

#[test]
fn spaces_their_tabs_and_folders_survive_a_restart() {
    let mut state = AppState::new(Some("home.example"));
    let work = state
        .browser
        .create_space("Work", Some("blue".into()), None)
        .unwrap();
    state.browser.focus_space(work);
    let a = state.browser.open_tab("a.example").unwrap();
    let b = state.browser.open_tab("b.example").unwrap();
    state.browser.create_folder(&[a, b], "Pair").unwrap();
    let session = state.session_snapshot();
    let bytes = elaris_session::encode(&[session], true).unwrap();
    let session = elaris_session::decode(&bytes).unwrap().unwrap().remove(0);

    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    let browser = &restored.browser;
    assert_eq!(browser.spaces().len(), 2);
    assert_eq!(browser.active_space(), work);
    assert_eq!(browser.shown_tabs().len(), 2);
    assert_eq!(browser.folders().len(), 1);
    assert_eq!(browser.tabs().len(), 3);
    let mut restored = restored;
    restored
        .browser
        .focus_space(restored.browser.spaces().first());
    assert_eq!(restored.browser.shown_tabs().len(), 1);
    assert!(
        restored.browser.shown_tabs()[0]
            .url
            .contains("home.example")
    );
}

#[test]
fn a_session_without_spaces_restores_into_the_first() {
    let state = AppState::new(Some("home.example"));
    let session = state.session_snapshot();
    assert!(session.spaces.is_empty());
    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    assert_eq!(restored.browser.spaces().len(), 1);
    assert_eq!(restored.browser.shown_tabs().len(), 1);
}

#[test]
fn a_spaces_search_engine_survives_a_restart() {
    let mut state = AppState::new(Some("home.example"));
    let id = state.browser.create_space("Reading", None, None).unwrap();
    state
        .browser
        .set_space_search_engine(id, Some("brave".into()));
    let session = state.session_snapshot();

    let mut restored = AppState::new(None);
    restored.restore_session(&session);
    let space = restored.browser.spaces().get(id).unwrap();
    assert_eq!(space.search_engine.as_deref(), Some("brave"));
}
