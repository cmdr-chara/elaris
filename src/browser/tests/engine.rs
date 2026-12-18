// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::engine::{TabUpdate, Update};
use crate::tab::Tab;
use elaris_ui::{Key as RuneKey, KeyEvent, Mods};

#[test]
fn a_tab_opened_before_the_engine_opens_once_it_connects() {
    let mut browser = Browser::default();
    let tab = browser.open_tab("example.com").unwrap();
    let (engine, fake) = Engine::fake();
    browser.connect(engine);
    assert_eq!(
        sent(&fake),
        [Command::Open(
            tab,
            surface(&browser, tab),
            false,
            60.0.into(),
            0
        )]
    );
    assert_eq!(browser.active_tab().map(Tab::id), Some(tab));
}

#[test]
fn restored_background_tabs_open_their_views_only_when_selected() {
    let mut browser = Browser::default();
    let active = browser.open_tab("active.example").unwrap();
    let first_background = browser.restore_tab("first.example", "First", true).unwrap();
    let second_background = browser
        .restore_tab("second.example", "Second", true)
        .unwrap();
    let closed_background = browser
        .restore_tab("closed.example", "Closed", true)
        .unwrap();
    let (engine, fake) = Engine::fake();

    browser.connect(engine);

    let opened = |commands: &[Command]| {
        commands
            .iter()
            .filter_map(|command| match command {
                Command::Open(id, _, _, _, _) => Some(*id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        opened(&sent(&fake)),
        [active],
        "connecting a restored window opens only its selected page"
    );

    browser.close_tab(closed_background);
    assert!(
        sent(&fake).iter().all(|command| !matches!(
            command,
            Command::Close(id) if *id == closed_background
        )),
        "closing an unopened restored tab sends no engine close command"
    );

    lay_out(&mut browser, [100.0, 50.0], 1.0, false);
    browser.poll();
    assert!(sent(&fake).iter().any(|command| matches!(
        command,
        Command::View(id, ViewCommand::Load(url))
            if *id == active && url == "https://active.example"
    )));

    browser.activate_tab(first_background);
    let first_commands = sent(&fake);
    assert_eq!(opened(&first_commands), [first_background]);
    assert!(
        first_commands.iter().any(|command| matches!(
            command,
            Command::View(id, ViewCommand::Load(url))
                if *id == first_background && url == "https://first.example"
        )),
        "the selected page loads into its own view"
    );

    browser.activate_tab(second_background);
    let second_commands = sent(&fake);
    assert_eq!(
        opened(&second_commands),
        [second_background],
        "switching to another restored tab creates only that view"
    );
    assert!(
        second_commands.iter().any(|command| matches!(
            command,
            Command::View(id, ViewCommand::Load(url))
                if *id == second_background && url == "https://second.example"
        )),
        "switching tabs keeps each page associated with its tab"
    );
}

#[test]
fn restored_view_open_count_stays_at_the_visible_tab_count() {
    for tab_count in [1, 5, 10, 25, 50] {
        let mut browser = Browser::default();
        let active = browser.open_tab("active.example").unwrap();
        for index in 1..tab_count {
            browser
                .restore_tab(&format!("background-{index}.example"), "Background", true)
                .unwrap();
        }
        let (engine, fake) = Engine::fake();

        browser.connect(engine);

        let opened: Vec<_> = sent(&fake)
            .into_iter()
            .filter_map(|command| match command {
                Command::Open(id, _, _, _, _) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(
            opened,
            [active],
            "a restored {tab_count}-tab window opens only its selected page"
        );
    }
}

#[test]
fn restored_split_opens_both_visible_views_and_defers_other_tabs() {
    let mut browser = Browser::default();
    let left = browser.open_tab("left.example").unwrap();
    let right = browser.restore_tab("right.example", "Right", true).unwrap();
    let background = browser
        .restore_tab("background.example", "Background", true)
        .unwrap();
    browser.split = crate::browser::split::Split::of(&[left, right], 0.5);
    let (engine, fake) = Engine::fake();

    browser.connect(engine);

    let opened: Vec<_> = sent(&fake)
        .into_iter()
        .filter_map(|command| match command {
            Command::Open(id, _, _, _, _) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(opened, [left, right]);
    assert!(
        browser.tab(background).unwrap().engine.deferred_load,
        "a page outside the restored split remains deferred"
    );
}

#[test]
fn connection_applies_accessibility_enabled_before_engine_start() {
    let mut browser = Browser::default();
    let tab = browser.open_tab("example.com").unwrap();
    browser.set_accessibility(true);
    let (engine, fake) = Engine::fake();

    browser.connect(engine);

    assert_eq!(
        sent(&fake),
        [
            Command::Open(tab, surface(&browser, tab), false, 60.0.into(), 0),
            Command::View(tab, ViewCommand::SetAccessibility(true)),
        ],
        "a view opened during connection must inherit the current accessibility setting"
    );
}

#[test]
fn a_deferred_tab_uses_current_settings_when_its_view_is_created() {
    let mut browser = Browser::default();
    browser.open_tab("active.example").unwrap();
    let deferred = browser
        .restore_tab("deferred.example", "Deferred", true)
        .unwrap();
    browser.set_zoom_preferences(125, &Default::default());
    browser.set_accessibility(true);
    lay_out(&mut browser, [100.0, 50.0], 1.0, false);
    let (engine, fake) = Engine::fake();

    browser.connect(engine);
    sent(&fake);
    browser.activate_tab(deferred);

    let commands = sent(&fake);
    assert!(commands.contains(&Command::Open(
        deferred,
        surface(&browser, deferred),
        false,
        60.0.into(),
        0
    )));
    assert!(commands.contains(&Command::View(deferred, ViewCommand::SetZoom(125),)));
    assert!(commands.contains(&Command::View(
        deferred,
        ViewCommand::SetAccessibility(true),
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::View(id, ViewCommand::Load(url))
            if *id == deferred && url == "https://deferred.example"
    )));
}

#[test]
fn navigating_a_deferred_tab_before_selection_loads_its_latest_url() {
    let mut browser = Browser::default();
    browser.open_tab("active.example").unwrap();
    let deferred = browser.restore_tab("old.example", "Old", true).unwrap();
    let (engine, fake) = Engine::fake();

    browser.connect(engine);
    lay_out(&mut browser, [100.0, 50.0], 1.0, false);
    browser.poll();
    sent(&fake);

    browser
        .navigate(deferred, "new.example/path")
        .expect("deferred tab can navigate before it has a view");
    assert!(sent(&fake).iter().all(|command| !matches!(
        command,
        Command::Open(id, ..) | Command::View(id, _) if *id == deferred
    )));
    assert_eq!(
        browser
            .tab(deferred)
            .unwrap()
            .engine
            .pending_load
            .as_deref(),
        Some("https://new.example/path")
    );

    browser.activate_tab(deferred);

    let commands = sent(&fake);
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::Open(id, ..) if *id == deferred
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::View(id, ViewCommand::Load(url))
            if *id == deferred && url == "https://new.example/path"
    )));
    assert!(commands.iter().all(|command| !matches!(
        command,
        Command::View(id, ViewCommand::Load(url))
            if *id == deferred && url == "https://old.example"
    )));
}

#[test]
fn a_deferred_tab_survives_engine_restart_until_it_is_selected() {
    let (mut browser, fake) = ready();
    browser.open_tab("active.example").unwrap();
    let deferred = browser
        .restore_tab("deferred.example", "Deferred", true)
        .unwrap();
    browser.poll();
    sent(&fake);

    browser.engine.as_ref().unwrap().fake_restart();
    assert!(browser.poll().engine_restarted);
    let tab = browser.tab(deferred).unwrap();
    assert!(tab.asleep);
    assert_eq!(tab.engine.pending_load.as_deref(), Some(tab.url.as_str()));
    assert!(sent(&fake).iter().all(|command| !matches!(
        command,
        Command::Open(id, ..) if *id == deferred
    )));

    browser.activate_tab(deferred);
    let commands = sent(&fake);
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::Open(id, ..) if *id == deferred
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::View(id, ViewCommand::Load(url))
            if *id == deferred && url == "https://deferred.example"
    )));
}

#[test]
fn transferring_a_deferred_tab_opens_its_own_surface_in_the_destination() {
    let (engine, fake) = Engine::fake();
    let mut source = Browser::default();
    let mut destination = Browser::default();
    source.open_tab("source.example").unwrap();
    let deferred = source
        .restore_tab("deferred.example", "Deferred", true)
        .unwrap();
    destination.open_tab("destination.example").unwrap();
    source.connect(engine.clone());
    destination.connect(engine);
    lay_out(&mut source, [100.0, 50.0], 1.0, false);
    lay_out(&mut destination, [100.0, 50.0], 1.0, false);
    source.poll();
    destination.poll();
    sent(&fake);

    let page_surface = surface(&source, deferred);
    source
        .transfer_tab(
            &mut destination,
            deferred,
            crate::tab::TabSection::Regular,
            0,
        )
        .unwrap();

    assert!(source.tab(deferred).is_none());
    assert_eq!(surface(&destination, deferred), page_surface);
    let commands = sent(&fake);
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::Open(id, opened_surface, false, _, _) if *id == deferred && *opened_surface == page_surface
    )));
    assert!(
        commands.iter().any(|command| matches!(
            command,
            Command::View(id, ViewCommand::Load(url))
                if *id == deferred && url == "https://deferred.example"
        )),
        "transferred page commands: {commands:#?}"
    );
}

#[test]
fn a_known_color_scheme_reaches_the_engine_before_views_open() {
    let mut browser = Browser::default();
    browser.open_tab("example.com").unwrap();
    browser.note_dark(true);
    let (engine, fake) = Engine::fake();

    browser.connect(engine);

    assert!(matches!(
        sent(&fake).as_slice(),
        [Command::ColorScheme(true), Command::Open(..)]
    ));
}

#[test]
fn a_private_browser_opens_every_page_in_the_private_session() {
    let (engine, fake) = Engine::fake();
    let mut browser = Browser {
        private: true,
        ..Browser::default()
    };
    browser.connect(engine);
    let tab = browser.open_tab("example.com").unwrap();
    assert!(
        sent(&fake)
            .iter()
            .any(|command| matches!(command, Command::Open(id, _, true, _, _) if *id == tab))
    );
}

#[test]
fn shared_engine_updates_are_demultiplexed_to_the_owning_browser_window() {
    let (engine, fake) = Engine::fake();
    let mut first = Browser::default();
    let mut second = Browser::default();
    first.connect(engine.clone());
    second.connect(engine);
    let first_tab = first.open_tab("first.example").unwrap();
    let second_tab = second.open_tab("second.example").unwrap();
    assert_ne!(first_tab, second_tab);

    fake.updates
        .send(Update::Tab(
            first_tab,
            TabUpdate::Title("First window".into()),
        ))
        .unwrap();
    fake.updates
        .send(Update::Tab(
            second_tab,
            TabUpdate::Title("Second window".into()),
        ))
        .unwrap();

    first.poll();
    assert_eq!(first.tab(first_tab).unwrap().title, "First window");
    assert!(second.tab(second_tab).unwrap().title.is_empty());
    second.poll();
    assert_eq!(second.tab(second_tab).unwrap().title, "Second window");
}

#[test]
fn updates_for_a_closed_window_tab_are_discarded_without_affecting_other_windows() {
    let (engine, fake) = Engine::fake();
    let mut first = Browser::default();
    let mut second = Browser::default();
    first.connect(engine.clone());
    second.connect(engine);
    let closed_tab = first.open_tab("closed.example").unwrap();
    let live_tab = second.open_tab("live.example").unwrap();
    first.close_tab(closed_tab);
    fake.updates
        .send(Update::Tab(closed_tab, TabUpdate::Title("stale".into())))
        .unwrap();
    fake.updates
        .send(Update::Tab(live_tab, TabUpdate::Title("live".into())))
        .unwrap();

    first.poll();
    second.poll();
    assert_eq!(second.tab(live_tab).unwrap().title, "live");
}

#[test]
fn an_engine_failure_shows_in_every_tab_and_new_ones() {
    let (mut browser, fake) = ready();
    let tab = browser.open_tab("example.com").unwrap();
    fake.updates.send(Update::Failed("gone".into())).unwrap();
    assert!(browser.poll().changed);
    assert_eq!(browser.tab(tab).unwrap().error.as_deref(), Some("gone"));
    let later = browser.open_tab("example.org").unwrap();
    assert_eq!(browser.tab(later).unwrap().error.as_deref(), Some("gone"));
}

#[test]
fn a_restarted_engine_has_every_tab_open_its_view_again() {
    let (mut browser, fake) = ready();
    let first = browser.open_tab("example.com").unwrap();
    let second = browser.open_tab("example.org").unwrap();
    let shown = browser.active_tab().map(Tab::id).unwrap();
    let background = if shown == first { second } else { first };
    browser.poll();
    browser.engine.as_ref().unwrap().fake_restart();
    drop(sent(&fake));

    let polled = browser.poll();
    assert!(polled.engine_restarted && polled.changed);
    // A tab out of sight waits, with no history for Ladybird to restore, until it is shown.
    let waiting = browser.tab(background).unwrap();
    assert!(waiting.asleep && !waiting.engine.restore);
    assert_eq!(
        waiting.engine.pending_load.as_deref(),
        Some(waiting.url.as_str())
    );
    // The tab on screen opens a view again at once.
    assert!(!browser.tab(shown).unwrap().asleep);
    assert!(
        sent(&fake)
            .iter()
            .any(|command| matches!(command, Command::Open(id, ..) if *id == shown))
    );
    // The same restart is noticed once.
    assert!(!browser.poll().engine_restarted);
}

#[test]
fn a_page_that_keeps_crashing_is_reloaded_only_once_in_a_while() {
    let (mut browser, _fake) = ready();
    let tab = browser.open_tab("example.com").unwrap();
    assert!(browser.allow_crash_reload(tab));
    assert!(!browser.allow_crash_reload(tab));
}

#[test]
fn shutting_down_asks_the_engine_to_stop() {
    let (mut browser, fake) = connected();
    browser.shut_down();
    assert_eq!(sent(&fake), [Command::Shutdown]);
}

#[test]
fn closing_a_window_suspends_pages_without_stopping_the_engine() {
    let (mut browser, fake) = ready();
    let tab = browser.open_tab("example.com").unwrap();
    browser.poll();
    sent(&fake);
    browser.set_window_focus(true);
    browser.suspend_window();

    assert_eq!(sent(&fake), [view(tab, ViewCommand::Visible(false)),]);
    assert!(!browser.window_focused());
}

#[test]
fn an_idling_window_keeps_pages_hidden_until_the_user_resumes_it() {
    let (mut browser, fake) = ready();
    let tab = browser.open_tab("example.com").unwrap();
    browser.poll();
    sent(&fake);

    browser.suspend_window();
    assert_eq!(sent(&fake), [view(tab, ViewCommand::Visible(false))]);
    browser.set_window_focus(true);
    browser.set_viewport_focus(true);
    browser.poll();
    assert!(
        sent(&fake).is_empty(),
        "focus alone must not show an idling page"
    );

    browser.resume_window();
    browser.poll();
    assert_eq!(
        sent(&fake),
        [
            view(tab, ViewCommand::Visible(true)),
            view(tab, ViewCommand::Focus(true)),
        ]
    );
}

#[test]
fn closing_a_window_releases_its_views_without_stopping_the_shared_engine() {
    let (mut browser, fake) = ready();
    let tab = browser.open_tab("example.com").unwrap();
    browser.poll();
    sent(&fake);

    browser.close_window_views();

    assert_eq!(
        sent(&fake),
        [view(tab, ViewCommand::Visible(false)), Command::Close(tab),]
    );
    assert!(browser.tabs().is_empty());
    assert!(!tab.is_live());
}

#[test]
fn without_an_engine_tabs_keep_their_page_and_take_no_keys() {
    let mut browser = Browser::default();
    let tab = browser.open_tab("example.com").unwrap();
    browser.navigate(tab, "example.org").unwrap();
    assert_eq!(
        browser.tab(tab).unwrap().engine.pending_load.as_deref(),
        Some("https://example.org")
    );
    let key = KeyEvent {
        key: RuneKey::Enter,
        mods: Mods::default(),
    };
    assert!(!browser.key(&key, true, false, None));
    assert!(!browser.poll().changed);
}

#[test]
fn transferring_a_tab_retains_its_view_and_routes_pending_updates_to_its_new_owner() {
    let (engine, fake) = Engine::fake();
    let mut source = Browser::default();
    let mut destination = Browser::default();
    source.connect(engine.clone());
    destination.connect(engine);
    let tab = source.open_tab("first.example").unwrap();
    let existing = destination.open_tab("second.example").unwrap();
    let pixels = surface(&source, tab);
    sent(&fake);

    fake.updates
        .send(Update::Tab(tab, TabUpdate::Title("Still loading".into())))
        .unwrap();
    source
        .transfer_tab(&mut destination, tab, crate::tab::TabSection::Regular, 1)
        .unwrap();
    assert!(source.tabs().is_empty());
    assert!(source.active_tab().is_none());
    assert!(tab.is_live());
    assert_eq!(destination.tabs()[0].id(), existing);
    assert_eq!(destination.active_tab().unwrap().id(), tab);
    assert_eq!(surface(&destination, tab), pixels);
    source.close_window_views();
    source.poll();
    destination.poll();
    assert_eq!(destination.tab(tab).unwrap().title, "Still loading");

    destination
        .transfer_tab(&mut source, tab, crate::tab::TabSection::Favourite, 0)
        .unwrap();
    assert_eq!(source.active_tab().unwrap().id(), tab);
    assert_eq!(
        source.tabs()[0].section(),
        crate::tab::TabSection::Favourite
    );
    assert_eq!(surface(&source, tab), pixels);
    assert_eq!(destination.active_tab().unwrap().id(), existing);
    assert!(
        sent(&fake)
            .iter()
            .all(|command| !matches!(command, Command::Open(..) | Command::Close(_)))
    );
}

#[test]
fn each_window_paces_only_its_own_pages_to_its_display() {
    let (engine, fake) = Engine::fake();
    let mut fast = Browser::default();
    let mut slow = Browser::default();
    fast.connect(engine.clone());
    slow.connect(engine);
    let fast_tab = fast.open_tab("fast.example").unwrap();
    let slow_tab = slow.open_tab("slow.example").unwrap();
    sent(&fake);

    fast.set_display(165.0.into());
    assert_eq!(
        sent(&fake),
        [Command::SetDisplay(vec![fast_tab], 165.0.into())]
    );

    let opened = fast.open_tab("later.example").unwrap();
    assert!(sent(&fake).contains(&Command::Open(
        opened,
        surface(&fast, opened),
        false,
        165.0.into(),
        0
    )));

    slow.transfer_tab(&mut fast, slow_tab, crate::tab::TabSection::Regular, 0)
        .unwrap();
    assert!(sent(&fake).contains(&Command::SetDisplay(vec![slow_tab], 165.0.into())));
}

#[test]
fn transfer_keeps_tabs_in_their_browsing_mode() {
    let mut source = Browser {
        private: true,
        ..Browser::default()
    };
    let mut destination = Browser::default();
    let tab = source.open_tab("https://example.com/").unwrap();

    assert!(
        source
            .transfer_tab(&mut destination, tab, crate::tab::TabSection::Regular, 0)
            .is_err()
    );
    assert!(source.tab(tab).is_some());
    assert!(destination.tab(tab).is_none());
}

#[test]
fn invalid_transfer_leaves_both_browsers_unchanged() {
    use crate::tab::TabSection;

    let (mut source, _) = connected();
    let (mut other_engine, _) = connected();
    let tab = source.open_tab("first.example").unwrap();
    let pixels = surface(&source, tab);
    assert!(
        source
            .transfer_tab(&mut other_engine, tab, TabSection::Regular, 1)
            .is_err()
    );
    assert!(
        source
            .transfer_tab(&mut other_engine, tab, TabSection::Regular, 0)
            .is_err()
    );
    assert_eq!(source.active_tab().unwrap().id(), tab);
    assert_eq!(surface(&source, tab), pixels);
    assert!(other_engine.tabs().is_empty());
}

#[cfg(feature = "ladybird-bridge")]
#[test]
#[ignore = "requires a built Ladybird bridge, helpers and resources"]
fn live_document_survives_a_browser_transfer() {
    use crate::tab::TabSection;
    use std::time::{Duration, Instant};

    let fixture = std::env::temp_dir().join(format!("elaris-transfer-{}", std::process::id()));
    std::fs::create_dir_all(&fixture).unwrap();
    let page = fixture.join("transfer.html");
    std::fs::write(
        &page,
        r#"<!doctype html><script>
        let ticks = 0;
        setInterval(() => document.title = performance.timeOrigin + ":" + ++ticks, 30);
        </script>"#,
    )
    .unwrap();
    let engine = Engine::start(std::sync::Arc::new(|| {}), fixture.join("profile"), None).unwrap();
    let mut source = Browser::default();
    let mut destination = Browser::default();
    source.connect(engine.clone());
    destination.connect(engine);
    lay_out(&mut source, [640.0, 480.0], 1.0, false);
    lay_out(&mut destination, [720.0, 480.0], 2.0, false);
    let id = source.open_tab(page.to_str().unwrap()).unwrap();
    let wait = |browser: &mut Browser, after: u64| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            browser.poll();
            let tab = browser.tab(id).unwrap();
            if let Some((document, ticks)) = tab.title.split_once(':')
                && let Ok(ticks) = ticks.parse::<u64>()
                && ticks > after
                && tab.surface.frames() > 0
            {
                break (document.to_owned(), ticks);
            }
            assert!(
                Instant::now() < deadline,
                "No live document update: {:?}, {:?}",
                tab.title,
                tab.error
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let (document, ticks) = wait(&mut source, 0);
    source
        .transfer_tab(&mut destination, id, TabSection::Regular, 0)
        .unwrap();
    source.close_window_views();
    let (after, _) = wait(&mut destination, ticks);
    assert_eq!(document, after);
    destination.shut_down();
}

#[test]
fn sleeping_a_tab_that_never_opened_its_view_sleeps_it_at_once() {
    let (mut browser, fake) = ready();
    browser.open_tab("active.example").unwrap();
    let deferred = browser
        .restore_tab("deferred.example", "Deferred", true)
        .unwrap();
    browser.poll();
    sent(&fake);

    browser.force_sleep_tab(deferred);
    let tab = browser.tab(deferred).unwrap();
    assert!(tab.asleep);
    assert!(!tab.engine.sleep_requested);
    assert!(sent(&fake).is_empty());
}

#[test]
fn terminal_engine_failure_reaches_every_window_once() {
    let (engine, fake) = Engine::fake();
    let mut first = Browser::default();
    let mut second = Browser::default();
    let first_tab = first.open_tab("example.com").unwrap();
    let second_tab = second.open_tab("example.org").unwrap();
    first.connect(engine.clone());
    second.connect(engine);
    for tab in [first_tab, second_tab] {
        fake.updates
            .send(Update::Tab(
                tab,
                TabUpdate::NavigationCommitted("https://pending.example/".into()),
            ))
            .unwrap();
    }
    fake.updates.send(Update::Failed("gone".into())).unwrap();
    for (browser, tab) in [(&mut second, second_tab), (&mut first, first_tab)] {
        assert_eq!(browser.poll().engine_failed.as_deref(), Some("gone"));
        assert_eq!(browser.tab(tab).unwrap().error.as_deref(), Some("gone"));
        assert!(browser.poll().engine_failed.is_none());
        let new = browser.open_tab("example.net").unwrap();
        assert_eq!(browser.tab(new).unwrap().error.as_deref(), Some("gone"));
    }
}

#[test]
fn navigation_state_only_invalidates_the_window_when_history_changes() {
    let (mut browser, fake) = ready();
    let id = browser.open_tab("example.com").unwrap();
    let mut report = |back, forward| {
        fake.updates
            .send(Update::Tab(id, TabUpdate::History { back, forward }))
            .unwrap();
        browser.poll().changed
    };
    assert!(report(true, false));
    assert!(!report(true, false));
    assert!(report(true, true));
    assert!(!report(true, true));
    assert!(report(false, true));
}

#[test]
fn repeated_page_details_do_not_invalidate_session_or_suggestions() {
    let (mut browser, fake) = ready();
    let id = browser.open_tab("example.com").unwrap();
    let send_details = || {
        fake.updates
            .send(Update::Tab(id, TabUpdate::Title("Example".into())))
            .unwrap();
        fake.updates
            .send(Update::Tab(
                id,
                TabUpdate::Favicon(Some(elaris::engine_api::Favicon {
                    width: 1,
                    height: 1,
                    rgba: vec![9; 4],
                })),
            ))
            .unwrap();
    };
    send_details();
    browser.poll();
    let revisions = (browser.tabs_revision(), browser.session_revision());
    send_details();
    assert!(!browser.poll().changed);
    assert_eq!(
        (browser.tabs_revision(), browser.session_revision()),
        revisions
    );
    fake.updates
        .send(Update::Tab(id, TabUpdate::Loading(true)))
        .unwrap();
    browser.poll();
    send_details();
    assert!(browser.poll().changed);
    assert_eq!(
        (browser.tabs_revision(), browser.session_revision()),
        revisions
    );
}

#[test]
#[ignore = "ui_only timing probe, run with --nocapture"]
fn ui_poll_timings() {
    let (mut browser, fake) = ready();
    for i in 0..199 {
        browser
            .restore_tab(&format!("https://{i}.example/"), "Background", true)
            .unwrap();
    }
    let id = browser.open_tab("example.com").unwrap();
    browser.poll();
    for count in [0, 100] {
        let mut samples = Vec::new();
        for _ in 0..101 {
            for _ in 0..count {
                fake.updates
                    .send(Update::Tab(id, TabUpdate::Cursor("Hand".into())))
                    .unwrap();
            }
            let start = std::time::Instant::now();
            std::hint::black_box(browser.poll());
            samples.push(start.elapsed());
        }
        samples.sort_unstable();
        eprintln!(
            "{count} updates median {:?} p95 {:?}",
            samples[50], samples[95]
        );
    }
}

#[test]
fn resetting_a_private_pin_reopens_in_the_private_session() {
    let (mut browser, fake) = connected();
    browser.enter_private_mode();
    let id = browser.open_tab("private.example").unwrap();
    browser
        .tab_mut(id)
        .unwrap()
        .set_section(crate::tab::TabSection::Pinned);
    sent(&fake);
    browser.reset_to_pinned_page(id, false).unwrap();
    let commands = sent(&fake);
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, Command::Open(tab,_,true,_,_) if *tab==id))
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Command::Open(_, _, false, _, _)))
    );
}

#[test]
fn a_reset_closes_the_old_view_before_its_identity_opens_again() {
    let (mut browser, fake) = connected();
    let id = browser.open_tab("pinned.example").unwrap();
    browser
        .tab_mut(id)
        .unwrap()
        .set_section(crate::tab::TabSection::Pinned);
    sent(&fake);
    browser.reset_to_pinned_page(id, false).unwrap();
    let commands = sent(&fake);
    let position =
        |wanted: fn(&Command, TabId) -> bool| commands.iter().position(|c| wanted(c, id));
    let close = position(|c, id| matches!(c, Command::CloseForReset(tab, _) if *tab == id));
    let forget = position(|c, id| matches!(c, Command::ForgetSleep(tab) if *tab == id));
    let open = position(|c, id| matches!(c, Command::Open(tab, ..) if *tab == id));
    // The engine runs commands in order, so a stale command can only reach the old view.
    assert!(close < forget && close < open, "{commands:?}");
}

#[test]
fn page_events_from_before_a_reset_wait_for_the_matching_barrier() {
    let (mut browser, fake) = connected();
    let id = browser.open_tab("pinned.example").unwrap();
    browser
        .tab_mut(id)
        .unwrap()
        .set_section(crate::tab::TabSection::Pinned);
    sent(&fake);
    browser.reset_to_pinned_page(id, false).unwrap();
    let epoch = sent(&fake)
        .into_iter()
        .find_map(|command| match command {
            Command::CloseForReset(tab, epoch) if tab == id => Some(epoch),
            _ => None,
        })
        .unwrap();
    let title = |text: &str| Update::Tab(id, TabUpdate::Title(text.into()));
    for update in [
        title("Old page"),
        // A barrier for some other reset does not release this tab.
        Update::ViewReset(id, epoch + 1),
        title("Still old"),
        Update::ViewReset(id, epoch),
        title("New page"),
    ] {
        fake.updates.send(update).unwrap();
    }
    browser.poll();
    assert_eq!(browser.tab(id).unwrap().title, "New page");
}

#[test]
fn closing_a_popup_mid_batch_does_not_redirect_its_remaining_events() {
    let (mut browser, fake) = connected();
    let popup = browser.open_tab("popup.example").unwrap();
    let next = browser.open_tab("next.example").unwrap();
    for update in [
        Update::Tab(next, TabUpdate::Title("Keep".into())),
        Update::Tab(popup, TabUpdate::Title("Close".into())),
        Update::PopupClosed(popup),
        Update::Tab(popup, TabUpdate::Title("Stale".into())),
    ] {
        fake.updates.send(update).unwrap();
    }
    browser.poll();
    assert!(browser.tab(popup).is_none());
    assert_eq!(browser.tab(next).unwrap().title, "Keep");
}

#[test]
#[ignore = "shell dispatch timing probe, run with --nocapture"]
fn shell_dispatch_timings() {
    let key = KeyEvent {
        key: RuneKey::Enter,
        mods: Mods::default(),
    };
    let mut samples = [const { Vec::new() }; 4];
    for _ in 0..501 {
        let (mut browser, fake) = connected();
        let first = browser.open_tab("first.example").unwrap();
        let mut measure = |index: usize, start: std::time::Instant| {
            samples[index].push(start.elapsed());
            std::hint::black_box(sent(&fake));
        };
        let start = std::time::Instant::now();
        let second = browser.open_tab("second.example").unwrap();
        measure(0, start);
        let start = std::time::Instant::now();
        browser.navigate(second, "next.example").unwrap();
        measure(1, start);
        let start = std::time::Instant::now();
        browser.activate_tab(first);
        measure(2, start);
        let start = std::time::Instant::now();
        assert!(browser.key(&key, true, false, None));
        measure(3, start);
    }
    for (name, mut values) in ["open", "navigate", "switch", "key"]
        .into_iter()
        .zip(samples)
    {
        values.sort_unstable();
        eprintln!("{name} median {:?} p95 {:?}", values[250], values[475]);
    }
}
