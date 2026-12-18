// SPDX-License-Identifier: GPL-3.0-only

//! The omnibox suggestion cache: each input a result reads must invalidate it, and a frame
//! that changes nothing must reuse it. The tests compare `Rc` pointers: a reused cache entry
//! is the same allocation.

use super::*;
use crate::omnibox::{self, Completion};
use elaris_core::address::SearchEngine;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_STORAGE: AtomicU64 = AtomicU64::new(1);

/// An isolated temporary profile for tests that need real history storage.
fn temp_paths() -> storage::Paths {
    let id = NEXT_STORAGE.fetch_add(1, Ordering::Relaxed);
    let data =
        std::env::temp_dir().join(format!("elaris-omnibox-cache-{}-{id}", std::process::id()));
    storage::Paths {
        application_dir: data.clone(),
        profile_dir: data.join("profile"),
        history_file: data.join("history.sqlite"),
        session_file: data.join("session.json"),
        download_history_file: data.join("downloads.json"),
        bookmarks_file: data.join("bookmarks.toml"),
        passport_file: data.join("passport.json"),
        config_file: data.join("config.toml"),
    }
}

/// Two back-to-back suggestions computed while nothing else moved the
/// process-wide bookmark revision. Other tests advance it in parallel,
/// which would invalidate the cache between the calls and fail a reuse
/// assertion for no product reason.
fn stable_pair(state: &AppState) -> (Rc<[omnibox::Suggestion]>, Rc<[omnibox::Suggestion]>) {
    for _ in 0..100 {
        let before = state.bookmarks_revision();
        let first = state.suggestions();
        let second = state.suggestions();
        if state.bookmarks_revision() == before {
            return (first, second);
        }
    }
    panic!("parallel bookmark changes kept moving the revision mid-check");
}

#[test]
fn unchanged_inputs_reuse_the_same_suggestions() {
    let state = AppState::new(None);
    let (first, second) = stable_pair(&state);
    assert!(Rc::ptr_eq(&first, &second), "an unchanged frame recomputed");
    assert_eq!(first, second);
}

#[test]
fn typing_invalidates_and_the_next_frame_reuses() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let first = state.suggestions();
    state.omnibox.input.replace_text("exa".to_owned());
    let (second, third) = stable_pair(&state);
    assert!(
        !Rc::ptr_eq(&first, &second),
        "a new query reused stale results"
    );
    assert!(Rc::ptr_eq(&second, &third), "an unchanged query recomputed");
}

#[test]
fn switching_scope_invalidates() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let first = state.suggestions();
    state.omnibox.set_scope(omnibox::Scope::Bookmarks);
    let second = state.suggestions();
    assert!(
        !Rc::ptr_eq(&first, &second),
        "a scope change reused stale results"
    );
}

#[test]
fn an_inline_completion_invalidates() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    state.omnibox.input.replace_text("you".to_owned());
    let first = state.suggestions();
    state.omnibox.complete(
        Some(Completion {
            rest: "tube.com/".into(),
            url: "https://www.youtube.com/".into(),
            title: "YouTube".into(),
        }),
        false,
    );
    let second = state.suggestions();
    assert!(
        !Rc::ptr_eq(&first, &second),
        "a new completion reused stale results"
    );
    // Accepting it types the completion out, so the cache changes again.
    assert!(state.omnibox.accept_completion());
    let third = state.suggestions();
    assert!(
        !Rc::ptr_eq(&second, &third),
        "an accepted completion reused stale results"
    );
}

#[test]
fn a_history_revision_change_invalidates() {
    let paths = temp_paths();
    let data = paths.application_dir.clone();
    let mut state = AppState::new(None);
    state.storage = Some(std::sync::Arc::new(
        Storage::open(paths).expect("open isolated history profile"),
    ));
    state.open_omnibox(omnibox::Mode::New);
    state.omnibox.input.replace_text("git".to_owned());
    let first = state.suggestions();
    state
        .storage
        .as_ref()
        .unwrap()
        .history()
        .record_visit("https://github.com/", "GitHub")
        .unwrap();
    state.storage.as_ref().unwrap().flush_on_close().unwrap();
    let second = state.suggestions();
    assert!(
        !Rc::ptr_eq(&first, &second),
        "a history change reused stale results"
    );
    drop(state);
    std::fs::remove_dir_all(data).expect("remove isolated history profile");
}

#[test]
fn private_omnibox_does_not_read_normal_history_or_send_queries_to_history_search() {
    let paths = temp_paths();
    let data = paths.application_dir.clone();
    let storage = std::sync::Arc::new(Storage::open(paths).expect("open isolated history profile"));
    storage
        .history()
        .record_visit(
            "https://search.example/?q=private-term",
            "Private term from normal history",
        )
        .expect("record normal history fixture");
    storage.flush_on_close().expect("save history fixture");

    let mut state = AppState::new(None);
    state.browser.private = true;
    state.storage = Some(storage);
    state.open_omnibox(omnibox::Mode::New);
    state.omnibox.input.replace_text("private-term".to_owned());

    let suggestions = state.suggestions();
    assert!(
        suggestions.iter().all(|suggestion| {
            suggestion.section != omnibox::Section::Recent
                && !suggestion
                    .title
                    .contains("Private term from normal history")
                && !suggestion.detail.contains("search.example")
        }),
        "private suggestions must not expose normal history: {suggestions:?}"
    );
    assert!(
        !state
            .storage
            .as_ref()
            .expect("storage remains open")
            .history()
            .has_search("private-term"),
        "private omnibox must not enqueue typed queries for history search"
    );

    drop(state);
    std::fs::remove_dir_all(data).expect("remove isolated history profile");
}

#[test]
fn adding_and_removing_a_bookmark_invalidate() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    state.omnibox.input.replace_text("boo".to_owned());
    let tab = state.browser.open_tab("https://book.example/").unwrap();
    let with_tab = state.suggestions();
    state.bookmark_tab(tab, false);
    let with_bookmark = state.suggestions();
    assert!(
        !Rc::ptr_eq(&with_tab, &with_bookmark),
        "a new bookmark reused stale results"
    );
    let id = state
        .bookmarks()
        .find_url("https://book.example/")
        .unwrap()
        .id;
    state.remove_bookmark(id);
    let removed = state.suggestions();
    assert!(
        !Rc::ptr_eq(&with_bookmark, &removed),
        "a removed bookmark reused stale results"
    );
}

#[test]
fn opening_closing_and_navigating_tabs_invalidate() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let empty = state.suggestions();
    let tab = state.browser.open_tab("https://one.example/").unwrap();
    let opened = state.suggestions();
    assert!(
        !Rc::ptr_eq(&empty, &opened),
        "a new tab reused stale results"
    );
    state.browser.navigate(tab, "https://two.example/").unwrap();
    let navigated = state.suggestions();
    assert!(
        !Rc::ptr_eq(&opened, &navigated),
        "a tab's new address reused stale results"
    );
    state.browser.close_tab(tab);
    let closed = state.suggestions();
    assert!(
        !Rc::ptr_eq(&navigated, &closed),
        "a closed tab reused stale results"
    );
}

#[test]
fn a_tab_title_change_invalidates() {
    let mut state = AppState::new(None);
    let (engine, fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    let tab = state.browser.open_tab("https://title.example/").unwrap();
    state.open_omnibox(omnibox::Mode::New);
    state.omnibox.input.replace_text("tit".to_owned());
    let before = state.suggestions();
    fake.updates
        .send(crate::engine::Update::Tab(
            tab,
            crate::engine::TabUpdate::Title("A new title".into()),
        ))
        .unwrap();
    state.browser.poll();
    let after = state.suggestions();
    assert!(
        !Rc::ptr_eq(&before, &after),
        "a tab's new title reused stale results"
    );
}

#[test]
fn moving_a_tab_between_sections_invalidates() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let _ = state.browser.open_tab("https://one.example/").unwrap();
    let tab = state.browser.open_tab("https://two.example/").unwrap();
    let before = state.suggestions();
    state
        .browser
        .move_tab_to(tab, TabSection::Favourite, 0)
        .unwrap();
    let after = state.suggestions();
    assert!(
        !Rc::ptr_eq(&before, &after),
        "a section move reused stale results"
    );
}

#[test]
fn a_search_engine_change_invalidates() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let before = state.suggestions();
    state.set_search_engine(SearchEngine::Bing);
    let after = state.suggestions();
    assert!(
        !Rc::ptr_eq(&before, &after),
        "a search engine change reused stale results"
    );
}

#[test]
fn collapsing_the_sidebar_invalidates() {
    let mut state = AppState::new(None);
    state.open_omnibox(omnibox::Mode::New);
    let before = state.suggestions();
    state.sidebar.collapsed = true;
    let after = state.suggestions();
    assert!(
        !Rc::ptr_eq(&before, &after),
        "collapsing the sidebar reused stale results"
    );
}

#[test]
fn the_bookmarks_scope_lists_a_new_bookmark_after_the_cache_changes() {
    let mut state = AppState::new(None);
    state.open_bookmark_search();
    let before = state.suggestions();
    assert!(before.is_empty());
    let tab = state.browser.open_tab("https://book.example/").unwrap();
    let with_tab = state.suggestions();
    state.bookmark_tab(tab, false);
    let after = state.suggestions();
    assert!(
        after
            .iter()
            .any(|suggestion| suggestion.action == omnibox::Action::SwitchTab(tab)),
        "the bookmarks scope missed the new bookmark: {after:?}"
    );
    assert!(
        !Rc::ptr_eq(&with_tab, &after),
        "adding a bookmark reused the results computed without it"
    );
}
