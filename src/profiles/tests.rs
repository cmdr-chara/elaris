// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use elaris_core::permissions::{PermissionKind, PermissionState};
use elaris_core::settings::Settings;

fn host_in(dir: &std::path::Path) -> Profiles {
    Profiles::open(Paths::for_profile_root(dir)).unwrap()
}

#[test]
fn profiles_hold_their_own_settings_permissions_and_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let profiles = host_in(dir.path());
    let other = profiles.registry().create("Other").unwrap();
    let first = profiles.services(ProfileId::DEFAULT).unwrap();
    let second = profiles.services(other).unwrap();
    assert!(!Arc::ptr_eq(first.shared(), second.shared()));
    assert_ne!(first.paths(), second.paths());

    let (mut settings, revision) = first.shared().settings(Settings::default());
    settings.confirm_quit = !settings.confirm_quit;
    first.shared().publish_settings(&settings);
    assert!(first.shared().settings_since(revision).is_some());
    let (untouched, _) = second.shared().settings(Settings::default());
    assert_eq!(untouched, Settings::default());
    assert!(second.shared().settings_since(0).is_none());

    // The same origin carries opposite decisions in each profile.
    let origin = "https://example.test";
    let (mut blocked, _) = first.shared().permissions(Default::default());
    blocked.set(origin, PermissionKind::Camera, PermissionState::Block);
    first.shared().publish_permissions(&blocked);
    let (allowed_store, _) = second.shared().permissions(Default::default());
    assert_eq!(
        allowed_store.state(origin, PermissionKind::Camera),
        PermissionState::Ask
    );
    assert!(!Arc::ptr_eq(
        &first.shared().downloads(),
        &second.shared().downloads()
    ));
}

#[test]
fn services_are_shared_while_held_and_released_afterwards() {
    let dir = tempfile::tempdir().unwrap();
    let profiles = host_in(dir.path());
    let id = profiles.registry().create("Transient").unwrap();
    let first = profiles.services(id).unwrap();
    assert!(Arc::ptr_eq(&first, &profiles.services(id).unwrap()));
    assert_eq!(
        profiles.registry().delete(id).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    drop(first);
    profiles.registry().delete(id).unwrap();
    assert!(
        profiles.services(id).is_err(),
        "no fallback to another profile"
    );
}

#[test]
fn a_fenced_or_unknown_profile_never_opens() {
    let dir = tempfile::tempdir().unwrap();
    let profiles = host_in(dir.path());
    let held = profiles.registry().create("Held").unwrap();
    let lease = profiles.registry().acquire(held).unwrap();
    let _ = profiles.registry().delete(held);
    assert!(profiles.services(held).is_err());
    drop(lease);
    let gone = profiles.registry().create("Gone").unwrap();
    profiles.registry().delete(gone).unwrap();
    assert!(profiles.services(gone).is_err());
}

#[test]
fn profiles_are_created_renamed_and_deleted_while_another_stays_live() {
    let dir = tempfile::tempdir().unwrap();
    let profiles = host_in(dir.path());
    let work = profiles.create("Work").unwrap();
    let home = profiles.create("Home").unwrap();
    profiles.rename(work, "Office").unwrap();
    let names: Vec<_> = profiles
        .list()
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert!(names.contains(&"Office".to_owned()) && names.contains(&"Home".to_owned()));

    let live = profiles.services(home).unwrap();
    let held = profiles.services(work).unwrap();
    // A profile someone holds cannot be deleted from under them.
    assert!(profiles.delete(work).is_err());
    drop(held);
    profiles.delete(work).unwrap();
    assert!(
        profiles.services(work).is_err(),
        "a deleted profile never loads again"
    );
    assert_eq!(live.id(), home, "the other profile kept running");
    assert!(profiles.delete(ProfileId::DEFAULT).is_err());
}

fn visit(services: &ProfileServices, url: &str) {
    services.storage().history().record_visit(url, url).unwrap();
    services.storage().flush_on_close().unwrap();
}

#[test]
fn history_and_saved_tabs_belong_to_the_profile_that_made_them_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let work_url = "https://work.example/";
    let home_url = "https://home.example/";
    let (work, home) = {
        let profiles = host_in(dir.path());
        let work = profiles.create("Work").unwrap();
        let home = profiles.create("Home").unwrap();
        for (id, url) in [(work, work_url), (home, home_url)] {
            let services = profiles.services(id).unwrap();
            visit(&services, url);
            let tab = elaris_session::SessionTab {
                url: url.into(),
                title: String::new(),
                favicon: None,
                pinned_page: None,
                custom_title: None,
            };
            services
                .storage()
                .save_session(elaris_session::Session::new(vec![tab], 0))
                .unwrap();
            services.storage().flush_on_close().unwrap();
        }
        // Renaming shows at once, to anything that lists, and moves no data.
        profiles.rename(work, "Office").unwrap();
        assert!(profiles.list().unwrap().iter().any(|p| p.name == "Office"));
        (work, home)
    };

    // A new process: each profile reopens its own history and its own saved tabs only.
    let profiles = host_in(dir.path());
    for (id, mine, theirs) in [(work, work_url, home_url), (home, home_url, work_url)] {
        let services = profiles.services(id).unwrap();
        let history = services.storage().history();
        history.request_search("example").unwrap();
        services.storage().flush_on_close().unwrap();
        let recent: Vec<_> = history
            .search("example", 10)
            .into_iter()
            .map(|entry| entry.url)
            .collect();
        assert!(recent.iter().any(|url| url == mine), "{id:?} lost its own");
        assert!(
            !recent.iter().any(|url| url == theirs),
            "{id:?} saw another's"
        );
        let restored = services.storage().take_sessions().unwrap_or_default();
        let urls: Vec<_> = restored
            .iter()
            .flat_map(|session| session.tabs.iter().map(|tab| tab.url.clone()))
            .collect();
        assert_eq!(urls, [mine.to_owned()], "{id:?} restores only its own tabs");
    }
}

#[test]
fn deleting_a_profile_waits_for_its_open_window_and_leaves_the_others_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let profiles = host_in(dir.path());
    let work = profiles.create("Work").unwrap();
    let home = profiles.create("Home").unwrap();
    let home_services = profiles.services(home).unwrap();
    visit(&home_services, "https://home.example/");
    let window_of_work = profiles.services(work).unwrap();
    let work_paths = window_of_work.paths().clone();

    assert!(
        profiles.delete(work).is_err(),
        "an open window holds its profile"
    );
    assert!(
        work_paths.profile_dir.exists(),
        "a refused delete removes nothing"
    );
    drop(window_of_work);
    profiles.delete(work).unwrap();
    assert!(
        !work_paths.profile_dir.exists(),
        "the profile's data is gone"
    );
    assert!(
        !home_services.storage().history().recent(10).is_empty(),
        "another profile keeps its data"
    );
}

#[test]
fn profile_details_are_saved_together_and_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let profiles = host_in(dir.path());
    profiles
        .save_details(None, " Work ", Some("green"), Some("star"))
        .unwrap();
    let work = profiles.list().unwrap().pop().unwrap();
    assert_eq!(work.name, "Work");
    assert_eq!(work.color.as_deref(), Some("green"));
    assert_eq!(work.icon.as_deref(), Some("star"));
    assert!(
        profiles
            .save_details(Some(work.id), " ", Some("blue"), Some("camera"))
            .is_err()
    );
    assert_eq!(profiles.list().unwrap().last(), Some(&work));
    profiles
        .save_details(Some(work.id), "Studio", Some("blue"), Some("camera"))
        .unwrap();
    drop(profiles);
    let saved = host_in(dir.path()).list().unwrap().pop().unwrap();
    assert_eq!(saved.id, work.id);
    assert_eq!(saved.name, "Studio");
    assert_eq!(saved.color.as_deref(), Some("blue"));
    assert_eq!(saved.icon.as_deref(), Some("camera"));
}
