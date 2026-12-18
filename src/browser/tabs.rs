// SPDX-License-Identifier: GPL-3.0-only

//! The ordered tab collection: finding tabs, their sections, and their order.

use super::Browser;
use super::Error;
use crate::tab::{Tab, TabId, TabSection};
use elaris_session::internal::{InternalPage, InternalRoute};

impl Browser {
    /// Lets every load bar that was just drawn empty grow toward its progress.
    pub(crate) fn release_load_progress(&mut self) -> bool {
        self.tabs.iter_mut().fold(false, |released, tab| {
            tab.load_progress.release() | released
        })
    }

    /// Every tab's load progress, to tell whether a poll moved any load bar.
    pub(crate) fn load_progress(
        &self,
    ) -> impl ExactSizeIterator<Item = crate::tab::LoadProgress> + '_ {
        self.tabs.iter().map(|tab| tab.load_progress)
    }

    pub(crate) fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The revision of the open tabs: what the omnibox suggestions read about them, so their
    /// cache can tell when a change needs new suggestions.
    pub(crate) fn tabs_revision(&self) -> u64 {
        self.tabs_revision
    }

    pub(crate) fn tab_membership_revision(&self) -> u64 {
        self.tab_membership_revision
    }

    /// Notes that tabs joined or left the flat list, which is then the newer truth; the tree
    /// catches up.
    pub(super) fn bump_tab_membership_revision(&mut self) {
        if self.folders.is_empty() {
            self.sync_roots_without_folders();
        } else {
            self.relayout();
        }
        self.tab_membership_revision = self.tab_membership_revision.wrapping_add(1);
        self.bump_tabs_revision();
    }

    /// Notes a change to the tabs the suggestions read, invalidating any cached suggestions.
    pub(super) fn bump_tabs_revision(&mut self) {
        self.tabs_revision = self.tabs_revision.wrapping_add(1);
    }

    pub(crate) fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id() == id)
    }

    /// Gives `id` the name `name`; a blank name gives it back its page's title.
    pub(crate) fn rename_tab(&mut self, id: TabId, name: &str) {
        if self
            .tab_mut(id)
            .is_some_and(|tab| tab.set_custom_title(Some(name)))
        {
            self.bump_tabs_revision();
            self.mark_session_changed();
        }
    }

    #[cfg(test)]
    pub(crate) fn restore_favicon(&mut self, id: TabId, width: u32, height: u32, rgba: Vec<u8>) {
        let Some(tab) = self.tab_mut(id) else { return };
        tab.update(crate::engine::TabUpdate::Favicon(Some(
            elaris::engine_api::Favicon {
                width,
                height,
                rgba,
            },
        )));
        self.mark_session_changed();
    }

    /// The tab `offset` places from `id` in the list, wrapping around its ends.
    pub(crate) fn tab_beside(&self, id: TabId, offset: isize) -> Option<TabId> {
        let shown: Vec<TabId> = self.space_tabs().map(Tab::id).collect();
        let index = shown.iter().position(|tab| *tab == id)?;
        let beside = (index as isize + offset).rem_euclid(shown.len() as isize) as usize;
        Some(shown[beside])
    }

    /// Moves an open tab to its zero-based position without touching its page or active state.
    #[cfg(test)]
    pub(crate) fn move_tab(&mut self, id: TabId, target_index: usize) -> Result<(), Error> {
        let Some(source_index) = self.tabs.iter().position(|tab| tab.id() == id) else {
            return Err(Error::NoSuchTab(id));
        };
        let section = self.tabs[source_index].section();
        let section_index = self.tabs[..source_index]
            .iter()
            .filter(|tab| tab.section() == section)
            .count();
        let section_len = self
            .tabs
            .iter()
            .filter(|tab| tab.section() == section)
            .count();
        if target_index >= section_len {
            return Err(Error::InvalidTabIndex(target_index));
        }
        if target_index == section_index {
            return Ok(());
        }
        self.move_tab_to(id, section, target_index)
    }

    /// Moves a live tab into `section` at its zero-based position without changing its page or
    /// active state. The single tab vector stays grouped in keyboard order: favourites, pinned,
    /// then regular tabs. A tab keeps its folder within its section, at the nearest position
    /// inside it, and leaves it for another section.
    pub(crate) fn move_tab_to(
        &mut self,
        id: TabId,
        section: TabSection,
        target_index: usize,
    ) -> Result<(), Error> {
        let Some(tab) = self.tab(id) else {
            return Err(Error::NoSuchTab(id));
        };
        let folder = tab.folder().filter(|_| tab.section() == section);
        if tab.section() == section && self.index_in_section(id) == Some(target_index) {
            return Ok(());
        }
        self.place_tab(id, section, target_index, folder)
    }

    pub(crate) fn section_tabs(&self, section: TabSection) -> impl Iterator<Item = &Tab> {
        let shown = self.shown_tabs();
        shown[section.range(shown, Tab::section)].iter()
    }

    pub(crate) fn internal_tab(&self, page: InternalPage) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|tab| tab.internal.as_ref().and_then(InternalRoute::page) == Some(page))
            .map(Tab::id)
    }

    pub(crate) fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id() == id)
    }

    /// The tab, or the peek page, with this id: whichever shows a page.
    pub(crate) fn page_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        if self.peek.as_ref().is_some_and(|peek| peek.page.id() == id) {
            return self.peek.as_mut().map(|peek| &mut peek.page);
        }
        self.tab_mut(id)
    }
}
