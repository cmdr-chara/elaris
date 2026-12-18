// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::profiles::ProfileShared;
use crate::tab::TabSection;
use elaris_core::bookmarks::BookmarkId;
use elaris_session::internal::{InternalPage, InternalRoute};
use elaris_ui::Tx;
use std::sync::Arc;

fn bookmark_on(state: &AppState) -> Option<BookmarkId> {
    let url = state.browser.active_tab()?.url.clone();
    state.bookmarks().find_url(&url).map(|bookmark| bookmark.id)
}

#[test]
fn the_star_bookmarks_the_page_in_the_bar_once_and_opens_its_editor() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.bookmark_active_tab();
    let id = bookmark_on(&state).expect("bookmarked");
    assert_eq!(state.bookmarks().bar()[0].id, id);
    let editor = state.bookmarks.editor.as_ref().unwrap();
    assert_eq!(
        (editor.id, editor.folder, editor.origin),
        (id, BookmarkId::BAR, BookmarkEditorOrigin::Address)
    );

    // Again, it edits the same bookmark rather than adding another.
    state.close_bookmark_editor();
    state.bookmark_active_tab();
    assert_eq!(state.bookmarks().bar().len(), 1);
    assert_eq!(state.bookmarks.editor.as_ref().unwrap().id, id);
}

#[test]
fn the_editor_renames_readdresses_and_moves_its_bookmark() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.bookmark_active_tab();
    let id = bookmark_on(&state).unwrap();
    {
        let editor = state.bookmarks.editor.as_mut().unwrap();
        editor.title.replace_text("Example".to_owned());
        editor.url.replace_text("https://example.org/".to_owned());
        editor.folder = BookmarkId::OTHER;
    }
    state.save_bookmark_editor();
    assert!(state.bookmarks.editor.is_none());
    let bookmarks = state.bookmarks();
    let bookmark = bookmarks.get(id).unwrap();
    assert_eq!(bookmark.title, "Example");
    assert_eq!(bookmark.url(), Some("https://example.org/"));
    assert_eq!(bookmarks.parent(id), Some((BookmarkId::OTHER, 0)));
}

#[test]
fn removing_a_bookmark_closes_its_editor() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.bookmark_active_tab();
    let id = bookmark_on(&state).unwrap();
    state.remove_bookmark(id);
    assert!(state.bookmarks.editor.is_none());
    assert!(state.bookmarks().bar().is_empty());
}

#[test]
fn a_tab_is_bookmarked_from_its_menu_without_the_editor() {
    let mut state = AppState::new(Some("https://example.com/"));
    let other = state.browser.open_tab("https://example.org/").unwrap();
    state.bookmark_tab(other, false);
    assert!(state.bookmarks.editor.is_none());
    assert!(state.bookmarks().find_url("https://example.org/").is_some());
    // Internal pages have nothing to bookmark.
    state
        .browser
        .navigate_internal(other, InternalRoute::Page(InternalPage::History))
        .unwrap();
    state.bookmark_tab(other, false);
    assert_eq!(state.bookmarks().bar().len(), 1);
}

#[test]
fn bookmarks_open_in_place_or_in_a_new_tab_and_join_the_favourites() {
    let mut state = AppState::new(Some("https://example.com/"));
    let id = {
        let mut bookmarks = state.bookmarks();
        bookmarks
            .add_link(BookmarkId::BAR, "Docs", "https://docs.rs/", 0)
            .unwrap()
    };
    let mut tx = Tx::default();
    state.open_bookmark(id, false, &mut tx);
    assert_eq!(state.browser.tabs().len(), 1);
    assert_eq!(state.browser.active_tab().unwrap().url, "https://docs.rs/");

    state.open_bookmark(id, true, &mut tx);
    assert_eq!(state.browser.tabs().len(), 2);

    state.add_bookmark_to_favourites(id);
    let favourites: Vec<_> = state
        .browser
        .section_tabs(TabSection::Favourite)
        .map(|tab| tab.url.clone())
        .collect();
    assert_eq!(favourites, ["https://docs.rs/"]);
}

#[test]
fn a_new_folder_opens_its_editor_to_be_named() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.add_bookmark_folder(BookmarkId::OTHER);
    let editor = state.bookmarks.editor.as_ref().unwrap();
    assert_eq!(editor.origin, BookmarkEditorOrigin::Page);
    assert_eq!(editor.folder, BookmarkId::OTHER);
    assert!(state.bookmarks().get(editor.id).unwrap().is_folder());
}

#[test]
fn a_change_in_one_window_is_seen_by_the_others() {
    let profile = ProfileShared::detached();
    let mut state = AppState::new_in(&profile, Some("https://example.com/"));
    let mut other = AppState::new_in(&profile, Some("https://example.org/"));
    other.poll_bookmarks();
    state.bookmark_active_tab();
    assert!(other.poll_bookmarks());
}

#[test]
fn a_change_in_one_profile_is_not_seen_by_another() {
    let mut state = AppState::new_in(&ProfileShared::detached(), Some("https://example.com/"));
    let mut other = AppState::new_in(&ProfileShared::detached(), Some("https://example.org/"));
    other.poll_bookmarks();
    let before = other
        .bookmarks()
        .get(BookmarkId::BAR)
        .unwrap()
        .children()
        .len();
    state.bookmark_active_tab();
    assert!(!other.poll_bookmarks());
    assert_eq!(
        other
            .bookmarks()
            .get(BookmarkId::BAR)
            .unwrap()
            .children()
            .len(),
        before
    );
}

#[test]
fn every_web_page_is_saved_to_a_new_folder_named_on_the_bookmarks_page() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.browser.open_tab("https://example.org/").unwrap();
    state.browser.open_tab("elaris://history").unwrap();
    state.bookmark_all_tabs(&mut Tx::default());
    let editor = state.bookmarks.editor.as_ref().expect("naming the folder");
    assert_eq!(editor.origin, BookmarkEditorOrigin::Page);
    let bookmarks = state.bookmarks();
    let folder = bookmarks.get(editor.id).unwrap();
    assert_eq!(folder.title, "Saved Tabs");
    let urls: Vec<_> = folder
        .children()
        .iter()
        .filter_map(|link| link.url())
        .collect();
    assert_eq!(urls, ["https://example.com/", "https://example.org/"]);
    assert_eq!(bookmarks.parent(folder.id).unwrap().0, BookmarkId::OTHER);
    drop(bookmarks);
    assert_eq!(
        state.browser.active_tab().unwrap().internal,
        Some(InternalRoute::Page(InternalPage::Bookmarks))
    );
}

#[test]
fn fetched_pages_and_open_tabs_fill_in_what_bookmarks_lack() {
    let mut state = AppState::new(Some("https://example.com/"));
    let (engine, fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    state.bookmarks.sidebar_menu = true;
    let id = {
        let mut bookmarks = state.bookmarks();
        bookmarks
            .add_link(BookmarkId::BAR, "", "https://docs.rs/", 0)
            .unwrap()
    };
    // On show in the bar and lacking a title, its page is fetched, once.
    let mut tx = Tx::default();
    state.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    let loads = |fake: &crate::engine::FakeEngine| {
        fake.commands
            .try_iter()
            .filter(|command| {
                matches!(command, crate::engine::Command::View(_, crate::engine::ViewCommand::Load(url)) if url == "https://docs.rs/")
            })
            .count()
    };
    assert_eq!(loads(&fake), 1);
    state.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(loads(&fake), 0);

    let polled = crate::browser::Polled {
        fetched: vec![crate::browser::Fetched {
            url: "https://docs.rs/".into(),
            title: Some("Docs.rs".into()),
            favicon: None,
        }],
        ..Default::default()
    };
    assert!(state.poll_bookmark_details(&polled, &mut tx));
    assert_eq!(state.bookmarks().get(id).unwrap().title, "Docs.rs");

    // An open tab at the page gives it its icon.
    let tab = state.browser.active_tab().unwrap().id();
    state.browser.navigate(tab, "https://docs.rs/").unwrap();
    state.browser.restore_favicon(tab, 1, 1, vec![9, 9, 9, 9]);
    let changed = crate::browser::Polled {
        changed: true,
        ..Default::default()
    };
    state.poll_bookmark_details(&changed, &mut tx);
    assert!(state.bookmarks().get(id).unwrap().favicon.is_some());
}

#[test]
fn a_bookmark_readdressed_to_a_page_fetched_before_fetches_it_again() {
    let mut state = AppState::new(Some("https://example.com/"));
    let (engine, fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    state.bookmarks.sidebar_menu = true;
    let id = state
        .bookmarks()
        .add_link(BookmarkId::BAR, "", "https://docs.rs/", 0)
        .unwrap();
    let mut tx = Tx::default();
    for url in ["https://docs.rs/", "https://crates.io/", "https://docs.rs/"] {
        if state.bookmarks().get(id).unwrap().url() != Some(url) {
            state.edit_bookmark(id, BookmarkEditorOrigin::Page);
            let editor = state.bookmarks.editor.as_mut().unwrap();
            editor.url.replace_text(url.to_owned());
            state.save_bookmark_editor();
        }
        state.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
        let fetches: Vec<_> =
            fake.commands
                .try_iter()
                .filter_map(|command| match command {
                    crate::engine::Command::View(
                        fetch,
                        crate::engine::ViewCommand::Load(loaded),
                    ) if loaded == url => Some(fetch),
                    _ => None,
                })
                .collect();
        assert_eq!(fetches.len(), 1, "{url} is fetched");
        for update in [
            crate::engine::TabUpdate::Title("Page".into()),
            crate::engine::TabUpdate::Favicon(Some(elaris::engine_api::Favicon {
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 4],
            })),
        ] {
            fake.updates
                .send(crate::engine::Update::Tab(fetches[0], update))
                .unwrap();
        }
        let polled = state.browser.poll();
        state.poll_bookmark_details(&polled, &mut tx);
        assert!(!state.bookmarks().get(id).unwrap().missing_details());
    }
}

#[test]
fn a_bookmark_readdressed_in_another_window_fetches_its_page_again() {
    let mut shown = AppState::new(Some("https://example.com/"));
    let (engine, fake) = crate::engine::Engine::fake();
    shown.browser.connect(engine);
    shown.bookmarks.sidebar_menu = true;
    let mut editing = AppState::new(Some("https://example.com/"));
    editing.bookmarks =
        crate::app::bookmarks::BookmarksState::with_list(shown.bookmarks.shared_list());
    let id = shown
        .bookmarks()
        .add_link(BookmarkId::BAR, "", "https://docs.rs/", 0)
        .unwrap();
    let mut tx = Tx::default();
    let loads = |fake: &crate::engine::FakeEngine| -> Vec<TabId> {
        fake.commands
            .try_iter()
            .filter_map(|command| match command {
                crate::engine::Command::View(fetch, crate::engine::ViewCommand::Load(url))
                    if url == "https://docs.rs/" =>
                {
                    Some(fetch)
                }
                _ => None,
            })
            .collect()
    };
    shown.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    let fetch = loads(&fake);
    assert_eq!(fetch.len(), 1);
    for update in [
        crate::engine::TabUpdate::Title("Docs".into()),
        crate::engine::TabUpdate::Favicon(Some(elaris::engine_api::Favicon {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 4],
        })),
    ] {
        fake.updates
            .send(crate::engine::Update::Tab(fetch[0], update))
            .unwrap();
    }
    let polled = shown.browser.poll();
    shown.poll_bookmark_details(&polled, &mut tx);
    assert!(!shown.bookmarks().get(id).unwrap().missing_details());

    // The other window moves it away and back, which clears what the first fetch found.
    for url in ["https://crates.io/", "https://docs.rs/"] {
        editing.edit_bookmark(id, BookmarkEditorOrigin::Page);
        let editor = editing.bookmarks.editor.as_mut().unwrap();
        editor.url.replace_text(url.to_owned());
        editing.save_bookmark_editor();
    }
    shown.poll_bookmarks();
    shown.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(loads(&fake).len(), 1);
}

fn docs_loads(fake: &crate::engine::FakeEngine) -> usize {
    fake.commands
        .try_iter()
        .filter(|command| {
            matches!(
                command,
                crate::engine::Command::View(_, crate::engine::ViewCommand::Load(url))
                    if url == "https://docs.rs/"
            )
        })
        .count()
}

fn window_sharing(list: Option<&AppState>) -> (AppState, crate::engine::FakeEngine) {
    let mut state = AppState::new(Some("https://example.com/"));
    if let Some(other) = list {
        state.bookmarks =
            crate::app::bookmarks::BookmarksState::with_list(other.bookmarks.shared_list());
    }
    let (engine, fake) = crate::engine::Engine::fake();
    state.browser.connect(engine);
    state.bookmarks.sidebar_menu = true;
    (state, fake)
}

#[test]
fn a_window_closed_mid_fetch_wakes_another_window_to_fetch_the_page() {
    let (mut closing, closing_fake) = window_sharing(None);
    let (mut other, other_fake) = window_sharing(Some(&closing));
    let woken = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = Arc::clone(&woken);
    crate::engine::register_window_waker(
        other.window_id,
        Arc::new(move || flag.store(true, std::sync::atomic::Ordering::SeqCst)),
    );
    closing
        .bookmarks()
        .add_link(BookmarkId::BAR, "", "https://docs.rs/", 0)
        .unwrap();
    let mut tx = Tx::default();
    closing.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(docs_loads(&closing_fake), 1);
    other.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(docs_loads(&other_fake), 0);
    woken.store(false, std::sync::atomic::Ordering::SeqCst);

    closing.release_bookmark_fetches();
    closing.browser.close_window_views();
    crate::engine::unregister_window_waker(other.window_id);
    assert!(woken.load(std::sync::atomic::Ordering::SeqCst));
    other.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(docs_loads(&other_fake), 1);
}

#[test]
fn a_window_closed_mid_fetch_keeps_a_newer_claim_from_another_window() {
    let (mut closing, closing_fake) = window_sharing(None);
    let (mut newer, newer_fake) = window_sharing(Some(&closing));
    let (mut third, third_fake) = window_sharing(Some(&closing));
    let id = closing
        .bookmarks()
        .add_link(BookmarkId::BAR, "", "https://docs.rs/", 0)
        .unwrap();
    let mut tx = Tx::default();
    closing.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(docs_loads(&closing_fake), 1);
    // Moving the bookmark away and back clears the claim, so the newer window fetches too.
    for url in ["https://crates.io/", "https://docs.rs/"] {
        newer.edit_bookmark(id, BookmarkEditorOrigin::Page);
        let editor = newer.bookmarks.editor.as_mut().unwrap();
        editor.url.replace_text(url.to_owned());
        newer.save_bookmark_editor();
    }
    newer.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(docs_loads(&newer_fake), 1);

    closing.release_bookmark_fetches();
    closing.browser.close_window_views();
    third.poll_bookmark_details(&crate::browser::Polled::default(), &mut tx);
    assert_eq!(docs_loads(&third_fake), 0);
}

#[test]
fn private_windows_do_not_enrich_shared_bookmarks() {
    let mut state = AppState::new(Some("https://example.com/"));
    state.browser.private = true;
    let id = state
        .bookmarks()
        .add_link(BookmarkId::BAR, "", "https://example.com/", 0)
        .unwrap();
    let tab = state.browser.active_tab().unwrap().id();
    state.browser.restore_favicon(tab, 1, 1, vec![9; 4]);
    let polled = crate::browser::Polled {
        changed: true,
        ..Default::default()
    };

    assert!(!state.poll_bookmark_details(&polled, &mut Tx::default()));
    assert!(state.bookmarks().get(id).unwrap().favicon.is_none());
}

#[test]
fn the_tab_menu_removes_a_bookmark_it_made() {
    let mut state = AppState::new(Some("https://example.com/"));
    let tab = state.browser.active_tab().unwrap().id();
    state.bookmark_tab(tab, false);
    let id = bookmark_on(&state).unwrap();
    state.remove_bookmark(id);
    assert!(bookmark_on(&state).is_none());
}

#[test]
fn reload_bookmarks_replaces_the_shared_list_and_invalidates_open_editors() {
    use crate::storage::{Paths, Storage};
    use elaris_core::paths::Platform;
    use std::sync::Arc;

    let data = tempfile::tempdir().unwrap();
    let paths = Paths::resolve_with(
        Platform::MacOs,
        Some(data.path()),
        None,
        None,
        None,
        None,
        false,
    )
    .unwrap();
    let mut state = AppState::new(Some("https://example.com/"));
    let mut other = AppState::new(Some("elaris://bookmarks"));
    state.storage = Some(Arc::new(Storage::open(paths.clone()).unwrap()));
    other.bookmarks =
        crate::app::bookmarks::BookmarksState::with_list(state.bookmarks.shared_list());
    state.bookmark_active_tab();
    let id = bookmark_on(&state).unwrap();
    other.edit_bookmark(id, BookmarkEditorOrigin::Page);

    std::fs::write(&paths.bookmarks_file, "[[bar]]\ntitle = [").unwrap();
    state.reload_bookmark_file(&mut Tx::default());
    assert!(state.bookmarks.error.is_some());
    assert_eq!(bookmark_on(&state), Some(id));

    let tab = state.browser.open_tab("https://unsaved.example/").unwrap();
    state.bookmark_tab(tab, false);
    assert_eq!(state.bookmarks().bar().len(), 1);

    std::fs::write(
        &paths.bookmarks_file,
        "[[bar]]\ntitle = 'From my editor'\nurl = 'https://example.org/'\n",
    )
    .unwrap();
    state.reload_bookmark_file(&mut Tx::default());

    assert!(other.poll_bookmarks());
    assert!(other.bookmarks.editor.is_none());
    assert!(other.bookmarks().get(id).is_none());
    assert_eq!(other.bookmarks().bar()[0].label(), "From my editor");
}

#[test]
fn open_tab_details_fill_all_duplicate_bookmarks_without_overwriting_names() {
    let mut state = AppState::new(Some("https://example.com/"));
    let tab = state.browser.active_tab().unwrap().id();
    state.browser.restore_favicon(tab, 1, 1, vec![9; 4]);
    state.browser.tab_mut(tab).unwrap().title = "From tab".into();
    let (first, second, unrelated) = {
        let mut bookmarks = state.bookmarks();
        (
            bookmarks
                .add_link(BookmarkId::BAR, "", "https://example.com/", 0)
                .unwrap(),
            bookmarks
                .add_link(BookmarkId::OTHER, "Custom", "https://example.com/", 0)
                .unwrap(),
            bookmarks
                .add_link(BookmarkId::OTHER, "", "https://unrelated.example/", 0)
                .unwrap(),
        )
    };
    assert!(state.poll_bookmark_details(
        &crate::browser::Polled {
            changed: true,
            ..Default::default()
        },
        &mut Tx::default()
    ));
    let bookmarks = state.bookmarks();
    assert_eq!(bookmarks.get(first).unwrap().title, "From tab");
    assert_eq!(bookmarks.get(second).unwrap().title, "Custom");
    assert!(bookmarks.get(first).unwrap().favicon.is_some());
    assert!(bookmarks.get(second).unwrap().favicon.is_some());
    assert!(bookmarks.get(unrelated).unwrap().favicon.is_none());
}
