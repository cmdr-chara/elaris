// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::Tx;

use super::new_tab;
use crate::browser::Browser;
use crate::omnibox::{self, Action, Completion, Scope, Suggestion};
use crate::tab::{Tab, TabId, TabSection};
use crate::ui::viewport::focus_key;
use elaris_core::address::{self, Destination, SearchEngine, SearchEngineRef};
use elaris_core::permissions::PermissionStore;
use elaris_core::settings::NewTabPosition;
use elaris_memory_saver::site_of;
use elaris_session::internal::InternalRoute;
use std::rc::Rc;

/// How many matching history entries the omnibox reads from a search.
const HISTORY_SEARCH_LIMIT: usize = 100;

/// Everything the omnibox suggestions were computed from. Building it is cheap: mostly
/// revision counters and booleans, with only the query, the inline completion and the search
/// engine label as small strings. The cache in [`AppState::suggestions`] compares these, so
/// a frame that changed none of them reuses its result.
#[derive(PartialEq, Eq)]
pub(crate) struct SuggestionCacheKey {
    query: String,
    scope: Scope,
    completion: Option<Completion>,
    history_revision: u64,
    bookmarks_revision: u64,
    tabs_revision: u64,
    sidebar_collapsed: bool,
    search_engine: String,
}

impl SuggestionCacheKey {
    fn of(state: &super::AppState) -> Self {
        Self {
            query: state.omnibox.query().to_owned(),
            scope: state.omnibox.scope,
            completion: state.omnibox.site().cloned(),
            history_revision: state
                .storage
                .as_ref()
                .map_or(0, |storage| storage.history().revision()),
            bookmarks_revision: state.bookmarks_revision(),
            tabs_revision: state.browser.tabs_revision(),
            sidebar_collapsed: state.sidebar.collapsed,
            search_engine: state.omnibox_engine_name().to_owned(),
        }
    }
}

impl super::AppState {
    /// The provider a plain search uses here: the one the space on screen chose, or else the
    /// browser's. A space whose provider was removed since follows the browser's too.
    pub(crate) fn default_search_engine(&self) -> SearchEngine {
        self.browser
            .spaces()
            .get(self.browser.active_space())
            .and_then(|space| space.search_engine.as_deref())
            .and_then(|key| {
                SearchEngine::from_config_key(key, &self.settings.custom_search_engines)
            })
            .unwrap_or(self.settings.search_engine)
    }

    /// The engine the omnibox searches with: the one whose keyword was typed, or else the space's
    /// default. `None` when the typed one has been removed since.
    fn omnibox_engine(&self) -> Option<SearchEngine> {
        match self.omnibox.engine() {
            Some(engine) => engine.resolve(&self.settings.custom_search_engines),
            None => Some(self.default_search_engine()),
        }
    }

    /// The name of the engine the omnibox searches with, or the typed keyword once it is removed.
    pub(crate) fn omnibox_engine_name(&self) -> &str {
        match self.omnibox_engine() {
            Some(engine) => self.settings.search_engine_label(engine),
            None => self.omnibox.keyword(),
        }
    }

    /// Goes back to searching everything.
    pub(crate) fn leave_omnibox_scope(&mut self, tx: &mut Tx) {
        self.omnibox.set_scope(Scope::All);
        self.request_history_search();
        tx.animated();
    }

    /// Loads what the omnibox holds in the active tab.
    pub(crate) fn submit_omnibox(&mut self) {
        let address = self.omnibox.input.text.clone();
        let result = match address::destination_for_input(&address) {
            Ok(Destination::Url(url)) => self.navigate_destination(&url),
            Ok(Destination::Search(query)) => self.navigate_destination(
                &self
                    .settings
                    .search_url_with(self.default_search_engine(), &query),
            ),
            Err(error) => Err(crate::browser::Error::Address(error)),
        };
        self.address_error = result.err().map(|error| error.to_string());
    }

    pub(crate) fn open_omnibox(&mut self, mode: omnibox::Mode) {
        // A mini window has no address bar to type into.
        if self.mini {
            return;
        }
        self.dismiss_find();
        self.dismiss_page_menu();
        self.downloads_open = false;
        self.omnibox.mode = mode;
        let use_active_url = mode == omnibox::Mode::Current;
        let query = if use_active_url {
            self.browser
                .active_tab()
                .and_then(Tab::display_address)
                .map(str::to_owned)
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.omnibox
            .open(&query, use_active_url && !query.is_empty());
        self.request_history_search();
        self.address_error = None;
    }

    /// Keeps the omnibox with the tab it belongs to. Leaving a tab, the omnibox is remembered on
    /// it; arriving at one, the omnibox shows if that tab had it (every New Tab does) and hides
    /// otherwise. Runs each frame and on the paths that open a tab, so the omnibox is there in the
    /// same frame the tab is.
    pub(crate) fn sync_omnibox_tab(&mut self) {
        self.remember_omnibox_on_tab();
        let active = self.browser.active_tab();
        if self.omnibox_tab == active.map(Tab::id) {
            return;
        }
        let showing = active.map(|tab| tab.omnibox_open);
        self.omnibox_tab = active.map(Tab::id);
        match showing {
            Some(true) => self.open_omnibox(omnibox::Mode::New),
            // With no tab left the omnibox stays, as the way to open one.
            Some(false) => self.omnibox.close(),
            None => {}
        }
    }

    fn remember_omnibox_on_tab(&mut self) {
        let open = self.omnibox.open;
        if let Some(tab) = self.omnibox_tab.and_then(|id| self.browser.tab_mut(id)) {
            tab.omnibox_open = open && tab.display_address().is_none();
        }
    }

    /// Opens the omnibox searching only bookmarks, to open one in the active tab.
    pub(crate) fn open_bookmark_search(&mut self) {
        self.open_omnibox(omnibox::Mode::Current);
        if self.omnibox.open {
            self.omnibox.set_scope(omnibox::Scope::Bookmarks);
        }
    }

    /// Completes what was just typed to a site, when the edit allows it (`omnibox::State::note_edit`).
    pub(crate) fn omnibox_edited(&mut self) {
        // Typing `>` first, as in an editor's palette, turns the omnibox into the palette.
        if self.omnibox.scope == Scope::All && self.omnibox.input.text == ">" {
            self.omnibox.set_scope(Scope::Commands);
            self.omnibox.input.replace_text(String::new());
            self.omnibox.note_edit();
            return;
        }
        // A search engine's keyword and a space search that engine.
        if let Some((split, engine)) = self.omnibox.keyword_split().and_then(|split| {
            let engine = self
                .settings
                .engine_for_keyword(&self.omnibox.input.text[..split.0])?;
            Some((split, engine))
        }) {
            let engine = SearchEngineRef::new(engine, &self.settings.custom_search_engines);
            self.omnibox.enter_engine(split, engine);
            return;
        }
        if self.omnibox.note_edit() {
            self.complete_omnibox();
        }
    }

    /// Completes what was typed once a history search that was still running arrives.
    pub(crate) fn complete_pending_omnibox(&mut self) {
        if self.omnibox.completion_pending() {
            self.complete_omnibox();
        }
    }

    /// Completes from history already in memory, the most visited sites with the search for what
    /// was typed (or while that runs, an earlier search it extends), with bookmarks and open tabs.
    fn complete_omnibox(&mut self) {
        let typed = self.omnibox.query();
        if !omnibox::completes(typed) {
            return;
        }
        let (completion, pending) = match self.storage.as_ref().filter(|_| !self.browser.private) {
            Some(storage) => {
                let history = storage.history();
                let pending = !history.has_search(typed);
                let searched = history.search(typed, HISTORY_SEARCH_LIMIT);
                let frequent = history.frequent(HISTORY_SEARCH_LIMIT);
                let completion = omnibox::site_completion(
                    typed,
                    self.browser.tabs(),
                    &self.bookmark_hints(),
                    searched.iter().chain(&frequent),
                );
                (completion, pending)
            }
            None => (
                omnibox::site_completion(typed, self.browser.tabs(), &self.bookmark_hints(), []),
                false,
            ),
        };
        self.omnibox.complete(completion, pending);
    }

    /// The suggestions for what the omnibox holds, computed once per change and reused across
    /// the frames in between. The view calls this on every frame while the omnibox is open, so
    /// the computation must not run then: the cache key captures every input the result reads.
    pub(crate) fn suggestions(&self) -> Rc<[Suggestion]> {
        let key = SuggestionCacheKey::of(self);
        if let Some((cached, suggestions)) = self.suggestion_cache.borrow().as_ref()
            && *cached == key
        {
            return suggestions.clone();
        }
        let suggestions: Rc<[Suggestion]> = self.compute_suggestions(&key).into();
        *self.suggestion_cache.borrow_mut() = Some((key, suggestions.clone()));
        suggestions
    }

    /// Computes the suggestions from the cache key's inputs, reading nothing else.
    fn compute_suggestions(&self, key: &SuggestionCacheKey) -> Vec<Suggestion> {
        let query = key.query.trim();
        if key.scope == Scope::Commands {
            return omnibox::command_suggestions(query);
        }
        if key.scope == Scope::Engine {
            return omnibox::engine_suggestions(query, &key.search_engine);
        }
        let history = self
            .storage
            .as_ref()
            .filter(|_| !self.browser.private)
            .map_or_else(Vec::new, |storage| {
                let history = storage.history();
                if query.is_empty() {
                    Vec::new()
                } else {
                    history.search(query, HISTORY_SEARCH_LIMIT)
                }
            });
        let bookmarks = self.bookmark_hints();
        match key.scope {
            Scope::Bookmarks => {
                return omnibox::bookmark_suggestions(
                    query,
                    self.browser.tabs(),
                    &bookmarks,
                    &history,
                );
            }
            Scope::Commands => return omnibox::command_suggestions(query),
            Scope::All | Scope::Engine => {}
        }
        omnibox::suggestions(
            query,
            self.browser.tabs(),
            &bookmarks,
            &history,
            key.completion.as_ref(),
            key.sidebar_collapsed,
            &key.search_engine,
        )
    }

    fn bookmark_hints(&self) -> Rc<[omnibox::BookmarkHint]> {
        let revision = self.bookmarks_revision();
        if let Some((cached, hints)) = self.bookmark_hint_cache.borrow().as_ref()
            && *cached == revision
        {
            return hints.clone();
        }
        fn walk(
            node: &elaris_core::bookmarks::Bookmark,
            path: &mut String,
            hints: &mut Vec<omnibox::BookmarkHint>,
        ) {
            if let Some(url) = node.url() {
                hints.push(omnibox::BookmarkHint {
                    title: node.title.clone(),
                    url: url.to_owned(),
                    folders: path.clone(),
                });
                return;
            }
            let length = path.len();
            if length > 0 {
                path.push(' ');
            }
            path.push_str(node.label());
            for child in node.children() {
                walk(child, path, hints);
            }
            path.truncate(length);
        }
        let mut hints = Vec::new();
        let mut path = String::new();
        for root in self.bookmarks().roots() {
            walk(root, &mut path, &mut hints);
        }
        let hints: Rc<[omnibox::BookmarkHint]> = hints.into();
        *self.bookmark_hint_cache.borrow_mut() = Some((revision, hints.clone()));
        hints
    }

    pub(crate) fn request_history_search(&self) {
        if !self.browser.private
            && self.omnibox.scope != Scope::Engine
            && let Some(storage) = &self.storage
            && let Err(error) = storage.history().request_search(self.omnibox.query())
        {
            elaris_core::log::warn!("storage", "cannot request a history search: {error}");
        }
    }

    pub(crate) fn choose_suggestion(&mut self, suggestion: Suggestion, tx: &mut Tx) {
        let result = match suggestion.action {
            Action::Navigate(url) => self.navigate_destination(&url),
            Action::Search(query) => {
                // The engine is gone: give the text back rather than send it to another one.
                let Some(engine) = self.omnibox_engine() else {
                    self.leave_omnibox_scope(tx);
                    tx.focus("omnibox-input", false);
                    return;
                };
                let url = self.settings.search_url_with(engine, &query);
                self.navigate_destination(&url)
            }
            Action::VisitRecent(url) => self.navigate_destination(&url),
            Action::SwitchTab(tab) => {
                self.activate(tab);
                Ok(())
            }
            Action::NewTab => {
                new_tab(self, tx);
                return;
            }
            Action::ReloadPage => {
                self.with_active_tab(Browser::reload);
                Ok(())
            }
            Action::CloseTab => {
                self.close_active();
                if self.browser.tabs().is_empty() {
                    tx.focus("omnibox-input", false);
                    return;
                }
                Ok(())
            }
            Action::ToggleSidebar => {
                crate::ui::toggle_sidebar(self, tx);
                Ok(())
            }
            Action::OpenSettings => return super::open_settings(self, tx),
            Action::OpenHistory => return super::open_history(self, tx),
            Action::OpenBookmarks => return super::open_bookmarks(self, tx),
            Action::RunCommand(shortcut) => {
                // Close first and hand focus to the page, so a command that opens something
                // (the omnibox, find) takes focus after this and not before.
                self.omnibox.close();
                tx.focus(focus_key(&self.browser), false);
                crate::shortcuts::dispatch(self, shortcut, tx);
                return;
            }
        };
        self.address_error = result.err().map(|error| error.to_string());
        if self.address_error.is_none() {
            self.omnibox.close();
            tx.focus(focus_key(&self.browser), false);
        }
    }

    fn navigate_destination(&mut self, url: &str) -> Result<(), crate::browser::Error> {
        self.site_permissions_open = false;
        let route = InternalRoute::parse(url);
        // A pinned tab or favourite keeps its site: another site opens beside it.
        let current = self
            .browser
            .active_tab()
            .filter(|tab| !self.opens_beside_pinned(tab, url))
            .map(Tab::id);
        let new_tab_target = current.filter(|id| {
            self.browser
                .tab(*id)
                .is_some_and(|tab| tab.internal.as_ref().is_some_and(InternalRoute::is_new_tab))
        });
        match (self.omnibox.mode, current, new_tab_target, route) {
            (omnibox::Mode::New, _, Some(tab), Some(route)) => {
                self.browser.navigate_internal(tab, route)?;
            }
            (omnibox::Mode::New, _, Some(tab), None) => self.browser.navigate(tab, url)?,
            (omnibox::Mode::Current, Some(tab), _, Some(route)) => {
                self.browser.navigate_internal(tab, route)?;
            }
            (omnibox::Mode::Current, Some(tab), _, None) => self.browser.navigate(tab, url)?,
            (_, _, _, _) => {
                self.open_tab_in_front(url)?;
            }
        }
        self.address_error = None;
        Ok(())
    }

    fn opens_beside_pinned(&self, tab: &Tab, url: &str) -> bool {
        // `site_of` knows only named hosts, so an IP address compares as its host.
        let site = |url: &str| site_of(url).or_else(|| PermissionStore::host(url));
        self.settings.pinned_other_sites_in_new_tab
            && tab.section() != TabSection::Regular
            && tab.url != url
            && site(&tab.url).is_none_or(|tab_site| site(url) != Some(tab_site))
    }

    /// Opens `url` in a new tab where the New Tab setting places it, and shows it.
    pub(crate) fn open_tab_in_front(&mut self, url: &str) -> Result<TabId, crate::browser::Error> {
        let tab = self.browser.open_tab(url)?;
        if self.settings.new_tab_position == NewTabPosition::Top {
            self.browser.move_tab_to(tab, TabSection::Regular, 0)?;
        }
        self.browser.activate_tab(tab);
        Ok(tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elaris_core::bookmarks::BookmarkId;

    #[test]
    fn bookmark_hints_keep_depth_first_order_and_folder_paths() {
        let mut state = super::super::AppState::new(None);
        state
            .change_bookmarks(|bookmarks| {
                let folder = bookmarks.add_folder(BookmarkId::BAR, "News", 0)?;
                let nested = bookmarks.add_folder(folder, "Daily", 0)?;
                bookmarks.add_link(nested, "First", "https://first.example/", 0)?;
                bookmarks.add_link(folder, "Second", "https://second.example/", 0)?;
                bookmarks.add_link(BookmarkId::OTHER, "Third", "https://third.example/", 0)?;
                Ok(())
            })
            .unwrap();
        let expected: Vec<_> = {
            let bookmarks = state.bookmarks();
            bookmarks
                .links()
                .map(|link| omnibox::BookmarkHint {
                    title: link.title.clone(),
                    url: link.url().unwrap().to_owned(),
                    folders: bookmarks
                        .path(link.id)
                        .iter()
                        .map(|folder| folder.label())
                        .collect::<Vec<_>>()
                        .join(" "),
                })
                .collect()
        };
        assert_eq!(&*state.bookmark_hints(), expected);
        state.omnibox.scope = Scope::Commands;
        state.bookmark_hint_cache.borrow_mut().take();
        state.compute_suggestions(&SuggestionCacheKey::of(&state));
        assert!(state.bookmark_hint_cache.borrow().is_none());
        state
            .change_bookmarks(|bookmarks| {
                bookmarks.add_link(BookmarkId::BAR, "Fourth", "https://fourth.example/", 0)
            })
            .unwrap();
        assert_eq!(state.bookmark_hints().len(), 4);
    }
}
