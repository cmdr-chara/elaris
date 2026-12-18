// SPDX-License-Identifier: GPL-3.0-only

//! Only linked against a bridge built with ELARIS_BUILD_SMOKE_TESTS.
use super::*;
#[cfg(test)]
use elaris_core::context::{BrowsingContextId, ContainerId, NativeSessionId};
#[cfg(test)]
use std::time::Instant;

unsafe extern "C" {
    #[cfg(test)]
    fn elaris_ladybird_test_open_session(bridge: *mut RawBridge, key: u64, id: *mut u64) -> i32;
    #[cfg(test)]
    fn elaris_ladybird_test_session_child(
        view: *mut RawView,
        network: bool,
        terminate: bool,
    ) -> u64;
    fn elaris_ladybird_test_view_content_blocking(
        view: *mut RawView,
        enabled: *mut i32,
        sites: *mut u64,
    ) -> i32;
    fn elaris_ladybird_test_view_permission(
        view: *mut RawView,
        site: *const std::ffi::c_char,
        key: *const std::ffi::c_char,
        blocked: *mut i32,
        decision: *mut i32,
    ) -> i32;
    fn elaris_ladybird_test_view_force_dark(
        view: *mut RawView,
        enabled: *mut i32,
        overrides: *mut u64,
    ) -> i32;
}

impl Ladybird {
    #[cfg(test)]
    fn open_session(&mut self, key: u64) -> Result<NativeSessionId, String> {
        let id = BrowsingContextId::Persistent(
            ProfileId::DEFAULT,
            ContainerId::from_raw(key).ok_or("invalid container")?,
        );
        let session = self.contexts.open_persistent(id, || {
            let mut id = 0;
            // SAFETY: Owner thread, live bridge and writable ID.
            status_result(unsafe {
                elaris_ladybird_test_open_session(self.owner.raw.as_ptr(), key, &mut id)
            })?;
            Ok(NativeSessionId(
                id.try_into().map_err(|_| "invalid native ID")?,
            ))
        })?;
        self.track_downloads(session)?;
        Ok(session)
    }
}

#[test]
fn native_session_leases() {
    let profile = tempfile::tempdir().unwrap();
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/ladybird/Base/res");
    let mut engine = Ladybird::new(
        Some(&resources),
        &profile.path().canonicalize().unwrap(),
        |_, _| {},
    )
    .unwrap();
    let a = engine.open_session(2).unwrap();
    let b = engine.open_session(3).unwrap();
    let one = engine.session_view(a, 901).unwrap();
    let two = engine.session_view(b, 902).unwrap();
    assert_ne!(one.context, two.context);
    let child = |view: &WebView, terminate| {
        // SAFETY: Both secondary views remain owned by this thread until recovery completes.
        unsafe { elaris_ladybird_test_session_child(view.raw.as_ptr(), false, terminate) }
    };
    let previous = child(&one, true);
    let other = child(&two, false);
    assert_ne!(previous, 0);
    assert_ne!(other, 0);
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(child(&one,false), current if current == 0 || current == previous) {
        assert!(Instant::now() < deadline, "renderer did not recover");
        engine.pump().unwrap();
        std::thread::sleep(Duration::from_millis(4));
    }
    assert_eq!(child(&two, false), other);
    assert!(Rc::ptr_eq(
        &one.context,
        &engine.contexts.persistent_lease(a).unwrap()
    ));
    assert!(engine.close_session(a).is_err());
    drop(one);
    verify_download_lease(&mut engine, a, profile.path());
    assert!(engine.session_view(a, 903).is_err());
    drop(two);
    engine.close_session(b).unwrap();
}

#[cfg(test)]
fn verify_download_lease(engine: &mut Ladybird, a: NativeSessionId, profile: &Path) {
    // Keep the response open across view destruction. The transfer must pin the Rust
    // lease even though its initiating tab is gone, then release it at completion.
    use std::io::{ErrorKind, Read, Write};
    let mut one = engine.session_view(a, 904).unwrap();
    let destination = profile.canonicalize().unwrap().join("Downloads");
    std::fs::create_dir_all(&destination).unwrap();
    engine.set_download_directory(&destination).unwrap();
    let fixture = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    fixture.set_nonblocking(true).unwrap();
    one.load(&format!(
        "http://{}/transfer",
        fixture.local_addr().unwrap()
    ))
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let pump = |engine: &mut Ladybird| {
        assert!(Instant::now() < deadline, "timed out waiting for download");
        engine.pump().unwrap();
        std::thread::sleep(Duration::from_millis(4));
    };
    let mut stream = loop {
        match fixture.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => pump(engine),
            Err(error) => panic!("{error}"),
        }
    };
    stream.set_nonblocking(true).unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut bytes = [0; 2048];
        match stream.read(&mut bytes) {
            Ok(0) => panic!("unexpected EOF"),
            Ok(n) => request.extend_from_slice(&bytes[..n]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => pump(engine),
            Err(error) => panic!("{error}"),
        }
    }
    assert!(request.starts_with(b"GET /transfer "));
    stream.set_nonblocking(false).unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .write_all(
            concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: application/octet-stream\r\n",
                "Content-Disposition: attachment; filename=lease.bin\r\n",
                "Content-Length: 65539\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let mut payload = vec![b'a'; 65536];
    stream.write_all(&payload).unwrap();
    let lease = Rc::downgrade(&one.context);
    // Registry, WebView and active download each hold a reference.
    while lease.strong_count() < 3 {
        pump(engine);
    }
    drop(one);
    assert_eq!(engine.close_session(a).unwrap_err(), "session in use");
    stream.write_all(b"def").unwrap();
    payload.extend_from_slice(b"def");
    while lease.strong_count() > 1 {
        pump(engine);
    }
    engine.close_session(a).unwrap();
    assert_eq!(
        std::fs::read(destination.join("lease.bin")).unwrap(),
        payload
    );
    assert!(lease.upgrade().is_none());
}

unsafe extern "C" {
    fn elaris_ladybird_test_session_stores(view: *mut RawView, value: u32, seed: bool) -> bool;
}

/// Two profiles of the registry, each with native stores in roots it owns, in one engine.
#[test]
fn two_profiles_keep_native_website_data_apart_and_across_restarts() {
    use elaris_core::context::ContainerId;
    use elaris_core::paths::Paths;
    use elaris_core::profiles::ProfileRegistry;

    let home = tempfile::tempdir().unwrap();
    let base = home.path().canonicalize().unwrap();
    let registry = ProfileRegistry::open(Paths::for_profile_root(&base.join("app"))).unwrap();
    let second = registry.create("Second").unwrap();
    let default_lease = registry.acquire(ProfileId::DEFAULT).unwrap();
    let second_lease = registry.acquire(second).unwrap();
    let key_a = ContextKey::Persistent(ProfileId::DEFAULT, ContainerId::from_raw(2).unwrap());
    let key_b = ContextKey::Persistent(second, ContainerId::DEFAULT);
    let roots_a = default_lease
        .native_roots(ContainerId::from_raw(2).unwrap())
        .unwrap()
        .unwrap();
    let roots_b = second_lease
        .native_roots(ContainerId::DEFAULT)
        .unwrap()
        .unwrap();

    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/ladybird/Base/res");
    let engine_profile = base.join("engine");
    std::fs::create_dir_all(&engine_profile).unwrap();
    let mut engine = Ladybird::new(Some(&resources), &engine_profile, |_, _| {}).unwrap();

    // A context that is not open never falls back to another session.
    assert!(engine.create_view_in(700, 60.0, key_b).is_err());
    engine.open_context(key_a, &roots_a).unwrap();
    engine.open_context(key_b, &roots_b).unwrap();
    assert!(
        engine.open_context(key_b, &roots_b).is_err(),
        "already open"
    );
    for roots in [&roots_a, &roots_b] {
        assert!(roots.data.is_dir() && roots.cache.is_dir());
    }

    let seed = |view: &WebView, value, seed| {
        // SAFETY: The view is live on this thread and belongs to a probe-built bridge.
        unsafe { elaris_ladybird_test_session_stores(view.raw.as_ptr(), value, seed) }
    };
    let one = engine.create_view_in(701, 60.0, key_a).unwrap();
    let two = engine.create_view_in(702, 60.0, key_b).unwrap();
    assert_ne!(one.context, two.context);
    assert!(seed(&one, 1, true));
    assert!(seed(&two, 2, true));
    // Each profile reads its own value and finds nothing of the other's.
    assert!(seed(&one, 1, false) && !seed(&one, 2, false));
    assert!(seed(&two, 2, false) && !seed(&two, 1, false));

    // Closing one profile's session leaves the other's views working, and what it stored survives.
    assert_eq!(engine.close_context(key_a).unwrap_err(), "session in use");
    drop(one);
    engine.close_context(key_a).unwrap();
    assert!(engine.create_view_in(703, 60.0, key_a).is_err());
    assert!(seed(&two, 2, false));
    engine.open_context(key_a, &roots_a).unwrap();
    let again = engine.create_view_in(704, 60.0, key_a).unwrap();
    assert!(seed(&again, 1, false) && !seed(&again, 2, false));
    drop((again, two));
    engine.close_context(key_a).unwrap();
    engine.close_context(key_b).unwrap();
}

impl WebView {
    /// Seeds or checks the fixture values in this view's own session stores.
    pub fn session_stores(&self, value: u32, seed: bool) -> bool {
        // SAFETY: The view is live on this thread and belongs to a probe-built bridge.
        unsafe { elaris_ladybird_test_session_stores(self.raw.as_ptr(), value, seed) }
    }

    /// Whether this view's session blocks `permission` for sites with no decision, and what it has
    /// decided for `site` (`Some(true)` allows, `Some(false)` blocks).
    pub fn session_permission(
        &self,
        site: &str,
        permission: &str,
    ) -> Result<(bool, Option<bool>), String> {
        let site = CString::new(site).map_err(|error| error.to_string())?;
        let permission = CString::new(permission).map_err(|error| error.to_string())?;
        let (mut blocked, mut decision) = (0, 0);
        // SAFETY: The view is live on this thread and belongs to a probe-built bridge.
        status_result(unsafe {
            elaris_ladybird_test_view_permission(
                self.raw.as_ptr(),
                site.as_ptr(),
                permission.as_ptr(),
                &mut blocked,
                &mut decision,
            )
        })?;
        Ok((
            blocked != 0,
            match decision {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            },
        ))
    }

    /// Whether content blocking is on for this view's session, and how many sites it is off for.
    pub fn session_content_blocking(&self) -> Result<(bool, u64), String> {
        let (mut enabled, mut sites) = (0, 0);
        // SAFETY: The view is live on this thread and belongs to a probe-built bridge.
        status_result(unsafe {
            elaris_ladybird_test_view_content_blocking(self.raw.as_ptr(), &mut enabled, &mut sites)
        })?;
        Ok((enabled != 0, sites))
    }

    /// The force-dark setting this view's pages were given, and how many host overrides came with it.
    pub fn session_force_dark(&self) -> Result<(bool, u64), String> {
        let (mut enabled, mut overrides) = (0, 0);
        // SAFETY: The view is live on this thread and belongs to a probe-built bridge.
        status_result(unsafe {
            elaris_ladybird_test_view_force_dark(self.raw.as_ptr(), &mut enabled, &mut overrides)
        })?;
        Ok((enabled != 0, overrides))
    }
}
