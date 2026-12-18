// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc::channel;

use super::*;

#[test]
fn an_idle_engine_does_not_collect_window_tab_ids() {
    let (engine, fake) = Engine::fake();
    assert!(
        engine
            .updates_for(|| panic!("idle poll collected tabs"), false)
            .is_empty()
    );
    fake.updates.send(Update::Failed("gone".into())).unwrap();
    let collected = std::cell::Cell::new(false);
    engine.updates_for(
        || {
            collected.set(true);
            Vec::new()
        },
        false,
    );
    assert!(collected.get());
    assert_eq!(engine.failure_after(0), Some((1, "gone".into())));
}

#[test]
fn progress_held_for_absent_windows_keeps_the_announcement_and_the_newest_report() {
    let (engine, fake) = Engine::fake();
    let id = elaris_core::downloads::DownloadId::next().unwrap();
    for (status, bytes) in [
        (elaris_core::downloads::Status::Downloading, 0),
        (elaris_core::downloads::Status::Downloading, 1),
        (elaris_core::downloads::Status::Downloading, 2),
        (elaris_core::downloads::Status::Completed, 3),
    ] {
        fake.updates
            .send(Update::Download(
                id,
                elaris_core::downloads::Update {
                    filename: "file.zip".into(),
                    source_url: "https://example.com/file.zip".into(),
                    destination: None,
                    status,
                    bytes_downloaded: bytes,
                    total_bytes: None,
                    error: None,
                    private: false,
                    can_resume: false,
                    retrying: false,
                    announced: bytes == 0,
                    native_id: 1,
                },
                elaris_core::context::ContextKey::DEFAULT,
            ))
            .unwrap();
        // Only a private window polls.
        assert!(engine.updates_for(Vec::new, true).is_empty());
    }
    let held: Vec<_> = engine
        .updates_for(Vec::new, false)
        .into_iter()
        .map(|update| match update {
            Update::Download(_, download, _) => download.bytes_downloaded,
            _ => panic!("only downloads were sent"),
        })
        .collect();
    assert_eq!(held, [0, 3]);
}

fn resize(tab: u64, width: i32) -> Command {
    Command::View(
        TabId::from_raw(tab),
        ViewCommand::Resize {
            width,
            height: 10,
            scale: 2.0,
        },
    )
}

fn focus(tab: u64) -> Command {
    Command::View(TabId::from_raw(tab), ViewCommand::Focus(true))
}

fn drained(queue: impl IntoIterator<Item = Command>) -> (Vec<Command>, bool) {
    let (sender, receiver) = channel();
    queue.into_iter().for_each(|c| sender.send(c).unwrap());
    let mut applied = Vec::new();
    let open = drain(&receiver, |c| applied.push(c));
    (applied, open)
}

#[test]
fn applies_only_each_tabs_newest_resize_after_the_rest() {
    let (applied, open) = drained([
        resize(1, 1),
        focus(1),
        resize(2, 5),
        resize(1, 2),
        Command::ColorScheme(true),
        resize(1, 3),
    ]);
    assert!(open);
    assert_eq!(
        applied,
        [
            focus(1),
            Command::ColorScheme(true),
            resize(2, 5),
            resize(1, 3)
        ]
    );
}

#[test]
fn stops_at_shutdown_without_applying_what_follows() {
    let (applied, open) = drained([focus(1), resize(1, 1), Command::Shutdown, focus(2)]);
    assert!(!open);
    assert_eq!(applied, [focus(1)]);
}

#[test]
fn stops_once_the_browser_drops_its_engine() {
    let (sender, receiver) = channel::<Command>();
    drop(sender);
    assert!(!drain(&receiver, |_| unreachable!()));
}

#[test]
fn sending_wakes_the_engine_once_it_can_be_woken() {
    let (engine, fake) = Engine::fake();
    engine.send(focus(1));
    let woken = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&woken);
    let _ = engine.wake.set(Box::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    }));
    engine.shut_down();
    assert_eq!(woken.load(Ordering::Relaxed), 1);
    let queued: Vec<_> = fake.commands.try_iter().collect();
    assert_eq!(queued, [focus(1), Command::Shutdown]);
}

#[test]
fn command_batches_wake_only_after_queuing_and_on_early_exit() {
    let (engine, fake) = Engine::fake();
    let woken = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&woken);
    let _ = engine.wake.set(Box::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    }));

    drop(engine.batch());
    assert_eq!(woken.load(Ordering::Relaxed), 0);
    {
        let batch = engine.batch();
        batch.send(focus(1));
        batch.send(resize(1, 100));
        assert_eq!(woken.load(Ordering::Relaxed), 0);
    }
    assert_eq!(woken.load(Ordering::Relaxed), 1);
    assert_eq!(
        fake.commands.try_iter().collect::<Vec<_>>(),
        [focus(1), resize(1, 100)]
    );

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let batch = engine.batch();
        batch.send(focus(2));
        panic!("exit before the batch's end");
    }));
    assert!(result.is_err());
    assert_eq!(woken.load(Ordering::Relaxed), 2);
    assert_eq!(fake.commands.try_iter().collect::<Vec<_>>(), [focus(2)]);

    engine.send(focus(3));
    engine.send(focus(4));
    assert_eq!(woken.load(Ordering::Relaxed), 4);
}

#[test]
fn switching_tabs_wakes_once_and_preserves_command_order() {
    let (engine, fake) = Engine::fake();
    let mut browser = crate::browser::Browser::default();
    browser.note_scale(1.0);
    browser.note_dark(false);
    browser.set_viewport([100.0, 50.0]);
    browser.set_window_focus(true);
    browser.set_viewport_focus(true);
    let first = browser.open_tab("example.com").unwrap();
    let second = browser.open_tab("example.org").unwrap();
    browser.connect(engine.clone());
    browser.poll();
    browser.set_viewport([120.0, 50.0]);
    browser.poll();
    fake.commands.try_iter().for_each(drop);

    let woken = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&woken);
    let _ = engine.wake.set(Box::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    }));
    browser.activate_tab(second);
    assert_eq!(woken.load(Ordering::Relaxed), 1);
    assert_eq!(
        fake.commands.try_iter().collect::<Vec<_>>(),
        [
            Command::View(first, ViewCommand::Focus(false)),
            Command::View(first, ViewCommand::Visible(false)),
            Command::View(second, ViewCommand::Visible(true)),
            Command::View(
                second,
                ViewCommand::Resize {
                    width: 120,
                    height: 50,
                    scale: 1.0
                }
            ),
            Command::View(second, ViewCommand::Focus(true)),
        ]
    );
    browser.activate_tab(first);
    assert_eq!(woken.load(Ordering::Relaxed), 2);
    assert_eq!(
        fake.commands.try_iter().collect::<Vec<_>>(),
        [
            Command::View(second, ViewCommand::Focus(false)),
            Command::View(first, ViewCommand::Visible(true)),
            Command::View(first, ViewCommand::Focus(true)),
            Command::View(second, ViewCommand::Visible(false)),
        ]
    );
    browser.poll();
    assert_eq!(woken.load(Ordering::Relaxed), 2);
    assert!(fake.commands.try_recv().is_err());
}

#[test]
fn surfaces_are_equal_only_to_themselves() {
    let surface = Surface::default();
    assert_eq!(surface, surface.clone());
    assert_ne!(surface, Surface::default());
}

#[test]
fn reopened_views_capture_preview_revision_before_later_navigation() {
    let (engine, fake) = Engine::fake();
    let surface = Surface::default();
    let tab = TabId::from_raw(1);
    for _ in 0..3 {
        surface.request_preview_invalidation();
    }
    engine.open(tab, surface.clone(), false, 60.0.into());
    let restore = ViewCommand::Restore("https://example.com".into());
    assert!(restore.invalidates_preview());
    surface.request_preview_invalidation();
    engine.send(Command::View(tab, restore));
    let queued: Vec<_> = fake.commands.try_iter().collect();
    assert!(matches!(&queued[0], Command::Open(_, _, _, _, 3)));
    assert_eq!(surface.preview_source.revision(), 4);
}
