// SPDX-License-Identifier: GPL-3.0-only

//! A window's spaces: which tabs each holds, which is on screen, and switching, creating and
//! deleting them.
//!
//! Every tab stays in the one list the engine and the session read, in the order favourites,
//! pinned, regular, and within a section space by space. What people see and navigate is the
//! active space's tabs plus the favourites, which every space shares. The active space's folder
//! roots live in `folder_roots`; the others park until their space comes on screen.

use elaris_session::spaces::{SpaceId, Spaces};

use super::Browser;
use super::folders::Node;
use crate::tab::{Tab, TabId, TabSection};

/// What a space keeps while another is on screen.
#[derive(Default)]
pub(super) struct SpaceMemory {
    /// The pinned or regular tab it showed when it was left, which it shows again.
    pub(super) last_tab: Option<TabId>,
}

impl Browser {
    pub(crate) fn spaces(&self) -> &Spaces {
        &self.spaces
    }

    pub(crate) fn active_space(&self) -> SpaceId {
        self.active_space
    }

    /// The favourites and the active space's tabs, which the list keeps together at its start:
    /// favourites, then pinned, then regular, as the sidebar shows them.
    pub(crate) fn shown_tabs(&self) -> &[Tab] {
        let active = self.active_space;
        &self.tabs[..self.tabs.partition_point(|tab| tab.in_space(active))]
    }

    /// The tabs of the active space and the favourites, in sidebar order.
    pub(crate) fn space_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.shown_tabs().iter()
    }

    /// How many pinned and regular tabs `space` holds.
    pub(crate) fn space_tab_count(&self, space: SpaceId) -> usize {
        self.tabs
            .iter()
            .filter(|tab| tab.section() != TabSection::Favourite && tab.space() == space)
            .count()
    }

    /// Where a tab entering `section` in `space` goes in the flat list: after that space's
    /// tabs of the section and everything ordered before them.
    pub(super) fn block_end(&self, section: TabSection, space: SpaceId) -> usize {
        let wanted = self.order_key(section, space);
        self.tabs
            .partition_point(|tab| self.order_key(tab.section(), tab.space()) <= wanted)
    }

    /// Where the flat list puts a tab: favourites first, then the active space, then the others
    /// in switcher order, each pinned before regular.
    pub(super) fn order_key(&self, section: TabSection, space: SpaceId) -> (u8, usize, TabSection) {
        if section == TabSection::Favourite {
            return (0, 0, section);
        }
        let rank = if space == self.active_space {
            0
        } else {
            1 + self.spaces.index_of(space).unwrap_or(0)
        };
        (1, rank, section)
    }

    /// Puts the flat list back in order after the active space changed. Within a space and
    /// section the order is the sidebar's, which a stable sort keeps.
    fn resort(&mut self) {
        let mut tabs = std::mem::take(&mut self.tabs);
        tabs.sort_by_key(|tab| self.order_key(tab.section(), tab.space()));
        self.tabs = tabs;
    }

    /// Brings `id`'s roots on screen and parks the active space's, with no tab chosen.
    fn enter_space(&mut self, id: SpaceId) {
        if id == self.active_space {
            return;
        }
        self.reset_input();
        self.park_split();
        self.dismiss_peek();
        let arriving = self.parked_roots.remove(&id).unwrap_or_default();
        let leaving = std::mem::replace(&mut self.folder_roots, arriving);
        self.parked_roots.insert(self.active_space, leaving);
        self.active_space = id;
        self.resort();
        self.bump_tab_membership_revision();
        self.mark_session_changed();
    }

    /// Puts `id` on screen, showing the tab it showed when it was left, else its first, else
    /// the blank page. Whether the space changed.
    pub(crate) fn focus_space(&mut self, id: SpaceId) -> bool {
        if id == self.active_space || !self.spaces.contains(id) {
            return false;
        }
        let leaving = self.active_space;
        let current = self
            .selection
            .active()
            .and_then(|tab| self.tab(tab))
            .filter(|tab| tab.section() != TabSection::Favourite)
            .map(Tab::id);
        if let Some(tab) = current {
            self.space_memory.entry(leaving).or_default().last_tab = Some(tab);
        }
        self.enter_space(id);
        let shown = self.remembered_tab(id).or_else(|| {
            [TabSection::Pinned, TabSection::Regular]
                .into_iter()
                .find_map(|section| self.section_tabs(section).next())
                .map(Tab::id)
        });
        match shown {
            Some(tab) => self.activate_tab(tab),
            None => self.show_no_tab(),
        }
        true
    }

    /// The tab space `id` showed when it was left, if it still holds it.
    pub(crate) fn remembered_tab(&self, id: SpaceId) -> Option<TabId> {
        self.space_memory
            .get(&id)
            .and_then(|memory| memory.last_tab)
            .filter(|tab| self.tab(*tab).is_some_and(|tab| tab.space() == id))
    }

    /// Makes sure `tab`'s space is on screen, as showing it needs.
    pub(super) fn reveal_space_of(&mut self, tab: TabId) {
        if let Some(space) = self
            .tab(tab)
            .filter(|tab| !tab.in_space(self.active_space))
            .map(Tab::space)
        {
            self.enter_space(space);
        }
    }

    pub(crate) fn create_space(
        &mut self,
        name: &str,
        color: Option<String>,
        search_engine: Option<String>,
    ) -> Option<SpaceId> {
        if self.private {
            return None;
        }
        let id = self.spaces.create(name, color, search_engine)?;
        self.mark_session_changed();
        Some(id)
    }

    pub(crate) fn rename_space(&mut self, id: SpaceId, name: &str) {
        if self.spaces.rename(id, name) {
            self.mark_session_changed();
        }
    }

    pub(crate) fn set_space_search_engine(&mut self, id: SpaceId, engine: Option<String>) {
        if self.spaces.set_search_engine(id, engine) {
            self.mark_session_changed();
        }
    }

    pub(crate) fn move_space(&mut self, id: SpaceId, index: usize) {
        if self.spaces.move_to(id, index) {
            self.relayout();
            self.bump_tab_membership_revision();
            self.mark_session_changed();
        }
    }

    /// Deletes a space, folders and all moving into its nearest neighbour so no page is lost.
    /// That neighbour, or `None` for the last space, which stays.
    pub(crate) fn delete_space(&mut self, id: SpaceId) -> Option<SpaceId> {
        let target = self
            .spaces
            .neighbour(id, -1)
            .or_else(|| self.spaces.neighbour(id, 1))?;
        if self.active_space == id {
            self.focus_space(target);
        }
        let leaving = self.parked_roots.remove(&id).unwrap_or_default();
        let arriving = if target == self.active_space {
            &mut self.folder_roots
        } else {
            self.parked_roots.entry(target).or_default()
        };
        for (into, from) in arriving.iter_mut().zip(leaving) {
            into.extend(from);
        }
        for tab in self.tabs.iter_mut().filter(|tab| tab.space() == id) {
            tab.set_space(target);
        }
        self.spaces.remove(id);
        self.space_memory.remove(&id);
        self.relayout();
        self.bump_tab_membership_revision();
        self.mark_session_changed();
        Some(target)
    }

    /// Moves a pinned or regular tab to the end of its section in `space`, out of any folder.
    /// Whether it moved. The tab shown stays shown unless it was the active space's: then the
    /// space shows its neighbour.
    pub(crate) fn move_tab_to_space(&mut self, id: TabId, space: SpaceId) -> bool {
        let Some(tab) = self.tab(id) else {
            return false;
        };
        let section = tab.section();
        if section == TabSection::Favourite || tab.space() == space || !self.spaces.contains(space)
        {
            return false;
        }
        // Removing the active pane may already have selected its replacement.
        self.remove_from_split(id);
        let was_shown = self.selection.active() == Some(id);
        if was_shown {
            self.reset_input();
        }
        let neighbour = was_shown
            .then(|| self.neighbour_outside_split(id, |tab| tab.in_space(self.active_space)))
            .flatten();
        let at = self.tabs.iter().position(|tab| tab.id() == id).unwrap_or(0);
        let mut tab = self.tabs.remove(at);
        tab.set_space(space);
        tab.set_folder(None);
        let end = self.block_end(section, space);
        self.tabs.insert(end, tab);
        self.relayout();
        self.bump_tab_membership_revision();
        self.mark_session_changed();
        if was_shown && space != self.active_space {
            match neighbour {
                Some(next) => self.activate_tab(next),
                None => self.show_no_tab(),
            }
        }
        true
    }

    /// Replaces the window's spaces with those of a restored session, with `active` on screen.
    /// Only for a window with no tabs yet.
    pub(crate) fn restore_spaces(&mut self, spaces: Spaces, active: SpaceId) {
        if self.private {
            return;
        }
        self.active_space = if spaces.contains(active) {
            active
        } else {
            spaces.first()
        };
        self.spaces = spaces;
        self.parked_roots.clear();
        self.space_memory.clear();
        self.folder_roots = Default::default();
    }

    /// The appended tabs are still in session order, with omitted entries skipped.
    /// Apply the first saved assignment for each index, as in Session::space_of.
    pub(super) fn order_restored_tabs(
        &mut self,
        session: &elaris_session::Session,
        restored: &[Option<TabId>],
        start: usize,
    ) {
        if self.spaces.len() > 1 {
            let first = self.spaces.first();
            let mut spaces = vec![first; restored.len()];
            for space in session.spaces.iter().rev() {
                let id = if self.spaces.contains(space.id) {
                    space.id
                } else {
                    first
                };
                for &index in &space.tabs {
                    if let Some(slot) = spaces.get_mut(index) {
                        *slot = id;
                    }
                }
            }
            let assigned = restored
                .iter()
                .zip(spaces)
                .filter_map(|(id, space)| id.map(|_| space));
            for (tab, space) in self.tabs[start..].iter_mut().zip(assigned) {
                if tab.section() != TabSection::Favourite {
                    tab.set_space(space);
                }
            }
        }
        self.resort();
    }

    /// The nodes of the pinned or regular root of `space`, wherever it is kept.
    pub(crate) fn space_root(&self, section: TabSection, space: SpaceId) -> &[Node] {
        if space == self.active_space {
            return self.section_root(section);
        }
        let index = match section {
            TabSection::Pinned => 0,
            TabSection::Regular => 1,
            TabSection::Favourite => return &[],
        };
        self.parked_roots
            .get(&space)
            .map_or(&[], |roots| &roots[index])
    }
}

impl Browser {
    /// The space `folder` sits in.
    pub(crate) fn folder_space(&self, folder: crate::tab::FolderId) -> SpaceId {
        let holds = |nodes: &[Node]| {
            nodes
                .iter()
                .any(|node| self.node_holds_folder(*node, folder))
        };
        self.spaces
            .all()
            .iter()
            .find(|space| {
                [TabSection::Pinned, TabSection::Regular]
                    .into_iter()
                    .any(|section| holds(self.space_root(section, space.id)))
            })
            .map_or_else(|| self.spaces.first(), |space| space.id)
    }

    fn node_holds_folder(&self, node: Node, folder: crate::tab::FolderId) -> bool {
        match node {
            Node::Tab(_) => false,
            Node::Folder(id) => {
                id == folder
                    || self.folder(id).is_some_and(|inner| {
                        inner
                            .children
                            .iter()
                            .any(|child| self.node_holds_folder(*child, folder))
                    })
            }
        }
    }
}
