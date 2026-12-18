// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::browser::{folders::Node, split::Split};
use crate::tab::Tab;

fn request(source: &AppState, destination: &AppState, tabs: &[TabId], index: usize) {
    TRANSFER.with_borrow_mut(|pending| {
        assert!(pending.is_none());
        *pending = Some(Transfer {
            source: source.window_id,
            destination: destination.window_id,
            tabs: tabs.to_vec(),
            section: TabSection::Regular,
            index,
            slot: None,
            profile: std::sync::Arc::clone(&source.shared),
            phase: Phase::Requested {
                runtime: Box::new(source.browser.transfer_buffer()),
                internal: false,
            },
        });
    });
}

fn split_tabs(splits: &[Split]) -> Vec<Vec<TabId>> {
    splits.iter().map(|split| split.tabs().collect()).collect()
}

/// Opens an a|b|c split with a 0.3 ratio in `browser`, with b focused.
fn three_pane_split(browser: &mut Browser) -> [TabId; 3] {
    browser.split_view_limit = 3;
    let [a, b, c] =
        ["a.example", "b.example", "c.example"].map(|url| browser.open_tab(url).unwrap());
    browser.activate_tab(a);
    browser.place_split(b, 1);
    assert!(browser.add_split_pane(false));
    browser.place_split(c, 2);
    browser.split.as_mut().unwrap().dividers[0] = 0.3;
    browser.activate_tab(b);
    [a, b, c]
}

#[test]
fn a_missing_tab_fails_the_transfer_check_after_a_web_tab() {
    let mut browser = Browser::default();
    let web = browser.open_tab("a.example").unwrap();
    let settings = browser.open_tab("elaris://settings").unwrap();
    let missing = browser.open_tab("gone.example").unwrap();
    browser.close_tab(missing);
    assert_eq!(all_internal(&browser, &[web, missing]), None);
    assert_eq!(all_internal(&browser, &[settings]), Some(true));
    assert_eq!(all_internal(&browser, &[web, settings]), Some(false));
}

#[test]
fn tabs_never_move_to_a_window_of_another_profile() {
    let source = AppState::new_in(
        &crate::profiles::ProfileShared::detached(),
        Some("one.example"),
    );
    let mut destination = AppState::new_in(
        &crate::profiles::ProfileShared::detached(),
        Some("two.example"),
    );
    destination.workers_started = true;
    let tab = source.browser.active_tab().unwrap().id();
    let destination_tabs = destination.browser.tabs().len();
    request(&source, &destination, &[tab], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(!in_progress(), "the handoff is abandoned, not advanced");
    assert!(source.browser.tab(tab).is_some());
    assert_eq!(destination.browser.tabs().len(), destination_tabs);
}

#[test]
fn a_split_moves_to_another_window_whole_and_shown() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    destination.browser.split_view_limit = 3;
    let [a, b, c] = three_pane_split(&mut source.browser);
    request(
        &source,
        &destination,
        &moving_tabs(&source.browser, b, true),
        1,
    );

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    let shown = destination.browser.displayed_split().unwrap();
    assert_eq!(shown.tabs().collect::<Vec<_>>(), [a, b, c]);
    assert_eq!(shown.dividers[0], 0.3);
    assert_eq!(destination.browser.active_tab().unwrap().id(), b);
    assert!(source.browser.split.is_none());
    assert!(source.browser.parked_splits.is_empty());
    assert!(
        [a, b, c]
            .iter()
            .all(|tab| source.browser.tab(*tab).is_none())
    );
    assert_eq!(source.browser.tabs().len(), 1);
}

#[test]
fn a_parked_split_keeps_its_focused_pane_when_it_moves() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    destination.browser.split_view_limit = 3;
    let [a, b, c] = three_pane_split(&mut source.browser);
    source.browser.park_split();
    let other = source.browser.open_tab("d.example").unwrap();
    source.browser.activate_tab(other);
    request(&source, &destination, &[a, b, c], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert_eq!(destination.browser.active_tab().unwrap().id(), b);
}

#[test]
fn panes_past_the_destination_limit_arrive_as_normal_tabs() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let other = destination.browser.active_tab().unwrap().id();
    let [a, b, c] = three_pane_split(&mut source.browser);
    request(
        &source,
        &destination,
        &moving_tabs(&source.browser, b, true),
        0,
    );

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert_eq!(destination.browser.visible_tabs(), [Some(a), Some(b)]);
    assert_eq!(destination.browser.active_tab().unwrap().id(), b);
    assert!(!destination.browser.splits().any(|split| split.contains(c)));
    assert_eq!(
        destination
            .browser
            .tabs()
            .iter()
            .map(Tab::id)
            .collect::<Vec<_>>(),
        [a, b, c, other]
    );
}

#[test]
fn a_released_split_moves_only_while_it_still_holds_the_card() {
    let mut browser = Browser::default();
    let [a, b, c] = three_pane_split(&mut browser);
    let slots = card_slots(&browser, &[a, b, c]);
    assert_eq!(released_tabs(&browser, b, &slots), Some(vec![a, b, c]));
    assert_eq!(released_tabs(&browser, c, &[Some(c)]), Some(vec![c]));

    // A config reload lowers the limit after release: c leaves the split.
    browser.set_split_view_limit(2);
    assert_eq!(released_tabs(&browser, a, &slots), None);
}

#[test]
fn a_released_split_that_loses_its_open_picker_stays_put() {
    let mut browser = Browser::default();
    browser.split_view_limit = 3;
    let [a, b] = ["a.example", "b.example"].map(|url| browser.open_tab(url).unwrap());
    browser.activate_tab(a);
    browser.place_split(b, 1);
    assert!(browser.add_split_pane(false));
    let slots = card_slots(&browser, &[a, b]);
    assert_eq!(slots, [Some(a), Some(b), None]);
    assert_eq!(released_tabs(&browser, a, &slots), Some(vec![a, b]));

    // A config reload lowers the limit after release and closes the picker.
    browser.set_split_view_limit(2);
    assert_eq!(released_tabs(&browser, a, &slots), None);
}

#[test]
fn a_released_split_whose_panes_were_reordered_stays_put() {
    let mut browser = Browser::default();
    let [a, b, c] = three_pane_split(&mut browser);
    let slots = card_slots(&browser, &[a, b, c]);
    browser.swap_split_of(a);
    assert_eq!(released_tabs(&browser, a, &slots), None);
}

#[test]
fn a_deferred_pane_past_the_destination_limit_stays_unloaded() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let [a, b, c] = three_pane_split(&mut source.browser);
    source.browser.tab_mut(c).unwrap().engine.deferred_load = true;
    request(&source, &destination, &[a, b, c], 0);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert_eq!(destination.browser.visible_tabs(), [Some(a), Some(b)]);
    assert!(destination.browser.tab(c).unwrap().engine.deferred_load);
}

#[test]
fn detaching_a_split_row_keeps_the_source_profile_and_split() {
    let mut source = AppState::new_in(
        &crate::profiles::ProfileShared::detached(),
        Some("keep.example"),
    );
    let mut destination = source.new_window_for_detach().unwrap();
    destination.workers_started = true;
    destination.browser.split_view_limit = 3;
    let [a, b, c] = three_pane_split(&mut source.browser);
    request(
        &source,
        &destination,
        &moving_tabs(&source.browser, a, true),
        0,
    );

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    let shown = destination.browser.displayed_split().unwrap();
    assert_eq!(shown.tabs().collect::<Vec<_>>(), [a, b, c]);
    assert_eq!(shown.dividers[0], 0.3);
    assert_eq!(destination.browser.tabs().len(), 3);
    assert_eq!(destination.browser.active_tab().unwrap().id(), b);
}

#[test]
fn a_failed_split_move_leaves_both_windows_as_they_were() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    destination.browser.split_view_limit = 3;
    let keep = source.browser.active_tab().unwrap().id();
    let [a, b, c] = three_pane_split(&mut source.browser);
    // Only a move that empties the source saves synchronously, so only it can fail here.
    source.browser.close_tab(keep);
    let destination_tabs: Vec<_> = destination.browser.tabs().iter().map(Tab::id).collect();
    let destination_active = destination.browser.active_tab().unwrap().id();
    let data =
        std::env::temp_dir().join(format!("elaris-failed-group-move-{}", std::process::id()));
    let session_file = data.join("session.json");
    let storage = crate::storage::Storage::open(crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: session_file.clone(),
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    })
    .unwrap();
    // An existing directory prevents the worker from atomically replacing the session file.
    std::fs::create_dir(&session_file).unwrap();
    destination.storage = Some(std::sync::Arc::new(storage));
    request(&source, &destination, &[a, b, c], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    let shown = source.browser.displayed_split().unwrap();
    assert_eq!(shown.tabs().collect::<Vec<_>>(), [a, b, c]);
    assert_eq!(shown.dividers[0], 0.3);
    assert_eq!(source.browser.active_tab().unwrap().id(), b);
    assert_eq!(
        destination
            .browser
            .tabs()
            .iter()
            .map(Tab::id)
            .collect::<Vec<_>>(),
        destination_tabs
    );
    assert!(destination.browser.split.is_none());
    assert_eq!(
        destination.browser.active_tab().unwrap().id(),
        destination_active
    );
    drop(destination);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn a_failed_split_move_leaves_a_sleeping_pane_asleep() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    destination.browser.split_view_limit = 3;
    let (engine, _fake) = crate::engine::Engine::fake();
    source.browser.connect(engine.clone());
    destination.browser.connect(engine);
    let keep = source.browser.active_tab().unwrap().id();
    let [a, b, c] = three_pane_split(&mut source.browser);
    source.browser.activate_tab(keep);
    source.browser.tab_mut(c).unwrap().asleep = true;
    let data = std::env::temp_dir().join(format!(
        "elaris-failed-sleeping-group-move-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&data).unwrap();
    let session_file = data.join("session.json");
    // A session that can't be read is never overwritten, so the move can't be saved.
    std::fs::write(&session_file, "not a session").unwrap();
    let storage = crate::storage::Storage::open(crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file,
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    })
    .unwrap();
    destination.storage = Some(std::sync::Arc::new(storage));
    request(&source, &destination, &[a, b, c], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert_eq!(source.browser.active_tab().unwrap().id(), keep);
    assert!(source.browser.tab(c).unwrap().asleep);
    drop(destination);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn a_cancelled_split_move_puts_the_whole_parked_split_back() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let [a, b, c] = three_pane_split(&mut source.browser);
    source.browser.park_split();
    let other = source.browser.open_tab("d.example").unwrap();
    source.browser.activate_tab(other);
    let recent = source.browser.recent_tabs();
    request(&source, &destination, &[a, b, c], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(source.cancel_tab_transfer());
    assert!(source.browser.split.is_none());
    assert_eq!(split_tabs(&source.browser.parked_splits), [vec![a, b, c]]);
    assert_eq!(source.browser.parked_splits[0].dividers[0], 0.3);
    assert_eq!(source.browser.active_tab().unwrap().id(), other);
    // b stays the split's last-used pane, so it still leads the row.
    assert_eq!(source.browser.recent_tabs(), recent);
    assert!(destination.browser.tab(a).is_none());
}

#[test]
fn a_cancelled_split_move_keeps_the_open_pane_picker() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let browser = &mut source.browser;
    browser.split_view_limit = 3;
    let [a, b] = ["a.example", "b.example"].map(|url| browser.open_tab(url).unwrap());
    browser.activate_tab(a);
    browser.place_split(b, 1);
    assert!(browser.add_split_pane(false));
    request(&source, &destination, &[a, b], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(source.cancel_tab_transfer());
    assert_eq!(
        source.browser.split.unwrap().panes(),
        [Some(a), Some(b), None]
    );
}

#[test]
fn a_split_move_keeps_the_open_pane_picker() {
    let mut source = AppState::new(Some("keep.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    destination.browser.split_view_limit = 3;
    let browser = &mut source.browser;
    browser.split_view_limit = 3;
    let [a, b] = ["a.example", "b.example"].map(|url| browser.open_tab(url).unwrap());
    browser.activate_tab(a);
    browser.place_split(b, 1);
    assert!(browser.add_split_pane(false));
    request(&source, &destination, &[a, b], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert_eq!(
        destination.browser.displayed_split().unwrap().panes(),
        [Some(a), Some(b), None]
    );
}

#[test]
fn cancelled_handoff_puts_a_whole_parked_split_back() {
    let mut source = AppState::new(Some("one.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let browser = &mut source.browser;
    browser.split_view_limit = 3;
    let [a, b, c, other] = ["a.example", "b.example", "c.example", "d.example"]
        .map(|url| browser.open_tab(url).unwrap());
    browser.place_split(a, 0);
    browser.place_split(b, 1);
    assert!(browser.add_split_pane(false));
    browser.place_split(c, 2);
    browser.park_split();
    browser.activate_tab(other);
    request(&source, &destination, &[a], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(source.cancel_tab_transfer());
    assert!(source.browser.split.is_none());
    assert_eq!(split_tabs(&source.browser.parked_splits), [vec![a, b, c]]);
    assert_eq!(source.browser.active_tab().unwrap().id(), other);
}

#[test]
fn failed_merge_save_keeps_the_destination_splits() {
    let mut source = AppState::new(Some("one.example"));
    let moved = source.browser.active_tab().unwrap().id();
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let browser = &mut destination.browser;
    let [a, b, c, d] = ["a.example", "b.example", "c.example", "d.example"]
        .map(|url| browser.open_tab(url).unwrap());
    browser.activate_tab(c);
    browser.place_split(d, 1);
    browser.activate_tab(a);
    browser.place_split(b, 1);
    let before = section_index(&destination, c);
    let data =
        std::env::temp_dir().join(format!("elaris-failed-merge-splits-{}", std::process::id()));
    let session_file = data.join("session.json");
    let storage = crate::storage::Storage::open(crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: session_file.clone(),
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    })
    .unwrap();
    // An existing directory prevents the worker from atomically replacing the session file.
    std::fs::create_dir(&session_file).unwrap();
    destination.storage = Some(std::sync::Arc::new(storage));
    request(&source, &destination, &[moved], before);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.browser.tab(moved).is_none());
    assert_eq!(
        split_tabs(destination.browser.split.as_slice()),
        [vec![a, b]]
    );
    assert_eq!(split_tabs(&destination.browser.parked_splits), [vec![c, d]]);
    assert_eq!(destination.browser.active_tab().unwrap().id(), b);
    drop(destination);
    std::fs::remove_dir_all(data).unwrap();
}

fn section_index(state: &AppState, tab: TabId) -> usize {
    state
        .browser
        .section_tabs(TabSection::Regular)
        .position(|candidate| candidate.id() == tab)
        .unwrap()
}

#[test]
fn handoff_keeps_the_old_snapshot_until_both_new_owners_can_be_saved_together() {
    let _registry = crate::app::tests::session_registry_guard();
    let mut source = AppState::new(Some("one.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let (engine, fake) = crate::engine::Engine::fake();
    source.browser.connect(engine.clone());
    destination.browser.connect(engine);
    while fake.commands.try_recv().is_ok() {}
    let data = std::env::temp_dir().join(format!("elaris-transfer-session-{}", std::process::id()));
    let paths = crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: data.join("session.json"),
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    };
    let storage = std::sync::Arc::new(crate::storage::Storage::open(paths).unwrap());
    source.storage = Some(storage.clone());
    destination.storage = Some(storage.clone());
    source.persist_session();
    destination.persist_session();
    storage.flush_on_close().unwrap();
    let prior = std::fs::read(data.join("session.json")).unwrap();
    let tab = source.browser.active_tab().unwrap().id();
    let surface = source.browser.tab(tab).unwrap().surface.clone();
    request(&source, &destination, &[tab], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(source.browser.tab(tab).is_none());
    assert!(destination.browser.tab(tab).is_none());
    source.persist_session_if_changed();
    destination.persist_session_if_changed();
    storage.flush_on_close().unwrap();
    assert_eq!(std::fs::read(data.join("session.json")).unwrap(), prior);

    assert!(destination.advance_tab_transfer(tx));
    assert!(!source.cancel_tab_transfer());
    assert!(in_progress());
    source.closing_tab_transfer();
    assert!(source.merged_away);
    assert!(!in_progress());
    source.persist_session();
    assert_eq!(destination.browser.active_tab().unwrap().id(), tab);
    assert_eq!(destination.browser.tab(tab).unwrap().surface, surface);
    assert!(fake.commands.try_iter().all(|command| !matches!(
        command,
        crate::engine::Command::Open(..) | crate::engine::Command::Close(_)
    )));
    storage.flush_on_close().unwrap();
    let json = std::fs::read_to_string(data.join("session.json")).unwrap();
    assert_eq!(json.matches("one.example").count(), 1);
    let sessions = source.shared.sessions();
    assert!(sessions.get(source.window_id).is_none());
    assert_eq!(
        sessions.get(destination.window_id),
        Some(&destination.session_snapshot())
    );
    drop(sessions);
    super::super::remove_window_session(&source.shared, source.window_id, &storage);
    super::super::remove_window_session(&destination.shared, destination.window_id, &storage);
    storage.flush_on_close().unwrap();
    drop(source);
    drop(destination);
    drop(storage);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn private_tab_handoff_keeps_both_windows_out_of_the_session_registry() {
    let _registry = crate::app::tests::session_registry_guard();
    let mut source = AppState::new(Some("https://example.com/"));
    let mut destination = AppState::new(Some("https://example.org/"));
    source.browser.private = true;
    destination.browser.private = true;
    destination.workers_started = true;
    let data = std::env::temp_dir().join(format!(
        "elaris-private-transfer-{}-{}",
        std::process::id(),
        destination.window_id
    ));
    let storage = crate::storage::Storage::open(crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: data.join("session.json"),
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    })
    .unwrap();
    destination.storage = Some(std::sync::Arc::new(storage));
    let tab = source.browser.active_tab().unwrap().id();
    request(&source, &destination, &[tab], 1);
    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert_eq!(destination.browser.active_tab().unwrap().id(), tab);

    destination
        .storage
        .as_ref()
        .unwrap()
        .flush_on_close()
        .unwrap();
    assert!(!data.join("session.json").exists());
    {
        let registry = destination.shared.sessions();
        assert!(registry.get(source.window_id).is_none());
        assert!(registry.get(destination.window_id).is_none());
    }
    drop(destination);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn failed_merge_save_restores_tab_and_leaves_source_open() {
    let _registry = crate::app::tests::session_registry_guard();
    let mut source = AppState::new(Some("one.example"));
    let moved = source.browser.active_tab().unwrap().id();
    let moved_surface = source.browser.tab(moved).unwrap().surface.clone();
    let previous = source.session_snapshot();
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let data = std::env::temp_dir().join(format!("elaris-failed-merge-{}", std::process::id()));
    let session_file = data.join("session.json");
    let storage = crate::storage::Storage::open(crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: session_file.clone(),
        download_history_file: session_file.with_file_name("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: session_file.with_file_name("passport.json"),
        config_file: data.join("config.toml"),
    })
    .unwrap();
    // An existing directory prevents the worker from atomically replacing the session file.
    std::fs::create_dir(&session_file).unwrap();
    destination.storage = Some(std::sync::Arc::new(storage));
    request(&source, &destination, &[moved], 1);
    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert_eq!(source.session_snapshot(), previous);
    assert_eq!(source.browser.active_tab().unwrap().id(), moved);
    assert_eq!(source.browser.tab(moved).unwrap().surface, moved_surface);
    assert!(destination.browser.tab(moved).is_none());
    assert!(!source.merged_away);
    assert!(
        session_file.is_dir(),
        "failed save must leave the blocking path intact"
    );
    drop(destination);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn rejected_session_save_restores_tab_when_source_still_has_tabs() {
    let mut source = AppState::new(Some("one.example"));
    let original = source.browser.active_tab().unwrap().id();
    let moved = source.browser.open_tab("another.example").unwrap();
    source.browser.activate_tab(moved);
    // A pinned tab away from its pinned page keeps that page when it comes back.
    source
        .browser
        .move_tab_to(moved, TabSection::Pinned, 0)
        .unwrap();
    source.browser.tab_mut(moved).unwrap().url = "https://another.example/away".into();
    let source_before = source.session_snapshot();
    let moved_surface = source.browser.tab(moved).unwrap().surface.clone();

    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let destination_before = destination.session_snapshot();
    let destination_active = destination.browser.active_tab().unwrap().id();

    let data = tempfile::tempdir().unwrap();
    let session_file = data.path().join("session.json");
    let unsupported_session = br#"{"format":255,"restore_on_launch":true,"windows":[]}"#;
    std::fs::write(&session_file, unsupported_session).unwrap();
    let storage = crate::storage::Storage::open(crate::storage::Paths {
        application_dir: data.path().to_owned(),
        profile_dir: data.path().join("profile"),
        history_file: data.path().join("history.sqlite"),
        session_file: session_file.clone(),
        download_history_file: data.path().join("downloads.json"),
        bookmarks_file: data.path().join("bookmarks.toml"),
        passport_file: data.path().join("passport.json"),
        config_file: data.path().join("config.toml"),
    })
    .unwrap();
    destination.storage = Some(std::sync::Arc::new(storage));

    request(&source, &destination, &[moved], 1);
    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(source.browser.tab(moved).is_none());
    assert!(source.browser.tab(original).is_some());

    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(!in_progress());
    assert_eq!(source.session_snapshot(), source_before);
    assert_eq!(source.browser.active_tab().unwrap().id(), moved);
    assert_eq!(source.browser.tab(moved).unwrap().surface, moved_surface);
    assert_ne!(
        source
            .browser
            .tab(moved)
            .unwrap()
            .pinned_page()
            .unwrap()
            .url,
        "https://another.example/away"
    );
    assert_eq!(destination.session_snapshot(), destination_before);
    assert_eq!(
        destination.browser.active_tab().unwrap().id(),
        destination_active
    );
    assert!(destination.browser.tab(moved).is_none());
    assert_eq!(std::fs::read(&session_file).unwrap(), unsupported_session);
}

#[test]
fn destination_closure_restores_the_original_owner_and_selection() {
    let mut source = AppState::new(Some("one.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let tab = source.browser.active_tab().unwrap().id();
    let previous = source.session_snapshot();
    request(&source, &destination, &[tab], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    destination.closing_tab_transfer();
    assert!(source.tab_transfer_blocks_session());
    assert!(source.advance_tab_transfer(tx));
    assert_eq!(source.browser.active_tab().unwrap().id(), tab);
    assert_eq!(source.session_snapshot(), previous);
    assert!(!source.tab_transfer_blocks_session());
    assert!(destination.browser.tab(tab).is_none());
}
#[test]
fn invalidated_destination_index_rolls_back_the_handoff() {
    let mut source = AppState::new(Some("one.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    let tab = source.browser.active_tab().unwrap().id();
    let previous = source.session_snapshot();
    let destination_tab = destination.browser.active_tab().unwrap().id();
    request(&source, &destination, &[tab], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    destination.browser.close_tab(destination_tab);
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert_eq!(source.session_snapshot(), previous);
    assert!(destination.browser.tab(tab).is_none());
}
#[test]
fn escape_and_app_deactivation_rollback_a_pending_final_tab_transfer() {
    for escape in [true, false] {
        let mut source = AppState::new(Some("source.example"));
        let mut destination = AppState::new(Some("destination.example"));
        destination.workers_started = true;
        let tab = source.browser.active_tab().unwrap().id();
        let surface = source.browser.tab(tab).unwrap().surface.clone();
        let before = source.session_snapshot();
        let tx = &mut Tx::default();
        request(&source, &destination, &[tab], 1);
        assert!(destination.advance_tab_transfer(tx));
        assert!(source.advance_tab_transfer(tx));
        if escape {
            assert!(crate::shortcuts::on_key(
                &mut source,
                &elaris_ui::KeyEvent {
                    key: elaris_ui::Key::Escape,
                    mods: elaris_ui::Mods::default(),
                },
                tx
            ));
        } else {
            super::super::lifecycle::cancel_deactivated_drag(&mut source, tx);
        }
        assert!(!in_progress());
        assert!(!source.merged_away);
        assert_eq!(source.session_snapshot(), before);
        assert_eq!(source.browser.tab(tab).unwrap().surface, surface);
        assert!(destination.browser.tab(tab).is_none());
        assert!(source.tab_drag.visual().is_none());
        assert!(!destination.advance_tab_transfer(tx));
    }
}

/// A window of `count` tabs, the first open on one.example.
fn window(count: usize) -> (AppState, Vec<TabId>) {
    let mut state = AppState::new(Some("one.example"));
    let mut tabs = vec![state.browser.active_tab().unwrap().id()];
    for index in 1..count {
        tabs.push(
            state
                .browser
                .open_tab(&format!("t{index}.example"))
                .unwrap(),
        );
    }
    (state, tabs)
}

fn splits_holding(state: &AppState, id: TabId) -> usize {
    state
        .browser
        .splits()
        .filter(|split| split.contains(id))
        .count()
}

#[test]
fn rollback_keeps_one_copy_of_a_split_parked_while_the_tab_was_away() {
    let (mut source, tabs) = window(4);
    source.browser.begin_split(tabs[0], 0);
    source.browser.place_split(tabs[1], 1);
    let mut moved = InTransit::extract(&mut source, &[tabs[3]]).unwrap();
    source.browser.begin_split(tabs[2], 0);
    moved.restore(&mut source);
    assert_eq!(splits_holding(&source, tabs[0]), 1);
    assert_eq!(splits_holding(&source, tabs[1]), 1);
}

#[test]
fn rollback_puts_a_tab_back_in_the_parked_split_it_left() {
    for members in [2, 3] {
        let (mut source, tabs) = window(4);
        source.browser.split_view_limit = 3;
        source.browser.begin_split(tabs[0], 0);
        for (side, &tab) in tabs.iter().enumerate().take(members).skip(1) {
            source.browser.place_split(tab, side);
        }
        source.activate(tabs[3]);
        source.browser.park_split();
        let mut moved = InTransit::extract(&mut source, &[tabs[0]]).unwrap();
        moved.restore(&mut source);
        assert_eq!(source.browser.parked_splits.len(), 1, "{members}");
        assert_eq!(source.browser.parked_splits[0].tabs().count(), members);
    }

    // A tab of the split that joined another one meanwhile keeps that split; the rest come back.
    let (mut source, tabs) = window(4);
    source.browser.split_view_limit = 3;
    source.browser.begin_split(tabs[0], 0);
    source.browser.place_split(tabs[1], 1);
    source.browser.place_split(tabs[2], 2);
    source.activate(tabs[3]);
    source.browser.park_split();
    let mut moved = InTransit::extract(&mut source, &[tabs[0]]).unwrap();
    source.browser.begin_split(tabs[1], 0);
    source.browser.place_split(tabs[3], 1);
    moved.restore(&mut source);
    assert_eq!(splits_holding(&source, tabs[0]), 1);
    assert_eq!(source.browser.split_members(tabs[0]), [tabs[0], tabs[2]]);
    assert_eq!(source.browser.split_members(tabs[1]), [tabs[1], tabs[3]]);
}

fn regular_order(state: &AppState) -> Vec<(TabId, bool)> {
    state
        .browser
        .section_tabs(TabSection::Regular)
        .map(|tab| (tab.id(), tab.folder().is_some()))
        .collect()
}

#[test]
fn rollback_puts_a_tab_back_in_the_middle_of_its_folder() {
    let (mut source, tabs) = window(4);
    source.browser.create_folder(&tabs[..3], "F").unwrap();
    let before = regular_order(&source);
    let mut moved = InTransit::extract(&mut source, &[tabs[1]]).unwrap();
    moved.restore(&mut source);
    assert_eq!(regular_order(&source), before);
}

#[test]
fn rollback_puts_a_split_back_in_the_middle_of_its_folder() {
    let (mut source, tabs) = window(5);
    source.browser.create_folder(&tabs[..4], "F").unwrap();
    source.browser.begin_split(tabs[1], 0);
    source.browser.place_split(tabs[2], 1);
    let before = regular_order(&source);
    let mut moved = InTransit::extract(&mut source, &[tabs[1], tabs[2]]).unwrap();
    moved.restore(&mut source);
    assert_eq!(regular_order(&source), before);
    assert_eq!(source.browser.split_members(tabs[1]), [tabs[1], tabs[2]]);
}

fn regular_root(state: &AppState) -> Vec<Node> {
    state.browser.section_root(TabSection::Regular).to_vec()
}

#[test]
fn a_drop_past_an_empty_top_level_folder_lands_past_it() {
    for members in [1, 2] {
        let (mut source, tabs) = window(3);
        if members == 2 {
            source.browser.begin_split(tabs[1], 0);
            source.browser.place_split(tabs[2], 1);
        }
        let moving = moving_tabs(&source.browser, tabs[1], members == 2);
        let mut destination = AppState::new(Some("x.example"));
        let x = destination.browser.active_tab().unwrap().id();
        let empty = destination
            .browser
            .create_empty_folder(TabSection::Regular, None, "E")
            .unwrap();
        let mut moved = InTransit::extract(&mut source, &moving).unwrap();
        moved
            .commit(
                &mut destination,
                source.window_id,
                &moving,
                TabSection::Regular,
                1,
                Some(2),
            )
            .unwrap();
        let mut expected = vec![Node::Tab(x), Node::Folder(empty)];
        expected.extend(moving.iter().map(|tab| Node::Tab(*tab)));
        assert_eq!(regular_root(&destination), expected, "{members}");
    }
}

#[test]
fn a_split_dropped_by_index_beside_a_folder_keeps_its_order() {
    let (mut source, tabs) = window(3);
    source.browser.begin_split(tabs[1], 0);
    source.browser.place_split(tabs[2], 1);
    let moving = moving_tabs(&source.browser, tabs[1], true);
    let mut destination = AppState::new(Some("a.example"));
    let a = destination.browser.active_tab().unwrap().id();
    let b = destination.browser.open_tab("https://b.example").unwrap();
    let folder = destination.browser.create_folder(&[a, b], "F").unwrap();
    let mut moved = InTransit::extract(&mut source, &moving).unwrap();
    moved
        .commit(
            &mut destination,
            source.window_id,
            &moving,
            TabSection::Regular,
            1,
            None,
        )
        .unwrap();
    let mut expected = vec![Node::Folder(folder)];
    expected.extend(moving.iter().map(|tab| Node::Tab(*tab)));
    assert_eq!(regular_root(&destination), expected);
}

#[test]
fn a_drop_between_empty_top_level_folders_keeps_its_slot() {
    let (mut source, tabs) = window(2);
    let mut destination = AppState::new(Some("x.example"));
    let x = destination.browser.active_tab().unwrap().id();
    let [first, second] = ["A", "B"].map(|name| {
        destination
            .browser
            .create_empty_folder(TabSection::Regular, None, name)
            .unwrap()
    });
    let mut moved = InTransit::extract(&mut source, &[tabs[1]]).unwrap();
    moved
        .commit(
            &mut destination,
            source.window_id,
            &[tabs[1]],
            TabSection::Regular,
            1,
            Some(2),
        )
        .unwrap();
    assert_eq!(
        regular_root(&destination),
        [
            Node::Tab(x),
            Node::Folder(first),
            Node::Tab(tabs[1]),
            Node::Folder(second)
        ]
    );
}

#[test]
fn rollback_puts_tabs_back_past_an_empty_top_level_folder() {
    for members in [1, 2] {
        let (mut source, tabs) = window(4);
        let empty = source
            .browser
            .create_empty_folder(TabSection::Regular, None, "E")
            .unwrap();
        if members == 2 {
            source.browser.begin_split(tabs[1], 0);
            source.browser.place_split(tabs[2], 1);
        }
        // Root: t0, E, t1, t2, t3. The moved tabs sit just past the empty folder.
        source.browser.move_folder(empty, None, 1);
        let before = regular_root(&source);
        let moving = moving_tabs(&source.browser, tabs[1], members == 2);
        let mut moved = InTransit::extract(&mut source, &moving).unwrap();
        moved.restore(&mut source);
        assert_eq!(regular_root(&source), before, "{members}");
    }
}

#[test]
fn a_failed_commit_beside_an_empty_folder_leaves_both_trees_as_they_were() {
    let (mut source, tabs) = window(3);
    let empty = source
        .browser
        .create_empty_folder(TabSection::Regular, None, "E")
        .unwrap();
    source.browser.move_folder(empty, None, 1);
    let source_before = regular_root(&source);
    let mut destination = AppState::new(Some("x.example"));
    destination
        .browser
        .create_empty_folder(TabSection::Regular, None, "D")
        .unwrap();
    let destination_before = regular_root(&destination);
    let mut moved = InTransit::extract(&mut source, &[tabs[1]]).unwrap();
    // An index past the destination's tabs fails the commit.
    assert!(
        moved
            .commit(
                &mut destination,
                source.window_id,
                &[tabs[1]],
                TabSection::Regular,
                9,
                Some(1),
            )
            .is_err()
    );
    assert_eq!(regular_root(&destination), destination_before);
    moved.restore(&mut source);
    assert_eq!(regular_root(&source), source_before);
}

#[test]
fn moving_the_last_tab_keeps_a_window_that_still_holds_folders() {
    let _registry = crate::app::tests::session_registry_guard();
    let mut source = AppState::new(Some("one.example"));
    let mut destination = AppState::new(Some("two.example"));
    destination.workers_started = true;
    source
        .browser
        .create_empty_folder(TabSection::Regular, None, "Later")
        .unwrap();
    let data = std::env::temp_dir().join(format!("elaris-transfer-folders-{}", std::process::id()));
    let paths = crate::storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: data.join("session.json"),
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    };
    let storage = std::sync::Arc::new(crate::storage::Storage::open(paths.clone()).unwrap());
    source.storage = Some(storage.clone());
    destination.storage = Some(storage.clone());
    source.persist_session();
    destination.persist_session();
    let tab = source.browser.active_tab().unwrap().id();
    request(&source, &destination, &[tab], 1);

    let tx = &mut Tx::default();
    assert!(destination.advance_tab_transfer(tx));
    assert!(source.advance_tab_transfer(tx));
    assert!(destination.advance_tab_transfer(tx));
    source.closing_tab_transfer();
    assert!(!source.merged_away, "its folder keeps the window");
    assert!(source.browser.tabs().is_empty());
    storage.flush_on_close().unwrap();
    drop(storage);
    source.storage = None;
    destination.storage = None;

    let reopened = crate::storage::Storage::open(paths).unwrap();
    let sessions = reopened.take_sessions().unwrap();
    assert_eq!(sessions.len(), 2);
    assert!(
        sessions
            .iter()
            .any(|session| session.tabs.is_empty() && session.folders.len() == 1),
        "the folder-only window is saved"
    );
    for id in [source.window_id, destination.window_id] {
        source.shared.sessions().remove(id);
    }
    drop(reopened);
    std::fs::remove_dir_all(data).unwrap();
}
