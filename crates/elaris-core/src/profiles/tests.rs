// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn registry(root: &Path) -> ProfileRegistry {
    ProfileRegistry::open(Paths::for_profile_root(root)).unwrap()
}

fn damaged(root: &Path, contents: &str) -> io::Result<ProfileRegistry> {
    let directory = root.join("profiles");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("registry.json"), contents).unwrap();
    ProfileRegistry::open(Paths::for_profile_root(root))
}

#[test]
fn a_new_registry_holds_only_the_default_profile_at_its_legacy_paths() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let profiles = registry.list().unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].id, ProfileId::DEFAULT);
    assert_eq!(
        registry.paths(ProfileId::DEFAULT),
        Paths::for_profile_root(dir.path())
    );
    assert_eq!(
        registry.acquire(ProfileId::DEFAULT).unwrap().id(),
        ProfileId::DEFAULT
    );
}

#[test]
fn profiles_get_separate_roots_and_renaming_never_moves_them() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let work = registry.create("Work").unwrap();
    let home = registry.create("Home").unwrap();
    assert_ne!(work, home);
    let before = registry.paths(work);
    assert!(before.profile_dir.is_dir());
    assert_ne!(before.application_dir, registry.paths(home).application_dir);
    assert!(
        before
            .application_dir
            .starts_with(dir.path().join("profiles"))
    );
    registry.rename(work, "Office").unwrap();
    assert_eq!(registry.get(work).unwrap().name, "Office");
    assert_eq!(registry.paths(work), before);
    assert!(before.application_dir.is_dir());
}

#[test]
fn identities_are_never_reused_after_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let first = registry.create("One").unwrap();
    registry.delete(first).unwrap();
    let second = registry.create("Two").unwrap();
    assert_ne!(first, second);
    assert!(registry.get(first).is_err());
}

#[test]
fn deletion_waits_for_every_lease_and_fences_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let doomed = registry.create("Doomed").unwrap();
    let kept = registry.create("Kept").unwrap();
    let kept_file = registry.paths(kept).application_dir.join("history.sqlite");
    fs::write(&kept_file, "keep").unwrap();
    let lease = registry.acquire(doomed).unwrap();
    let root = lease.paths().application_dir.clone();

    let error = registry.delete(doomed).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    assert!(root.is_dir(), "nothing is removed while a lease is held");
    assert_eq!(registry.get(doomed).unwrap().state, ProfileState::Deleting);
    assert!(
        registry.acquire(doomed).is_err(),
        "the fence refuses leases"
    );

    drop(lease);
    registry.delete(doomed).unwrap();
    assert!(!root.exists());
    assert!(registry.get(doomed).is_err());
    assert_eq!(fs::read(&kept_file).unwrap(), b"keep");
}

#[test]
fn the_default_profile_and_its_legacy_files_are_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    fs::write(dir.path().join("history.sqlite"), "legacy").unwrap();
    assert_eq!(
        registry.delete(ProfileId::DEFAULT).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_eq!(
        fs::read(dir.path().join("history.sqlite")).unwrap(),
        b"legacy"
    );
    assert_eq!(
        registry.get(ProfileId::DEFAULT).unwrap().state,
        ProfileState::Active
    );
}

#[test]
fn two_registries_on_one_directory_respect_each_others_leases() {
    let dir = tempfile::tempdir().unwrap();
    let first = registry(dir.path());
    let second = registry(dir.path());
    let id = first.create("Shared").unwrap();
    assert_eq!(second.get(id).unwrap().name, "Shared");
    let lease = second.acquire(id).unwrap();
    assert_eq!(
        first.delete(id).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    drop(lease);
    first.delete(id).unwrap();
    assert!(second.get(id).is_err());
}

#[test]
fn an_abandoned_creation_is_removed_but_one_in_progress_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    // A creator that died after allocating: a record and a half-built root.
    let _guard = registry.lock().unwrap();
    let mut document = registry.load().unwrap();
    for raw in [2, 3] {
        let owner = [raw as u8; 16];
        document.profiles.push(Record {
            id: raw,
            name: "Half".into(),
            state: ProfileState::Creating,
            owner: Some(owner),
            color: None,
            icon: None,
        });
        fs::create_dir_all(
            registry
                .root(ProfileId::from_raw(raw).unwrap())
                .join("profile"),
        )
        .unwrap();
        fs::write(
            registry
                .root(ProfileId::from_raw(raw).unwrap())
                .join(OWNER_FILE),
            owner,
        )
        .unwrap();
    }
    document.next_id = 4;
    registry.save(&document).unwrap();
    drop(_guard);
    // Profile 3's creator is still running and holds its lock.
    let alive = registry
        .exclusive_lease_lock(ProfileId::from_raw(3).unwrap())
        .unwrap();

    let reopened = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
    let ids: Vec<_> = reopened
        .list()
        .unwrap()
        .iter()
        .map(|p| p.id.raw())
        .collect();
    assert_eq!(ids, [1, 3]);
    assert!(!registry.root(ProfileId::from_raw(2).unwrap()).exists());
    assert!(registry.root(ProfileId::from_raw(3).unwrap()).exists());
    drop(alive);
}

#[test]
fn an_interrupted_deletion_finishes_at_the_next_open() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let id = registry.create("Leaving").unwrap();
    let root = registry.paths(id).application_dir;
    drop(registry.acquire(id).unwrap());
    let _guard = registry.lock().unwrap();
    let mut document = registry.load().unwrap();
    document
        .profiles
        .iter_mut()
        .find(|r| r.id == id.raw())
        .unwrap()
        .state = ProfileState::Deleting;
    registry.save(&document).unwrap();
    drop(_guard);

    let reopened = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
    assert!(reopened.get(id).is_err());
    assert!(!root.exists());
}

#[test]
fn a_damaged_registry_fails_and_is_left_for_the_user() {
    let cases = [
        "not json",
        r#"{"version":2,"next_id":2,"profiles":[]}"#,
        r#"{"version":1,"next_id":2,"profiles":[]}"#,
        r#"{"version":1,"next_id":3,"profiles":[{"id":1,"name":"A","state":"active"},{"id":1,"name":"B","state":"active"}]}"#,
        r#"{"version":1,"next_id":2,"profiles":[{"id":1,"name":"A","state":"active"},{"id":5,"name":"B","state":"active"}]}"#,
        r#"{"version":1,"next_id":2,"profiles":[{"id":1,"name":"","state":"active"}]}"#,
        r#"{"version":1,"next_id":2,"profiles":[{"id":1,"name":"A","state":"deleting"}]}"#,
    ];
    for contents in cases {
        let dir = tempfile::tempdir().unwrap();
        let error = damaged(dir.path(), contents).err().expect(contents);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{contents}");
        assert_eq!(
            fs::read_to_string(dir.path().join("profiles/registry.json")).unwrap(),
            contents
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symlinked_root_is_refused_and_its_target_survives() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("precious"), "data").unwrap();
    let registry = registry(dir.path());
    let id = registry.create("Linked").unwrap();
    let root = registry.paths(id).application_dir;
    fs::remove_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(outside.path(), &root).unwrap();
    assert!(registry.delete(id).is_err());
    assert_eq!(fs::read(outside.path().join("precious")).unwrap(), b"data");
}

#[test]
fn names_are_display_metadata_with_sane_limits() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    for bad in ["", "   ", "tab\there", &"x".repeat(65)] {
        assert!(registry.create(bad).is_err(), "{bad:?}");
    }
    let a = registry.create("Same").unwrap();
    let b = registry.create("Same").unwrap();
    assert_ne!(registry.paths(a), registry.paths(b));
}

#[cfg(unix)]
#[test]
fn registry_files_are_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let id = registry.create("Private").unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir.path().join("profiles")), 0o700);
    assert_eq!(mode(&dir.path().join("profiles/registry.json")), 0o600);
    assert_eq!(mode(&registry.paths(id).application_dir), 0o700);
}

#[test]
fn failed_creation_does_not_remove_an_existing_directory() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let existing = dir.path().join("profiles/2");
    fs::create_dir(&existing).unwrap();
    let history = existing.join("history.sqlite");
    fs::write(&history, b"keep").unwrap();

    assert_eq!(
        registry.create("Collision").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let reopened = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
    assert_eq!(fs::read(&history).unwrap(), b"keep");
    assert_eq!(reopened.create("Next").unwrap().raw(), 3);
}

#[test]
fn crash_recovery_preserves_a_root_with_an_unrelated_marker() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let root = dir.path().join("profiles/2");
    fs::create_dir(&root).unwrap();
    fs::write(root.join(OWNER_FILE), [7; 16]).unwrap();
    let data = root.join("session.json");
    fs::write(&data, b"keep").unwrap();
    let mut document = registry.load().unwrap();
    document.profiles.push(Record {
        id: 2,
        name: "Interrupted".into(),
        state: ProfileState::Creating,
        owner: Some([8; 16]),
        color: None,
        icon: None,
    });
    document.next_id = 3;
    registry.save(&document).unwrap();

    let reopened = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
    assert_eq!(fs::read(&data).unwrap(), b"keep");
    assert!(reopened.get(ProfileId::from_raw(2).unwrap()).is_err());
}

#[test]
fn a_replaced_root_cannot_be_opened_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let id = registry.create("Original").unwrap();
    let root = registry.paths(id).application_dir;
    fs::rename(&root, dir.path().join("original")).unwrap();
    fs::create_dir(&root).unwrap();
    let data = root.join("session.json");
    fs::write(&data, b"keep").unwrap();

    assert!(registry.acquire(id).is_err());
    assert!(registry.delete(id).is_err());
    assert_eq!(fs::read(data).unwrap(), b"keep");
}

#[test]
fn every_container_of_every_profile_has_native_roots_of_its_own() {
    use crate::context::ContainerId;
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let other = registry.create("Other").unwrap();
    let default = registry.acquire(ProfileId::DEFAULT).unwrap();
    let second = registry.acquire(other).unwrap();
    let extra = ContainerId::from_raw(2).unwrap();

    // The default container of the default profile is the engine's own session on the legacy layout.
    assert_eq!(default.native_roots(ContainerId::DEFAULT).unwrap(), None);
    let roots = [
        default.native_roots(extra).unwrap().unwrap(),
        second.native_roots(ContainerId::DEFAULT).unwrap().unwrap(),
        second.native_roots(extra).unwrap().unwrap(),
    ];
    for (index, one) in roots.iter().enumerate() {
        assert!(one.data.is_absolute() && one.cache.is_absolute());
        assert_ne!(one.data, one.cache);
        for other in &roots[index + 1..] {
            assert_ne!(one.data, other.data);
            assert_ne!(one.cache, other.cache);
            assert!(!one.data.starts_with(&other.data) && !other.data.starts_with(&one.data));
        }
    }
    assert!(
        roots[1]
            .data
            .starts_with(registry.paths(other).application_dir)
    );
}

#[test]
fn a_lease_held_through_a_failed_deletion_cannot_open_native_storage() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let id = registry.create("Other").unwrap();
    let lease = registry.acquire(id).unwrap();
    let container = crate::context::ContainerId::DEFAULT;
    assert!(lease.native_roots(container).unwrap().is_some());
    // The lease blocks removal, and the fence it leaves refuses new native storage.
    assert_eq!(
        registry.delete(id).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert_eq!(
        lease.native_roots(container).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    drop(lease);
    registry.delete(id).unwrap();
}

#[test]
fn appearance_changes_neither_identity_nor_storage_and_survives_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let first = registry(dir.path());
    let work = first.create("Work").unwrap();
    let home = first.create("Home").unwrap();
    let paths = first.paths(work);
    first
        .set_appearance(work, Some("blue"), Some("briefcase"))
        .unwrap();

    let reopened = registry(dir.path());
    let info = reopened.get(work).unwrap();
    assert_eq!(
        (info.color.as_deref(), info.icon.as_deref()),
        (Some("blue"), Some("briefcase"))
    );
    assert_eq!(info.id, work);
    assert_eq!(
        reopened.paths(work),
        paths,
        "customising never moves storage"
    );
    // Another profile is never recoloured, and the default keeps its own.
    let other = reopened.get(home).unwrap();
    assert_eq!((other.color, other.icon), (None, None));
    assert_eq!(reopened.get(ProfileId::DEFAULT).unwrap().color, None);

    reopened.set_appearance(work, None, None).unwrap();
    assert_eq!(reopened.get(work).unwrap().color, None);
}

#[test]
fn appearance_tokens_are_short_ascii_and_never_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path());
    let id = registry.create("Work").unwrap();
    for bad in ["", "../etc", "Blue", "a b", "<b>", &"x".repeat(25)] {
        assert!(
            registry.set_appearance(id, Some(bad), None).is_err(),
            "{bad:?}"
        );
        assert!(
            registry.set_appearance(id, None, Some(bad)).is_err(),
            "{bad:?}"
        );
    }
    assert_eq!(
        registry.get(id).unwrap().color,
        None,
        "a refused change leaves it as it was"
    );
}

#[test]
fn a_registry_written_before_appearance_existed_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    let old = r#"{"version":1,"next_id":3,"profiles":[{"id":1,"name":"Default","state":"active"},{"id":2,"name":"Old","state":"active","owner":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]}]}"#;
    let registry = damaged(dir.path(), old).unwrap();
    let listed = registry.list().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|p| p.color.is_none() && p.icon.is_none()));
}
