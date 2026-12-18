// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::engine::{TabUpdate, Update};
use crate::tab::TabSection;
use elaris::engine_api::{FileDragStage, MouseEvent, MouseKind, PinchEvent};
use elaris_ui::{GesturePhase, Key as RuneKey, KeyEvent, MagnifyEvent, Mods, PointerButton};

#[test]
fn closing_the_active_tab_activates_its_neighbour() {
    let (mut browser, _fake) = ready();
    let [a, b, c] = ["a.com", "b.com", "c.com"].map(|a| browser.open_tab(a).unwrap());
    browser.activate_tab(b);

    // An inactive tab closes without changing which one is active.
    browser.close_tab(a);
    assert_eq!(browser.active_tab().map(Tab::id), Some(b));

    // The active one hands over to the tab after it, or before it when it was last.
    browser.close_tab(b);
    assert_eq!(browser.active_tab().map(Tab::id), Some(c));
    let d = browser.open_tab("d.com").unwrap();
    browser.activate_tab(d);
    browser.close_tab(d);
    assert_eq!(browser.active_tab().map(Tab::id), Some(c));
    browser.close_tab(c);
    assert!(browser.active_tab().is_none());
}

#[test]
fn finds_the_tab_beside_another_wrapping_around() {
    let (mut browser, _fake) = ready();
    let [a, b, c] = ["a.com", "b.com", "c.com"].map(|a| browser.open_tab(a).unwrap());
    assert_eq!(browser.tab_beside(a, 1), Some(b));
    assert_eq!(browser.tab_beside(c, 1), Some(a));
    assert_eq!(browser.tab_beside(a, -1), Some(c));
    browser.close_tab(b);
    assert_eq!(browser.tab_beside(b, 1), None);
}

#[test]
fn file_drags_reach_only_the_visible_page_in_device_pixels() {
    let (mut browser, fake) = ready();
    let first = browser.open_tab("example.com").unwrap();
    let hidden = browser.open_tab("example.org").unwrap();
    browser.poll();
    sent(&fake);

    browser.note_scale(2.0);
    let paths = vec![std::path::PathBuf::from("/tmp/a.png")];
    browser.file_drag_page(
        hidden,
        FileDragStage::Start,
        [1.0, 2.0],
        Mods::default(),
        paths.clone(),
    );
    browser.file_drag_page(
        first,
        FileDragStage::Start,
        [1.0, 2.0],
        Mods::default(),
        paths.clone(),
    );
    let sent = sent(&fake);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(matches!(
        &sent[0],
        Command::View(id, ViewCommand::FileDrag { stage: FileDragStage::Start, point: [2, 4], paths: sent_paths, .. })
            if *id == first && *sent_paths == paths
    ));
}

#[test]
fn input_goes_only_to_the_active_tab_in_device_pixels() {
    let (mut browser, fake) = ready();
    let first = browser.open_tab("example.com").unwrap();
    browser.open_tab("example.org").unwrap();
    browser.poll();
    sent(&fake);

    browser.note_scale(2.0);
    browser.drag_pointer(
        MouseKind::Down,
        [1.0, 2.0],
        PointerButton::Primary,
        Mods::default(),
        1,
    );
    let enter = KeyEvent {
        key: RuneKey::Enter,
        mods: Mods::default(),
    };
    assert!(browser.key(&enter, true, false, None));
    assert!(browser.key(&enter, false, false, None));
    let shortcut = KeyEvent {
        key: RuneKey::Command('q'),
        mods: Mods::default(),
    };
    assert!(!browser.key(&shortcut, true, false, None));
    let sent = sent(&fake);
    assert_eq!(sent.len(), 3);
    assert!(matches!(
        sent[0],
        Command::View(id, ViewCommand::Mouse(MouseEvent { x: 2, y: 4, .. })) if id == first
    ));
    assert!(
        sent[1..]
            .iter()
            .all(|c| matches!(c, Command::View(id, ViewCommand::Key(_)) if *id == first))
    );
}

#[test]
fn mouse_side_buttons_reach_the_page_for_ladybird_to_traverse() {
    use elaris::engine_api::button;

    let (mut browser, fake) = ready();
    let tab = browser.open_tab("example.com").unwrap();
    browser.poll();
    sent(&fake);

    for (side, bit) in [
        (PointerButton::Back, button::BACKWARD),
        (PointerButton::Forward, button::FORWARD),
    ] {
        for kind in [MouseKind::Down, MouseKind::Up] {
            browser.drag_pointer(kind, [1.0, 2.0], side, Mods::default(), 1);
        }
        let sent = sent(&fake);
        let [
            Command::View(down_tab, ViewCommand::Mouse(down)),
            Command::View(up_tab, ViewCommand::Mouse(up)),
        ] = sent.as_slice()
        else {
            panic!("{side:?} sent {sent:?}");
        };
        assert_eq!((*down_tab, *up_tab), (tab, tab));
        assert_eq!(
            (down.kind, down.button, down.buttons),
            (MouseKind::Down, bit, bit)
        );
        assert_eq!((up.kind, up.button, up.buttons), (MouseKind::Up, bit, 0));
    }
}

#[test]
fn moves_tabs_in_both_directions_without_replacing_their_pages() {
    let (mut browser, fake) = connected();
    let [a, b, c, d] = ["a.example", "b.example", "c.example", "d.example"]
        .map(|address| browser.open_tab(address).unwrap());
    browser.activate_tab(c);
    let surfaces = [a, b, c, d].map(|id| (id, surface(&browser, id)));
    sent(&fake);

    browser.move_tab(d, 0).unwrap();
    assert_eq!(
        browser.tabs().iter().map(Tab::id).collect::<Vec<_>>(),
        [d, a, b, c]
    );
    browser.move_tab(d, 3).unwrap();
    assert_eq!(
        browser.tabs().iter().map(Tab::id).collect::<Vec<_>>(),
        [a, b, c, d]
    );
    browser.move_tab(a, 3).unwrap();
    assert_eq!(
        browser.tabs().iter().map(Tab::id).collect::<Vec<_>>(),
        [b, c, d, a]
    );
    browser.move_tab(a, 3).unwrap();

    assert_eq!(browser.active_tab().map(Tab::id), Some(c));
    for (id, old_surface) in surfaces {
        assert_eq!(surface(&browser, id), old_surface);
    }
    assert!(
        sent(&fake).is_empty(),
        "reordering sends no engine commands"
    );
    assert_eq!(browser.tab_beside(c, 1), Some(d));
    assert_eq!(browser.tab_beside(c, -1), Some(b));
}

#[test]
fn rejects_missing_tabs_and_out_of_range_positions() {
    let mut browser = Browser::default();
    let first = browser.open_tab("a.example").unwrap();
    let second = browser.open_tab("b.example").unwrap();
    let missing = TabId::from_raw(99);

    assert_eq!(browser.move_tab(missing, 0), Err(Error::NoSuchTab(missing)));
    assert_eq!(browser.move_tab(first, 2), Err(Error::InvalidTabIndex(2)));
    assert_eq!(
        browser.move_tab(first, usize::MAX),
        Err(Error::InvalidTabIndex(usize::MAX))
    );
    assert_eq!(
        browser.tabs().iter().map(Tab::id).collect::<Vec<_>>(),
        [first, second]
    );
}

#[test]
fn private_windows_keep_no_favourites_or_pinned_tabs() {
    let mut browser = Browser {
        private: true,
        ..Default::default()
    };
    let tab = browser.open_tab("a.example").unwrap();
    for section in [TabSection::Favourite, TabSection::Pinned] {
        assert_eq!(
            browser.move_tab_to(tab, section, 0),
            Err(Error::PrivateSection)
        );
    }
    assert_eq!(
        browser.tab(tab).map(Tab::section),
        Some(TabSection::Regular)
    );
}

#[test]
fn tab_ids_are_never_reused() {
    let (mut browser, _fake) = ready();
    let first = browser.open_tab("example.com").unwrap();
    browser.close_tab(first);
    let second = browser.open_tab("example.com").unwrap();
    assert_ne!(first, second);
    assert!(browser.tab(first).is_none());
    browser.activate_tab(first);
    assert_eq!(browser.active_tab().map(Tab::id), Some(second));
}

#[test]
fn updates_reach_only_their_own_tab_and_never_a_closed_one() {
    let (mut browser, fake) = ready();
    let first = browser.open_tab("example.com").unwrap();
    let second = browser.open_tab("example.org").unwrap();
    let send = |id, update| fake.updates.send(Update::Tab(id, update)).unwrap();
    send(first, TabUpdate::Title("First".into()));
    send(second, TabUpdate::Title("Second".into()));
    send(second, TabUpdate::Loading(true));
    assert!(browser.poll().changed);
    assert_eq!(browser.tab(first).unwrap().title, "First");
    assert!(!browser.tab(first).unwrap().loading);
    assert_eq!(browser.tab(second).unwrap().title, "Second");
    assert!(browser.tab(second).unwrap().loading);

    browser.close_tab(second);
    send(second, TabUpdate::Title("Late".into()));
    assert!(!browser.poll().changed);
    assert_eq!(browser.tab(first).unwrap().title, "First");
}

#[test]
fn trackpad_pinches_zoom_the_page_and_ctrl_wheel_stays_a_wheel() {
    let (mut browser, fake) = ready();
    let id = browser.open_tab("example.com").unwrap();
    browser.poll();
    sent(&fake);

    browser.note_scale(2.0);
    for (delta, phase) in [
        (0.0, GesturePhase::Began),
        (0.1, GesturePhase::Moved),
        (0.2, GesturePhase::Moved),
        (0.0, GesturePhase::Ended),
    ] {
        let pinch = MagnifyEvent::new(delta).at(3.0, 4.0).phase(phase);
        browser.pinch_page(id, pinch, Mods::default());
    }
    let mut wheel = MagnifyEvent::new(0.5);
    wheel.wheel = true;
    browser.pinch_page(id, wheel, Mods::default());

    let sent = sent(&fake);
    let continues: Vec<_> = sent
        .iter()
        .filter_map(|command| match command {
            Command::View(
                to,
                ViewCommand::Pinch(PinchEvent {
                    x: 6,
                    y: 8,
                    continues,
                    ..
                }),
            ) if *to == id => Some(*continues),
            _ => None,
        })
        .collect();
    assert_eq!(continues, [false, true]);
    assert!(sent.iter().any(|command| matches!(
        command,
        Command::View(_, ViewCommand::Mouse(MouseEvent { kind: MouseKind::Wheel, wheel, .. }))
            if wheel.1 < 0.0
    )));
}

#[test]
fn a_menu_link_opens_beside_its_page_and_never_replaces_it_in_a_full_split() {
    let (mut browser, fake) = ready();
    let [a, b] = ["a.example", "b.example"].map(|address| browser.open_tab(address).unwrap());
    browser.activate_tab(a);
    browser.place_split(b, 1);
    sent(&fake);

    // A full two-pane split keeps the page and replaces its neighbour.
    let link = browser
        .split_context_link(a, "https://link.example/".into(), 3)
        .unwrap();
    let panes = browser.split.unwrap();
    assert_eq!(panes.panes(), [Some(a), Some(link)]);
    let sent = sent(&fake);
    assert!(sent.contains(&view(a, ViewCommand::PrepareContext(3))));
    assert!(sent.contains(&view(
        link,
        ViewCommand::LoadPrepared {
            source: a,
            request: 3
        }
    )));

    // From the right-hand pane, the link takes the left one.
    let other = browser
        .split_context_link(link, "https://other.example/".into(), 4)
        .unwrap();
    assert_eq!(browser.split.unwrap().panes(), [Some(other), Some(link)]);
}

#[test]
fn a_menu_link_from_a_page_outside_the_split_starts_a_split_of_its_own() {
    let (mut browser, fake) = ready();
    let [a, b, c] =
        ["a.example", "b.example", "c.example"].map(|address| browser.open_tab(address).unwrap());
    browser.activate_tab(a);
    browser.place_split(b, 1);
    browser.activate_tab(c);
    sent(&fake);

    let link = browser
        .split_context_link(c, "https://link.example/".into(), 5)
        .unwrap();
    assert_eq!(browser.split.unwrap().panes(), [Some(c), Some(link)]);
}

#[test]
fn a_menu_link_never_opens_a_native_page_in_split_view() {
    let (mut browser, fake) = ready();
    let page = browser.open_tab("a.example").unwrap();
    let settings = browser.open_tab("elaris://settings").unwrap();
    sent(&fake);

    assert_eq!(
        browser.split_context_link(page, "elaris://settings".into(), 6),
        None
    );
    assert_eq!(
        browser.split_context_link(settings, "https://link.example/".into(), 7),
        None
    );
    assert!(browser.split.is_none());
    assert!(sent(&fake).is_empty());
}

#[test]
fn switching_tabs_leaves_page_fullscreen_before_the_engine_replies() {
    let (mut browser, fake) = ready();
    let first = browser.open_tab("example.com").unwrap();
    let second = browser.open_tab("example.org").unwrap();
    fake.updates
        .send(Update::Tab(first, TabUpdate::WebFullscreen(true)))
        .unwrap();
    browser.poll();
    assert_eq!(browser.fullscreen_tab().map(Tab::id), Some(first));
    sent(&fake);

    browser.activate_tab(second);
    assert!(sent(&fake).contains(&view(first, ViewCommand::ExitWebFullscreen)));
    browser.activate_tab(first);

    assert!(browser.fullscreen_tab().is_none());
}
