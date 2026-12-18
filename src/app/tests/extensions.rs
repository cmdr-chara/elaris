// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::engine::{Command, Update};
use elaris::ladybird::{
    ExtensionList, ExtensionManagement, ExtensionPromptKind, InstalledExtension, ManagedPrompt,
    ManagedPromptKind,
};

fn extension(id: &str, enabled: bool) -> InstalledExtension {
    InstalledExtension {
        id: id.into(),
        name: format!("Extension {id}"),
        version: "1.0".into(),
        enabled,
        loaded: enabled,
        update_pending: false,
        removal_pending: false,
        has_options: true,
        permissions: None,
    }
}

fn list(extensions: Vec<InstalledExtension>) -> Result<ExtensionList, String> {
    Ok(ExtensionList {
        extensions,
        prompt: None,
    })
}

struct Page {
    runtime: elaris_ui::Runtime<AppState>,
    fake: crate::engine::FakeEngine,
    tab: crate::tab::TabId,
    time: f64,
}

impl Page {
    fn open() -> Self {
        let mut state = AppState::new(Some("elaris://extensions"));
        let tab = state.browser.active_tab().unwrap().id();
        let (engine, fake) = crate::engine::Engine::fake();
        state.browser.connect(engine);
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            elaris_ui::Env::default(),
        );
        runtime.poll = Some(crate::app::poll);
        runtime.frame(0.0);
        Self {
            runtime,
            fake,
            tab,
            time: 0.0,
        }
    }

    fn frame(&mut self) {
        self.time += 0.016;
        self.runtime.frame(self.time);
    }

    /// The extension actions the page has sent since the last call.
    fn sent(&self) -> Vec<ExtensionManagement> {
        self.fake
            .commands
            .try_iter()
            .filter_map(|command| match command {
                Command::Extensions(tab, action) => {
                    assert_eq!(tab, self.tab);
                    Some(action)
                }
                _ => None,
            })
            .collect()
    }

    fn answer(&mut self, result: Result<ExtensionList, String>) {
        self.fake
            .updates
            .send(Update::Extensions(self.tab, result))
            .unwrap();
        self.frame();
    }
}

#[test]
fn the_page_lists_the_extensions_when_it_opens_and_after_each_action() {
    let mut page = Page::open();
    assert_eq!(page.sent(), [ExtensionManagement::List]);
    // The engine has not answered yet, and the page is not shown asking again.
    page.frame();
    assert!(page.sent().is_empty());

    page.answer(list(vec![extension("a@x", true), extension("b@x", false)]));
    let shown = page.runtime.state.extensions_page.list.as_ref().unwrap();
    assert_eq!(shown.len(), 2);

    page.runtime
        .update(|state, _| state.set_extension_enabled("b@x", true));
    page.runtime
        .update(|state, _| state.remove_extension("a@x"));
    page.runtime
        .update(|state, _| state.open_extension_options("a@x"));
    assert_eq!(
        page.sent(),
        [
            ExtensionManagement::SetEnabled("b@x".into(), true),
            ExtensionManagement::Remove("a@x".into()),
            ExtensionManagement::Options("a@x".into()),
        ]
    );
    page.answer(list(vec![extension("b@x", true)]));
    assert_eq!(
        page.runtime
            .state
            .extensions_page
            .list
            .as_ref()
            .map(Vec::len),
        Some(1)
    );
}

#[test]
fn engine_activation_selects_an_existing_tab() {
    let mut page = Page::open();
    page.runtime.update(|state, _| {
        let other = state.browser.open_tab("https://example.com").unwrap();
        state.activate(other);
    });
    page.frame();
    assert_ne!(
        page.runtime.state.browser.active_tab().unwrap().id(),
        page.tab
    );
    page.fake.updates.send(Update::Activate(page.tab)).unwrap();
    page.frame();
    assert_eq!(
        page.runtime.state.browser.active_tab().unwrap().id(),
        page.tab
    );
}

fn pending_install() -> Page {
    let mut page = Page::open();
    let _ = page.sent();
    page.answer(Ok(ExtensionList {
        extensions: vec![],
        prompt: Some(ManagedPrompt {
            kind: ManagedPromptKind::Install,
            request: 7,
            message: "Add “Fixture”?\nVersion 1".into(),
        }),
    }));
    page
}

#[test]
fn an_inactive_install_can_still_be_declined() {
    let mut page = pending_install();
    page.runtime.update(|state, _| {
        let other = state.browser.open_tab("https://example.com").unwrap();
        state.activate(other);
    });
    page.frame();
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 7, false));
    assert_eq!(page.sent(), [ExtensionManagement::Answer(7, false)]);
}

#[test]
fn navigating_to_the_web_declines_the_install() {
    let mut page = pending_install();
    page.runtime.update(|state, _| {
        state
            .browser
            .navigate(page.tab, "https://example.com")
            .unwrap();
    });
    assert_eq!(page.sent(), [ExtensionManagement::Answer(7, false)]);
    assert!(
        page.runtime
            .state
            .browser
            .tab(page.tab)
            .unwrap()
            .extension_prompt
            .is_none()
    );
}

#[test]
fn opening_another_internal_page_declines_the_install() {
    let mut page = pending_install();
    page.runtime.update(|state, _| {
        let settings = elaris_session::internal::InternalRoute::parse("elaris://settings").unwrap();
        state.browser.navigate_internal(page.tab, settings).unwrap();
    });
    assert_eq!(page.sent(), [ExtensionManagement::Answer(7, false)]);
    assert!(
        page.runtime
            .state
            .browser
            .tab(page.tab)
            .unwrap()
            .extension_prompt
            .is_none()
    );
}

#[test]
fn closing_the_tab_or_window_declines_the_install() {
    for window in [false, true] {
        let mut page = pending_install();
        page.runtime.update(|state, _| {
            if window {
                state.browser.close_window_views();
            } else {
                state.browser.close_tab(page.tab);
            }
        });
        assert_eq!(page.sent(), [ExtensionManagement::Answer(7, false)]);
    }
}

#[test]
fn an_install_is_asked_on_the_page_and_answered_through_the_engine() {
    let mut page = pending_install();
    let asked = page
        .runtime
        .state
        .browser
        .tab(page.tab)
        .unwrap()
        .extension_prompt
        .clone()
        .expect("the install is asked on the extensions tab");
    assert_eq!((asked.kind, asked.token), (ExtensionPromptKind::Install, 7));

    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 7, true));
    assert_eq!(page.sent(), [ExtensionManagement::Answer(7, true)]);
    let tab = page.runtime.state.browser.tab(page.tab).unwrap();
    assert!(tab.extension_prompt.is_none());

    // A stale answer, or one for a token the page is not asking, does nothing.
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 7, true));
    assert!(page.sent().is_empty());
}

#[test]
fn a_notice_is_dismissed_without_asking_the_engine() {
    let mut page = Page::open();
    let _ = page.sent();
    page.answer(Ok(ExtensionList {
        extensions: vec![extension("a@x", true)],
        prompt: Some(ManagedPrompt {
            kind: ManagedPromptKind::Notice,
            request: 0,
            message: "Couldn’t install extension\n\nThe package is not valid.".into(),
        }),
    }));
    let tab = page.runtime.state.browser.tab(page.tab).unwrap();
    assert_eq!(
        tab.extension_prompt.as_ref().map(|prompt| prompt.kind),
        Some(ExtensionPromptKind::Notice)
    );
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 0, false));
    assert!(page.sent().is_empty());
    assert!(
        page.runtime
            .state
            .browser
            .tab(page.tab)
            .unwrap()
            .extension_prompt
            .is_none()
    );
}

#[test]
fn a_failed_action_is_a_notice_and_a_failed_listing_is_the_page() {
    let mut page = Page::open();
    let _ = page.sent();
    page.answer(Err("could not list".into()));
    assert_eq!(
        page.runtime.state.extensions_page.load_error.as_deref(),
        Some("could not list")
    );
    page.answer(list(vec![extension("a@x", true)]));
    assert!(page.runtime.state.extensions_page.load_error.is_none());
    page.answer(Err("busy".into()));
    let tab = page.runtime.state.browser.tab(page.tab).unwrap();
    assert!(tab.extension_prompt.as_ref().is_some_and(|prompt| {
        prompt.kind == ExtensionPromptKind::Notice && prompt.message.ends_with("busy")
    }));
    // The list the page already had stays.
    assert!(page.runtime.state.extensions_page.list.is_some());
}

#[test]
fn the_page_says_so_without_an_engine() {
    let mut runtime = elaris_ui::Runtime::new(
        AppState::new(Some("elaris://extensions")),
        crate::ui::view,
        (1280.0, 800.0),
        elaris_ui::Env::default(),
    );
    runtime.poll = Some(crate::app::poll);
    runtime.frame(0.0);
    assert!(runtime.state.extensions_page.load_error.is_some());
}

#[test]
fn private_windows_do_not_manage_extensions() {
    let mut state = AppState::new(Some("elaris://extensions"));
    state.browser.private = true;
    let (engine, fake) = crate::engine::Engine::fake();
    state.browser.connect(engine.in_mode(true));
    let mut runtime = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        elaris_ui::Env::default(),
    );
    runtime.poll = Some(crate::app::poll);
    runtime.frame(0.0);
    assert!(
        !fake
            .commands
            .try_iter()
            .any(|command| matches!(command, Command::Extensions(..)))
    );
    assert!(
        runtime
            .state
            .extensions_page
            .load_error
            .as_deref()
            .is_some_and(|error| error.contains("private"))
    );
}
