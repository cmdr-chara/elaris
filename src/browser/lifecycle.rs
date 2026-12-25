// SPDX-License-Identifier: GPL-3.0-only

//! Opening, closing, and moving tabs, including between windows.

use super::Browser;
use super::Error;

use crate::engine::{Command, ViewCommand};
use crate::tab::{Tab, TabId, TabSection};
use elaris_core::address::url_for_address;
use elaris_session::internal::{InternalPage, InternalRoute};
use elaris_session::spaces::SpaceId;
use elaris_session::{PinnedPage, Restore, Session, SessionTab};

impl Browser {
    pub(crate) fn awaiting_extension_bindings(&self) -> bool {
        !self.private
            && self.engine_error.is_none()
            && self
                .engine
                .as_ref()
                .is_none_or(|engine| !engine.extension_bindings_ready())
    }

    pub(crate) fn extension_new_tab(&self) -> Option<String> {
        self.engine
            .as_ref()
            .filter(|_| !self.private && self.engine_error.is_none())?
            .extension_new_tab()
    }

    pub(crate) fn finish_initial_new_tab(&mut self, id: TabId) -> bool {
        let Some(url) = self.extension_new_tab() else {
            return false;
        };
        let Some(tab) = self.active_tab().filter(|tab| {
            tab.id() == id
                && tab.internal.as_ref().is_some_and(InternalRoute::is_new_tab)
                && tab.section() == TabSection::Regular
                && !tab.can_go_back
                && !tab.can_go_forward
        }) else {
            return false;
        };
        self.decline_pending_install(tab);
        let mut page = Tab::new(id, url);
        page.set_space(tab.space());
        page.set_folder(tab.folder());
        *self.tab_mut(id).unwrap() = page;
        self.bump_tabs_revision();
        self.mark_session_changed();
        self.sync_engine();
        true
    }

    /// Opens a tab at the end of the list loading `address`, and makes it active if no tab is.
    pub(crate) fn open_tab(&mut self, address: &str) -> Result<TabId, Error> {
        if address == InternalPage::NewTab.address()
            && let Some(url) = self.extension_new_tab()
        {
            return Ok(self.insert_tab(url));
        }
        if let Some(route) = InternalRoute::parse(address)
            && let Some(id) = self.settings_for_route(&route)
        {
            self.navigate_internal(id, route)?;
            return Ok(id);
        }
        self.restore_tab_in_section(address, "", false, TabSection::Regular)
    }

    pub(crate) fn insert_tab(&mut self, url: String) -> TabId {
        let tab = self.web_tab(url, String::new(), false, None);
        self.insert_page(tab, TabSection::Regular)
    }

    /// Restores a tab without starting a background page until it becomes active.
    #[cfg(test)]
    pub(crate) fn restore_tab(
        &mut self,
        address: &str,
        title: &str,
        deferred_load: bool,
    ) -> Result<TabId, Error> {
        self.restore_tab_in_section(address, title, deferred_load, TabSection::Regular)
    }

    pub(crate) fn restore_tab_in_section(
        &mut self,
        address: &str,
        title: &str,
        deferred_load: bool,
        section: TabSection,
    ) -> Result<TabId, Error> {
        let tab = self.prepare_page(address, title, deferred_load)?;
        Ok(self.insert_page(tab, section))
    }

    /// Append in session order so duplicate Settings pages see earlier tabs. Rebuild
    /// sidebar order and membership once, after every successful page has a space.
    pub(crate) fn restore_session_tabs(
        &mut self,
        session: &Session,
        mode: Restore,
        restore_home: bool,
    ) -> Vec<Option<TabId>> {
        let start = self.tabs.len();
        if matches!(mode, Restore::All) {
            self.tabs.reserve(session.tabs.len());
        }
        let restored = session.restore_tabs(mode, |saved, deferred, section| {
            let tab = self.saved_page(saved, deferred, section, restore_home)?;
            let id = tab.id();
            self.tabs.push(tab);
            Some(id)
        });
        if let Some(first) = self.tabs.get(start).map(Tab::id) {
            self.order_restored_tabs(session, &restored, start);
            self.bump_tab_membership_revision();
            self.mark_session_changed();
            if self.selection.active().is_none() {
                self.set_active(first);
            }
        }
        restored
    }

    /// Restores a saved tab into `section`. Favourites and pinned tabs keep their pinned page,
    /// and open on it instead when the settings ask.
    fn saved_page(
        &self,
        tab: &SessionTab,
        deferred: bool,
        section: TabSection,
        restore_home: bool,
    ) -> Option<Tab> {
        let pinned = (section != TabSection::Regular).then(|| {
            tab.pinned_page.clone().unwrap_or_else(|| PinnedPage {
                url: tab.url.clone(),
                title: tab.title.clone(),
                favicon: tab.favicon.clone(),
                landing: None,
            })
        });
        let (url, title, favicon) = match &pinned {
            Some(page) if restore_home => (&page.url, &page.title, &page.favicon),
            _ => (&tab.url, &tab.title, &tab.favicon),
        };
        let mut page = self.prepare_page(url, title, deferred).ok()?;
        page.set_favicon(favicon.clone());
        page.set_pinned_page(pinned);
        page.set_section(section);
        page.set_space(self.active_space);
        page.set_custom_title(tab.custom_title.as_deref());
        Some(page)
    }

    fn prepare_page(&self, address: &str, title: &str, deferred_load: bool) -> Result<Tab, Error> {
        if let Some(route) = InternalRoute::parse(address) {
            if self.settings_for_route(&route).is_some() {
                return Err(Error::Address("Settings is already open"));
            }
            return Ok(Tab::new_internal(TabId::next(), route));
        }
        let url = url_for_address(address).map_err(Error::Address)?;
        Ok(self.web_tab(url, title.to_owned(), deferred_load, None))
    }

    pub(crate) fn insert_popup(&mut self, source: TabId, request: u64, activate: bool) {
        let page = self.web_tab(
            "about:blank".into(),
            String::new(),
            false,
            Some((source, request)),
        );
        let tab = self.insert_page(page, TabSection::Regular);
        self.join_source_folder(tab, source);
        // A popup belongs where its opener does, which may not be the space on screen.
        if let Some(space) = self
            .tab(source)
            .filter(|opener| opener.section() != TabSection::Favourite)
            .map(Tab::space)
        {
            self.move_tab_to_space(tab, space);
        }
        if activate {
            self.activate_tab(tab);
        }
    }

    fn web_tab(
        &self,
        url: String,
        title: String,
        deferred_load: bool,
        popup: Option<(TabId, u64)>,
    ) -> Tab {
        let id = TabId::next();
        let mut tab = Tab::new(id, url);
        if let Some((source, _)) = popup {
            tab.engine.pending_load = None;
            id.set_opener(source);
        }
        tab.title = title;
        tab.engine.deferred_load = deferred_load;
        tab.error.clone_from(&self.engine_error);
        if !deferred_load && let Some(engine) = &self.engine {
            self.view_setup().open(&engine.batch(), &mut tab, popup);
        }
        tab
    }

    fn insert_page(&mut self, tab: Tab, section: TabSection) -> TabId {
        self.insert_page_in(tab, section, self.active_space)
    }

    pub(super) fn insert_page_in(
        &mut self,
        mut tab: Tab,
        section: TabSection,
        space: SpaceId,
    ) -> TabId {
        let id = tab.id();
        tab.set_section(section);
        tab.set_space(space);
        let index = self.block_end(section, space);
        self.tabs.insert(index, tab);
        self.bump_tab_membership_revision();
        self.mark_session_changed();
        if self.selection.active().is_none() {
            self.set_active(id);
        }
        id
    }

    /// Opens another tab at the same address as `id`.
    pub(crate) fn duplicate_tab(&mut self, id: TabId) -> Option<TabId> {
        let url = self.tab(id)?.url.clone();
        let tab = self
            .restore_tab_in_section(&url, "", false, TabSection::Regular)
            .ok()?;
        self.join_source_folder(tab, id);
        Some(tab)
    }

    pub(super) fn decline_pending_install(&self, tab: &Tab) {
        if !tab.is_internal() || self.private || !self.manages_extensions() {
            return;
        }
        let Some(review) = &tab.extension_review else {
            return;
        };
        for prompt in tab
            .extension_prompt
            .iter()
            .chain(&review.prompts)
            .filter(|prompt| prompt.kind == elaris::ladybird::ExtensionPromptKind::Install)
        {
            self.manage_extensions(
                tab.id(),
                crate::engine::ExtensionTarget::Visit(review.visit),
                elaris::ladybird::ExtensionManagement::Answer(prompt.token, false),
            );
        }
    }

    /// Closes the tab and activates its neighbor if it was active.
    pub(crate) fn close_tab(&mut self, id: TabId) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) else {
            return;
        };
        let tab = self.remove_tab_at(index);
        self.decline_pending_install(&tab);
        id.release();
        if !tab.is_internal()
            && let Some(engine) = &self.engine
        {
            if !tab.asleep && tab.engine.opened {
                engine.send(Command::Close(id));
            }
            if tab.asleep || tab.engine.sleep_requested {
                engine.send(Command::ForgetSleep(id));
            }
        }
    }

    /// Moves the existing tab and its pixel stream between browsers on the UI thread, and shows
    /// it in `destination`. Both browsers must be connected to the same runtime if the tab has a
    /// live view.
    pub(crate) fn transfer_tab(
        &mut self,
        destination: &mut Self,
        id: TabId,
        section: TabSection,
        index: usize,
    ) -> Result<(), Error> {
        self.hand_over_tab(destination, id, section, index)?;
        destination.activate_tab(id);
        Ok(())
    }

    /// [`Self::transfer_tab`] without showing the tab in `destination`, so a sleeping or
    /// deferred page stays that way.
    pub(crate) fn hand_over_tab(
        &mut self,
        destination: &mut Self,
        id: TabId,
        section: TabSection,
        index: usize,
    ) -> Result<(), Error> {
        let source_index = self
            .tabs
            .iter()
            .position(|tab| tab.id() == id)
            .ok_or(Error::NoSuchTab(id))?;
        destination.prepare_transfer(
            id,
            section,
            index,
            self,
            self.tabs[source_index].is_internal(),
        )?;
        // A tab arriving from another window joins no folder: the tree puts it at the root,
        // past the folder holding the tab before it.
        let insertion = section.range(destination.shown_tabs(), Tab::section).start + index;

        let mut tab = self.remove_tab_at(source_index);
        tab.link_source = None;
        let previous_zoom = self.page_zoom(&tab);
        if tab.engine.focused {
            if let Some(engine) = &self.engine {
                engine.send(Command::View(id, ViewCommand::Focus(false)));
            }
            tab.engine.focused = false;
        }
        if destination.display != self.display
            && !tab.is_internal()
            && let Some(engine) = &destination.engine
        {
            engine.send(Command::SetDisplay(vec![id], destination.display));
        }
        tab.set_section(section);
        tab.set_space(destination.active_space);
        tab.set_folder(None);
        destination.tabs.insert(insertion, tab);
        destination.mark_session_changed();
        destination.apply_transferred_zoom(id, previous_zoom);
        destination.bump_tab_membership_revision();
        Ok(())
    }

    pub(crate) fn prepare_transfer(
        &mut self,
        id: TabId,
        section: TabSection,
        index: usize,
        source: &Self,
        internal: bool,
    ) -> Result<(), Error> {
        if self.private != source.private {
            return Err(Error::Address(
                "Tabs cannot move between private and ordinary windows",
            ));
        }
        if index > self.section_tabs(section).count() {
            return Err(Error::InvalidSectionIndex(index));
        }
        if self.tab(id).is_some() {
            return Err(Error::Address("The destination already owns this tab"));
        }
        if internal
            && let Some(route) = source.tab(id).and_then(|tab| tab.internal.as_ref())
            && self.settings_for_route(route).is_some()
        {
            return Err(Error::Address("Settings is already open in this window"));
        }
        let compatible = match (&source.engine, &self.engine) {
            (Some(source), Some(target)) => source.same_runtime(target),
            (None, None) => true,
            _ => false,
        };
        if !internal && !compatible {
            return Err(Error::Address(
                "The destination uses a different web engine",
            ));
        }
        self.tabs.reserve(1);
        Ok(())
    }

    fn remove_tab_at(&mut self, index: usize) -> Tab {
        let id = self.tabs[index].id();
        if self.selection.active() == Some(id) {
            self.reset_input();
        }
        let tab = self.tabs.remove(index);
        self.bump_tab_membership_revision();
        self.mark_session_changed();
        self.remove_from_split(id);
        if self.selection.remove(id)
            && let Some(next) = self.neighbour_in_space(index)
        {
            self.activate_tab(next);
        }
        tab
    }

    /// The tab to show after the one at `index` left the list: the next one the active space
    /// shows, else the one before. None when the space has no other tab.
    fn neighbour_in_space(&self, index: usize) -> Option<TabId> {
        let active = self.active_space;
        let after = self.tabs.get(index..).unwrap_or_default();
        after
            .iter()
            .find(|tab| tab.in_space(active))
            .or_else(|| {
                self.tabs[..index.min(self.tabs.len())]
                    .iter()
                    .rev()
                    .find(|tab| tab.in_space(active))
            })
            .map(Tab::id)
    }

    /// Releases every view owned by a window that is being destroyed. The engine itself remains
    /// shared with the other live windows.
    pub(crate) fn close_window_views(&mut self) {
        self.suspend_window();
        self.close_all_sidebars();
        self.dismiss_peek();
        for fetch in std::mem::take(&mut self.fetches) {
            fetch.close(self.engine.as_ref());
        }
        for tab in &self.tabs {
            self.decline_pending_install(tab);
            let id = tab.id();
            if !tab.is_internal()
                && let Some(engine) = &self.engine
            {
                engine.discard_tab_updates(id);
                if !tab.asleep && tab.engine.opened {
                    engine.send(Command::Close(id));
                }
                if tab.asleep || tab.engine.sleep_requested {
                    engine.send(Command::ForgetSleep(id));
                }
            }
            id.release();
        }
        self.tabs.clear();
        self.bump_tab_membership_revision();
        self.selection = Default::default();
        self.split = None;
        self.parked_splits.clear();
        self.mark_session_changed();
        self.promoted_visit = None;
    }
}
