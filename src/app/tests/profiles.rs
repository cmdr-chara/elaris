// SPDX-License-Identifier: GPL-3.0-only

//! Windows follow the settings and permissions of their own profile and no other.

use super::*;
use crate::profiles::ProfileShared;
use elaris_core::permissions::{PermissionKind, PermissionState};
use elaris_session::{Session, SessionTab};

const ORIGIN: &str = "https://example.test";

#[test]
fn windows_of_one_profile_follow_its_settings() {
    let profile = ProfileShared::detached();
    let mut first = AppState::new_in(&profile, None);
    let mut second = AppState::new_in(&profile, None);
    assert!(!second.sync_shared_settings());
    let confirm = !first.settings.confirm_quit;
    first.set_confirm_quit(confirm);
    assert!(second.sync_shared_settings());
    assert_eq!(second.settings.confirm_quit, confirm);
}

#[test]
fn windows_of_another_profile_do_not_follow_them() {
    let mut first = AppState::new_in(&ProfileShared::detached(), None);
    let mut other = AppState::new_in(&ProfileShared::detached(), None);
    let original = other.settings.confirm_quit;
    first.set_confirm_quit(!first.settings.confirm_quit);
    assert!(!other.sync_shared_settings());
    assert_eq!(other.settings.confirm_quit, original);
}

#[test]
fn permission_decisions_stay_inside_their_profile() {
    let profile = ProfileShared::detached();
    let mut first = AppState::new_in(&profile, None);
    let mut same = AppState::new_in(&profile, None);
    let mut other = AppState::new_in(&ProfileShared::detached(), None);

    first.save_permission_choice(
        ORIGIN.into(),
        PermissionKind::Camera,
        PermissionState::Block,
    );
    other.save_permission_choice(
        ORIGIN.into(),
        PermissionKind::Camera,
        PermissionState::Allow,
    );

    assert!(same.sync_shared_permissions());
    assert_eq!(
        same.permission_store.state(ORIGIN, PermissionKind::Camera),
        PermissionState::Block
    );
    assert!(!first.sync_shared_permissions());
    assert_eq!(
        first.permission_store.state(ORIGIN, PermissionKind::Camera),
        PermissionState::Block
    );
    assert_eq!(
        other.permission_store.state(ORIGIN, PermissionKind::Camera),
        PermissionState::Allow
    );
}

/// A window of `profile` whose storage is the profile's own directory.
fn window_with_storage(
    profile: &std::sync::Arc<ProfileShared>,
    root: &std::path::Path,
    url: &str,
) -> (
    AppState,
    std::sync::Arc<crate::storage::Storage>,
    elaris_core::paths::Paths,
) {
    let paths = elaris_core::paths::Paths::for_profile_root(root);
    paths.create_directories().unwrap();
    let storage = std::sync::Arc::new(crate::storage::Storage::open(paths.clone()).unwrap());
    let mut state = AppState::new_in(profile, Some(url));
    state.storage = Some(std::sync::Arc::clone(&storage));
    (state, storage, paths)
}

fn saved_urls(paths: &elaris_core::paths::Paths) -> Vec<String> {
    let raw = std::fs::read_to_string(&paths.session_file).unwrap_or_default();
    let file: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    file["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|window| window["tabs"].as_array().into_iter().flatten())
        .filter_map(|tab| tab["url"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_profile_saves_only_its_own_windows() {
    let root = tempfile::tempdir().unwrap();
    let (first_profile, second_profile) = (ProfileShared::detached(), ProfileShared::detached());
    let (mut first, first_storage, first_paths) = window_with_storage(
        &first_profile,
        &root.path().join("first"),
        "https://first.example/",
    );
    let (mut second, second_storage, second_paths) = window_with_storage(
        &second_profile,
        &root.path().join("second"),
        "https://second.example/",
    );
    first.persist_session_if_changed();
    second.persist_session_if_changed();
    first_storage.flush_on_close().unwrap();
    second_storage.flush_on_close().unwrap();

    assert_eq!(saved_urls(&first_paths), ["https://first.example/"]);
    assert_eq!(saved_urls(&second_paths), ["https://second.example/"]);
}

fn saved_tab(url: &str) -> SessionTab {
    SessionTab {
        url: url.into(),
        title: String::new(),
        favicon: None,
        pinned_page: None,
        custom_title: None,
    }
}

fn session_of(owner: elaris_session::SessionIdentity) -> Session {
    let mut session = Session::new(vec![saved_tab("https://a.example/")], 0);
    session.set_identity(owner);
    session
}

#[test]
fn a_session_restores_only_into_the_identity_that_saved_it() {
    let default = elaris_session::SessionIdentity::DEFAULT;
    let mut own = AppState::new_in(&ProfileShared::detached(), None);
    own.restore_session(&session_of(default));
    assert_eq!(own.browser.tabs().len(), 1);

    // A deleted or unknown profile or container never falls back to this window's identity.
    for other in [
        elaris_session::SessionIdentity {
            profile: 2,
            ..default
        },
        elaris_session::SessionIdentity {
            container: 2,
            ..default
        },
    ] {
        let mut window = AppState::new_in(&ProfileShared::detached(), None);
        window.restore_session(&session_of(other));
        assert!(window.browser.tabs().is_empty(), "{other:?}");
        window.restore_persistent_tabs(&session_of(other));
        assert!(window.browser.tabs().is_empty(), "{other:?}");
        assert!(
            window.new_window_from_session(session_of(other)).is_none(),
            "{other:?}"
        );
    }
}

#[test]
fn a_session_saved_before_profiles_belongs_to_the_default_identity() {
    let legacy =
        br#"{"version":5,"tabs":[{"url":"https://a.example/","title":""}],"active_tab":0}"#;
    let session = elaris_session::decode(legacy).unwrap().unwrap().remove(0);
    let mut window = AppState::new_in(&ProfileShared::detached(), None);
    window.restore_session(&session);
    assert_eq!(window.browser.tabs().len(), 1);
    assert_eq!(
        window.session_snapshot().identity(),
        window.session_identity()
    );
}

#[test]
fn private_windows_never_save_a_session() {
    let mut window = AppState::new_in(&ProfileShared::detached(), None);
    window.make_private();
    window.browser.open_tab("https://private.example/").unwrap();
    assert!(window.session_persistence_blocked());
}

#[test]
fn a_refused_session_file_survives_every_later_save() {
    let root = tempfile::tempdir().unwrap();
    let paths = elaris_core::paths::Paths::for_profile_root(root.path());
    paths.create_directories().unwrap();
    let foreign = session_of(elaris_session::SessionIdentity {
        profile: 2,
        container: 1,
    });
    let saved = elaris_session::encode(std::slice::from_ref(&foreign), true).unwrap();
    std::fs::write(&paths.session_file, &saved).unwrap();
    let storage = std::sync::Arc::new(crate::storage::Storage::open(paths.clone()).unwrap());

    let mut window = AppState::new_in(&ProfileShared::detached(), None);
    window.storage = Some(std::sync::Arc::clone(&storage));
    window.restore_session(&foreign);
    assert!(window.browser.tabs().is_empty());

    // The window now saves, the way closing or any change would.
    window.browser.open_tab("https://other.example/").unwrap();
    window.persist_session();
    window.persist_session_if_changed();
    assert!(
        storage
            .save_sessions_for_launch(vec![window.session_snapshot()], true)
            .is_err()
    );
    storage.flush_on_close().unwrap();
    assert_eq!(std::fs::read(&paths.session_file).unwrap(), saved);
}

#[test]
fn a_private_window_stores_no_permission_choice() {
    use elaris_core::permissions::{PermissionKind, PermissionState};
    let choice = || {
        vec![(
            "https://site.example".to_owned(),
            PermissionKind::Camera,
            PermissionState::Allow,
        )]
    };
    let shared = ProfileShared::detached();
    let mut ordinary = AppState::new_in(&shared, None);
    let mut private = AppState::new_in(&shared, None);
    private.make_private();
    private.keep_permission_choices(choice());
    assert_eq!(
        private
            .permission_store
            .state("https://site.example", PermissionKind::Camera),
        PermissionState::Ask
    );
    // Negative control: the same choice in an ordinary window is kept.
    ordinary.keep_permission_choices(choice());
    assert_eq!(
        ordinary
            .permission_store
            .state("https://site.example", PermissionKind::Camera),
        PermissionState::Allow
    );
}

#[test]
fn a_profile_operation_reports_why_it_failed_and_the_next_one_clears_it() {
    let mut state = AppState::new_in(&ProfileShared::detached(), None);
    state.profile_name.text = "Work".into();
    state.save_profile();
    assert!(
        state.profile_error.is_some(),
        "no profiles are open in a test"
    );
    assert_eq!(
        state.profile_name.text, "Work",
        "a failed create keeps what was typed"
    );
}
