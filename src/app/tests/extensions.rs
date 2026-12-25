// SPDX-License-Identifier: GPL-3.0-only

mod private;

use super::*;
use crate::engine::{Command, ExtensionTarget, Update};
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
        load_error: None,
        can_review: false,
        update_pending: false,
        removal_pending: false,
        has_options: true,
        private_browsing_allowed: false,
        private_browsing_refused: false,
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
    engine: crate::engine::Engine,
    tab: crate::tab::TabId,
    visit: u64,
    time: f64,
}

impl Page {
    fn open() -> Self {
        let mut state = AppState::new(Some("elaris://extensions"));
        let tab = state.browser.active_tab().unwrap().id();
        let (engine, fake) = crate::engine::Engine::fake();
        state.browser.connect(engine.clone());
        let mut runtime = elaris_ui::Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            elaris_ui::Env::default(),
        );
        runtime.poll = Some(crate::app::poll);
        runtime.frame(0.0);
        let visit = runtime
            .state
            .browser
            .tab(tab)
            .unwrap()
            .extension_review
            .as_ref()
            .unwrap()
            .visit;
        Self {
            runtime,
            fake,
            engine,
            tab,
            visit,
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
                Command::Extensions(tab, _, _, action) => {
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
            .send(Update::Extensions(
                self.tab,
                self.engine.restarts(),
                ExtensionTarget::Visit(self.visit),
                result,
            ))
            .unwrap();
        self.frame();
    }

    fn pick(&mut self, paths: &[&str]) {
        self.runtime.update(AppState::choose_extension_to_install);
        assert!(self.runtime.file_dialog_multiple());
        self.runtime
            .resolve_file_dialog_files(Some(paths.iter().copied().map(Into::into).collect()))
            .unwrap();
        self.frame();
    }
}

#[test]
#[ignore = "queries Firefox Add-ons and downloads a public XPI"]
fn live_catalog_download_uses_the_existing_review_queue() {
    use ExtensionManagement::*;
    let mut page = Page::open();
    page.answer(list(vec![]));
    assert_eq!(page.sent(), [List]);
    let wait = |page: &mut Page| {
        let start = std::time::Instant::now();
        while page.runtime.state.extensions_page.catalog.busy() {
            assert!(start.elapsed().as_secs() < 55);
            std::thread::sleep(std::time::Duration::from_millis(30));
            page.frame();
        }
        assert_eq!(page.runtime.state.extensions_page.catalog.error, None);
    };
    page.runtime.state.discover_extensions();
    wait(&mut page);
    assert!(page.runtime.state.extensions_page.catalog.more);
    let start = std::time::Instant::now();
    while page
        .runtime
        .state
        .extensions_page
        .catalog
        .icon("uBlock0@raymondhill.net")
        .is_none()
    {
        assert!(
            start.elapsed().as_secs() < 15,
            "Mozilla’s icon did not load"
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
        page.frame();
    }
    page.frame();
    assert!(
        page.runtime
            .find("extension-art-uBlock0@raymondhill.net")
            .is_some()
    );
    if let Some(path) = std::env::var_os("ELARIS_DISCOVER_SHOT") {
        use elaris_ui::render::{Gpu, Offscreen, Renderer, write_png};
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, elaris_ui::render::OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, 1280, 800);
        for _ in 0..40 {
            page.frame();
        }
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut page.runtime);
        write_png(
            std::path::Path::new(&path),
            1280,
            800,
            &target.read(&gpu.device),
        )
        .unwrap();
    }
    page.runtime.state.extensions_page.catalog.input = elaris_ui::TextEdit::new("uBlock Origin");
    page.runtime.state.search_extensions(false);
    wait(&mut page);
    page.runtime
        .state
        .download_extension("uBlock0@raymondhill.net");
    wait(&mut page);
    let commands = page.sent();
    let [Install(path)] = commands.as_slice() else {
        panic!("{commands:?}")
    };
    assert!(std::fs::read(path).unwrap().starts_with(b"PK"));
    page.answer(Ok(ExtensionList {
        extensions: vec![],
        prompt: Some(ManagedPrompt {
            kind: ManagedPromptKind::Install,
            request: 123,
            message: "Add?".into(),
        }),
    }));
    assert!(path.exists());
    assert!(page.sent().is_empty());
    page.runtime
        .state
        .answer_extension_prompt(page.tab, 123, false);
    assert_eq!(page.sent(), [Answer(123, false)]);
    page.answer(list(vec![]));
    assert!(!path.exists());
}

#[test]
fn packages_wait_for_each_decision_and_notice_even_with_a_list_in_flight() {
    use ExtensionManagement::*;
    let mut page = Page::open();
    page.runtime.update(AppState::choose_extension_to_install);
    page.runtime.resolve_file_dialog_files(None).unwrap();
    page.frame();
    page.pick(&["first.xpi", "bad.zip", "last.zip"]);
    assert_eq!(page.sent(), [List]);
    page.answer(list(vec![]));
    assert_eq!(page.sent(), [Install("first.xpi".into())]);
    let prompt = |request| {
        Ok(ExtensionList {
            extensions: vec![],
            prompt: Some(ManagedPrompt {
                kind: ManagedPromptKind::Install,
                request,
                message: "Add?".into(),
            }),
        })
    };
    page.answer(prompt(7));
    page.answer(Err("refresh failed".into()));
    assert!(page.sent().is_empty());
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 7, false));
    assert_eq!(page.sent(), [Answer(7, false)]);
    page.answer(list(vec![]));
    assert!(page.sent().is_empty());
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 0, false));
    assert_eq!(page.sent(), [Install("bad.zip".into())]);
    page.answer(Err("invalid archive".into()));
    assert!(page.sent().is_empty());
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 0, false));
    assert_eq!(page.sent(), [Install("last.zip".into())]);
    page.answer(prompt(9));
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 7, true));
    assert!(page.sent().is_empty());
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 9, true));
    assert_eq!(page.sent(), [Answer(9, true)]);
    page.answer(list(vec![extension("last", true)]));
    assert!(page.sent().is_empty());
}

#[test]
fn leaving_and_returning_cancels_queued_packages_and_declines_late_prompts() {
    use ExtensionManagement::*;
    let mut page = Page::open();
    page.answer(list(vec![]));
    page.pick(&["first.xpi", "second.zip"]);
    assert_eq!(page.sent(), [List, Install("first.xpi".into())]);
    page.runtime.update(AppState::choose_extension_to_install);
    page.runtime.update(|state, _| {
        for url in ["elaris://settings", "elaris://extensions"] {
            state
                .browser
                .navigate_internal(
                    page.tab,
                    elaris_session::internal::InternalRoute::parse(url).unwrap(),
                )
                .unwrap();
        }
    });
    page.runtime
        .resolve_file_dialog_files(Some(vec!["late.zip".into()]))
        .unwrap();
    page.answer(Ok(ExtensionList {
        extensions: vec![],
        prompt: Some(ManagedPrompt {
            kind: ManagedPromptKind::Install,
            request: 42,
            message: "Add?".into(),
        }),
    }));
    assert_eq!(page.sent(), [List, Answer(42, false)]);
    page.answer(list(vec![]));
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
fn returning_before_the_initial_list_arrives_requests_a_new_one() {
    let mut page = Page::open();
    assert_eq!(page.sent(), [ExtensionManagement::List]);
    page.runtime.update(|state, _| {
        for url in ["elaris://settings", "elaris://extensions"] {
            state
                .browser
                .navigate_internal(
                    page.tab,
                    elaris_session::internal::InternalRoute::parse(url).unwrap(),
                )
                .unwrap();
        }
    });
    page.answer(list(vec![]));
    assert_eq!(page.sent(), [ExtensionManagement::List]);
    assert!(page.runtime.state.extensions_page.list.is_none());
    page.visit = page
        .runtime
        .state
        .browser
        .tab(page.tab)
        .unwrap()
        .extension_review
        .as_ref()
        .unwrap()
        .visit;
    page.answer(list(vec![extension("new", true)]));
    assert_eq!(
        page.runtime.state.extensions_page.list.as_ref().unwrap()[0].id,
        "new"
    );
}

#[test]
fn a_replacement_registry_never_receives_old_answers_even_before_the_window_polls() {
    for accepted in [true, false] {
        let mut page = pending_install();
        page.engine.fake_restart();
        // The old prompt is still visible until the next UI frame.
        page.runtime
            .update(|state, _| state.answer_extension_prompt(page.tab, 7, accepted));
        page.frame();
        let mut applied = Vec::new();
        crate::engine::drain_for_runtime(&page.fake.commands, page.engine.restarts(), |command| {
            if let Command::Extensions(_, _, _, action) = command {
                applied.push(action);
            }
        });
        assert_eq!(applied, [ExtensionManagement::List]);
    }
}

#[test]
fn a_late_old_registry_prompt_cannot_decline_a_reused_request_number() {
    let mut page = Page::open();
    let _ = page.sent();
    page.engine.fake_restart();
    page.frame();
    assert_eq!(page.sent(), [ExtensionManagement::List]);
    let prompt = || {
        Ok(ExtensionList {
            extensions: vec![],
            prompt: Some(ManagedPrompt {
                kind: ManagedPromptKind::Install,
                request: 1,
                message: "Add?".into(),
            }),
        })
    };
    page.fake
        .updates
        .send(Update::Extensions(
            page.tab,
            0,
            ExtensionTarget::Visit(page.visit),
            prompt(),
        ))
        .unwrap();
    page.visit = page
        .runtime
        .state
        .browser
        .tab(page.tab)
        .unwrap()
        .extension_review
        .as_ref()
        .unwrap()
        .visit;
    page.answer(prompt());
    assert!(page.sent().is_empty());
    page.runtime
        .update(|state, _| state.answer_extension_prompt(page.tab, 1, true));
    assert_eq!(page.sent(), [ExtensionManagement::Answer(1, true)]);
}

#[test]
fn terminal_failure_cancels_review_and_stays_visible_until_reconnect() {
    use ExtensionManagement::*;
    let mut page = Page::open();
    page.answer(list(vec![]));
    page.pick(&["first.zip", "queued.xpi"]);
    assert_eq!(page.sent(), [List, Install("first.zip".into())]);
    page.fake
        .updates
        .send(Update::Failed("engine stopped".into()))
        .unwrap();
    page.frame();
    page.frame();
    assert!(page.sent().is_empty());
    let state = &page.runtime.state;
    assert_eq!(
        state.extensions_page.load_error.as_deref(),
        Some("engine stopped")
    );
    assert!(state.extensions_page.list.is_none());
    assert!(!state.extensions_manageable());
    assert!(
        state
            .browser
            .tab(page.tab)
            .unwrap()
            .extension_review
            .is_none()
    );
    assert!(
        !state
            .browser
            .manage_extensions(page.tab, ExtensionTarget::Visit(page.visit), List)
    );
    assert!(page.sent().is_empty());

    let (engine, fake) = crate::engine::Engine::fake();
    page.runtime
        .update(|state, _| state.browser.connect(engine));
    page.fake = fake;
    page.frame();
    assert_eq!(page.sent(), [List]);
    assert!(page.runtime.state.extensions_page.load_error.is_none());
}

#[test]
fn restart_clears_unanswered_requests_and_prompts_before_the_next_pick() {
    use ExtensionManagement::*;
    for showing_prompt in [false, true] {
        let mut page = Page::open();
        page.answer(list(vec![]));
        page.pick(&["first.zip", "queued.xpi"]);
        assert_eq!(page.sent(), [List, Install("first.zip".into())]);
        if showing_prompt {
            page.answer(Ok(ExtensionList {
                extensions: vec![],
                prompt: Some(ManagedPrompt {
                    kind: ManagedPromptKind::Install,
                    request: 7,
                    message: "Add?".into(),
                }),
            }));
        }
        page.engine.fake_restart();
        page.frame();
        assert_eq!(page.sent(), [List]);
        let tab = page.runtime.state.browser.tab(page.tab).unwrap();
        assert!(tab.extension_prompt.is_none());
        page.visit = tab.extension_review.as_ref().unwrap().visit;
        page.runtime
            .update(|state, _| state.answer_extension_prompt(page.tab, 7, true));
        page.answer(list(vec![]));
        page.pick(&["fresh.xpi"]);
        assert_eq!(page.sent(), [Install("fresh.xpi".into())]);
    }
}

#[test]
fn legacy_extensions_keep_the_engine_review_decision() {
    let result: ExtensionList = serde_json::from_str(
        r#"{"extensions":[
            {"id":"a","name":"A","version":"1","enabled":true,"loaded":false,
             "load_error":"Review this extension before it can run.","can_review":true},
            {"id":"b","name":"B","version":"1","enabled":true,"loaded":false,
             "load_error":"Invalid signature."}
        ]}"#,
    )
    .unwrap();
    let mut page = Page::open();
    page.answer(Ok(result));
    let entries = page.runtime.state.extensions_page.list.as_ref().unwrap();
    assert!(entries[0].can_review);
    assert!(!entries[1].can_review);
    assert_eq!(entries[1].load_error.as_deref(), Some("Invalid signature."));
    assert_eq!(page.sent(), [ExtensionManagement::List]);
    assert!(page.runtime.find("extension-review-b").is_none());
    let (x, y) = page.runtime.find("extension-review-a").unwrap();
    page.runtime.pointer_down(x, y);
    page.runtime.pointer_up(x, y);
    page.frame();
    assert_eq!(page.sent(), [ExtensionManagement::Review("a".into())]);
}

#[test]
fn installed_switch_sends_one_enable_request_for_the_selected_extension() {
    let mut page = Page::open();
    assert_eq!(page.sent(), [ExtensionManagement::List]);
    page.answer(list(vec![extension("a@x", true), extension("b@x", false)]));
    for _ in 0..20 {
        page.frame();
    }
    let ([x, y, w, h], _) = page
        .runtime
        .presented("page-switch-0-extension-enabled-b@x")
        .unwrap();
    assert_eq!([w, h], [44.0, 20.0]);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    page.runtime.pointer_move(x, y);
    page.runtime.pointer_down(x, y);
    page.runtime.pointer_up(x, y);
    page.frame();
    assert_eq!(
        page.sent(),
        [ExtensionManagement::SetEnabled("b@x".into(), true)]
    );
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
    // A website can pin a new extension before the page refreshes its list.
    page.runtime.state.set_address_pin("b@x", "B", true);
    page.answer(Err("busy".into()));
    assert!(page.runtime.state.is_extension_pinned("b@x"));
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

#[test]
fn pinning_an_extension_puts_its_button_on_the_toolbar_and_unpinning_keeps_the_rest() {
    use elaris_core::settings::ToolbarItem;
    let mut state = AppState::new(Some("elaris://extensions"));
    state.extensions_page.list = Some(vec![extension("a", true), extension("b", true)]);
    assert!(!state.settings.toolbar.contains(ToolbarItem::Extensions));

    state.set_extension_pinned("b", true);
    state.set_extension_pinned("a", true);
    state.set_extension_pinned("missing", true);
    let names: Vec<_> = state
        .settings
        .pinned_extensions
        .iter()
        .map(|pin| pin.name.as_str())
        .collect();
    assert_eq!(names, ["Extension b", "Extension a"]);
    assert!(state.settings.toolbar.contains(ToolbarItem::Extensions));

    state.set_extension_pinned("b", false);
    assert!(!state.is_extension_pinned("b"));
    assert!(state.is_extension_pinned("a"));
}

#[test]
fn a_removed_extension_loses_its_pin() {
    let mut state = AppState::new(Some("elaris://extensions"));
    state.extensions_page.list = Some(vec![extension("a", true), extension("b", true)]);
    state.set_extension_pinned("a", true);
    state.set_extension_pinned("b", true);
    state.extensions_page.list = Some(vec![extension("b", true)]);
    state.sync_pinned_extensions();
    assert!(!state.is_extension_pinned("a"));
    assert!(state.is_extension_pinned("b"));
}

#[test]
fn installed_icon_is_available_before_a_website_or_pin_exists() {
    let mut page = Page::open();
    page.answer(list(vec![extension("a@x", true)]));
    page.fake
        .updates
        .send(Update::ExtensionIcon(Some(
            elaris::ladybird::ExtensionButton {
                id: "a@x".into(),
                serial: 42,
                enabled: false,
                name: String::new(),
                icon: Some(elaris::engine_api::Favicon {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 32, 255, 255],
                }),
            },
        )))
        .unwrap();
    page.frame();
    assert!(page.runtime.find("extension-icon-a@x").is_some());
    let state = &page.runtime.state;
    let site = crate::site_controls::SiteControlPresentation::from_state(state);
    let buttons = site.extensions.unwrap();
    assert_eq!(
        buttons[0].icon.as_ref().unwrap().signature(),
        state.pinned_extension_icon("a@x").unwrap().signature()
    );
    page.fake.updates.send(Update::ExtensionIcon(None)).unwrap();
    page.frame();
    assert!(page.runtime.state.pinned_extension_icon("a@x").is_none());
}

#[test]
fn inactive_pin_is_neutral_without_changing_the_live_icon() {
    let mut state = AppState::new(Some("https://example.org/"));
    let website = state.browser.active_tab().unwrap().id();
    let mut action = button(42, "a");
    let rgba = vec![0, 64, 245, 212];
    std::sync::Arc::get_mut(&mut action).unwrap().icon =
        Some(elaris_ui::Pixels::from_rgba(1, 1, rgba.clone()));
    state.browser.tab_mut(website).unwrap().extensions = Some(vec![action]);
    state.set_address_pin("a", "Example", true);
    let settings = state.browser.open_tab("elaris://settings").unwrap();
    state.browser.activate_tab(settings);
    let neutral = state.inactive_extension_icon("a").unwrap().rgba();
    assert_eq!(neutral, [neutral[0], neutral[0], neutral[0], 212]);
    state.browser.activate_tab(website);
    let (_, live) = state.pinned_extension_target(0).unwrap();
    assert_eq!(live.icon.as_ref().unwrap().rgba(), rgba);
}

#[test]
fn details_keep_removal_and_options_out_of_the_collapsed_row() {
    let mut page = Page::open();
    page.answer(list(vec![extension("a", true)]));
    assert!(page.runtime.find("extension-remove-a").is_none());
    assert!(page.runtime.find("extension-options-a").is_none());
    let (x, y) = page.runtime.find("extension-permissions-a").unwrap();
    page.runtime.pointer_move(x, y);
    page.runtime.pointer_down(x, y);
    page.runtime.pointer_up(x, y);
    page.frame();
    assert!(page.runtime.find("extension-permissions-list-a").is_some());
    assert!(page.runtime.find("extension-remove-a").is_some());
    assert!(page.runtime.find("extension-options-a").is_some());
}

#[test]
fn extensions_page_pins_to_the_address_bar_without_adding_a_toolbar_item() {
    use elaris_core::settings::ToolbarItem;
    let mut page = Page::open();
    page.answer(list(vec![extension("a@x", true)]));
    for expected in [true, false] {
        let [x, y, w, h] = page
            .runtime
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("extension-pin-a@x"))
            .unwrap()
            .rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        page.runtime.pointer_move(x, y);
        page.runtime.pointer_down(x, y);
        page.runtime.pointer_up(x, y);
        page.frame();
        let settings = &page.runtime.state.settings;
        assert_eq!(settings.pinned_extensions.in_address_bar("a@x"), expected);
        assert_eq!(settings.pinned_extensions.is_pinned("a@x"), expected);
        assert!(!settings.toolbar.contains(ToolbarItem::Extensions));
    }
}

#[test]
fn a_disabled_pinned_extension_can_be_unpinned_from_the_page() {
    let mut page = Page::open();
    page.answer(list(vec![extension("a@x", false)]));
    page.runtime
        .update(|state, _| state.set_extension_pinned("a@x", true));
    page.frame();
    assert!(page.runtime.find("extension-pin-a@x").is_some());
}

fn button(serial: u64, id: &str) -> std::sync::Arc<crate::tab::TabExtensionButton> {
    std::sync::Arc::new(crate::tab::TabExtensionButton {
        serial,
        id: id.into(),
        name: "Same".into(),
        enabled: true,
        icon: None,
    })
}

#[test]
fn a_pinned_button_is_found_by_extension_id_on_the_active_website_tab_only() {
    let mut state = AppState::new(Some("https://example.com/"));
    let website = state.browser.active_tab().unwrap().id();
    let mut twin = extension("b", true);
    twin.name = "Extension a".into();
    state.extensions_page.list = Some(vec![extension("a", true), twin]);
    state.browser.tab_mut(website).unwrap().extensions = Some(vec![button(7, "b"), button(8, "a")]);
    state.set_extension_pinned("a", true);

    // Two extensions share a name; the pin still reaches its own button.
    let target = state.pinned_extension_target(0).expect("a's button");
    assert_eq!((target.0, target.1.serial), (website, 8));

    state.browser.tab_mut(website).unwrap().extensions = Some(vec![button(7, "b")]);
    assert!(state.pinned_extension_target(0).is_none());

    // A background website tab's buttons are not pressed from an Elaris page.
    state.browser.tab_mut(website).unwrap().extensions = Some(vec![button(8, "a")]);
    state.browser.open_tab("elaris://extensions").unwrap();
    let settings_tab = state.browser.tabs().last().unwrap().id();
    state.browser.activate_tab(settings_tab);
    assert!(state.pinned_extension_target(0).is_none());
}
