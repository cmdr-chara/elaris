// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::engine::{Command, Engine, FakeEngine, Update, ViewCommand};
use crate::tab::TabId;
use elaris::engine_api::PageMenu;
use elaris_ui::{Env, Runtime};

const PAGE: [f32; 2] = [700.0, 400.0];

fn window(private: bool) -> (Runtime<AppState>, FakeEngine, TabId) {
    let mut state = if private {
        let mut state = AppState::new(None);
        state.make_private();
        state.browser.open_tab("source.example").unwrap();
        state
    } else {
        AppState::new(Some("source.example"))
    };
    let tab = state.browser.active_tab().unwrap().id();
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1080.0, 720.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.frame(0.016);
    fake.commands.try_iter().for_each(drop);
    (runtime, fake, tab)
}

/// Right-clicks the page and opens the menu the engine answers with.
fn open_menu(runtime: &mut Runtime<AppState>, fake: &FakeEngine, tab: TabId, menu: PageMenu) {
    runtime.secondary_down(PAGE[0], PAGE[1]);
    runtime.secondary_up(PAGE[0], PAGE[1]);
    // Rune delivers the press on the next frame; the engine answers after that.
    runtime.frame(0.05);
    fake.updates.send(Update::ContextMenu(tab, menu)).unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 0.1, tx));
    for step in 1..20 {
        runtime.frame(0.1 + f64::from(step) * 0.016);
    }
    fake.commands.try_iter().for_each(drop);
}

fn labels(runtime: &Runtime<AppState>) -> Vec<String> {
    runtime
        .elements()
        .into_iter()
        .filter(|element| {
            element.role == "menuitem"
                && !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("page-context-menu"))
        })
        .filter_map(|element| element.label)
        .collect()
}

fn choose(runtime: &mut Runtime<AppState>, label: &str) {
    let [x, y, w, h] = runtime
        .elements()
        .into_iter()
        .find(|element| element.role == "menuitem" && element.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no {label} in {:?}", labels(runtime)))
        .rect;
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(1.0);
}

fn link(url: &str) -> PageMenu {
    PageMenu {
        request: 7,
        url: url.to_owned(),
        image: false,
        copyable_image: false,
        editable: false,
        selection: String::new(),
        media: None,
        extensions: Vec::new(),
    }
}

#[test]
fn a_link_opens_in_another_window_split_view_or_peek_and_saves() {
    let (mut runtime, fake, tab) = window(false);
    open_menu(&mut runtime, &fake, tab, link("https://target.example/a"));
    assert_eq!(
        labels(&runtime),
        [
            "Open Link",
            "Open Link in New Tab",
            "Open Link in New Window",
            "Open Link in Private Window",
            "Open Link in Split View",
            "Peek Link",
            "Save Link As…",
            "Copy Link Address",
        ]
    );

    choose(&mut runtime, "Peek Link");
    let sent: Vec<_> = fake.commands.try_iter().collect();
    assert!(sent.contains(&Command::View(tab, ViewCommand::PeekContext(7))));
    // Ladybird answers as it does a Shift click, and Peek opens.
    fake.updates
        .send(Update::Peek(tab, "https://target.example/a".into(), 9))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 1.1, tx));
    runtime.frame(1.1);
    assert!(runtime.state.browser.peek.is_some());
}

#[test]
fn only_background_links_show_a_toast_that_switches_tabs() {
    let (mut runtime, fake, source) = window(false);
    let url = "https://target.example/";
    fake.updates
        .send(Update::NewTab(source, url.into(), 1, false))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 0.1, tx));
    assert_eq!(runtime.state.browser.active_tab().unwrap().id(), source);
    for step in 1..20 {
        runtime.frame(0.1 + f64::from(step) * 0.016);
    }
    let [x, y, w, h] = runtime
        .elements()
        .into_iter()
        .find(|element| element.label.as_deref() == Some("New background tab opened!"))
        .unwrap()
        .rect;
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(0.5);
    let active = runtime.state.browser.active_tab().unwrap();
    assert_eq!(active.url, url);
    assert!(runtime.state.toasts.shown.is_empty());

    fake.updates
        .send(Update::NewTab(
            active.id(),
            "https://next.example/".into(),
            2,
            true,
        ))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 0.6, tx));
    assert_eq!(
        runtime.state.browser.active_tab().unwrap().url,
        "https://next.example/"
    );
    assert!(runtime.state.toasts.shown.is_empty());
}

/// Presses `key`, with Shift when `shift`, and lets the window draw it.
fn press(runtime: &mut Runtime<AppState>, key: elaris_ui::Key, shift: bool, clock: &mut f64) {
    runtime.key(elaris_ui::KeyEvent {
        key,
        mods: elaris_ui::Mods {
            shift,
            ..elaris_ui::Mods::default()
        },
    });
    *clock += 0.016;
    runtime.frame(*clock);
}

fn focused(runtime: &mut Runtime<AppState>) -> Option<String> {
    let mut key = None;
    runtime.update(|_, tx| key = tx.focused().map(str::to_owned));
    key
}

/// Shift-Tabs back from the window's first control, as the page keeps Tab, until a toast takes focus. `None`
/// once focus is stuck in the page.
fn tab_to_toast(runtime: &mut Runtime<AppState>, clock: &mut f64) -> Option<String> {
    runtime.update(|_, tx| tx.focus("toggle-sidebar", true));
    runtime.frame(*clock);
    for _ in 0..20 {
        press(runtime, elaris_ui::Key::Tab, true, clock);
        if let Some(key) = focused(runtime).filter(|key| key.starts_with("toast-")) {
            return Some(key);
        }
    }
    None
}

#[test]
fn the_switch_toast_takes_tab_space_and_return_but_status_toasts_do_not() {
    let (mut runtime, fake, source) = window(false);
    let mut clock = 0.1;
    let open = |runtime: &mut Runtime<AppState>, n: u64, clock: f64| {
        fake.updates
            .send(Update::NewTab(
                source,
                format!("https://target{n}.example/"),
                n,
                false,
            ))
            .unwrap();
        runtime.update_if(|state, tx| crate::app::poll(state, clock, tx));
    };

    // A switch toast hidden behind three newer status toasts is no Tab stop.
    open(&mut runtime, 1, clock);
    runtime.update(|state, tx| {
        for n in 0..3 {
            state.toasts.show(tx, format!("status {n}"));
        }
    });
    runtime.frame(clock);
    assert_eq!(tab_to_toast(&mut runtime, &mut clock), None);

    // One peeking out behind a status toast is, and focusing it spreads the stack.
    runtime.update(|state, _| state.toasts.shown.clear());
    open(&mut runtime, 2, clock);
    runtime.update(|state, tx| state.toasts.show(tx, "Copied address"));
    runtime.frame(clock);
    let switch = runtime.state.toasts.shown[0].id;
    assert_eq!(
        tab_to_toast(&mut runtime, &mut clock),
        Some(format!("toast-{switch}"))
    );
    assert!(runtime.state.toasts.held());

    press(
        &mut runtime,
        elaris_ui::Key::Text(" ".into()),
        false,
        &mut clock,
    );
    assert_eq!(
        runtime.state.browser.active_tab().unwrap().url,
        "https://target2.example/"
    );
    assert_eq!(runtime.state.toasts.shown.len(), 1);
    assert_eq!(
        focused(&mut runtime).as_deref(),
        Some(crate::ui::viewport::page_focus_key(&runtime.state.browser))
    );
    assert!(!runtime.state.toasts.focused);

    // Return presses it too, once.
    runtime.update(|state, _| state.toasts.shown.clear());
    open(&mut runtime, 3, clock);
    runtime.frame(clock);
    assert!(tab_to_toast(&mut runtime, &mut clock).is_some());
    press(&mut runtime, elaris_ui::Key::Enter, false, &mut clock);
    press(&mut runtime, elaris_ui::Key::Enter, false, &mut clock);
    assert_eq!(
        runtime.state.browser.active_tab().unwrap().url,
        "https://target3.example/"
    );
    assert!(runtime.state.toasts.shown.is_empty());
    assert!(!runtime.state.toasts.focused);
}

#[test]
fn a_private_window_keeps_links_private_and_saves_nothing() {
    let (mut runtime, fake, tab) = window(true);
    open_menu(&mut runtime, &fake, tab, link("https://target.example/a"));
    let labels = labels(&runtime);
    assert!(
        labels
            .iter()
            .any(|label| label == "Open Link in New Window")
    );
    assert!(
        !labels
            .iter()
            .any(|label| label == "Open Link in Private Window")
    );
    assert!(!labels.iter().any(|label| label == "Save Link As…"));
}

#[test]
fn links_that_only_work_in_their_page_stay_there() {
    for url in [
        "javascript:alert(1)",
        "elaris://settings",
        "mailto:someone@example.com",
    ] {
        let (mut runtime, fake, tab) = window(false);
        open_menu(&mut runtime, &fake, tab, link(url));
        let labels = labels(&runtime);
        for elsewhere in [
            "Open Link in New Window",
            "Open Link in Private Window",
            "Open Link in Split View",
            "Peek Link",
        ] {
            assert!(
                !labels.iter().any(|label| label == elsewhere),
                "{url}: {elsewhere}"
            );
        }
    }
}

#[test]
fn a_link_opens_beside_its_page_in_split_view() {
    let (mut runtime, fake, tab) = window(false);
    open_menu(&mut runtime, &fake, tab, link("https://target.example/a"));
    choose(&mut runtime, "Open Link in Split View");

    let browser = &runtime.state.browser;
    let split = browser.split.expect("a split view opens");
    let new = split.panes[1].expect("the link fills the second pane");
    // Keys go to the link's pane, which is now the active one.
    assert_eq!(browser.active_tab().unwrap().id(), new);
    assert!(runtime.elements().iter().any(|element| {
        element.focused && element.key.as_deref() == Some(crate::ui::viewport::focus_key(browser))
    }));
    assert_eq!(split.panes[0], Some(tab));
    assert_eq!(browser.tab(new).unwrap().url, "https://target.example/a");
    let sent: Vec<_> = fake.commands.try_iter().collect();
    // The new tab loads the navigation Ladybird prepared, keeping its referrer.
    let prepare = sent
        .iter()
        .position(|command| *command == Command::View(tab, ViewCommand::PrepareContext(7)))
        .expect("the page keeps the link for the new tab");
    let load = sent
        .iter()
        .position(|command| {
            *command
                == Command::View(
                    new,
                    ViewCommand::LoadPrepared {
                        source: tab,
                        request: 7,
                    },
                )
        })
        .expect("the new tab loads the kept link");
    assert!(prepare < load);
}

#[test]
fn selected_text_searches_in_a_new_tab() {
    let (mut runtime, fake, tab) = window(false);
    let mut menu = link("");
    menu.selection = "  Rust\n  programming   language for everyone  ".to_owned();
    open_menu(&mut runtime, &fake, tab, menu);
    let label = "Search Google for \u{201c}Rust programming languag…\u{201d}";
    assert!(
        labels(&runtime).iter().any(|item| item == label),
        "{:?}",
        labels(&runtime)
    );

    choose(&mut runtime, label);
    let active = runtime.state.browser.active_tab().unwrap();
    assert_ne!(active.id(), tab);
    assert_eq!(
        active.url,
        "https://www.google.com/search?q=Rust%20programming%20language%20for%20everyone"
    );
}

#[test]
fn the_page_menu_bookmarks_the_page_and_removes_the_bookmark() {
    let (mut runtime, fake, tab) = window(false);
    open_menu(&mut runtime, &fake, tab, link(""));
    choose(&mut runtime, "Bookmark Page");
    let url = runtime.state.browser.tab(tab).unwrap().url.clone();
    assert!(runtime.state.bookmarks().find_url(&url).is_some());

    open_menu(&mut runtime, &fake, tab, link(""));
    choose(&mut runtime, "Remove Bookmark");
    assert!(runtime.state.bookmarks().find_url(&url).is_none());
}

#[test]
fn copy_image_copies_the_image_the_menu_was_opened_on() {
    let (mut runtime, fake, tab) = window(false);
    let clipboard = elaris_ui::clipboard::memory();
    runtime.use_clipboard(&clipboard);
    let mut menu = link("https://target.example/cat.png");
    menu.image = true;
    // Without the engine's pixels there is nothing to copy.
    open_menu(&mut runtime, &fake, tab, menu.clone());
    assert!(!labels(&runtime).iter().any(|label| label == "Copy Image"));
    runtime.update(|state, _| state.dismiss_page_menu());
    for step in 0..20 {
        runtime.frame(1.0 + f64::from(step) * 0.016);
    }

    menu.copyable_image = true;
    open_menu(&mut runtime, &fake, tab, menu);
    choose(&mut runtime, "Copy Image");
    assert!(
        fake.commands
            .try_iter()
            .any(|command| command == Command::View(tab, ViewCommand::CopyContextImage(7)))
    );

    // Two pixels, red then translucent blue, as the engine answers.
    let image = elaris::engine_api::Favicon {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 128],
    };
    fake.updates.send(Update::ContextImage(tab, image)).unwrap();
    let mut clock = 2.0;
    for _ in 0..200 {
        runtime.update_if(|state, tx| crate::app::poll(state, clock, tx));
        runtime.frame(clock);
        if clipboard
            .content()
            .is_some_and(|content| content.image().is_some())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        clock += 0.016;
    }
    let copied = clipboard.content().expect("the image is on the clipboard");
    assert_eq!(
        copied.image().map(elaris_ui::ClipboardImage::size),
        Some((2, 1))
    );
    assert!(runtime.state.copying_image.is_none());
}

#[test]
fn closing_history_drops_entries_and_rejects_replies_from_older_menus() {
    let (mut runtime, fake, id) = window(false);
    let point = elaris_ui::PointerPress { x: 100.0, y: 100.0 };
    let items = || {
        vec![elaris::engine_api::NavigationItem {
            step: 1,
            url: "https://old.example".into(),
        }]
    };
    let mut request = 0;
    runtime.update(|state, _| {
        request = state.browser.tab_mut(id).unwrap().clear_navigation_items();
        state.navigation_menu = Some((id, point));
    });
    fake.updates
        .send(Update::Tab(
            id,
            crate::engine::TabUpdate::NavigationItems {
                request,
                items: items(),
            },
        ))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 1.0, tx));
    assert_eq!(
        runtime
            .state
            .browser
            .tab(id)
            .unwrap()
            .navigation_items
            .len(),
        1
    );
    runtime.update(|state, _| state.dismiss_navigation_menu());
    let tab = runtime.state.browser.tab(id).unwrap();
    assert_eq!(tab.navigation_items.capacity(), 0);
    // A late reply to the closed menu keeps nothing.
    fake.updates
        .send(Update::Tab(
            id,
            crate::engine::TabUpdate::NavigationItems {
                request,
                items: items(),
            },
        ))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 1.05, tx));
    assert!(
        runtime
            .state
            .browser
            .tab(id)
            .unwrap()
            .navigation_items
            .is_empty()
    );

    runtime.update(|state, _| {
        state.browser.tab_mut(id).unwrap().clear_navigation_items();
        state.navigation_menu = Some((id, point));
    });
    fake.updates
        .send(Update::Tab(
            id,
            crate::engine::TabUpdate::NavigationItems {
                request,
                items: items(),
            },
        ))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 1.1, tx));
    assert!(
        runtime
            .state
            .browser
            .tab(id)
            .unwrap()
            .navigation_items
            .is_empty()
    );
    let request = runtime.state.browser.tab(id).unwrap().navigation_request;
    fake.updates
        .send(Update::Tab(
            id,
            crate::engine::TabUpdate::NavigationItems {
                request,
                items: items(),
            },
        ))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, 1.2, tx));
    assert_eq!(
        runtime
            .state
            .browser
            .tab(id)
            .unwrap()
            .navigation_items
            .len(),
        1
    );
}

#[test]
fn a_switch_toast_for_a_closed_tab_offers_no_switch() {
    let (mut runtime, fake, source) = window(false);
    let mut clock = 0.1;
    fake.updates
        .send(Update::NewTab(
            source,
            "https://gone.example/".to_owned(),
            1,
            false,
        ))
        .unwrap();
    runtime.update_if(|state, tx| crate::app::poll(state, clock, tx));
    runtime.frame(clock);
    let id = runtime.state.toasts.shown[0].id;
    let toast = |runtime: &Runtime<AppState>| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(format!("toast-{id}").as_str()))
            .unwrap()
    };
    assert_eq!(toast(&runtime).role, "button");

    let gone = runtime.state.toasts.shown[0].toast.switch_to.unwrap();
    runtime.update(|state, _| {
        state.browser.close_tab(gone);
    });
    clock += 0.016;
    runtime.frame(clock);
    assert_eq!(toast(&runtime).role, "status");
    assert_eq!(tab_to_toast(&mut runtime, &mut clock), None);
}

#[test]
fn an_extension_item_in_the_page_menu_clicks_through_to_the_extension() {
    use elaris::engine_api::{ExtensionMenu, ExtensionMenuItem, ExtensionMenuItemKind};
    let (mut runtime, fake, tab) = window(false);
    let mut menu = link("https://target.example/a");
    menu.url.clear();
    menu.extensions = vec![ExtensionMenu {
        id: "blocker".to_owned(),
        name: "Blocker".to_owned(),
        items: vec![ExtensionMenuItem {
            id: 41,
            parent: None,
            kind: ExtensionMenuItemKind::Normal,
            title: "Block element…".to_owned(),
            enabled: true,
            checked: false,
        }],
    }];
    open_menu(&mut runtime, &fake, tab, menu);
    assert!(labels(&runtime).contains(&"Block element…".to_owned()));
    choose(&mut runtime, "Block element…");
    let sent: Vec<_> = fake.commands.try_iter().collect();
    assert!(sent.contains(&Command::View(tab, ViewCommand::ExtensionMenuItem(41))));
}
