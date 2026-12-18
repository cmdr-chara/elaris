// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use super::*;

#[test]
#[ignore = "requires a built Ladybird bridge and helper processes"]
fn resetting_a_view_cancels_only_its_cache_reloads() {
    let profile = tempfile::tempdir().unwrap();
    let (mut runtime, _) = Runtime::start(profile.path().to_owned(), None).unwrap();
    let reset = TabId::from_raw(1);
    let other = TabId::from_raw(2);
    for tab in [reset, other] {
        assert!(
            runtime
                .apply(Command::Open(
                    tab,
                    Surface::default(),
                    false,
                    60.0.into(),
                    0
                ))
                .is_none()
        );
    }
    runtime
        .cache_reloads
        .extend([(2, reset), (3, other), (4, reset)]);

    assert!(matches!(
        runtime.apply(Command::CloseForReset(reset, 1)),
        Some(Update::ViewReset(id, 1)) if id == reset
    ));
    assert_eq!(runtime.cache_reloads, HashMap::from([(3, other)]));
    runtime.close();
}

#[test]
#[ignore = "requires a built Ladybird bridge and helper processes"]
fn hidden_frames_keep_two_recent_views_and_restore_idle_tabs() {
    let profile =
        std::env::temp_dir().join(format!("elaris-frame-eviction-{}", std::process::id()));
    let (mut runtime, _) = Runtime::start(profile.clone(), None).unwrap();
    runtime.hidden_order = Some(Vec::new());
    let url = format!("file://{}/benchmarks/idle.html", env!("CARGO_MANIFEST_DIR"));
    let tabs: Vec<_> = (1..=5)
        .map(|id| (TabId::from_raw(id), Surface::default()))
        .collect();
    let size = (400, 300);
    let mut previews = HashMap::new();

    for (id, surface) in &tabs {
        surface.request_preview_invalidation();
        for command in [
            Command::Open(*id, surface.clone(), false, 60.0.into(), 0),
            Command::View(
                *id,
                ViewCommand::Resize {
                    width: size.0 as i32,
                    height: size.1 as i32,
                    scale: 1.0,
                },
            ),
            Command::View(*id, ViewCommand::Load(url.clone())),
        ] {
            assert!(runtime.apply(command).is_none());
        }
    }
    let until = Instant::now() + Duration::from_secs(10);
    while previews.len() < tabs.len() && Instant::now() < until {
        runtime
            .ladybird
            .wait(Some(Duration::from_millis(100)))
            .unwrap();
        for update in runtime.handle_events() {
            if let Update::Thumbnail(id, thumbnail) = update {
                previews.insert(id, thumbnail);
            }
        }
    }
    assert_eq!(previews.len(), tabs.len());
    for (id, _) in &tabs[..3] {
        assert!(
            runtime
                .apply(Command::View(*id, ViewCommand::Visible(false)))
                .is_none()
        );
    }
    runtime.trim_hidden_frames();

    let (evicted, surface) = &tabs[0];
    assert_eq!(surface.pixels.size(), (160, 120));
    assert!(previews[evicted].get(surface).is_some());
    for (_, surface) in &tabs[1..] {
        assert_eq!(surface.pixels.size(), size);
    }
    assert!(
        runtime
            .apply(Command::View(*evicted, ViewCommand::Visible(true)))
            .is_none()
    );
    assert_eq!(surface.pixels.size(), size);
    runtime.close();
    std::fs::remove_dir_all(profile).unwrap();
}

#[test]
#[ignore = "requires a built Ladybird bridge and helper processes"]
fn visible_views_sample_their_own_ladybird_frames() {
    let profile = std::env::temp_dir().join(format!("elaris-thumbnails-{}", std::process::id()));
    let (mut runtime, _) = Runtime::start(profile.clone(), None).unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("bridge/tests/smoke.html");
    let url = format!("file://{}", path.display());
    let left = TabId::from_raw(1);
    let right = TabId::from_raw(2);
    let hidden = TabId::from_raw(3);
    let left_surface = Surface::default();
    let right_surface = Surface::default();
    for (id, width, surface) in [
        (left, 640, left_surface.clone()),
        (right, 320, right_surface.clone()),
        (hidden, 480, Surface::default()),
    ] {
        assert!(
            runtime
                .apply(Command::Open(id, surface.clone(), false, 60.0.into(), 0))
                .is_none()
        );
        if id == hidden {
            assert!(
                runtime
                    .apply(Command::View(id, ViewCommand::Visible(false)))
                    .is_none()
            );
        }
        assert!(
            runtime
                .apply(Command::View(
                    id,
                    ViewCommand::Resize {
                        width,
                        height: 480,
                        scale: 1.0,
                    }
                ))
                .is_none()
        );
        surface.request_preview_invalidation();
        assert!(
            runtime
                .apply(Command::View(id, ViewCommand::Load(url.clone())))
                .is_none()
        );
    }
    let until = Instant::now() + Duration::from_secs(10);
    let mut samples = HashMap::new();
    while samples.len() < 2 && Instant::now() < until {
        runtime
            .ladybird
            .wait(Some(Duration::from_millis(100)))
            .unwrap();
        for update in runtime.handle_events() {
            if let Update::Thumbnail(id, thumbnail) = update {
                samples.insert(id, thumbnail);
            }
        }
    }
    let dimensions = |id, surface| samples.get(&id)?.get(surface).map(|pixels| pixels.size());
    let left_size = dimensions(left, &left_surface);
    let right_size = dimensions(right, &right_surface);
    assert!(dimensions(left, &right_surface).is_none());
    assert!(dimensions(right, &left_surface).is_none());

    left_surface.request_preview_invalidation();
    assert!(dimensions(left, &left_surface).is_none());
    assert!(
        runtime
            .apply(Command::View(
                left,
                ViewCommand::Load(format!("{url}?next"))
            ))
            .is_none()
    );
    let until = Instant::now() + Duration::from_secs(10);
    let mut next = None;
    while next.is_none() && Instant::now() < until {
        runtime
            .ladybird
            .wait(Some(Duration::from_millis(100)))
            .unwrap();
        for update in runtime.handle_events() {
            if let Update::Thumbnail(id, thumbnail) = update
                && id == left
            {
                next = thumbnail.get(&left_surface).map(|pixels| pixels.size());
            }
        }
    }
    runtime.close();
    std::fs::remove_dir_all(profile).unwrap();
    assert!(!samples.contains_key(&hidden));
    assert_eq!(left_size, Some((320, 180)));
    assert_eq!(right_size, Some((320, 180)));
    assert_eq!(next, left_size);
}

/// Two profiles through the real host path: engine handles, ownership checks, the runtime and
/// native sessions in roots each profile owns.
#[cfg(elaris_session_probes)]
mod two_profiles {
    use super::*;
    use crate::engine::{Engine, Owner};
    use elaris_core::context::{ContainerId, ProfileId};
    use elaris_core::paths::Paths;
    use elaris_core::profiles::{ProfileRegistry, ProfileState};

    /// Ladybird's application is one per process, so tests that start a runtime take turns.
    fn one_engine_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        static ENGINE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        ENGINE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn open_tab(engine: &Engine, tab: TabId) {
        engine.open(tab, Surface::default(), false, 60.0.into());
    }

    fn deliver(runtime: &mut Runtime, fake: &crate::engine::FakeEngine) -> Vec<Update> {
        fake.commands
            .try_iter()
            .filter_map(|command| runtime.apply(command))
            .collect()
    }

    /// A profile whose session cannot open gets an error and no view, and never the default session.
    fn a_profile_whose_session_cannot_open_gets_an_error_and_no_view(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        let other = registry.create("Other").unwrap();
        let lease = registry.acquire(other).unwrap();
        let owner = Owner {
            profile: other,
            container: ContainerId::DEFAULT,
            private: false,
        };
        // No directories were given, so the engine has nowhere to open the session.
        let tab = TabId::next();
        open_tab(&engine.owned_by(owner), tab);
        let updates = deliver(runtime, fake);
        assert!(matches!(updates.as_slice(), [Update::Tab(id, TabUpdate::Error(_))] if *id == tab));
        assert!(!runtime.views.contains_key(&tab));

        // A lease of another profile never reaches the engine, so it cannot name this context.
        let foreign = Arc::new(registry.acquire(ProfileId::DEFAULT).unwrap());
        open_tab(
            &engine.owned_by(owner).leased_by(Some(foreign)),
            TabId::next(),
        );
        assert_eq!(fake.commands.try_iter().count(), 0);
        // A working profile still opens afterwards.
        let tab = TabId::next();
        open_tab(
            &engine.owned_by(owner).leased_by(Some(Arc::new(lease))),
            tab,
        );
        assert!(deliver(runtime, fake).is_empty());
        assert!(runtime.views.contains_key(&tab));
    }

    #[test]
    fn views_open_in_their_own_profiles_session_and_never_the_default() {
        // Ladybird binds to the first thread that starts it, so one test runs every scenario.
        let _turn = one_engine_at_a_time();
        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let registry = ProfileRegistry::open(Paths::for_profile_root(&base.join("app"))).unwrap();
        let [first, second] = ["First", "Second"].map(|name| registry.create(name).unwrap());
        let leases = [first, second].map(|id| Arc::new(registry.acquire(id).unwrap()));
        let owner = |profile| Owner {
            profile,
            container: ContainerId::DEFAULT,
            private: false,
        };

        let engine_profile = base.join("engine");
        std::fs::create_dir_all(&engine_profile).unwrap();
        let (mut runtime, _) = Runtime::start(engine_profile, None).unwrap();
        let (engine, fake) = Engine::fake();
        let [one, two] = [0, 1].map(|index| {
            let owner = owner([first, second][index]);
            engine
                .owned_by(owner)
                .leased_by(Some(Arc::clone(&leases[index])))
        });
        let (a, b, ordinary) = (TabId::next(), TabId::next(), TabId::next());

        // Interleaved: both profiles open views and the default profile opens its own.
        open_tab(&one, a);
        open_tab(&two, b);
        engine
            .owned_by(Owner::DEFAULT)
            .open(ordinary, Surface::default(), false, 60.0.into());
        assert!(deliver(&mut runtime, &fake).is_empty());

        let key = |tab| runtime.views[&tab].view.context();
        assert_ne!(key(a), key(b));
        assert_ne!(key(a), key(ordinary));
        assert_ne!(key(b), key(ordinary));
        for (tab, value) in [(a, 1), (b, 2)] {
            assert!(runtime.views[&tab].view.session_stores(value, true));
        }
        assert!(runtime.views[&a].view.session_stores(1, false));
        assert!(!runtime.views[&a].view.session_stores(2, false));
        assert!(runtime.views[&b].view.session_stores(2, false));
        assert!(!runtime.views[&b].view.session_stores(1, false));
        // The default session holds neither value.
        assert!(!runtime.views[&ordinary].view.session_stores(1, false));
        assert!(!runtime.views[&ordinary].view.session_stores(2, false));

        // A profile cannot command the other's view, and the refusal never reaches the runtime.
        two.send(Command::View(a, ViewCommand::Reload));
        assert_eq!(fake.commands.try_iter().count(), 0);

        // Closing one profile's view leaves the other's session working.
        one.send(Command::Close(a));
        assert!(deliver(&mut runtime, &fake).is_empty());
        assert!(runtime.views[&b].view.session_stores(2, false));
        a_profile_whose_session_cannot_open_gets_an_error_and_no_view(
            &mut runtime,
            &engine,
            &fake,
            &registry,
        );
        session_lifecycle(&mut runtime, &engine, &fake, &registry);
        session_downloads(&mut runtime, &engine, &fake, &registry, &base);
        session_settings(&mut runtime, &engine, &fake, &registry);
        session_policies(&mut runtime, &engine, &fake, &registry);
        session_cache_reload(&mut runtime, &engine, &fake, &registry);
        session_processes(&mut runtime, &engine, &fake, &registry);
        session_restoration(&mut runtime, &engine, &fake);
        session_host_downloads(&mut runtime, &engine, &fake, &registry);
        runtime.close();
    }

    /// Whether `key`'s native session is open in the runtime, and so holds its profile's lease.
    fn is_open(runtime: &Runtime, key: ContextKey) -> bool {
        runtime.sessions.contains_key(&key)
    }

    /// Opens, retires and reopens independent profiles in one runtime, and checks that deletion
    /// stays fenced for exactly as long as native resources exist.
    fn session_lifecycle(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        let [a, b] = ["Lifecycle A", "Lifecycle B"].map(|name| registry.create(name).unwrap());
        let owner = |profile| Owner {
            profile,
            container: ContainerId::DEFAULT,
            private: false,
        };
        let handle = |profile| {
            let lease = Arc::new(registry.acquire(profile).unwrap());
            engine.owned_by(owner(profile)).leased_by(Some(lease))
        };
        let key = |profile| ContextKey::Persistent(profile, ContainerId::DEFAULT);
        let (mut handle_a, handle_b) = (Some(handle(a)), handle(b));
        let (tab_a, tab_b) = (TabId::next(), TabId::next());

        // 1. Two independent profiles open lazily and both operate.
        assert!(!is_open(runtime, key(a)) && !is_open(runtime, key(b)));
        open_tab(handle_a.as_ref().unwrap(), tab_a);
        open_tab(&handle_b, tab_b);
        assert!(deliver(runtime, fake).is_empty());
        assert!(is_open(runtime, key(a)) && is_open(runtime, key(b)));
        assert!(runtime.views[&tab_a].view.session_stores(1, true));
        assert!(runtime.views[&tab_b].view.session_stores(2, true));

        // 10. A session in use is not retired.
        runtime.handle_events();
        assert!(is_open(runtime, key(a)) && is_open(runtime, key(b)));

        // 2. Closing profile A retires its session and releases its lease.
        handle_a.as_ref().unwrap().send(Command::Close(tab_a));
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        assert!(!is_open(runtime, key(a)));
        // 8. Nothing can create a view in the retired session, by engine call or by command.
        assert!(runtime.ladybird.create_view_in(900, 60.0, key(a)).is_err());
        handle_a
            .as_ref()
            .unwrap()
            .send(Command::View(tab_a, ViewCommand::Reload));
        assert!(deliver(runtime, fake).is_empty());
        assert!(!runtime.views.contains_key(&tab_a));

        // 3. Profile B carried on throughout.
        assert!(is_open(runtime, key(b)));
        assert!(runtime.views[&tab_b].view.session_stores(2, false));

        // 4. Reopening A on first use brings back what it stored, and none of B's.
        let again = TabId::next();
        open_tab(handle_a.as_ref().unwrap(), again);
        assert!(deliver(runtime, fake).is_empty());
        assert!(is_open(runtime, key(a)));
        assert!(runtime.views[&again].view.session_stores(1, false));
        assert!(!runtime.views[&again].view.session_stores(2, false));

        // 5. Deleting A while its session is open fails and fences the profile.
        let stale = handle_a.take().unwrap();
        assert_eq!(
            registry.delete(a).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(registry.get(a).unwrap().state, ProfileState::Deleting);
        assert!(registry.acquire(a).is_err());
        // The fence refuses a new view in the open session too, not just a new session.
        let late = TabId::next();
        open_tab(&stale, late);
        assert!(matches!(
            deliver(runtime, fake).as_slice(),
            [Update::Tab(id, TabUpdate::Error(_))] if *id == late
        ));
        assert!(!runtime.views.contains_key(&late));

        // 6. Deletion completes only once native retirement has.
        stale.send(Command::Close(again));
        drop(stale);
        assert!(deliver(runtime, fake).is_empty());
        assert_eq!(
            registry.delete(a).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock,
            "the runtime still holds the session until its next pass"
        );
        runtime.handle_events();
        assert!(!is_open(runtime, key(a)));
        registry.delete(a).unwrap();
        assert!(registry.get(a).is_err());
        // Retiring A never touched B.
        assert!(runtime.views[&tab_b].view.session_stores(2, false));

        // 7. A retirement that fails keeps the session, its lease and the fence.
        let held = runtime.ladybird.hold_context(key(b)).unwrap();
        handle_b.send(Command::Close(tab_b));
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        assert!(is_open(runtime, key(b)), "close failed, so it stays open");
        drop(handle_b);
        assert_eq!(
            registry.delete(b).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert!(registry.acquire(b).is_err());
        // Once whatever held it lets go, the next pass retires it and deletion finishes.
        drop(held);
        runtime.handle_events();
        assert!(!is_open(runtime, key(b)));
        registry.delete(b).unwrap();
        assert!(registry.get(b).is_err());
        // Nothing of either profile is left in the runtime.
        assert!(
            !runtime
                .sessions
                .keys()
                .any(|key| [a, b].contains(&key.profile()))
        );
    }

    /// Two profiles download a file of the same name at the same time, each in its own session and
    /// directory. Neither can act on the other's transfer, and a session lives exactly as long as
    /// its transfer.
    fn session_downloads(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
        base: &std::path::Path,
    ) {
        use crate::engine::{SessionCommand, Update};
        use elaris_core::downloads::{DownloadId, Request, Status};
        use std::io::{ErrorKind, Read, Write};

        let profiles = ["Download X", "Download Y"].map(|name| registry.create(name).unwrap());
        let handles = profiles.map(|profile| {
            let lease = Arc::new(registry.acquire(profile).unwrap());
            engine
                .owned_by(Owner {
                    profile,
                    container: ContainerId::DEFAULT,
                    private: false,
                })
                .leased_by(Some(lease))
        });
        let keys = profiles.map(|profile| ContextKey::Persistent(profile, ContainerId::DEFAULT));
        let directories = ["x", "y"].map(|name| base.join(format!("downloads-{name}")));
        for (handle, directory) in handles.iter().zip(&directories) {
            let scope = handle.session_scope().unwrap();
            handle.send(Command::InSession(
                scope,
                SessionCommand::Directory(Some(directory.clone())),
            ));
        }
        assert!(deliver(runtime, fake).is_empty());
        // A directory is only a setting: it opens no session.
        assert!(keys.iter().all(|key| !is_open(runtime, *key)));

        // Each profile's own server, so a transfer that crossed sessions would be seen.
        let bodies = [b"xxxxxxxxxx", b"yyyyyyyyyy"];
        let servers = [0, 1].map(|_| {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            listener
        });
        let ids = [0, 1].map(|_| DownloadId::next().unwrap());
        for index in 0..2 {
            let url = format!("http://{}/same", servers[index].local_addr().unwrap());
            handles[index].send(Command::InSession(
                handles[index].session_scope().unwrap(),
                SessionCommand::Start(ids[index], Request::new(url).suggested_filename("same.bin")),
            ));
        }
        // The first use of each profile's session is its download.
        assert!(deliver(runtime, fake).is_empty());
        assert!(keys.iter().all(|key| is_open(runtime, *key)));

        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut updates: Vec<Update> = Vec::new();
        let pump = |runtime: &mut Runtime, updates: &mut Vec<Update>| {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for a download"
            );
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(4)))
                .unwrap();
            updates.extend(runtime.handle_events());
        };
        let mut streams = Vec::new();
        for (index, server) in servers.iter().enumerate() {
            let mut stream = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        pump(runtime, &mut updates)
                    }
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
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        pump(runtime, &mut updates)
                    }
                    Err(error) => panic!("{error}"),
                }
            }
            stream.set_nonblocking(false).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 10\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            stream.write_all(&bodies[index][..5]).unwrap();
            streams.push(stream);
        }
        let running = |updates: &[Update], id| {
            updates.iter().any(|update| {
                matches!(update, Update::Download(got, download, _)
                    if *got == id && download.status == Status::Downloading)
            })
        };
        while !(running(&updates, ids[0]) && running(&updates, ids[1])) {
            pump(runtime, &mut updates);
        }

        // Transfers in flight keep their sessions open, and each keeps its own profile's lease.
        runtime.handle_events();
        assert!(keys.iter().all(|key| is_open(runtime, *key)));
        let live: Vec<_> = (1..256)
            .filter_map(|raw| {
                std::num::NonZeroU64::new(raw).map(elaris_core::context::NativeSessionId)
            })
            .filter(|native| {
                runtime
                    .ladybird
                    .context_of(*native)
                    .is_some_and(|key| keys.contains(&key))
            })
            .collect();
        assert_eq!(live.len(), 2);
        for profile in profiles {
            assert_eq!(
                registry.delete(profile).unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }

        // Y cannot pause X's transfer, and cancelling it by X's identifier does nothing.
        updates.clear();
        handles[1].send(Command::InSession(
            handles[1].session_scope().unwrap(),
            SessionCommand::Action(ids[0], crate::engine::DownloadAction::Pause),
        ));
        handles[1].send(Command::InSession(
            handles[1].session_scope().unwrap(),
            SessionCommand::Action(ids[0], crate::engine::DownloadAction::Cancel),
        ));
        updates.extend(deliver(runtime, fake));
        assert!(matches!(
            updates.as_slice(),
            [Update::DownloadActionFailed(id, _, _)] if *id == ids[0]
        ));
        // And a profile cannot send another's session scope at all.
        handles[1].send(Command::InSession(
            handles[0].session_scope().unwrap(),
            SessionCommand::Action(ids[0], crate::engine::DownloadAction::Cancel),
        ));
        assert_eq!(fake.commands.try_iter().count(), 0);

        // Both finish, and each file lands in its own profile's directory.
        for (index, stream) in streams.iter_mut().enumerate() {
            stream.write_all(&bodies[index][5..]).unwrap();
        }
        let done = |updates: &[Update], id| {
            updates.iter().any(|update| {
                matches!(update, Update::Download(got, download, _)
                    if *got == id && download.status == Status::Completed)
            })
        };
        while !(done(&updates, ids[0]) && done(&updates, ids[1])) {
            pump(runtime, &mut updates);
        }
        for index in 0..2 {
            assert_eq!(
                std::fs::read(directories[index].join("same.bin")).unwrap(),
                bodies[index]
            );
        }

        // Every update names the context of the session its transfer ran in, and only the windows
        // of that context receive it, whatever the native or browser identifier.
        for (index, id) in ids.iter().enumerate() {
            let own = updates.iter().filter(|update| {
                matches!(update, Update::Download(got, ..)
                    | Update::DownloadActionFailed(got, ..) if got == id)
            });
            assert!(own.clone().count() > 0);
            assert!(
                own.map(Update::origin)
                    .all(|origin| origin == Some(keys[index]) || origin == Some(keys[1]))
            );
        }
        let mut sent = 0;
        for update in updates.drain(..) {
            fake.updates.send(update).unwrap();
            sent += 1;
        }
        assert!(sent > 0);
        let delivered = [0, 1].map(|index| handles[index].updates_for(Vec::new, false));
        let [one, other] = &delivered;
        let about = |updates: &[Update], id: DownloadId| {
            updates.iter().any(|update| {
                matches!(update, Update::Download(got, ..) | Update::DownloadActionFailed(got, ..)
                    if *got == id)
            })
        };
        assert!(about(one, ids[0]) && about(other, ids[1]));
        assert!(!about(one, ids[1]));
        // Of X's transfer, Y hears only of its own refused attempt, never its progress.
        assert!(
            !other
                .iter()
                .any(|update| matches!(update, Update::Download(got, ..) if *got == ids[0]))
        );
        // X never hears of Y's transfer, nor of the refused attempt on its own.
        assert!(
            !one.iter()
                .any(|update| matches!(update, Update::DownloadActionFailed(..)))
        );
        assert!(
            !one.iter()
                .any(|update| matches!(update, Update::Download(got, ..) if *got == ids[1]))
        );
        // Negative control: the attempt's failure reached only its sender.
        assert!(other.iter().any(
            |update| matches!(update, Update::DownloadActionFailed(got, _, key)
            if *got == ids[0] && *key == keys[1])
        ));
        // The default and private windows hear nothing of either profile's transfers.
        assert!(
            engine
                .owned_by(Owner::DEFAULT)
                .updates_for(Vec::new, false)
                .is_empty()
        );
        assert!(
            engine
                .owned_by(Owner::DEFAULT)
                .updates_for(Vec::new, true)
                .is_empty()
        );

        // With nothing left running, the sessions retire and their profiles can be deleted.
        runtime.handle_events();
        assert!(keys.iter().all(|key| !is_open(runtime, *key)));
        // A late callback of a retired session finds nothing: no record, no identifier, no update.
        let stale = || elaris_core::downloads::Update {
            filename: "late.bin".into(),
            source_url: "http://127.0.0.1/late".into(),
            destination: None,
            status: Status::Downloading,
            bytes_downloaded: 1,
            total_bytes: None,
            error: None,
            private: false,
            can_resume: false,
            retrying: false,
            announced: false,
            native_id: 1,
        };
        let known = runtime.downloads.len();
        for native in live {
            assert!(runtime.session_download_update(native, stale()).is_none());
        }
        assert_eq!(runtime.downloads.len(), known);
        // An action on the engine's own transfers needs the window kind that owns them: a private
        // download is out of reach of an ordinary window, and an ordinary one of a private window.
        for private in [false, true] {
            let id = DownloadId::next().unwrap();
            runtime.downloads.insert(
                id,
                elaris_core::downloads::Update { private, ..stale() }.into_download(id),
            );
            let cancel = || crate::engine::DownloadAction::Cancel;
            assert!(
                runtime
                    .engine_download_action(id, cancel(), !private)
                    .is_err()
            );
            assert!(
                runtime
                    .engine_download_action(id, cancel(), private)
                    .is_ok()
            );
        }
        drop(handles);
        for profile in profiles {
            registry.delete(profile).unwrap();
        }
    }

    /// Serves two pages on loopback, one per profile, each with a script a content blocker rule
    /// matches, and records every path requested.
    fn policy_fixture() -> (u16, Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let recorded = Arc::clone(&recorded);
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut request = [0; 2048];
                    let read = stream.read(&mut request).unwrap_or(0);
                    let request = String::from_utf8_lossy(&request[..read]);
                    let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                    recorded.lock().unwrap().push(path.clone());
                    let (kind, body) = if path.ends_with(".js") {
                        ("application/javascript", String::new())
                    } else {
                        let who = path.trim_start_matches('/');
                        (
                            "text/html",
                            format!(
                                "<title>start</title><script src=\"/{who}.js\"></script>\
                                 <audio id=a src=\"data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQAAAAA=\"></audio>\
                                 <script>a.play().then(() => document.title = 'play:allowed',\
                                 e => document.title = 'play:' + e.name)</script>"
                            ),
                        )
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        (port, seen)
    }

    /// Two profiles chose opposite autoplay and content blocking. Each session follows only its
    /// own, the filter rules are shared, and clearing one profile's data leaves the other's.
    fn session_policies(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        use crate::engine::{SessionCommand, Update};
        use elaris_core::permissions::AutoplayPolicy;

        let [x, y] = ["Policy X", "Policy Y"].map(|name| registry.create(name).unwrap());
        let handle = |profile| {
            engine
                .owned_by(Owner {
                    profile,
                    container: ContainerId::DEFAULT,
                    private: false,
                })
                .leased_by(Some(Arc::new(registry.acquire(profile).unwrap())))
        };
        let [hx, hy] = [handle(x), handle(y)];
        let ordinary = engine.owned_by(Owner::DEFAULT);
        // The rules are the engine's, so every session shares one set: no script from loopback.
        ordinary
            .application()
            .send(Command::SetCustomContentBlockerFilters(
                "||127.0.0.1^$script".into(),
                ContextKey::DEFAULT,
            ));
        ordinary.send(Command::SetContentBlocking(true, Vec::new()));
        hx.send(Command::SetContentBlocking(true, Vec::new()));
        hx.send(Command::SetAutoplay(AutoplayPolicy::Block, Vec::new()));
        hy.send(Command::SetContentBlocking(false, Vec::new()));
        hy.send(Command::SetAutoplay(AutoplayPolicy::Allow, Vec::new()));
        assert!(deliver(runtime, fake).is_empty());

        let (tx, ty) = (TabId::next(), TabId::next());
        open_tab(&hx, tx);
        open_tab(&hy, ty);
        assert!(deliver(runtime, fake).is_empty());
        let blocking =
            |runtime: &Runtime, tab| runtime.views[&tab].view.session_content_blocking().unwrap();
        assert_eq!(blocking(runtime, tx), (true, 0));
        assert_eq!(blocking(runtime, ty), (false, 0));

        // A profile that chose nothing gets Elaris's defaults, not what another profile chose.
        let z = registry.create("Policy Z").unwrap();
        let hz = handle(z);
        let tz = TabId::next();
        open_tab(&hz, tz);
        assert!(deliver(runtime, fake).is_empty());
        assert_eq!(blocking(runtime, tz), (true, 0));
        hz.send(Command::Close(tz));
        assert!(deliver(runtime, fake).is_empty());

        let (port, seen) = policy_fixture();
        let titles = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let pump = |runtime: &mut Runtime| {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out: {:?} {:?}",
                seen.lock().unwrap(),
                titles.lock().unwrap()
            );
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(4)))
                .unwrap();
            for update in runtime.handle_events() {
                if let Update::Tab(tab, TabUpdate::Title(title)) = update {
                    titles.lock().unwrap().insert(tab, title);
                }
            }
        };
        for (tab, who) in [(tx, "x"), (ty, "y")] {
            runtime
                .views
                .get_mut(&tab)
                .unwrap()
                .view
                .load(&format!("http://127.0.0.1:{port}/{who}"))
                .unwrap();
        }
        let requested = |path: &str| seen.lock().unwrap().iter().any(|seen| seen == path);
        let title = |tab| titles.lock().unwrap().get(&tab).cloned();
        let played = |tab| title(tab).is_some_and(|title| title.starts_with("play:"));
        while !(requested("/y.js") && played(tx) && played(ty)) {
            pump(runtime);
        }
        // Settle, so a blocked request that was merely late would have arrived.
        let settled = std::time::Instant::now() + Duration::from_millis(750);
        while std::time::Instant::now() < settled {
            pump(runtime);
        }
        assert!(requested("/x") && requested("/y"));
        assert!(!requested("/x.js"), "X blocks scripts and Y does not");
        assert_eq!(title(tx).as_deref(), Some("play:NotAllowedError"));
        assert_ne!(title(ty).as_deref(), Some("play:NotAllowedError"));

        // Clearing X's site data leaves Y's, and leaves both views open.
        assert!(runtime.views[&tx].view.session_stores(1, true));
        assert!(runtime.views[&ty].view.session_stores(2, true));
        hx.send(Command::ClearBrowsingData(
            None,
            elaris::engine_api::BrowsingData {
                cache: true,
                site_data: true,
                download_history: false,
            },
        ));
        assert!(deliver(runtime, fake).is_empty());
        let settled = std::time::Instant::now() + Duration::from_millis(500);
        while std::time::Instant::now() < settled {
            pump(runtime);
        }
        assert!(runtime.views[&tx].view.session_stores(0, false));
        assert!(runtime.views[&ty].view.session_stores(2, false));
        assert!(is_open(
            runtime,
            ContextKey::Persistent(x, ContainerId::DEFAULT)
        ));
        // Y's own policies survived X's clear, and X kept its own.
        assert_eq!(blocking(runtime, tx), (true, 0));
        assert_eq!(blocking(runtime, ty), (false, 0));
        // A profile cannot clear another's data by naming its scope.
        hy.send(Command::InSession(
            hx.session_scope().unwrap(),
            SessionCommand::ClearBrowsingData(None, Default::default()),
        ));
        assert_eq!(fake.commands.try_iter().count(), 0);

        for (handle, tab) in [(&hx, tx), (&hy, ty)] {
            handle.send(Command::Close(tab));
        }
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        drop((hx, hy, hz));
        for profile in [x, y, z] {
            registry.delete(profile).unwrap();
        }
        ordinary
            .application()
            .send(Command::SetCustomContentBlockerFilters(
                String::new(),
                ContextKey::DEFAULT,
            ));
        assert!(deliver(runtime, fake).is_empty());
    }

    /// Serves cacheable pages on loopback and records each request, so a test can tell which
    /// session went back to the network.
    struct CacheServer {
        address: std::net::SocketAddr,
        hits: Arc<std::sync::Mutex<Vec<String>>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl CacheServer {
        fn start() -> Self {
            Self::start_on(std::net::SocketAddr::from(([127, 0, 0, 1], 0)))
        }

        fn start_on(address: std::net::SocketAddr) -> Self {
            use std::io::{Read, Write};
            use std::sync::atomic::Ordering;
            let listener = std::net::TcpListener::bind(address).unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let hits = Arc::new(std::sync::Mutex::new(Vec::new()));
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (seen, done) = (Arc::clone(&hits), Arc::clone(&stop));
            let thread = std::thread::spawn(move || {
                while !done.load(Ordering::Acquire) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let mut bytes = [0; 1024];
                        match stream.read(&mut bytes) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => request.extend_from_slice(&bytes[..n]),
                        }
                    }
                    let request = String::from_utf8_lossy(&request);
                    let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let body = format!("<title>{path}</title>cached");
                    seen.lock().unwrap().push(path);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: max-age=3600\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            Self {
                address,
                hits,
                stop,
                thread: Some(thread),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}/{path}", self.address)
        }

        fn hits(&self, path: &str) -> usize {
            let path = format!("/{path}");
            self.hits
                .lock()
                .unwrap()
                .iter()
                .filter(|hit| **hit == path)
                .count()
        }
    }

    impl Drop for CacheServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Release);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// Runs the engine until `done`, failing the test if it takes too long.
    fn pump_until(runtime: &mut Runtime, what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(10)))
                .unwrap();
            runtime.handle_events();
        }
    }

    /// Clearing the cache and reloading a tab acts on that tab's own session. Another profile's
    /// cache, the default session's and the private session's keep what they hold, and their
    /// views are neither reloaded nor interrupted.
    fn session_cache_reload(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        let [x, y] = ["Cache X", "Cache Y"].map(|name| registry.create(name).unwrap());
        let second = ContainerId::from_raw(2).unwrap();
        let handle = |profile, container| {
            engine
                .owned_by(Owner {
                    profile,
                    container,
                    private: false,
                })
                .leased_by(Some(Arc::new(registry.acquire(profile).unwrap())))
        };
        let (hx, hx2, hy) = (
            handle(x, ContainerId::DEFAULT),
            handle(x, second),
            handle(y, ContainerId::DEFAULT),
        );
        let ordinary = engine.owned_by(Owner::DEFAULT);
        let private = ordinary.in_mode(true);
        let server = CacheServer::start();
        let pages = ["x", "x2", "y", "default", "private"];
        let tabs = pages.map(|_| TabId::next());
        let [tx, tx2, ty, td, tp] = tabs;
        open_tab(&hx, tx);
        open_tab(&hx2, tx2);
        open_tab(&hy, ty);
        open_tab(&ordinary, td);
        private.open(tp, Surface::default(), true, 60.0.into());
        assert!(deliver(runtime, fake).is_empty());
        let load = |runtime: &mut Runtime, handle: &Engine, tab, page: &str| {
            handle.send(Command::View(tab, ViewCommand::Load(server.url(page))));
            let _ = runtime;
        };
        for ((handle, tab), page) in [
            (&hx, tx),
            (&hx2, tx2),
            (&hy, ty),
            (&ordinary, td),
            (&private, tp),
        ]
        .into_iter()
        .zip(pages)
        {
            handle.send(Command::View(
                tab,
                ViewCommand::Resize {
                    width: 320,
                    height: 240,
                    scale: 1.0,
                },
            ));
            load(runtime, handle, tab, page);
        }
        assert!(deliver(runtime, fake).is_empty());
        pump_until(runtime, "every page to load once", || {
            pages.iter().all(|page| server.hits(page) == 1)
        });
        // Settle, so a late duplicate request would be seen.
        pump_until(runtime, "the caches to settle", {
            let until = Instant::now() + Duration::from_millis(500);
            move || Instant::now() >= until
        });
        let hits = || pages.map(|page| server.hits(page));
        assert_eq!(hits(), [1; 5]);
        let keys = [
            ContextKey::Persistent(x, ContainerId::DEFAULT),
            ContextKey::Persistent(x, second),
            ContextKey::Persistent(y, ContainerId::DEFAULT),
        ];
        assert!(keys.iter().all(|key| is_open(runtime, *key)));

        // Each session in turn, by a command only that session's own window can send.
        for (index, (handle, tab)) in [
            (&hx, tx),
            (&hx2, tx2),
            (&hy, ty),
            (&ordinary, td),
            (&private, tp),
        ]
        .into_iter()
        .enumerate()
        {
            let before = hits();
            handle.send(Command::ClearCacheAndReload(tab));
            assert!(deliver(runtime, fake).is_empty());
            pump_until(runtime, "the reload to reach the network", || {
                server.hits(pages[index]) == before[index] + 1
            });
            pump_until(runtime, "late requests", {
                let until = Instant::now() + Duration::from_millis(500);
                move || Instant::now() >= until
            });
            let mut expected = before;
            expected[index] += 1;
            assert_eq!(
                hits(),
                expected,
                "only {} went back to the network",
                pages[index]
            );
            // Every other session's cache still answers a fresh visit without the network.
            for (other, ((handle, tab), page)) in
                [(&hx, tx), (&hx2, tx2), (&hy, ty), (&ordinary, td)]
                    .into_iter()
                    .zip(pages)
                    .enumerate()
                    .filter(|(other, _)| *other != index)
            {
                let _ = other;
                load(runtime, handle, tab, page);
            }
            assert!(deliver(runtime, fake).is_empty());
            pump_until(runtime, "revisits", {
                let until = Instant::now() + Duration::from_millis(800);
                move || Instant::now() >= until
            });
            assert_eq!(
                hits(),
                expected,
                "clearing {} emptied another session's cache",
                pages[index]
            );
        }
        // Every view survived, in the context it opened in.
        for (tab, key) in tabs.iter().zip([
            BrowsingContextId::Persistent(x, ContainerId::DEFAULT),
            BrowsingContextId::Persistent(x, second),
            BrowsingContextId::Persistent(y, ContainerId::DEFAULT),
            BrowsingContextId::Persistent(ProfileId::DEFAULT, ContainerId::DEFAULT),
        ]) {
            assert_eq!(runtime.views[tab].view.context(), key);
        }
        assert!(runtime.views[&tp].view.is_private());

        for (handle, tab) in [
            (&hx, tx),
            (&hx2, tx2),
            (&hy, ty),
            (&ordinary, td),
            (&private, tp),
        ] {
            handle.send(Command::Close(tab));
        }
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        drop((hx, hx2, hy));
        for profile in [x, y] {
            registry.delete(profile).unwrap();
        }
    }

    /// The Task Manager is the application's: it lists every process with the contexts it works
    /// for, ends one only by the pair it listed, and the profile's next tab after its renderer is
    /// ended opens in the profile's own session.
    fn session_processes(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        let profile = registry.create("Process X").unwrap();
        let handle = engine
            .owned_by(Owner {
                profile,
                container: ContainerId::DEFAULT,
                private: false,
            })
            .leased_by(Some(Arc::new(registry.acquire(profile).unwrap())));
        let ordinary = engine.owned_by(Owner::DEFAULT);
        let server = CacheServer::start();
        let (tx, td) = (TabId::next(), TabId::next());
        open_tab(&handle, tx);
        open_tab(&ordinary, td);
        assert!(deliver(runtime, fake).is_empty());
        assert!(runtime.views[&tx].view.session_stores(1, true));
        for (page_owner, tab, page) in [(&handle, tx, "px"), (&ordinary, td, "pd")] {
            page_owner.send(Command::View(
                tab,
                ViewCommand::Resize {
                    width: 320,
                    height: 240,
                    scale: 1.0,
                },
            ));
            page_owner.send(Command::View(tab, ViewCommand::Load(server.url(page))));
        }
        assert!(deliver(runtime, fake).is_empty());
        pump_until(runtime, "both pages", || {
            server.hits("px") == 1 && server.hits("pd") == 1
        });

        let list = |runtime: &mut Runtime| {
            let app = handle.application();
            app.send(Command::Processes(tx));
            let mut updates = deliver(runtime, fake);
            match updates.pop() {
                Some(Update::Processes(tab, Ok(list))) if tab == tx => list,
                other => panic!("expected the process list, got {other:?}"),
            }
        };
        let hosting = |list: &[elaris_core::processes::Process], tab: TabId| {
            list.iter()
                .find(|process| process.tabs.iter().any(|t| t.view == tab.raw()))
                .cloned()
                .expect("a process hosts the tab")
        };
        let mut processes = list(runtime);
        let (mut x, mut d) = (hosting(&processes, tx), hosting(&processes, td));
        // Whom each process works for is identifiable, and no process serves both profiles.
        assert_eq!(
            x.contexts,
            [BrowsingContextId::Persistent(profile, ContainerId::DEFAULT)]
        );
        assert_eq!(
            d.contexts,
            [BrowsingContextId::Persistent(
                ProfileId::DEFAULT,
                ContainerId::DEFAULT
            )]
        );
        assert_ne!(x.id, d.id);

        // An ordinary handle cannot read or end processes: nothing reaches the engine.
        for window in [&handle, &ordinary] {
            window.send(Command::Processes(tx));
            window.send(Command::EndProcess(tx, x.id, x.pid));
        }
        assert_eq!(fake.commands.try_iter().count(), 0);

        // A pair that no longer names the process, such as a replacement under a recycled process
        // ID, ends nothing, and neither does one for the browser's own process.
        handle
            .application()
            .send(Command::EndProcess(tx, x.id, x.pid + 1));
        assert!(matches!(
            deliver(runtime, fake).as_slice(),
            [Update::EndProcessFailed(tab, _)] if *tab == tx
        ));
        let browser = processes.iter().find(|p| p.is_browser()).cloned();
        if let Some(browser) = browser {
            handle
                .application()
                .send(Command::EndProcess(tx, browser.id, browser.pid));
            assert!(matches!(
                deliver(runtime, fake).as_slice(),
                [Update::EndProcessFailed(..)]
            ));
        }
        processes = list(runtime);
        assert_eq!(hosting(&processes, tx).id, x.id);
        assert_eq!(hosting(&processes, td).id, d.id);

        // Ending the renderer reaches only it. The tab's view stays, in its own session with its
        // own storage, and the other profile's renderer carries on.
        handle
            .application()
            .send(Command::EndProcess(tx, x.id, x.pid));
        assert!(deliver(runtime, fake).is_empty());
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the process to end"
            );
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(10)))
                .unwrap();
            runtime.handle_events();
            processes = list(runtime);
            if !processes.iter().any(|process| process.id == x.id) {
                break;
            }
        }
        assert_eq!(hosting(&processes, td).id, d.id);
        // A page loaded before the replacement renderer exists is lost, so wait for it.
        let deadline = Instant::now() + Duration::from_secs(20);
        while !list(runtime)
            .iter()
            .any(|p| p.id != x.id && p.tabs.iter().any(|t| t.view == tx.raw()))
        {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a replacement renderer"
            );
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(10)))
                .unwrap();
            runtime.handle_events();
        }
        assert_eq!(
            runtime.views[&tx].view.context(),
            BrowsingContextId::Persistent(profile, ContainerId::DEFAULT)
        );
        // Ending it again, by the pair it was listed under, finds it gone and is not an error, and
        // does not reach whatever the engine started in its place.
        handle
            .application()
            .send(Command::EndProcess(tx, x.id, x.pid));
        assert!(deliver(runtime, fake).is_empty());
        // The tab shows Ladybird's crash page and waits for the user. Closing it and opening
        // another tab of the profile lands in the same session, with the storage the first tab
        // wrote, and the other profile's value still absent.
        handle.send(Command::Close(tx));
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        let tx = TabId::next();
        open_tab(&handle, tx);
        assert!(deliver(runtime, fake).is_empty());
        handle.send(Command::View(
            tx,
            ViewCommand::Resize {
                width: 320,
                height: 240,
                scale: 1.0,
            },
        ));
        handle.send(Command::View(tx, ViewCommand::Load(server.url("px2"))));
        assert!(deliver(runtime, fake).is_empty());
        pump_until(runtime, "the new tab to load", || server.hits("px2") == 1);
        assert!(runtime.views[&tx].view.session_stores(1, false));
        assert!(!runtime.views[&tx].view.session_stores(2, false));
        x = hosting(&list(runtime), tx);
        assert_eq!(
            x.contexts,
            [BrowsingContextId::Persistent(profile, ContainerId::DEFAULT)]
        );
        d = hosting(&list(runtime), td);
        assert_eq!(
            runtime.views[&td].view.context(),
            BrowsingContextId::Persistent(ProfileId::DEFAULT, ContainerId::DEFAULT)
        );
        let _ = d;

        for (window, tab) in [(&handle, tx), (&ordinary, td)] {
            window.send(Command::Close(tab));
        }
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        drop(handle);
        registry.delete(profile).unwrap();
    }

    /// Save Link As and Retry start in the session of the window that asked, for each of two
    /// profiles: the bytes come from that profile's own address, land where it chose, and a private
    /// window starts nothing.
    fn session_host_downloads(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        use crate::browser::Browser;
        use crate::engine::SessionCommand;
        use elaris_core::downloads::Status;
        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let profiles = ["Host X", "Host Y"].map(|name| registry.create(name).unwrap());
        let handles = profiles.map(|profile| {
            engine
                .owned_by(Owner {
                    profile,
                    container: ContainerId::DEFAULT,
                    private: false,
                })
                .leased_by(Some(Arc::new(registry.acquire(profile).unwrap())))
        });
        let dirs = ["x", "y"].map(|name| base.join(format!("host-{name}")));
        for dir in &dirs {
            std::fs::create_dir_all(dir).unwrap();
        }
        let mut browsers = handles.each_ref().map(|handle| {
            let mut browser = Browser::default();
            browser.connect(handle.clone());
            browser
        });
        for (handle, dir) in handles.iter().zip(&dirs) {
            handle.send(Command::InSession(
                handle.session_scope().unwrap(),
                SessionCommand::Directory(Some(dir.clone())),
            ));
        }
        let servers = [CacheServer::start(), CacheServer::start()];

        let run_until = |runtime: &mut Runtime,
                         browsers: &mut [Browser; 2],
                         what: &str,
                         done: &dyn Fn(&[Browser; 2]) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                for update in deliver(runtime, fake) {
                    fake.updates.send(update).unwrap();
                }
                runtime
                    .ladybird
                    .wait(Some(Duration::from_millis(5)))
                    .unwrap();
                for update in runtime.handle_events() {
                    fake.updates.send(update).unwrap();
                }
                for browser in browsers.iter_mut() {
                    browser.poll();
                }
                if done(browsers) {
                    return;
                }
                assert!(Instant::now() < deadline, "timed out waiting for {what}");
            }
        };
        let status = |browser: &Browser, id| {
            browser
                .downloads()
                .iter()
                .find(|download| download.id == id)
                .map(|download| download.status)
        };

        // Save Link As: the destination is the window's choice, the address its own profile's.
        let saved = [0, 1].map(|index| {
            let request =
                elaris_core::downloads::Request::new(servers[index].url(&format!("file-{index}")))
                    .destination(dirs[index].join("saved.txt"));
            browsers[index].start_download(request).unwrap()
        });
        run_until(runtime, &mut browsers, "both saves", &|browsers| {
            (0..2).all(|i| status(&browsers[i], saved[i]) == Some(Status::Completed))
        });
        for index in 0..2 {
            let text = std::fs::read_to_string(dirs[index].join("saved.txt")).unwrap();
            assert!(
                text.contains(&format!("/file-{index}")),
                "the bytes came from its own server"
            );
            assert_eq!(servers[index].hits(&format!("file-{index}")), 1);
            assert_eq!(servers[1 - index].hits(&format!("file-{index}")), 0);
            let other = 1 - index;
            assert!(status(&browsers[other], saved[index]).is_none());
            assert!(!dirs[other].join("saved.txt").exists() || other != index);
        }
        assert_ne!(
            std::fs::read_to_string(dirs[0].join("saved.txt")).unwrap(),
            std::fs::read_to_string(dirs[1].join("saved.txt")).unwrap(),
            "each profile saved what its own server sent"
        );

        // Retry: an address that refused the first time, served by the time the retry runs. It is
        // the same profile's session that asks again, and the other profile never sees it.
        let reserved = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = reserved.local_addr().unwrap();
        drop(reserved);
        let failed = browsers[0]
            .start_download(elaris_core::downloads::Request::new(format!(
                "http://{address}/retry"
            )))
            .unwrap();
        run_until(
            runtime,
            &mut browsers,
            "the refused download",
            &|browsers| status(&browsers[0], failed) == Some(Status::Failed),
        );
        let retry_server = CacheServer::start_on(address);
        let retried = browsers[0].retry_download(failed).unwrap();
        assert!(
            status(&browsers[0], failed).is_none(),
            "in place of the old record"
        );
        run_until(runtime, &mut browsers, "the retry", &|browsers| {
            status(&browsers[0], retried) == Some(Status::Completed)
        });
        assert_eq!(retry_server.hits("retry"), 1);
        assert!(servers.iter().all(|server| server.hits("retry") == 0));
        assert!(
            browsers[1]
                .downloads()
                .iter()
                .all(|download| download.id == saved[1])
        );

        // A private window starts nothing, whatever it asks.
        let mut private = Browser::default();
        private.private = true;
        private.connect(handles[0].clone());
        assert!(
            private
                .start_download(elaris_core::downloads::Request::new(
                    servers[0].url("private")
                ))
                .is_err()
        );
        assert!(deliver(runtime, fake).is_empty());
        assert_eq!(servers[0].hits("private"), 0);

        drop((browsers, private, handles));
        for profile in profiles {
            registry.delete(profile).ok();
        }
    }

    /// Sessions of independent profiles are saved by real windows, the application is started
    /// again over the same directories, and each profile restores its own tabs into its own native
    /// session with its own website storage. Sessions of identities that cannot be restored are
    /// refused whole and kept, a session from before profiles restores as the default profile's,
    /// and a private window leaves nothing to restore.
    fn session_restoration(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
    ) {
        use crate::app::AppState;
        use crate::profiles::Profiles;
        use elaris_session::{Session, SessionIdentity, SessionTab};

        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let default_paths = Paths::for_profile_root(&base.join("app"));
        let server = CacheServer::start();
        // Views other scenarios left open are not this one's.
        let before: std::collections::HashSet<TabId> = runtime.views.keys().copied().collect();
        let fresh = |runtime: &Runtime| -> Vec<TabId> {
            runtime
                .views
                .keys()
                .filter(|tab| !before.contains(tab))
                .copied()
                .collect()
        };
        let context = |profile| BrowsingContextId::Persistent(profile, ContainerId::DEFAULT);
        let urls =
            |name: &str| [format!("r{name}1"), format!("r{name}2")].map(|page| server.url(&page));

        // The application's first run: two profiles with a window each, and a third that is deleted
        // afterwards. Each stores a value of its own in its native session.
        let (x, y, gone, saved) = {
            let profiles = Profiles::open(default_paths.clone()).unwrap();
            let [x, y, gone] = ["Restore X", "Restore Y", "Restore Gone"]
                .map(|name| profiles.registry().create(name).unwrap());
            let mut saved = Vec::new();
            for (profile, name, value) in [(x, "x", 1), (y, "y", 2)] {
                let services = profiles.services(profile).unwrap();
                let mut window = AppState::for_profile(&services);
                for url in urls(name) {
                    window.browser.open_tab(&url).unwrap();
                }
                let handle = window.engine_handle(engine);
                window.browser.connect(handle.clone());
                assert!(deliver(runtime, fake).is_empty());
                let tabs = window.page_tabs();
                assert_eq!(tabs.len(), 2);
                for (tab, _) in &tabs {
                    assert_eq!(runtime.views[tab].view.context(), context(profile));
                }
                assert!(runtime.views[&tabs[0].0].view.session_stores(value, true));
                window.save_session_now().unwrap();
                saved.push((
                    profile,
                    std::fs::read(services.paths().session_file.clone()).unwrap(),
                ));
                for (tab, _) in tabs {
                    handle.send(Command::Close(tab));
                }
                assert!(deliver(runtime, fake).is_empty());
                runtime.handle_events();
            }
            // A private window of the same profile saves nothing, whatever it shows.
            let services = profiles.services(x).unwrap();
            let before = std::fs::read(services.paths().session_file.clone()).unwrap();
            let mut private = AppState::new_in(services.shared(), None);
            private.make_private();
            private
                .browser
                .open_tab(&server.url("private-only"))
                .unwrap();
            let handle = private.engine_handle(engine);
            private.browser.connect(handle.clone());
            assert!(deliver(runtime, fake).is_empty());
            assert!(runtime.views.values().any(|view| view.view.is_private()));
            private.persist_session_if_changed();
            services.storage().flush_on_close().unwrap();
            assert_eq!(
                std::fs::read(services.paths().session_file.clone()).unwrap(),
                before
            );
            for (tab, _) in private.page_tabs() {
                handle.send(Command::Close(tab));
            }
            assert!(deliver(runtime, fake).is_empty());
            runtime.handle_events();
            drop(private);
            profiles.registry().delete(gone).unwrap();
            (x, y, gone, saved)
        };
        assert!(fresh(runtime).is_empty());

        // The application starts again. A session from before profiles is the default profile's.
        let legacy = format!(
            r#"{{"version":5,"tabs":[{{"url":"{}","title":""}}],"active_tab":0}}"#,
            server.url("legacy")
        );
        Paths::for_profile_root(&base.join("app"))
            .create_directories()
            .unwrap();
        std::fs::write(&default_paths.session_file, legacy).unwrap();
        let profiles = Profiles::open(default_paths.clone()).unwrap();
        let start = |profile, runtime: &mut Runtime| {
            let services = profiles.services(profile).unwrap();
            let mut window = AppState::for_profile(&services);
            window.browser.connect(window.engine_handle(engine));
            assert!(deliver(runtime, fake).is_empty());
            (services, window)
        };

        let (_services, window) = start(ProfileId::DEFAULT, runtime);
        let tabs = window.page_tabs();
        assert_eq!(
            tabs.len(),
            1,
            "the legacy session restores into the default profile"
        );
        assert_eq!(
            runtime.views[&tabs[0].0].view.context(),
            context(ProfileId::DEFAULT)
        );
        let handle = window.engine_handle(engine);
        handle.send(Command::Close(tabs[0].0));
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        drop(window);

        // Each profile restores its own tabs, in its own native context, with its own storage.
        for (profile, name, value, other) in [(x, "x", 1, 2), (y, "y", 2, 1)] {
            let (services, mut window) = start(profile, runtime);
            window.wake_tabs();
            assert!(deliver(runtime, fake).is_empty());
            let tabs = window.page_tabs();
            let expected = urls(name).to_vec();
            assert_eq!(
                tabs.iter().map(|(_, url)| url.clone()).collect::<Vec<_>>(),
                expected,
                "{name} restores exactly its own tabs"
            );
            for (tab, _) in &tabs {
                let view = &runtime.views[tab].view;
                assert_eq!(view.context(), context(profile));
                assert!(view.session_stores(value, false));
                assert!(
                    !view.session_stores(other, false),
                    "{name} sees the other's storage"
                );
            }
            assert!(
                fresh(runtime)
                    .iter()
                    .all(|tab| !runtime.views[tab].view.is_private())
            );
            let handle = window.engine_handle(engine);
            for (tab, _) in tabs {
                handle.send(Command::Close(tab));
            }
            assert!(deliver(runtime, fake).is_empty());
            runtime.handle_events();
            drop((window, services));
        }

        // Another profile's session, a deleted profile's, an unknown one and another container's
        // are refused whole by a window of X, which opens nothing, and the file is kept as written.
        let services = profiles.services(x).unwrap();
        let own = saved
            .iter()
            .find(|(profile, _)| *profile == x)
            .unwrap()
            .1
            .clone();
        let other = saved
            .iter()
            .find(|(profile, _)| *profile == y)
            .unwrap()
            .1
            .clone();
        let foreign = |identity: SessionIdentity| {
            let mut session = Session::new(
                vec![SessionTab {
                    url: server.url("foreign"),
                    title: String::new(),
                    favicon: None,
                    pinned_page: None,
                    custom_title: None,
                }],
                0,
            );
            session.set_identity(identity);
            elaris_session::encode(&[session], true).unwrap()
        };
        let refused = [
            other,
            foreign(SessionIdentity {
                profile: gone.raw(),
                container: 1,
            }),
            foreign(SessionIdentity {
                profile: 9_999,
                container: 1,
            }),
            foreign(SessionIdentity {
                profile: x.raw(),
                container: 2,
            }),
        ];
        drop(services);
        for bytes in refused {
            let services = profiles.services(x).unwrap();
            std::fs::write(&services.paths().session_file, &bytes).unwrap();
            drop(services);
            // A fresh storage reads the planted file, as a restarted application would.
            let profiles = Profiles::open(default_paths.clone()).unwrap();
            let services = profiles.services(x).unwrap();
            let mut window = AppState::for_profile(&services);
            window.browser.connect(window.engine_handle(engine));
            assert!(deliver(runtime, fake).is_empty());
            assert!(
                window.page_tabs().is_empty(),
                "a refused session opens nothing"
            );
            assert!(fresh(runtime).is_empty());
            window
                .browser
                .open_tab(&server.url("after-refusal"))
                .unwrap();
            // Whatever the window saves from here on, the refused file stays as it was written.
            let _ = window.save_session_now();
            assert_eq!(
                std::fs::read(&services.paths().session_file).unwrap(),
                bytes
            );
            // Put away what the window opened, so the next one starts from nothing.
            window.browser.poll();
            let handle = window.engine_handle(engine);
            assert!(deliver(runtime, fake).is_empty());
            for (tab, _) in window.page_tabs() {
                handle.send(Command::Close(tab));
            }
            assert!(deliver(runtime, fake).is_empty());
            runtime.handle_events();
        }
        // Negative control: with its own file back, the same window restores.
        let profiles = Profiles::open(default_paths.clone()).unwrap();
        std::fs::write(&profiles.services(x).unwrap().paths().session_file, &own).unwrap();
        let profiles = Profiles::open(default_paths).unwrap();
        let services = profiles.services(x).unwrap();
        let window = AppState::for_profile(&services);
        assert_eq!(window.page_tabs().len(), 2);
        drop((window, services));

        for profile in [x, y] {
            profiles.registry().delete(profile).ok();
        }
    }

    /// Each profile's permissions and force dark live in its own session, outlive its retirement,
    /// and never leak from the engine's own session or from another profile.
    fn session_settings(
        runtime: &mut Runtime,
        engine: &Engine,
        fake: &crate::engine::FakeEngine,
        registry: &ProfileRegistry,
    ) {
        use elaris_core::permissions::{PermissionKind, PermissionState};

        let [chosen, unchosen] =
            ["Settings P", "Settings Q"].map(|name| registry.create(name).unwrap());
        let handle = |profile| {
            engine
                .owned_by(Owner {
                    profile,
                    container: ContainerId::DEFAULT,
                    private: false,
                })
                .leased_by(Some(Arc::new(registry.acquire(profile).unwrap())))
        };
        let [p, q] = [handle(chosen), handle(unchosen)];
        let key = ContextKey::Persistent(chosen, ContainerId::DEFAULT);
        let site = "https://example.com";

        // The engine's own session is dark; a profile's settings are about its own session.
        let ordinary = engine.owned_by(Owner::DEFAULT);
        ordinary.send(Command::ColorScheme(true));
        ordinary.send(Command::SetForceDark(true, Vec::new()));
        ordinary.send(Command::SetPermissionDefault(
            PermissionKind::Microphone,
            true,
        ));
        p.send(Command::SetForceDark(
            true,
            vec![("kept.example".into(), false)],
        ));
        p.send(Command::SetPermissionDefault(PermissionKind::Camera, true));
        p.send(Command::SetPermission(
            site.into(),
            PermissionKind::Camera,
            PermissionState::Allow,
        ));
        assert!(deliver(runtime, fake).is_empty());
        // Choosing a setting opens nothing.
        assert!(!is_open(runtime, key));

        let tabs = [TabId::next(), TabId::next()];
        open_tab(&p, tabs[0]);
        open_tab(&q, tabs[1]);
        assert!(deliver(runtime, fake).is_empty());
        let view =
            |runtime: &Runtime, tab| runtime.views[&tab].view.session_permission(site, "camera");
        let ready = |runtime: &Runtime, tab| {
            let view = &runtime.views[&tab].view;
            (
                view.session_permission(site, "camera").unwrap(),
                view.session_permission(site, "microphone").unwrap(),
                view.session_force_dark().unwrap(),
            )
        };
        // The profile's own choices, as soon as its session opened: camera blocked by default
        // with this site allowed, microphone (blocked only for the engine) left to prompt, and
        // force dark on with its one host override.
        assert_eq!(
            ready(runtime, tabs[0]),
            ((true, Some(true)), (false, None), (true, 1))
        );
        // A profile that chose nothing fails closed, and never takes the engine's force dark.
        assert_eq!(
            ready(runtime, tabs[1]),
            ((true, None), (true, None), (false, 0))
        );

        // A change while the session is open reaches it, and only it.
        p.send(Command::SetPermissionDefault(PermissionKind::Camera, false));
        p.send(Command::SetPermission(
            site.into(),
            PermissionKind::Camera,
            PermissionState::Block,
        ));
        assert!(deliver(runtime, fake).is_empty());
        assert_eq!(view(runtime, tabs[0]).unwrap(), (false, Some(false)));
        assert_eq!(view(runtime, tabs[1]).unwrap(), (true, None));
        // Force dark only applies while pages see a dark scheme.
        ordinary.send(Command::ColorScheme(false));
        assert!(deliver(runtime, fake).is_empty());
        assert!(!runtime.views[&tabs[0]].view.session_force_dark().unwrap().0);
        ordinary.send(Command::ColorScheme(true));
        assert!(deliver(runtime, fake).is_empty());
        assert!(runtime.views[&tabs[0]].view.session_force_dark().unwrap().0);

        // Retire the profile's session, and reopening brings every choice back.
        p.send(Command::Close(tabs[0]));
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        assert!(!is_open(runtime, key));
        let again = TabId::next();
        open_tab(&p, again);
        assert!(deliver(runtime, fake).is_empty());
        assert_eq!(
            ready(runtime, again),
            ((false, Some(false)), (false, None), (true, 1))
        );

        // A profile's autoplay and content blocking commands become its own session's, never the
        // engine's: each reaches the runtime as a session command for that profile's context.
        let before = ready(runtime, tabs[1]);
        q.send(Command::SetAutoplay(Default::default(), Vec::new()));
        q.send(Command::SetContentBlocking(true, Vec::new()));
        let queued: Vec<_> = fake.commands.try_iter().collect();
        assert_eq!(queued.len(), 2);
        assert!(queued.iter().all(|command| matches!(
            command,
            Command::InSession(scope, _) if scope.key == ContextKey::Persistent(unchosen, ContainerId::DEFAULT)
        )));
        drop(queued);
        assert_eq!(ready(runtime, tabs[1]), before);

        for (handle, tab) in [(&p, again), (&q, tabs[1])] {
            handle.send(Command::Close(tab));
        }
        assert!(deliver(runtime, fake).is_empty());
        runtime.handle_events();
        drop((p, q));
        for profile in [chosen, unchosen] {
            registry.delete(profile).unwrap();
        }
        // The engine's own session kept its settings throughout.
        ordinary.send(Command::SetForceDark(false, Vec::new()));
        assert!(deliver(runtime, fake).is_empty());
    }

    #[test]
    fn a_tab_of_a_profile_the_engine_does_not_serve_cannot_open_without_naming_its_context() {
        let (engine, fake) = Engine::fake();
        let owner = Owner {
            profile: {
                let home = tempfile::tempdir().unwrap();
                let registry = ProfileRegistry::open(Paths::for_profile_root(home.path())).unwrap();
                registry.create("Other").unwrap()
            },
            container: ContainerId::DEFAULT,
            private: false,
        };
        let handle = engine.owned_by(owner);
        // Sent by hand, bypassing the binding the handle sends: refused at the host.
        handle.send(Command::Open(
            TabId::next(),
            Surface::default(),
            false,
            60.0.into(),
            0,
        ));
        assert_eq!(fake.commands.try_iter().count(), 0);
        assert_ne!(owner.profile, ProfileId::DEFAULT);
    }
}
