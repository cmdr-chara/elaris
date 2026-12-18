// SPDX-License-Identifier: GPL-3.0-only

use super::history_cache::HISTORY_SEARCH_CACHE_LIMIT;
use super::session::{load_session, load_sessions, write_session_atomic, write_sessions_atomic};
use super::*;
use elaris_core::history::History;
use elaris_core::paths::Platform;
use elaris_session::{PinnedPage, Session, SessionFavicon, SessionTab};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

pub(super) struct TempDir(pub(super) PathBuf);

impl TempDir {
    pub(super) fn new() -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("elaris-storage-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create temporary storage directory");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn quit_cleanup_clears_selected_records_after_writes_without_removing_files() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    let storage = Storage::open(paths.clone()).unwrap();
    let database = History::open(&paths.history_file).unwrap();
    database
        .record_visit("https://example.test/", "Example")
        .unwrap();
    let downloaded_file = temp.0.join("download.pdf");
    fs::write(&downloaded_file, "download content").unwrap();
    fs::write(&paths.bookmarks_file, "bookmarks content").unwrap();
    storage
        .save_download_history("older queued history".into())
        .unwrap();
    storage.mark_quit_cleanup_pending().unwrap();

    storage.clear_on_quit(false, true).unwrap();
    assert_eq!(database.search("Example", 10).unwrap().len(), 1);
    assert!(
        elaris_core::download_history::load(&paths.download_history_file)
            .unwrap()
            .is_empty()
    );

    storage.clear_on_quit(true, false).unwrap();
    assert!(database.search("Example", 10).unwrap().is_empty());
    assert_eq!(
        fs::read_to_string(downloaded_file).unwrap(),
        "download content"
    );
    assert_eq!(
        fs::read_to_string(&paths.bookmarks_file).unwrap(),
        "bookmarks content"
    );
    let reopened = Storage::open(paths).unwrap();
    assert!(reopened.previous_quit_cleanup_incomplete());
    reopened.mark_quit_cleanup_complete().unwrap();
}

#[test]
fn launch_data_worker_notification_handles_a_late_listener() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    let storage = Storage::open(paths).expect("open isolated storage");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !storage.startup_data_ready() {
        assert!(
            std::time::Instant::now() < deadline,
            "storage worker finishes launch data loading"
        );
        std::thread::yield_now();
    }

    let (wake, notifications) = mpsc::channel();
    storage.set_notify(Arc::new(move || {
        let _ = wake.send(());
    }));

    notifications
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("installing a late listener wakes the UI for loaded launch data");
}

#[test]
fn queued_close_barrier_keeps_prior_writes_ordered_for_shutdown_flush() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    let storage = Storage::open(paths.clone()).expect("open isolated storage");
    storage
        .save_download_history("[]".to_owned())
        .expect("queue download history");
    storage
        .queue_close_flush()
        .expect("queue close barrier without waiting");
    storage
        .flush_on_close()
        .expect("wait for queued writes before shutdown");

    assert_eq!(
        fs::read_to_string(paths.download_history_file).expect("read saved download history"),
        "[]"
    );
}

#[test]
fn clearing_download_history_before_launch_data_is_applied_stays_cleared() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    paths.create_directories().unwrap();
    fs::write(
        &paths.download_history_file,
        r#"[{"filename":"file.zip","source_url":"https://example.com/file.zip","destination":"/tmp/file.zip","status":"completed","bytes_downloaded":10,"total_bytes":10,"error":null,"started_at":1700000000}]"#,
    )
    .expect("write existing download history");
    let storage = Storage::open(paths).expect("open isolated storage");
    storage.clear_startup_download_history(None);

    let data = storage
        .wait_startup_data()
        .expect("storage worker loads launch data");
    assert!(data.download_history.is_empty());
}

#[test]
fn history_worker_reports_failed_writes_and_refreshes_omnibox_after_success() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    paths.create_directories().unwrap();
    let database = rusqlite::Connection::open(&paths.history_file).unwrap();
    History::open(&paths.history_file)
        .unwrap()
        .record_visit("https://github.com/", "GitHub")
        .unwrap();
    database
        .execute_batch(
            "CREATE TRIGGER block_delete BEFORE DELETE ON history BEGIN
                SELECT RAISE(ABORT, 'test failure');
             END;",
        )
        .unwrap();
    let storage = Storage::open(paths.clone()).unwrap();
    let history = storage.history();
    history.request_search("github").unwrap();
    history.request_page(7, 1, "", None).unwrap();
    storage.flush_on_close().unwrap();
    assert!(
        matches!(history.take_events(7).as_slice(), [HistoryEvent::Page(7, 1, Ok(page))]
            if page.entries.len() == 1)
    );
    assert_eq!(history.search("github", 10).len(), 1);

    for operation in [
        HistoryMutation::Remove(vec!["https://github.com/".into()]),
        HistoryMutation::Clear,
    ] {
        history.mutate(7, operation).unwrap();
        storage.flush_on_close().unwrap();
        assert!(matches!(
            history.take_events(7).as_slice(),
            [HistoryEvent::Mutation(7, Err(_))]
        ));
        assert_eq!(history.recent(10).len(), 1);
        assert_eq!(history.search("github", 10).len(), 1);
    }

    database.execute_batch("DROP TRIGGER block_delete").unwrap();
    history
        .mutate(
            7,
            HistoryMutation::Remove(vec!["https://github.com/".into()]),
        )
        .unwrap();
    storage.flush_on_close().unwrap();
    assert!(matches!(
        history.take_events(7).as_slice(),
        [HistoryEvent::Mutation(7, Ok(HistoryMutation::Remove(_)))]
    ));
    assert!(history.search("github", 10).is_empty());
    assert!(history.frequent(10).is_empty());

    history
        .record_visit("https://github.com/", "GitHub")
        .unwrap();
    history
        .record_visit("https://example.org/", "Example")
        .unwrap();
    history.mutate(7, HistoryMutation::Clear).unwrap();
    history.request_page(7, 2, "github", None).unwrap();
    storage.flush_on_close().unwrap();
    assert!(matches!(history.take_events(7).as_slice(), [
            HistoryEvent::Mutation(7, Ok(HistoryMutation::Clear)), HistoryEvent::Page(7, 2, Ok(page))
        ] if page.entries.is_empty()));
    assert!(history.search("github", 10).is_empty());
    assert!(
        History::open(&paths.history_file)
            .unwrap()
            .recent(10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn shared_history_page_results_stay_with_the_requesting_window() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::Linux,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    let storage = Storage::open(paths).unwrap();
    let history = storage.history();
    history.record_visit("https://one.example/", "One").unwrap();
    history.record_visit("https://two.example/", "Two").unwrap();
    history.request_page(101, 1, "one", None).unwrap();
    history.request_page(202, 1, "two", None).unwrap();
    storage.flush_on_close().unwrap();

    let first = history.take_events(101);
    let second = history.take_events(202);
    assert!(
        matches!(first.as_slice(), [HistoryEvent::Page(101, 1, Ok(page))] if page.entries.len() == 1)
    );
    assert!(
        matches!(second.as_slice(), [HistoryEvent::Page(202, 1, Ok(page))] if page.entries.len() == 1)
    );
}

#[test]
fn session_round_trips_order_and_active_tab() {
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
                favicon: Some(std::sync::Arc::new(SessionFavicon::new(
                    1,
                    1,
                    vec![1, 2, 3, 4],
                ))),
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
    let bytes = serde_json::to_vec(&session).unwrap();
    let encoded: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(encoded["tabs"][1]["favicon"]["rgba"], "01020304");
    let restored: Session = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.tabs[0].url, "https://one.example/");
    assert_eq!(restored.tabs[2].url, "https://three.example/");
    assert_eq!(restored.tabs[1].favicon, session.tabs[1].favicon);
    assert_eq!(restored.active_tab, 1);

    let legacy = serde_json::json!({
        "version": 4,
        "tabs": [{
            "url": "https://legacy.example/",
            "title": "Legacy",
            "favicon": {"width": 1, "height": 1, "rgba": [1, 2, 3, 4]}
        }],
        "active_tab": 0,
        "favourites": []
    });
    let restored: Session = serde_json::from_value(legacy).unwrap();
    assert_eq!(
        restored.tabs[0].favicon.as_ref().unwrap().rgba(),
        [1, 2, 3, 4]
    );
}

#[test]
fn session_round_trips_a_changed_favicon_without_changing_the_queued_save() {
    let temp = TempDir::new();
    let path = temp.0.join("session.json");
    let mut tab = crate::tab::Tab::new(
        crate::tab::TabId::from_raw(1),
        "https://icon.example/".into(),
    );
    let snapshot = |tab: &crate::tab::Tab| {
        Session::new(
            vec![SessionTab {
                url: tab.url.clone(),
                title: tab.title.clone(),
                favicon: tab.favicon_data.clone(),
                custom_title: None,
                pinned_page: None,
            }],
            0,
        )
    };
    let favicon = |rgba| {
        crate::engine::TabUpdate::Favicon(Some(elaris::engine_api::Favicon {
            width: 1,
            height: 1,
            rgba,
        }))
    };
    tab.update(favicon(vec![1, 2, 3, 4]));
    let queued = snapshot(&tab);
    write_session_atomic(&path, &queued).unwrap();
    assert_eq!(load_session(&path).unwrap().unwrap(), queued);

    tab.update(favicon(vec![255, 128, 16, 0]));
    let changed = snapshot(&tab);
    write_session_atomic(&path, &changed).unwrap();
    let encoded: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        encoded["windows"][0]["tabs"][0]["favicon"]["rgba"],
        "ff801000"
    );
    let restored = load_session(&path).unwrap().unwrap();
    assert_eq!(restored, changed);
    assert_eq!(
        restored.tabs[0].favicon.as_ref().unwrap().rgba(),
        [255, 128, 16, 0]
    );
    assert_eq!(
        serde_json::to_value(&queued).unwrap()["tabs"][0]["favicon"]["rgba"],
        "01020304"
    );
}

#[test]
fn session_metadata_keeps_internal_page_addresses() {
    let session = Session::new(
        vec![SessionTab {
            url: "elaris://settings".into(),
            title: "Settings".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    let bytes = serde_json::to_vec(&session).expect("serialize session");
    let restored: Session = serde_json::from_slice(&bytes).expect("restore session");
    assert_eq!(restored.tabs[0].url, "elaris://settings");
    assert_eq!(restored.tabs[0].title, "Settings");
}

#[test]
fn configuration_reload_runs_on_storage_worker_and_returns_typed_values() {
    let temp = TempDir::new();
    let data_dir = temp.0.join("data");
    let paths = Paths::resolve_with(
        Platform::Linux,
        Some(&data_dir),
        Some(Path::new("/home/tester")),
        None,
        None,
        None,
        false,
    )
    .expect("resolve isolated storage paths");
    let config_file = paths.config_file.clone();
    let storage = Storage::open(paths).expect("open isolated storage");
    let (wake, notifications) = mpsc::channel();
    storage.set_notify(Arc::new(move || {
        let _ = wake.send(());
    }));
    fs::write(
            &config_file,
            "[appearance]\ntheme = \"dark\"\n[search]\nengine = \"brave\"\n[downloads]\ndirectory = \"default\"\n[startup]\nmode = \"blank\"\n",
        )
        .expect("edit config file");
    storage
        .reload_configuration()
        .expect("queue asynchronous configuration reload");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let loaded = loop {
        notifications
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .expect("storage worker wakes the UI");
        if let Some(event) = storage.take_config_events().into_iter().next() {
            match event {
                ConfigEvent::Reloaded(result) => {
                    break result.expect("configuration reload succeeds");
                }
                ConfigEvent::Saved(_) => continue,
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "storage worker reloads config"
        );
    };
    assert!(loaded.issues.is_empty());
    assert_eq!(
        loaded.settings.search_engine,
        elaris_core::address::SearchEngine::Brave
    );
    assert_eq!(
        loaded.settings.startup,
        elaris_core::settings::StartupMode::BlankWindow
    );
}

#[test]
fn malformed_and_unsupported_sessions_fail_to_load() {
    let temp = TempDir::new();
    let path = temp.0.join("session.json");
    fs::write(&path, "not json").unwrap();
    assert_eq!(
        load_session(&path).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    fs::write(&path, r#"{"version":9,"tabs":[],"active_tab":0}"#).unwrap();
    assert_eq!(
        load_session(&path).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn closing_waits_for_the_latest_session_snapshot() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::Linux,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .expect("resolve isolated storage paths");
    let session_file = paths.session_file.clone();
    let storage = Storage::open(paths).expect("open isolated storage");
    let before = Session::new(
        vec![SessionTab {
            url: "about:blank".into(),
            title: "Closing tab".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    let after = Session::new(Vec::new(), 0);
    storage.save_session(before).expect("queue open tab");
    storage
        .save_session(after.clone())
        .expect("queue closed tab");
    storage.flush_on_close().expect("wait for queued writes");
    assert_eq!(
        load_session(&session_file).expect("read saved session"),
        Some(after)
    );
}

#[test]
fn immediate_shutdown_drains_snapshot_burst_and_restores_latest_state() {
    const SNAPSHOT_COUNT: usize = 192;

    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::Linux,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .expect("resolve isolated storage paths");
    let storage = Storage::open(paths.clone()).expect("open isolated storage");
    let expected = Session::new(
        vec![SessionTab {
            url: "https://last-before-quit.example/".into(),
            title: "Last intended session".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );

    for index in 0..SNAPSHOT_COUNT {
        storage
            .save_session(Session::new(
                vec![SessionTab {
                    url: format!("https://snapshot-{index}.example/"),
                    title: format!("Snapshot {index}"),
                    custom_title: None,
                    pinned_page: None,
                    favicon: None,
                }],
                0,
            ))
            .expect("queue session before immediate quit");
    }
    storage
        .save_session(expected.clone())
        .expect("queue final intended session");
    storage
        .flush_on_close()
        .expect("quit waits for the last session replacement");
    assert_eq!(storage.queue_metrics().queued, 0);
    drop(storage);

    let restored = Storage::open(paths)
        .expect("reopen storage after shutdown")
        .take_sessions();
    assert_eq!(restored, Some(vec![expected]));
}

#[test]
fn acknowledged_session_commit_is_a_snapshot_coalescing_barrier() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::Linux,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .expect("resolve isolated storage paths");
    let session_file = paths.session_file.clone();
    let storage = Storage::open(paths).expect("open isolated storage");
    let queued = Session::new(
        vec![SessionTab {
            url: "https://queued.example/".into(),
            title: "Queued snapshot".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    let committed = Session::new(
        vec![SessionTab {
            url: "https://committed.example/".into(),
            title: "Acknowledged snapshot".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    let after_commit = Session::new(
        vec![SessionTab {
            url: "https://after.example/".into(),
            title: "Later snapshot".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );

    storage
        .save_session(queued)
        .expect("queue ordinary snapshot");
    storage
        .commit_merged_session(vec![committed.clone()])
        .expect("wait for acknowledged snapshot");
    assert_eq!(
        load_sessions(&session_file).expect("read acknowledged snapshot"),
        Some(vec![committed])
    );

    storage
        .save_session(after_commit.clone())
        .expect("queue later snapshot");
    storage.flush_on_close().expect("drain later snapshot");
    assert_eq!(
        load_session(&session_file).expect("read final snapshot"),
        Some(after_commit)
    );
}

#[test]
fn mixed_storage_burst_preserves_latest_state_and_reports_queue_cost() {
    const BURST_SIZE: usize = 128;

    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::Linux,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .expect("resolve isolated storage paths");
    let session_file = paths.session_file.clone();
    let history_file = paths.history_file.clone();
    let storage = Storage::open(paths).expect("open isolated storage");

    storage
        .history()
        .request_search("burst.example")
        .expect("queue history search");
    let history_started = std::time::Instant::now();
    for index in 0..BURST_SIZE {
        storage
            .history()
            .record_visit(
                &format!("https://{index}.burst.example/"),
                &format!("Burst page {index}"),
            )
            .expect("queue history visit");
    }
    storage.flush_on_close().expect("drain history queue");
    let history_elapsed = history_started.elapsed();

    let sessions_started = std::time::Instant::now();
    for index in 0..BURST_SIZE {
        storage
            .save_session(Session::new(
                vec![SessionTab {
                    url: format!("https://{index}.burst.example/"),
                    title: format!("Snapshot {index}"),
                    custom_title: None,
                    pinned_page: None,
                    favicon: None,
                }],
                0,
            ))
            .expect("queue session snapshot");
    }
    storage.flush_on_close().expect("drain session queue");
    let sessions_elapsed = sessions_started.elapsed();

    assert_eq!(
        load_session(&session_file).expect("read final session"),
        Some(Session::new(
            vec![SessionTab {
                url: format!("https://{}.burst.example/", BURST_SIZE - 1),
                title: format!("Snapshot {}", BURST_SIZE - 1),
                custom_title: None,
                pinned_page: None,
                favicon: None,
            }],
            0,
        ))
    );
    assert_eq!(
        History::open(&history_file)
            .expect("open final history database")
            .recent(BURST_SIZE)
            .expect("read recorded history")
            .len(),
        BURST_SIZE
    );
    println!(
        "headless storage burst: {BURST_SIZE} visits {:?}, {BURST_SIZE} session snapshots {:?}",
        history_elapsed, sessions_elapsed
    );
}

#[test]
fn session_write_replaces_atomically_and_leaves_no_temporary_file() {
    let temp = TempDir::new();
    let path = temp.0.join("session.json");
    let session = Session::new(
        vec![SessionTab {
            url: "https://example.com/".into(),
            title: "Example".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    fs::write(&path, "old session").unwrap();
    write_session_atomic(&path, &session).unwrap();
    assert_eq!(load_session(&path).unwrap(), Some(session));
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
}

#[test]
fn multi_window_sessions_round_trip_and_legacy_single_sessions_still_load() {
    let temp = TempDir::new();
    let path = temp.0.join("session.json");
    let first = Session::new(
        vec![SessionTab {
            url: "https://first.example/".into(),
            title: "First".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    let second = Session::new(
        vec![SessionTab {
            url: "https://second.example/".into(),
            title: "Second".into(),
            custom_title: None,
            pinned_page: None,
            favicon: None,
        }],
        0,
    );
    write_sessions_atomic(&path, &[first.clone(), second.clone()], true).unwrap();
    assert_eq!(
        load_sessions(&path).unwrap(),
        Some(vec![first.clone(), second])
    );

    // A saved collection explicitly marked not to restore still stays closed.
    write_sessions_atomic(&path, std::slice::from_ref(&first), false).unwrap();
    assert!(load_sessions(&path).unwrap().is_none());

    fs::write(&path, r#"{"version":4,"tabs":[],"active_tab":0}"#).unwrap();
    assert_eq!(load_sessions(&path).unwrap().unwrap().len(), 1);
}

#[test]
fn empty_session_has_no_active_tab() {
    let session = Session::new(Vec::new(), 0);
    assert!(session.tabs.is_empty());
    assert_eq!(session.active_tab, 0);
    assert!(session.is_supported());
}

#[test]
fn version_4_pins_restore_as_pinned_tabs_and_save_their_pinned_page() {
    use crate::tab::TabSection;

    let temp = TempDir::new();
    let path = temp.0.join("session.json");
    fs::write(
        &path,
        r#"{"version":4,"tabs":[{"url":"https://example.com","title":"Former pin"},
        {"url":"https://example.org","title":"Favourite"}],"active_tab":0,
        "favourites":[1],"pinned":[0]}"#,
    )
    .unwrap();

    let mut session = load_session(&path).unwrap().unwrap();
    assert_eq!(session.tabs[0].url, "https://example.com");
    assert_eq!(session.section_at(0), TabSection::Pinned);
    assert_eq!(session.section_at(1), TabSection::Favourite);
    Arc::make_mut(&mut Arc::make_mut(&mut session.tabs)[0]).pinned_page = Some(PinnedPage {
        url: "https://example.com/start".into(),
        title: "Start".into(),
        favicon: None,
        landing: Some("https://example.com/landed".into()),
    });
    write_session_atomic(&path, &session).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["windows"][0]["pinned"], serde_json::json!([0]));
    let reloaded = load_session(&path).unwrap().unwrap();
    assert_eq!(reloaded.tabs, session.tabs);
    assert_eq!(reloaded.section_at(0), TabSection::Pinned);

    fs::write(
        &path,
        r#"{"version":7,"tabs":[{"url":"https://example.com","title":""}],"active_tab":0,
        "favourites":[0],"pinned":[0]}"#,
    )
    .unwrap();
    assert!(load_session(&path).is_err());
}

#[test]
fn a_longer_query_narrows_the_last_search_until_its_own_returns() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    paths.create_directories().unwrap();
    let storage = Storage::open(paths).unwrap();
    let history = storage.history();
    history
        .record_visit("https://github.com/", "GitHub")
        .unwrap();
    history
        .record_visit("https://gitlab.com/", "GitLab")
        .unwrap();
    history.request_search("git").unwrap();
    storage.flush_on_close().unwrap();
    assert_eq!(history.search("git", 10).len(), 2);

    let narrowed = history.search("GitH", 10);
    assert_eq!(narrowed.len(), 1);
    assert_eq!(narrowed[0].url, "https://github.com/");
    assert!(history.search("gitea", 10).is_empty());
    assert!(history.search("hub", 10).is_empty());

    for n in 1..HISTORY_SEARCH_CACHE_LIMIT {
        history.request_search(&format!("other {n}")).unwrap();
    }
    storage.flush_on_close().unwrap();
    history.request_search("gith").unwrap();
    storage.flush_on_close().unwrap();
    assert_eq!(
        history.search("git", 10).len(),
        2,
        "a full cache kept the prefix"
    );
}

#[test]
fn history_search_cache_stays_bounded_when_typing_one_long_query() {
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    paths.create_directories().unwrap();
    let storage = Storage::open(paths).unwrap();
    let history = storage.history();
    let title = "a".repeat(HISTORY_SEARCH_CACHE_LIMIT + 2);
    history
        .record_visit("https://example.com/", &title)
        .unwrap();

    // Queue a burst of progressively longer prefixes without waiting on the worker.
    for len in 1..=HISTORY_SEARCH_CACHE_LIMIT {
        history.request_search(&title[..len]).unwrap();
    }
    storage.flush_on_close().unwrap();

    let query = &title[..HISTORY_SEARCH_CACHE_LIMIT + 1];
    assert_eq!(history.search(query, 10)[0].title, title);
    history.request_search(query).unwrap();
    storage.flush_on_close().unwrap();

    let snapshot = history.shared.snapshot.read().unwrap();
    assert_eq!(snapshot.searches.len(), HISTORY_SEARCH_CACHE_LIMIT);
    assert!(!snapshot.searches.contains_key("a"));
    assert!(
        snapshot
            .searches
            .contains_key(&title[..HISTORY_SEARCH_CACHE_LIMIT])
    );
    assert!(snapshot.searches.contains_key(query));
}

#[test]
fn unreadable_or_future_sessions_survive_background_and_acknowledged_saves() {
    for contents in [
        "{ malformed",
        r#"{"format":2,"windows":[]}"#,
        r#"{"format":1,"restore_on_launch":false,"windows":[{"version":7,"tabs":[],"active_tab":0}]}"#,
    ] {
        let temp = TempDir::new();
        let paths = Paths::resolve_with(
            Platform::MacOs,
            Some(&temp.0),
            None,
            None,
            None,
            None,
            false,
        )
        .unwrap();
        paths.create_directories().unwrap();
        fs::write(&paths.session_file, contents).unwrap();
        let storage = Storage::open(paths.clone()).unwrap();
        assert!(storage.save_sessions_for_launch(Vec::new(), false).is_err());
        assert!(storage.commit_merged_session(Vec::new()).is_err());
        storage.flush_on_close().unwrap();
        assert_eq!(fs::read_to_string(&paths.session_file).unwrap(), contents);
    }
}

#[test]
fn old_multi_window_snapshot_keeps_tabs_selection_and_favicons_on_upgrade() {
    let temp = TempDir::new();
    let path = temp.0.join("session.json");
    let legacy = r#"{
        "format":1,"restore_on_launch":true,"windows":[
            {"version":4,"active_tab":1,"favourites":[0],"tabs":[
                {"url":"https://first.test","title":"First","favicon":{"width":1,"height":1,"rgba":[17,34,51,255]}},
                {"url":"https://second.test","title":"Second"}]},
            {"version":4,"active_tab":0,"tabs":[{"url":"https://other.test","title":"Other"}]}
        ]
    }"#;
    fs::write(&path, legacy).unwrap();

    let windows = load_sessions(&path).unwrap().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0].active_tab, 1);
    assert_eq!(windows[0].favourites, vec![0]);
    assert_eq!(windows[0].tabs[1].url, "https://second.test");
    assert_eq!(
        windows[0].tabs[0].favicon.as_ref().unwrap().rgba(),
        [17, 34, 51, 255]
    );
    assert_eq!(windows[1].tabs[0].url, "https://other.test");
    write_sessions_atomic(&path, &windows, true).unwrap();
    assert_eq!(load_sessions(&path).unwrap().unwrap(), windows);
}

#[test]
fn layout_adoption_retries_without_rewriting_legacy_files() {
    use elaris_core::context::adopt_storage;
    let temp = TempDir::new();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(&temp.0),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    paths.create_directories().unwrap();
    let legacy = br#"{"version":4,"tabs":[{"url":"https://example.test/","title":"Example"}],"active_tab":0}"#;
    fs::write(&paths.session_file, legacy).unwrap();
    let database = History::open(&paths.history_file).unwrap();
    database
        .record_visit("https://example.test/", "Example")
        .unwrap();
    drop(database);
    let original = fs::read(&paths.history_file).unwrap();
    assert!(adopt_storage(&paths, |_, _| Err(io::Error::other("interrupted"))).is_err());
    adopt_storage(&paths, |path, bytes| {
        super::session::create_private_atomic(path, bytes, "layout")
    })
    .unwrap();
    adopt_storage(&paths, |_, _| unreachable!()).unwrap();
    assert_eq!(fs::read(&paths.history_file).unwrap(), original);
    assert_eq!(fs::read(&paths.session_file).unwrap(), legacy);
    assert_eq!(
        load_session(&paths.session_file).unwrap().unwrap().tabs[0].url,
        "https://example.test/"
    );
    let marker = paths.application_dir.join("browsing-layout.toml");
    #[cfg(unix)]
    {
        let alias = marker.with_extension("alias");
        fs::hard_link(&marker, &alias).unwrap();
        assert!(adopt_storage(&paths, |_, _| unreachable!()).is_err());
        fs::remove_file(&marker).unwrap();
        std::os::unix::fs::symlink(&alias, &marker).unwrap();
        assert!(adopt_storage(&paths, |_, _| unreachable!()).is_err());
        fs::remove_file(&marker).unwrap();
        fs::rename(alias, &marker).unwrap();
        adopt_storage(&paths, |_, _| unreachable!()).unwrap();
    }
    fs::write(&marker, "version = 99").unwrap();
    assert!(Storage::open(paths).is_err());
    assert_eq!(fs::read_to_string(marker).unwrap(), "version = 99");
}

fn wait_for_reload(storage: &Storage) -> Box<elaris_core::config::ConfigLoad> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        for event in storage.take_config_events() {
            if let ConfigEvent::Reloaded(result) = event {
                return result.expect("configuration reload succeeds");
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "storage reloads config"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn a_configuration_reload_belongs_to_one_profile_and_survives_another_closing() {
    let temp = TempDir::new();
    let open = |name: &str| {
        let paths = Paths::for_profile_root(&temp.0.join(name));
        paths.create_directories().expect("create profile");
        (
            paths.config_file.clone(),
            Storage::open(paths).expect("open profile storage"),
        )
    };
    let (first_config, first) = open("first");
    let (second_config, second) = open("second");
    fs::write(&first_config, "[search]\nengine = \"brave\"\n").unwrap();
    fs::write(&second_config, "[search]\nengine = \"bing\"\n").unwrap();

    first.reload_configuration().unwrap();
    let loaded = wait_for_reload(&first);
    assert_eq!(
        loaded.settings.search_engine,
        elaris_core::address::SearchEngine::Brave
    );
    assert!(
        second.take_config_events().is_empty(),
        "another profile's reload never reaches this one"
    );

    drop(first);
    second.reload_configuration().unwrap();
    let loaded = wait_for_reload(&second);
    assert_eq!(
        loaded.settings.search_engine,
        elaris_core::address::SearchEngine::Bing
    );
}
