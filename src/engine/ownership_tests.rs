// SPDX-License-Identifier: GPL-3.0-only

use super::updates::{MAX_HELD_DOWNLOADS, MAX_HELD_NOTICES};
use super::*;
use elaris_core::context::{ContainerId, ContextKey, ProfileId};
use elaris_core::downloads::{DownloadId, Request as DownloadRequest, Update as DownloadUpdate};
use elaris_core::paths::Paths;
use elaris_core::permissions::{PermissionKind, PermissionState};
use elaris_core::profiles::ProfileRegistry;

/// Two windows of different profiles on one engine, as their own handles would be.
fn two_profiles() -> (tempfile::TempDir, Engine, Engine, FakeEngine) {
    let dir = tempfile::tempdir().unwrap();
    let registry = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
    let other = registry.create("Other").unwrap();
    let (engine, fake) = Engine::fake();
    let first = engine.owned_by(Owner {
        profile: ProfileId::DEFAULT,
        container: ContainerId::DEFAULT,
        private: false,
    });
    let second = engine.owned_by(Owner {
        profile: other,
        container: ContainerId::DEFAULT,
        private: false,
    });
    (dir, first, second, fake)
}

fn open(engine: &Engine, tab: TabId, private: bool) {
    engine.open(tab, Surface::default(), private, 60.0.into());
}

fn reload(tab: TabId) -> Command {
    Command::View(tab, ViewCommand::Reload)
}

fn queued(fake: &FakeEngine) -> Vec<String> {
    fake.commands
        .try_iter()
        // The context a handle names before it opens a view is checked in its own test.
        .filter(|command| !matches!(command, Command::BindTab(..)))
        .map(|command| match command {
            Command::Open(tab, ..) => format!("open {}", tab.raw()),
            Command::Close(tab) => format!("close {}", tab.raw()),
            Command::View(tab, _) => format!("view {}", tab.raw()),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_profile_cannot_command_a_view_of_another() {
    let (_dir, first, second, fake) = two_profiles();
    let (a, b) = (TabId::next(), TabId::next());
    open(&first, a, false);
    open(&second, b, false);
    // Interleaved: each profile acts on its own tab and then reaches for the other's.
    first.send(reload(a));
    second.send(reload(a));
    second.send(reload(b));
    first.send(reload(b));
    second.send(Command::Close(a));
    first.send(Command::SetDisplay(vec![a, b], 60.0.into()));
    first.send(Command::Close(a));
    second.send(Command::PreflightClose(b));
    first.send(Command::PreflightClose(b));

    assert_eq!(
        queued(&fake),
        [
            format!("open {}", a.raw()),
            format!("open {}", b.raw()),
            format!("view {}", a.raw()),
            format!("view {}", b.raw()),
            format!("close {}", a.raw()),
            format!("PreflightClose(TabId({}))", b.raw()),
        ]
    );
}

/// Every answer to something a page asked for goes to the view that asked. A profile that
/// knows another's tab cannot answer its passkey ceremony, permission prompt, dialog, picker
/// or external-link question, whatever request number it names.
#[test]
fn prompt_replies_stay_with_the_profile_that_owns_the_view() {
    let (_dir, first, second, fake) = two_profiles();
    let (a, b) = (TabId::next(), TabId::next());
    open(&first, a, false);
    open(&second, b, false);
    let replies = |tab| {
        [
            ViewCommand::ReplyToPasskey {
                request_id: 1,
                answer: elaris::engine_api::PasskeyAnswer::Pin("1234".into()),
            },
            ViewCommand::ReplyToPasskey {
                request_id: 1,
                answer: elaris::engine_api::PasskeyAnswer::Choose(0),
            },
            ViewCommand::ReplyToPermission {
                request_id: 1,
                choice: Some(true),
            },
            ViewCommand::AllowPermissionWhileVisiting { request_id: 1 },
            ViewCommand::ReplyToDialog {
                request_id: 1,
                response: Some("x".into()),
            },
            ViewCommand::ReplyToPicker {
                request_id: 1,
                response: None,
            },
            ViewCommand::ReplyToExternalUrl {
                request_id: 1,
                open: true,
            },
        ]
        .into_iter()
        .map(move |reply| Command::View(tab, reply))
    };
    let own = replies(a).count();
    for command in replies(a) {
        second.send(command);
    }
    for command in replies(b) {
        first.send(command);
    }
    // Only the two opens got through: nothing answered across profiles.
    assert_eq!(
        queued(&fake),
        [format!("open {}", a.raw()), format!("open {}", b.raw())]
    );
    // Positive control: the owner's own replies are admitted.
    for command in replies(a) {
        first.send(command);
    }
    assert_eq!(queued(&fake).len(), own);
}

/// Filter lists and their rules are the application's, shared by every session. Only the
/// application's own interface may manage them, never a window's ordinary handle, and never a
/// private window, whichever tab it names.
#[test]
fn only_the_application_manages_content_blocker_lists() {
    let (_dir, first, second, fake) = two_profiles();
    let private = first.in_mode(true);
    let (a, b, p) = (TabId::next(), TabId::next(), TabId::next());
    open(&first, a, false);
    open(&second, b, false);
    open(&private, p, true);
    let _ = queued(&fake);
    let commands = |tab: TabId| {
        vec![
            Command::AddContentBlockerSubscription {
                tab,
                url: "https://example.test/list.txt".into(),
            },
            Command::ImportContentBlockerList {
                tab,
                name: "x".into(),
                contents: String::new(),
            },
            Command::RemoveContentBlockerList {
                tab,
                identifier: "x".into(),
            },
            Command::GetContentBlockerLists(tab),
        ]
    };
    let rules = |handle: &Engine| {
        Command::SetCustomContentBlockerFilters(String::new(), handle.owner.key())
    };
    // Ordinary handles hold no such authority: default, secondary or private.
    for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
        for command in commands(tab).into_iter().chain([rules(handle)]) {
            handle.send(command);
        }
    }
    assert_eq!(queued(&fake).len(), 0);
    // With the application's authority a tab is still the sender's own to name.
    for command in commands(a) {
        second.application().send(command);
    }
    assert_eq!(
        queued(&fake).len(),
        0,
        "another profile's tab is no authority"
    );
    // A private window gains nothing persistent from it.
    for command in commands(p).into_iter().chain([rules(&private)]) {
        private.application().send(command);
    }
    assert_eq!(queued(&fake).len(), 0);
    // Positive controls: the default and a secondary profile's ordinary windows.
    for (handle, tab) in [(&first, a), (&second, b)] {
        for command in commands(tab).into_iter().chain([rules(handle)]) {
            handle.application().send(command);
        }
    }
    assert_eq!(queued(&fake).len(), 10);
    // A ruleset's rejection goes back to the window that sent it, so it cannot name another.
    first
        .application()
        .send(Command::SetCustomContentBlockerFilters(
            String::new(),
            second.owner.key(),
        ));
    assert_eq!(queued(&fake).len(), 0);
}

#[test]
fn only_the_engines_own_profile_changes_engine_wide_state() {
    let (_dir, first, second, fake) = two_profiles();
    // Conflicting settings from two profiles: the other profile's never reach the engine, so
    // they cannot change what the default profile browses with.
    for engine in [&second, &first, &second] {
        engine.send(Command::SetForceDark(true, Vec::new()));
        engine.send(Command::SetContentBlocking(true, Vec::new()));
        engine.send(Command::SetDownloadDirectory(None));
        engine.send(Command::SetPermissionDefault(PermissionKind::Camera, true));
        engine.send(Command::ClearBrowsingData(None, Default::default()));
    }
    assert_eq!(queued(&fake).len(), 5);
}

fn download(private: bool) -> DownloadUpdate {
    DownloadUpdate {
        filename: "file.zip".into(),
        source_url: "https://example.com/file.zip".into(),
        destination: None,
        status: elaris_core::downloads::Status::Downloading,
        bytes_downloaded: 1,
        total_bytes: None,
        error: None,
        private,
        can_resume: false,
        retrying: false,
        announced: true,
        native_id: 1,
    }
}

/// Actions on transfers stay with the window kind that owns them, whichever identifier is
/// named, and a profile's session transfers only with its own scope.
#[test]
fn download_actions_stay_with_their_own_kind_of_window() {
    let (_dir, first, second, fake) = two_profiles();
    let private = first.in_mode(true);
    let id = DownloadId::next().unwrap();
    let act = |private| Command::DownloadAction(id, DownloadAction::Cancel, private);
    private.send(act(false));
    first.send(act(true));
    second.send(act(false));
    second.send(act(true));
    private.send(Command::StartDownload(
        id,
        DownloadRequest::new("https://example.com/"),
    ));
    assert!(queued(&fake).is_empty());
    // Negative controls: each window's own.
    first.send(act(false));
    private.send(act(true));
    assert_eq!(queued(&fake).len(), 2);
}

/// A download update goes only to the windows of the context its session belongs to. It
/// waits for them, and closing a window never hands it to another.
#[test]
fn download_updates_reach_only_their_own_contexts_windows() {
    let (_dir, first, second, fake) = two_profiles();
    let private = first.in_mode(true);
    let origin = second.owner.key();
    let id = DownloadId::next().unwrap();
    // The same identifier from two sessions does not collide: they are different updates.
    for (id, origin, private) in [
        (id, origin, false),
        (id, ContextKey::DEFAULT, false),
        (id, ContextKey::Private(ProfileId::DEFAULT), true),
    ] {
        fake.updates
            .send(Update::Download(id, download(private), origin))
            .unwrap();
    }
    fake.updates
        .send(Update::DownloadActionFailed(id, "no".into(), origin))
        .unwrap();
    let origins = |updates: Vec<Update>| -> Vec<ContextKey> {
        updates.iter().filter_map(Update::origin).collect()
    };
    assert_eq!(
        origins(first.updates_for(Vec::new, false)),
        [ContextKey::DEFAULT]
    );
    assert_eq!(
        origins(private.updates_for(Vec::new, true)),
        [ContextKey::Private(ProfileId::DEFAULT)]
    );
    // With every window of the profile closed, nothing is redirected to another's.
    assert!(first.updates_for(Vec::new, false).is_empty());
    assert!(private.updates_for(Vec::new, true).is_empty());
    assert_eq!(
        origins(second.updates_for(Vec::new, false)),
        [origin, origin]
    );
}

fn report(
    status: elaris_core::downloads::Status,
    bytes: u64,
    private: bool,
    announced: bool,
) -> elaris_core::downloads::Update {
    elaris_core::downloads::Update {
        filename: "file.zip".into(),
        source_url: "https://example.com/file.zip".into(),
        destination: None,
        status,
        bytes_downloaded: bytes,
        total_bytes: None,
        error: None,
        private,
        can_resume: false,
        retrying: false,
        announced,
        native_id: 1,
    }
}

/// A window that never polls holds a bounded amount, however much arrives: pausing and
/// resuming one download keeps its announcement and newest report, and many downloads across
/// profiles drop the finished ones first and never the running.
#[test]
fn what_is_held_for_a_window_that_never_polls_is_bounded() {
    use elaris_core::downloads::Status;
    let (_dir, first, second, fake) = two_profiles();
    let x = second.owner.key();
    let held = |engine: &Engine| engine.updates.pending.lock().unwrap().len();
    let one = DownloadId::next().unwrap();
    for round in 0..1000 {
        let status = if round % 2 == 0 {
            Status::Paused
        } else {
            Status::Downloading
        };
        fake.updates
            .send(Update::Download(
                one,
                report(status, round, false, round == 0),
                x,
            ))
            .unwrap();
        // Only the default profile polls, so these wait for a window of the other.
        assert!(first.updates_for(Vec::new, false).is_empty());
    }
    assert_eq!(held(&first), 2, "the announcement and the newest report");
    // Simultaneous downloads: far more than may be held, some finished, some running.
    let running = DownloadId::next().unwrap();
    fake.updates
        .send(Update::Download(
            running,
            report(Status::Downloading, 0, false, true),
            x,
        ))
        .unwrap();
    for _ in 0..(MAX_HELD_DOWNLOADS * 2) {
        let id = DownloadId::next().unwrap();
        for (status, announced) in [(Status::Downloading, true), (Status::Completed, false)] {
            fake.updates
                .send(Update::Download(id, report(status, 1, false, announced), x))
                .unwrap();
        }
    }
    // Another profile's downloads are held beside them without displacing them.
    let own = DownloadId::next().unwrap();
    fake.updates
        .send(Update::Download(
            own,
            report(Status::Downloading, 0, false, true),
            ContextKey::DEFAULT,
        ))
        .unwrap();
    assert_eq!(first.updates_for(Vec::new, false).len(), 1);
    assert!(held(&first) <= MAX_HELD_DOWNLOADS * 2 + 2);
    let kept: Vec<_> = second
        .updates_for(Vec::new, false)
        .into_iter()
        .filter_map(|update| match update {
            Update::Download(id, _, _) => Some(id),
            _ => None,
        })
        .collect();
    assert!(
        kept.contains(&running),
        "a running download is never dropped"
    );
    assert!(kept.len() <= MAX_HELD_DOWNLOADS * 2 + 2);
    // Every report in the queue is the last of its download or its announcement.
    // Notices are bounded per context too, and the newest survive.
    for n in 0..(MAX_HELD_NOTICES * 3) {
        fake.updates
            .send(Update::DownloadStartFailed(
                DownloadId::next().unwrap(),
                n.to_string(),
                x,
            ))
            .unwrap();
        assert!(first.updates_for(Vec::new, false).is_empty());
    }
    let notices = second.updates_for(Vec::new, false);
    assert_eq!(notices.len(), MAX_HELD_NOTICES);
    assert!(matches!(
        notices.last(),
        Some(Update::DownloadStartFailed(_, error, _)) if *error == (MAX_HELD_NOTICES * 3 - 1).to_string()
    ));
}

/// A private session's cancellation leaves only itself held, so a window that polls late
/// never lists what the session took with it, and a closed window releases its lease.
#[test]
fn held_private_downloads_collapse_and_closed_windows_release_their_lease() {
    use elaris_core::downloads::Status;
    let (_dir, first, _second, fake) = two_profiles();
    let private = first.in_mode(true);
    let origin = ContextKey::Private(ProfileId::DEFAULT);
    let id = DownloadId::next().unwrap();
    for (status, announced) in [
        (Status::Downloading, true),
        (Status::Downloading, false),
        (Status::Cancelled, false),
    ] {
        fake.updates
            .send(Update::Download(
                id,
                report(status, 1, true, announced),
                origin,
            ))
            .unwrap();
        assert!(first.updates_for(Vec::new, false).is_empty());
    }
    let held = private.updates_for(Vec::new, true);
    assert!(matches!(
        held.as_slice(),
        [Update::Download(_, download, _)] if download.status == Status::Cancelled
    ));
    // Held updates name a context and hold no lease, so closing the window frees it.
    let dir = tempfile::tempdir().unwrap();
    let registry = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
    let profile = registry.create("Leased").unwrap();
    let lease = Arc::new(registry.acquire(profile).unwrap());
    let window = first
        .owned_by(Owner {
            profile,
            container: ContainerId::DEFAULT,
            private: false,
        })
        .leased_by(Some(Arc::clone(&lease)));
    let before = Arc::strong_count(&lease);
    fake.updates
        .send(Update::Download(
            DownloadId::next().unwrap(),
            report(Status::Downloading, 0, false, true),
            window.owner.key(),
        ))
        .unwrap();
    assert!(first.updates_for(Vec::new, false).is_empty());
    assert_eq!(Arc::strong_count(&lease), before);
    drop(window);
    assert_eq!(Arc::strong_count(&lease), before - 1);
}

/// A saved permission or a rejected ruleset goes only to the windows of the context it is
/// about, so another profile never stores another's choice or hears another's error.
#[test]
fn saved_permissions_and_rejected_rules_reach_only_their_own_contexts_windows() {
    let (_dir, first, second, fake) = two_profiles();
    let private = first.in_mode(true);
    let (x, d) = (second.owner.key(), ContextKey::DEFAULT);
    let own = ContextKey::Private(ProfileId::DEFAULT);
    let saved = |origin: &str, key| {
        Update::PermissionSaved(
            origin.into(),
            PermissionKind::Camera,
            PermissionState::Allow,
            key,
        )
    };
    for update in [
        saved("https://x.test", x),
        saved("https://d.test", d),
        saved("https://p.test", own),
        Update::ContentBlockerRulesRejected("x".into(), x),
        Update::ContentBlockerRulesRejected("d".into(), d),
    ] {
        fake.updates.send(update).unwrap();
    }
    let text = |updates: Vec<Update>| -> Vec<String> {
        updates
            .into_iter()
            .map(|update| match update {
                Update::PermissionSaved(origin, ..) => origin,
                Update::ContentBlockerRulesRejected(error, _) => error,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    };
    assert_eq!(
        text(first.updates_for(Vec::new, false)),
        ["https://d.test", "d"]
    );
    assert_eq!(
        text(private.updates_for(Vec::new, true)),
        ["https://p.test"]
    );
    // Nothing is redirected to another window once the first ones have taken theirs.
    assert!(first.updates_for(Vec::new, false).is_empty());
    assert_eq!(
        text(second.updates_for(Vec::new, false)),
        ["https://x.test", "x"]
    );
}

/// A private window of the default profile is not the default profile's ordinary session: it
/// cannot change or clear what persists, though its UI might offer to.
#[test]
fn a_private_window_cannot_change_the_default_sessions_state() {
    let (_dir, first, _second, fake) = two_profiles();
    let private = first.in_mode(true);
    let default_session = || {
        vec![
            Command::SetForceDark(true, Vec::new()),
            Command::SetContentBlocking(true, Vec::new()),
            Command::SetDownloadDirectory(None),
            Command::SetPermissionDefault(PermissionKind::Camera, true),
            Command::ClearBrowsingData(None, Default::default()),
            Command::SetAutoplay(elaris_core::permissions::AutoplayPolicy::Block, Vec::new()),
        ]
    };
    for command in default_session() {
        private.send(command);
        private
            .application()
            .send(Command::ClearBrowsingData(None, Default::default()));
    }
    assert!(queued(&fake).is_empty());
    // Negative control: the same commands from the ordinary window are admitted.
    for command in default_session() {
        first.send(command);
    }
    assert_eq!(queued(&fake).len(), 6);
    // Appearance is shared by every window and stays open to a private one.
    private.send(Command::ColorScheme(true));
    assert_eq!(queued(&fake).len(), 1);
}

/// Reading processes, ending one and stopping the engine are the application's, sent through
/// its own handle for a tab the sender owns. An ordinary handle cannot, whoever it is.
#[test]
fn process_commands_need_the_applications_authority() {
    let (_dir, first, second, fake) = two_profiles();
    let private = first.in_mode(true);
    let (a, b, p) = (TabId::next(), TabId::next(), TabId::next());
    open(&first, a, false);
    open(&second, b, false);
    open(&private, p, true);
    let _ = queued(&fake);
    let commands = |tab| [Command::Processes(tab), Command::EndProcess(tab, 7, 1234)];
    for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
        for command in commands(tab) {
            handle.send(command);
        }
        handle.send(Command::Shutdown);
    }
    assert!(queued(&fake).is_empty(), "no ordinary handle may");
    // The Task Manager's tab must be the sender's own.
    second.application().send(Command::Processes(a));
    second.application().send(Command::EndProcess(a, 7, 1234));
    assert!(queued(&fake).is_empty());
    // Positive controls: the application's handle, for each kind of window.
    for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
        for command in commands(tab) {
            handle.application().send(command);
        }
    }
    assert_eq!(queued(&fake).len(), 6);
}

/// Installing and removing extensions changes the default profile, so only the application's
/// own interface in that profile's ordinary window may, for a tab it owns.
#[test]
fn extension_commands_need_the_application_in_the_default_profiles_ordinary_window() {
    let (_dir, first, second, fake) = two_profiles();
    let private = first.in_mode(true);
    let (a, b, p) = (TabId::next(), TabId::next(), TabId::next());
    open(&first, a, false);
    open(&second, b, false);
    open(&private, p, true);
    let _ = queued(&fake);
    let list = |tab| Command::Extensions(tab, elaris::ladybird::ExtensionManagement::List);
    for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
        handle.send(list(tab));
    }
    assert!(queued(&fake).is_empty(), "no ordinary handle may");
    // Another window's tab is not the sender's own.
    first.application().send(list(b));
    assert!(queued(&fake).is_empty());
    // A private window, and a profile with its own session, hold the authority and still
    // have no extensions to manage.
    private.application().send(list(p));
    second.application().send(list(b));
    assert!(queued(&fake).is_empty());
    first.application().send(list(a));
    assert_eq!(queued(&fake).len(), 1);
}

#[test]
fn a_view_cannot_open_in_the_wrong_mode_or_take_a_tab_that_exists() {
    let (_dir, first, second, fake) = two_profiles();
    let (a, b) = (TabId::next(), TabId::next());
    // A non-private window cannot open a private view, whichever tab it names.
    open(&first, a, true);
    assert!(queued(&fake).is_empty());
    open(&first, a, false);
    open(&first, b, false);
    // A tab another profile already owns cannot be taken by opening it again.
    open(&second, a, false);
    open(&second, b, false);
    assert_eq!(
        queued(&fake),
        [format!("open {}", a.raw()), format!("open {}", b.raw())]
    );
}

#[test]
fn a_closed_tab_is_not_claimed_by_another_profile_and_a_reset_keeps_its_owner() {
    let (_dir, first, second, fake) = two_profiles();
    let a = TabId::next();
    open(&first, a, false);
    first.send(Command::CloseForReset(a, 1));
    // The reset reuses the identity: only its owner can open it again.
    open(&second, a, false);
    open(&first, a, false);
    first.send(Command::Close(a));
    // A closed tab stays its owner's, so it can wake, and nobody else can take or command it.
    open(&second, a, false);
    second.send(reload(a));
    open(&first, a, false);
    assert_eq!(
        queued(&fake),
        [
            format!("open {}", a.raw()),
            format!("{:?}", Command::CloseForReset(a, 1)),
            format!("open {}", a.raw()),
            format!("close {}", a.raw()),
            format!("open {}", a.raw()),
        ]
    );
}

/// A context cannot claim a tab another has named or opened, nor one the browser never issued,
/// and a naming is used up by the open it was for.
#[test]
fn a_tab_binds_only_once_to_the_owner_that_names_it() {
    let (_dir, first, second, _fake) = two_profiles();
    let named = |engine: &Engine, tab: TabId| {
        engine.admit(&Command::BindTab(
            tab,
            engine.owner.key(),
            engine.lease.clone(),
        ))
    };
    let (a, b) = (TabId::next(), TabId::next());
    // The second profile names a tab first: nobody else can open or name it afterwards.
    assert!(named(&second, a));
    assert!(!named(&first, a), "a pending tab is not another's to name");
    assert!(!named(&second, a), "a naming is not repeated");
    assert!(
        !first.admit(&open_command(a)),
        "nor opened from another context"
    );
    assert!(second.admit(&open_command(a)));
    assert!(!named(&first, a), "an open tab is not another's to name");
    // The naming was used up: the same owner must name again before reopening.
    assert!(!second.admit(&open_command(a)));
    assert!(named(&second, a));
    assert!(second.admit(&open_command(a)));
    // A tab the browser never issued cannot be named or opened by anyone.
    let forged = TabId::from_raw(u64::MAX - 7);
    assert!(!named(&second, forged));
    assert!(!first.admit(&open_command(forged)));
    // A released tab is stale: its identity can no longer be claimed.
    b.release();
    assert!(!named(&second, b));
    assert!(!first.admit(&open_command(b)));
}

fn open_command(tab: TabId) -> Command {
    Command::Open(tab, Surface::default(), false, 60.0.into(), 0)
}

/// A tab named by one context cannot be opened by another, and a refused open leaves the
/// owner's naming in place.
#[test]
fn another_owner_cannot_consume_a_pending_binding() {
    let (_dir, first, second, _fake) = two_profiles();
    let a = TabId::next();
    let key = second.owner.key();
    assert!(second.admit(&Command::BindTab(a, key, second.lease.clone())));
    // The default profile opens it with no naming of its own, as it always may for a tab
    // nobody else has claimed. This one is claimed, so it is refused.
    assert!(!first.admit(&open_command(a)));
    assert!(second.admit(&open_command(a)));
}

/// A popup keeps the context of the tab that opened it, and only its owner can adopt one.
#[test]
fn popups_join_only_their_openers_owner() {
    let (_dir, first, second, _fake) = two_profiles();
    let (opener, popup, other) = (TabId::next(), TabId::next(), TabId::next());
    assert!(first.admit(&open_command(opener)));
    let adopt = |source, tab| Command::AdoptPopup {
        source,
        request: 1,
        tab,
        surface: Surface::default(),
        display: 60.0.into(),
    };
    assert!(
        !second.admit(&adopt(opener, popup)),
        "another context's opener"
    );
    assert!(first.admit(&adopt(opener, popup)));
    assert!(!second.admit(&reload(popup)));
    assert!(
        !first.admit(&adopt(opener, popup)),
        "a popup is adopted once"
    );
    assert!(!first.admit(&adopt(opener, TabId::from_raw(u64::MAX - 9))));
    assert!(
        !first.admit(&adopt(other, TabId::next())),
        "an opener nobody opened"
    );
}
