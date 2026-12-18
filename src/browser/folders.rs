// SPDX-License-Identifier: GPL-3.0-only

//! Tab folders: named, collapsible, nestable groups of pinned or regular tabs that a window owns.
//!
//! The pinned and regular sections are each a tree: a root list of tabs and folders, where a
//! folder holds tabs and folders in turn and may be empty. The flat tab list, which keyboard
//! order and shortcuts read, is always the tree walked depth first, after the favourites. Every
//! change goes through the tree, and [`Browser::relayout`] then rebuilds the flat list, so a tab
//! the tree does not know yet, such as one just opened, still gets a place and is never lost.

use std::collections::{HashMap, HashSet};

use elaris_core::permissions::PermissionStore;
use elaris_session::folder_style::{FolderColor, FolderIcon};
use elaris_session::spaces::SpaceId;

mod snapshot;

pub(crate) use snapshot::FolderSnapshot;

use super::Browser;
use super::Error;
use crate::tab::{FolderId, Tab, TabId, TabSection};

pub(crate) const DEFAULT_FOLDER_NAME: &str = "New Folder";
/// The deepest a folder may sit: a root folder is at depth 1.
pub(crate) const MAX_FOLDER_DEPTH: usize = 5;

/// One entry of a section's tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    Tab(TabId),
    Folder(FolderId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    pub(crate) id: FolderId,
    pub(crate) name: String,
    /// Collapsed folders show only their header and their peeking tabs.
    pub(crate) collapsed: bool,
    /// The tabs inside that stay in view while the folder is collapsed: those that came on
    /// screen after it closed. Closing or opening the folder clears it.
    pub(crate) peeking: Vec<TabId>,
    /// Pinned or regular. A folder dragged to the other section takes its tabs along.
    pub(crate) section: TabSection,
    pub(crate) children: Vec<Node>,
    /// The user's icon, drawn in place of the plain folder. Moves and copies keep it.
    pub(crate) icon: Option<FolderIcon>,
    /// The user's colour token. Moves and copies keep it.
    pub(crate) color: Option<FolderColor>,
}

/// A restored folder's section, parent position among the saved folders, new id, and depth.
type Kept = (TabSection, Option<usize>, FolderId, usize);

/// One row of a section's sidebar outline: a folder header or a tab, `depth` folders deep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) kind: LineKind,
    /// The folder holding the row, or `None` at the root.
    pub(crate) parent: Option<FolderId>,
    pub(crate) depth: usize,
    /// Inside a collapsed folder, and neither a peeking tab nor a header on the way to one.
    pub(crate) hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineKind {
    Header(FolderId),
    Tab(TabId),
}

/// How [`Browser::sort_folder`] orders a folder's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderSort {
    Site,
    Title,
}

/// A folder read from a saved session, with its tabs already restored. `parent` and `slot`
/// index the session's folders and the parent's entries; anything that does not fit is
/// dropped while the tabs stay.
#[derive(Clone, Debug, Default)]
pub(crate) struct SavedFolder {
    pub(crate) name: String,
    pub(crate) collapsed: bool,
    pub(crate) parent: Option<usize>,
    pub(crate) pinned: Option<bool>,
    pub(crate) slot: Option<usize>,
    pub(crate) tabs: Vec<TabId>,
    pub(crate) icon: Option<FolderIcon>,
    pub(crate) color: Option<FolderColor>,
    /// The space it was saved in, which its tabs overrule.
    pub(crate) space: Option<SpaceId>,
}

/// `name` trimmed, or the default name when nothing is left.
pub(crate) fn folder_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        DEFAULT_FOLDER_NAME.to_owned()
    } else {
        name.to_owned()
    }
}

fn root_index(section: TabSection) -> Option<usize> {
    match section {
        TabSection::Pinned => Some(0),
        TabSection::Regular => Some(1),
        TabSection::Favourite => None,
    }
}

const TREE_SECTIONS: [TabSection; 2] = [TabSection::Pinned, TabSection::Regular];

impl Browser {
    pub(crate) fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub(crate) fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.id == id)
    }

    fn folder_mut(&mut self, id: FolderId) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|folder| folder.id == id)
    }

    /// The root entries of `section`, empty for favourites.
    pub(crate) fn section_root(&self, section: TabSection) -> &[Node] {
        root_index(section).map_or(&[], |index| &self.folder_roots[index])
    }

    fn container_mut(&mut self, section: TabSection, parent: Option<FolderId>) -> &mut Vec<Node> {
        match parent {
            Some(parent) => {
                &mut self
                    .folders
                    .iter_mut()
                    .find(|folder| folder.id == parent)
                    .expect("a placement checks its folder first")
                    .children
            }
            None => &mut self.folder_roots[root_index(section).expect("a tree section")],
        }
    }

    fn container(&self, section: TabSection, parent: Option<FolderId>) -> &[Node] {
        match parent {
            Some(parent) => self.folder(parent).map_or(&[], |folder| &folder.children),
            None => self.section_root(section),
        }
    }

    /// The folder holding `node`, or `None` at the root.
    pub(crate) fn parent_of(&self, node: Node) -> Option<FolderId> {
        self.folders
            .iter()
            .find(|folder| folder.children.contains(&node))
            .map(|folder| folder.id)
    }

    /// `folder`'s ancestors, nearest first.
    pub(crate) fn folder_ancestors(&self, folder: FolderId) -> Vec<FolderId> {
        let mut ancestors = Vec::new();
        let mut node = Node::Folder(folder);
        while let Some(parent) = self.parent_of(node) {
            if ancestors.contains(&parent) {
                break;
            }
            ancestors.push(parent);
            node = Node::Folder(parent);
        }
        ancestors
    }

    /// How deep `folder` sits: 1 at the root.
    pub(crate) fn folder_depth(&self, folder: FolderId) -> usize {
        self.folder_ancestors(folder).len() + 1
    }

    /// How many folder levels `folder` holds, itself included.
    pub(crate) fn folder_height(&self, folder: FolderId) -> usize {
        1 + self.folder(folder).map_or(0, |folder| {
            folder
                .children
                .iter()
                .filter_map(|child| match child {
                    Node::Folder(child) => Some(self.folder_height(*child)),
                    Node::Tab(_) => None,
                })
                .max()
                .unwrap_or(0)
        })
    }

    /// Whether `folder` is `ancestor` or sits somewhere inside it.
    pub(crate) fn folder_within(&self, folder: FolderId, ancestor: FolderId) -> bool {
        folder == ancestor || self.folder_ancestors(folder).contains(&ancestor)
    }

    /// `folder` and every folder inside it.
    pub(crate) fn folders_within(&self, folder: FolderId) -> Vec<FolderId> {
        self.folders
            .iter()
            .map(|inner| inner.id)
            .filter(|inner| self.folder_within(*inner, folder))
            .collect()
    }

    /// The tabs inside `folder` at any depth, in order.
    pub(crate) fn folder_tabs(&self, folder: FolderId) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(move |tab| {
            tab.folder()
                .is_some_and(|inner| self.folder_within(inner, folder))
        })
    }

    pub(crate) fn folder_section(&self, folder: FolderId) -> Option<TabSection> {
        self.folder(folder).map(|folder| folder.section)
    }

    /// `section`'s folders in sidebar order, each with its depth.
    pub(crate) fn section_folders(&self, section: TabSection) -> Vec<(FolderId, usize)> {
        fn walk(browser: &Browser, nodes: &[Node], depth: usize, out: &mut Vec<(FolderId, usize)>) {
            for node in nodes {
                if let Node::Folder(id) = node {
                    out.push((*id, depth));
                    if let Some(folder) = browser.folder(*id) {
                        walk(browser, &folder.children, depth + 1, out);
                    }
                }
            }
        }
        let mut folders = Vec::new();
        walk(self, self.section_root(section), 1, &mut folders);
        folders
    }

    /// `section`'s tree as sidebar rows, in flat tab order. A collapsed folder hides what it
    /// holds except its peeking tabs, with the headers on the way to them. A tab inside nested
    /// collapsed folders shows only when each of them lets it peek.
    pub(crate) fn outline(&self, section: TabSection) -> Vec<Line> {
        fn walk(
            browser: &Browser,
            nodes: &[Node],
            parent: Option<FolderId>,
            depth: usize,
            peeking: Option<&[TabId]>,
            lines: &mut Vec<Line>,
        ) {
            for node in nodes {
                let hidden = peeking
                    .is_some_and(|tabs| !tabs.iter().any(|tab| browser.node_holds(*node, *tab)));
                match *node {
                    Node::Tab(id) => lines.push(Line {
                        kind: LineKind::Tab(id),
                        parent,
                        depth,
                        hidden,
                    }),
                    Node::Folder(id) => {
                        let Some(folder) = browser.folder(id) else {
                            continue;
                        };
                        lines.push(Line {
                            kind: LineKind::Header(id),
                            parent,
                            depth,
                            hidden,
                        });
                        let narrowed: Vec<TabId>;
                        let inner = if folder.collapsed {
                            narrowed = folder
                                .peeking
                                .iter()
                                .copied()
                                .filter(|tab| peeking.is_none_or(|tabs| tabs.contains(tab)))
                                .collect();
                            Some(narrowed.as_slice())
                        } else {
                            peeking
                        };
                        walk(browser, &folder.children, Some(id), depth + 1, inner, lines);
                    }
                }
            }
        }
        let mut lines = Vec::new();
        walk(self, self.section_root(section), None, 0, None, &mut lines);
        lines
    }

    /// Lets `tab`, and the tabs split with it, peek out of every collapsed folder around them,
    /// as a tab that comes on screen inside a closed folder does.
    pub(crate) fn peek_out(&mut self, tab: TabId) {
        for tab in self.split_members(tab) {
            self.peek_tab_out(tab);
        }
    }

    /// Lets only `tab` peek out of every collapsed folder around it, leaving its split alone.
    fn peek_tab_out(&mut self, tab: TabId) {
        let mut at = self.tab(tab).and_then(Tab::folder);
        while let Some(id) = at {
            at = self.parent_of(Node::Folder(id));
            self.reveal(id, tab);
        }
    }

    /// Lets `tab`, on screen inside `id`, peek out of it while it is collapsed.
    fn reveal(&mut self, id: FolderId, tab: TabId) {
        let Some(folder) = self.folder_mut(id).filter(|folder| folder.collapsed) else {
            return;
        };
        if !folder.peeking.contains(&tab) {
            folder.peeking.push(tab);
        }
    }

    /// Whether `folder` may move into `parent` (the root when `None`) in its own section.
    pub(crate) fn can_move_folder_into(&self, folder: FolderId, parent: Option<FolderId>) -> bool {
        self.folder_section(folder)
            .is_some_and(|section| self.can_move_folder_to(folder, section, parent))
    }

    /// Whether `folder` may move into `parent`, or `section`'s root when `None`: pinned or
    /// regular, never into itself or a folder inside it, nor past [`MAX_FOLDER_DEPTH`]. A private
    /// window keeps folders in its regular tabs.
    pub(crate) fn can_move_folder_to(
        &self,
        folder: FolderId,
        section: TabSection,
        parent: Option<FolderId>,
    ) -> bool {
        if self.folder(folder).is_none()
            || !TREE_SECTIONS.contains(&section)
            || (self.private && section != TabSection::Regular)
        {
            return false;
        }
        let Some(parent) = parent else {
            return true;
        };
        self.folder_section(parent) == Some(section)
            && !self.folder_within(parent, folder)
            && self.folder_depth(parent) + self.folder_height(folder) <= MAX_FOLDER_DEPTH
    }

    /// Whether a new folder may go inside `parent`.
    pub(crate) fn can_add_subfolder(&self, parent: FolderId) -> bool {
        self.folder_depth(parent) < MAX_FOLDER_DEPTH
    }

    /// How many tabs `node` holds in the tree.
    fn node_tab_count(&self, node: Node) -> usize {
        match node {
            Node::Tab(_) => 1,
            Node::Folder(folder) => self.folder(folder).map_or(0, |folder| {
                folder
                    .children
                    .iter()
                    .map(|child| self.node_tab_count(*child))
                    .sum()
            }),
        }
    }

    /// How many of `section`'s tabs come before `node` in the tree walk.
    fn tabs_before(&self, section: TabSection, node: Node) -> usize {
        fn walk(browser: &Browser, nodes: &[Node], node: Node, count: &mut usize) -> bool {
            for child in nodes {
                if *child == node {
                    return true;
                }
                match child {
                    Node::Tab(_) => *count += 1,
                    Node::Folder(folder) => {
                        if let Some(folder) = browser.folder(*folder)
                            && walk(browser, &folder.children, node, count)
                        {
                            return true;
                        }
                    }
                }
            }
            false
        }
        let mut count = 0;
        walk(self, self.section_root(section), node, &mut count);
        count
    }

    /// The entry slot in `parent` nearest to `index` among the tabs in `section`'s tree, which
    /// leaves out whatever is being moved. An index inside
    /// a subfolder goes to its nearer edge, a tie to the start; an index outside `parent` goes
    /// to its nearer end.
    fn slot_for_index(&self, section: TabSection, parent: Option<FolderId>, index: usize) -> usize {
        let mut position =
            parent.map_or(0, |parent| self.tabs_before(section, Node::Folder(parent)));
        let sizes: Vec<usize> = self
            .container(section, parent)
            .iter()
            .map(|node| self.node_tab_count(*node))
            .collect();
        for (slot, size) in sizes.iter().enumerate() {
            if index <= position {
                return slot;
            }
            if index < position + size {
                return if index - position <= position + size - index {
                    slot
                } else {
                    slot + 1
                };
            }
            position += size;
        }
        sizes.len()
    }

    /// Takes `node` out of the tree, wherever it is.
    fn detach(&mut self, node: Node) {
        for root in &mut self.folder_roots {
            root.retain(|child| *child != node);
        }
        for folder in &mut self.folders {
            folder.children.retain(|child| *child != node);
        }
    }

    /// Rebuilds the tree after a move. A tab on screen that moved into a collapsed folder peeks
    /// out of it, so the move never hides the page in view.
    fn folders_changed(&mut self) {
        let on_screen: Vec<(TabId, Option<FolderId>)> = self
            .visible_tabs()
            .into_iter()
            .flatten()
            .map(|tab| (tab, self.tab(tab).and_then(Tab::folder)))
            .collect();
        self.relayout();
        for (tab, was) in on_screen {
            if self.tab(tab).and_then(Tab::folder) != was {
                self.peek_tab_out(tab);
            }
        }
        self.bump_tabs_revision();
        self.mark_session_changed();
    }

    /// `folder` and the folders around it, nearest first.
    fn chain(&self, folder: Option<FolderId>) -> Vec<FolderId> {
        let mut folders = Vec::new();
        let mut at = folder;
        while let Some(id) = at {
            folders.push(id);
            at = self.parent_of(Node::Folder(id));
        }
        folders
    }

    /// Moves a tab to `index` among `section`'s other tabs, in `folder`, without touching its
    /// page or active state. The position moves to the nearest one inside `folder`, or the
    /// nearest outside every subfolder. A folder in another section, or any folder among
    /// favourites, is ignored. Membership changes apply even when the position stays the same.
    pub(crate) fn place_tab(
        &mut self,
        id: TabId,
        section: TabSection,
        index: usize,
        folder: Option<FolderId>,
    ) -> Result<(), Error> {
        if self.tab(id).is_none() {
            return Err(Error::NoSuchTab(id));
        }
        if self.private && section != TabSection::Regular {
            return Err(Error::PrivateSection);
        }
        let others = self
            .section_tabs(section)
            .filter(|tab| tab.id() != id)
            .count();
        if index > others {
            return Err(Error::InvalidSectionIndex(index));
        }
        let folder = folder.filter(|folder| self.folder_section(*folder) == Some(section));
        self.detach(Node::Tab(id));
        let space = self.active_space;
        if let Some(tab) = self.tab_mut(id) {
            tab.set_section(section);
            if section != TabSection::Favourite {
                tab.set_space(space);
            }
        }
        if section == TabSection::Favourite {
            let source = self.tabs.iter().position(|tab| tab.id() == id).unwrap_or(0);
            let tab = self.tabs.remove(source);
            let start = self
                .tabs
                .partition_point(|tab| tab.section() == TabSection::Favourite);
            let at = self.tabs[..start]
                .iter()
                .enumerate()
                .filter(|(_, tab)| tab.section() == TabSection::Favourite)
                .nth(index)
                .map_or(start, |(at, _)| at);
            self.tabs.insert(at, tab);
        } else {
            let slot = self.slot_for_index(section, folder, index);
            self.container_mut(section, folder)
                .insert(slot, Node::Tab(id));
        }
        self.folders_changed();
        Ok(())
    }

    /// Puts `tabs`, in order, at entry `slot` of `parent` (the root when `None`) in `section`,
    /// with `slot` counted without them. Used where a drop names an exact place, such as beside
    /// an empty folder, which a tab index cannot.
    pub(crate) fn place_tabs_at(
        &mut self,
        tabs: &[TabId],
        section: TabSection,
        parent: Option<FolderId>,
        slot: usize,
    ) -> Result<(), Error> {
        if let Some(missing) = tabs.iter().find(|id| self.tab(**id).is_none()) {
            return Err(Error::NoSuchTab(*missing));
        }
        if self.private && section != TabSection::Regular {
            return Err(Error::PrivateSection);
        }
        if root_index(section).is_none()
            || parent.is_some_and(|parent| self.folder_section(parent) != Some(section))
        {
            return Err(Error::InvalidSectionIndex(slot));
        }
        for tab in tabs {
            self.detach(Node::Tab(*tab));
            let space = self.active_space;
            if let Some(tab) = self.tab_mut(*tab) {
                tab.set_section(section);
                tab.set_space(space);
            }
        }
        let container = self.container_mut(section, parent);
        let slot = slot.min(container.len());
        container.splice(slot..slot, tabs.iter().map(|tab| Node::Tab(*tab)));
        self.folders_changed();
        Ok(())
    }

    /// Moves `folder` whole to entry `slot` of `parent` (the root when `None`) in its own
    /// section, counted without it; a slot past the end appends.
    pub(crate) fn move_folder(
        &mut self,
        folder: FolderId,
        parent: Option<FolderId>,
        slot: usize,
    ) -> bool {
        self.folder_section(folder)
            .is_some_and(|section| self.move_folder_to(folder, section, parent, slot))
    }

    /// [`Self::move_folder`] into `section`, which may be the other one. Every folder and tab
    /// inside moves with it, and tabs entering Pinned are pinned on their current page, as a
    /// single tab is. Refuses what [`Self::can_move_folder_to`] refuses.
    pub(crate) fn move_folder_to(
        &mut self,
        folder: FolderId,
        section: TabSection,
        parent: Option<FolderId>,
        slot: usize,
    ) -> bool {
        if !self.can_move_folder_to(folder, section, parent) {
            return false;
        }
        if self.folder_section(folder) != Some(section) {
            let within = self.folders_within(folder);
            for inner in &mut self.folders {
                if within.contains(&inner.id) {
                    inner.section = section;
                }
            }
            for tab in &mut self.tabs {
                if tab.folder().is_some_and(|inner| within.contains(&inner)) {
                    tab.set_section(section);
                }
            }
        }
        let was = self.chain(self.parent_of(Node::Folder(folder)));
        self.detach(Node::Folder(folder));
        let container = self.container_mut(section, parent);
        let slot = slot.min(container.len());
        container.insert(slot, Node::Folder(folder));
        self.folders_changed();
        // A tab on screen inside peeks out of each collapsed folder the move put around it.
        let gained: Vec<FolderId> = self
            .chain(parent)
            .into_iter()
            .filter(|id| !was.contains(id))
            .collect();
        let on_screen: Vec<TabId> = self
            .visible_tabs()
            .into_iter()
            .flatten()
            .filter(|tab| self.node_holds(Node::Folder(folder), *tab))
            .collect();
        for id in gained {
            for &tab in &on_screen {
                self.reveal(id, tab);
            }
        }
        true
    }

    /// Puts `tab`, just opened from `source`, at the end of `source`'s folder when that is a
    /// regular one. Pinned folders keep what was pinned, so tabs opened from them stay outside.
    pub(crate) fn join_source_folder(&mut self, tab: TabId, source: TabId) {
        let Some(folder) = self
            .tab(source)
            .filter(|source| source.section() == TabSection::Regular)
            .and_then(Tab::folder)
        else {
            return;
        };
        if self.tab(tab).map(Tab::section) != Some(TabSection::Regular) {
            return;
        }
        self.move_into_folder(&[tab], folder);
    }

    /// Puts `tabs`, a tab or the tabs of one split, into a new folder where the first of them
    /// is. Favourites keep no folders, and a folder at the deepest level holds no new one.
    pub(crate) fn create_folder(&mut self, tabs: &[TabId], name: &str) -> Option<FolderId> {
        let first = self.tab(*tabs.first()?)?;
        let section = first.section();
        if section == TabSection::Favourite || tabs.iter().any(|id| self.tab(*id).is_none()) {
            return None;
        }
        let parent = self.parent_of(Node::Tab(first.id()));
        if parent.is_some_and(|parent| !self.can_add_subfolder(parent)) {
            return None;
        }
        let container = self.container(section, parent);
        let at = container
            .iter()
            .position(|node| *node == Node::Tab(tabs[0]))?;
        let slot = at
            - container[..at]
                .iter()
                .filter(|node| matches!(node, Node::Tab(tab) if tabs.contains(tab)))
                .count();
        for tab in tabs {
            self.detach(Node::Tab(*tab));
            if let Some(tab) = self.tab_mut(*tab) {
                tab.set_section(section);
            }
        }
        let id = FolderId::next();
        self.folders.push(Folder {
            id,
            name: folder_name(name),
            collapsed: false,
            peeking: Vec::new(),
            section,
            children: tabs.iter().map(|tab| Node::Tab(*tab)).collect(),
            icon: None,
            color: None,
        });
        let container = self.container_mut(section, parent);
        let slot = slot.min(container.len());
        container.insert(slot, Node::Folder(id));
        self.folders_changed();
        Some(id)
    }

    /// Adds an empty folder at the end of `parent`, or of `section`'s root.
    pub(crate) fn create_empty_folder(
        &mut self,
        section: TabSection,
        parent: Option<FolderId>,
        name: &str,
    ) -> Option<FolderId> {
        root_index(section)?;
        if self.private && section != TabSection::Regular {
            return None;
        }
        if let Some(parent) = parent
            && (self.folder_section(parent) != Some(section) || !self.can_add_subfolder(parent))
        {
            return None;
        }
        let id = FolderId::next();
        self.folders.push(Folder {
            id,
            name: folder_name(name),
            collapsed: false,
            peeking: Vec::new(),
            section,
            children: Vec::new(),
            icon: None,
            color: None,
        });
        self.container_mut(section, parent).push(Node::Folder(id));
        self.folders_changed();
        Some(id)
    }

    /// Where `tab` sits among its section's tabs.
    pub(crate) fn index_in_section(&self, tab: TabId) -> Option<usize> {
        let section = self.tab(tab)?.section();
        self.section_tabs(section)
            .position(|candidate| candidate.id() == tab)
    }

    pub(crate) fn rename_folder(&mut self, id: FolderId, name: &str) {
        if let Some(folder) = self.folder_mut(id) {
            let name = folder_name(name);
            if folder.name != name {
                folder.name = name;
                self.bump_tabs_revision();
                self.mark_session_changed();
            }
        }
    }

    /// Gives `id` an icon, or with `None` the plain folder back.
    pub(crate) fn set_folder_icon(&mut self, id: FolderId, icon: Option<FolderIcon>) {
        if let Some(folder) = self.folder_mut(id)
            && folder.icon != icon
        {
            folder.icon = icon;
            self.bump_tabs_revision();
            self.mark_session_changed();
        }
    }

    /// Gives `id` a colour, or with `None` the interface's own colours back.
    pub(crate) fn set_folder_color(&mut self, id: FolderId, color: Option<FolderColor>) {
        if let Some(folder) = self.folder_mut(id)
            && folder.color != color
        {
            folder.color = color;
            self.bump_tabs_revision();
            self.mark_session_changed();
        }
    }

    /// Opens or closes `id`. A change, or closing a folder already closed, stops every tab
    /// inside it from peeking, so closing a folder hides even the tab on screen.
    pub(crate) fn set_folder_collapsed(&mut self, id: FolderId, collapsed: bool) {
        let Some(folder) = self.folder_mut(id) else {
            return;
        };
        let changed = folder.collapsed != collapsed;
        if !changed && !collapsed {
            return;
        }
        folder.collapsed = collapsed;
        let within = self.folders_within(id);
        for folder in &mut self.folders {
            if within.contains(&folder.id) {
                folder.peeking.clear();
            }
        }
        if changed {
            self.bump_tabs_revision();
            self.mark_session_changed();
        }
    }

    /// Ends `folder`, leaving its tabs and subfolders where they are, one level up.
    pub(crate) fn ungroup_folder(&mut self, folder: FolderId) {
        let Some(index) = self
            .folders
            .iter()
            .position(|candidate| candidate.id == folder)
        else {
            return;
        };
        let section = self.folders[index].section;
        let parent = self.parent_of(Node::Folder(folder));
        let removed = self.folders.remove(index);
        let container = self.container_mut(section, parent);
        if let Some(at) = container
            .iter()
            .position(|node| *node == Node::Folder(folder))
        {
            container.splice(at..=at, removed.children);
        }
        self.folders_changed();
    }

    /// Removes `folder` and the folders inside it when none of them holds a tab.
    pub(crate) fn delete_empty_folder(&mut self, folder: FolderId) -> bool {
        if self.folder(folder).is_none() || self.folder_tabs(folder).next().is_some() {
            return false;
        }
        self.detach(Node::Folder(folder));
        self.relayout();
        self.bump_tabs_revision();
        self.mark_session_changed();
        true
    }

    /// Puts `tabs` at the end of `folder`, in their order.
    pub(crate) fn move_into_folder(&mut self, tabs: &[TabId], folder: FolderId) {
        let Some(section) = self.folder_section(folder) else {
            return;
        };
        if self.private && section != TabSection::Regular {
            return;
        }
        let mut moved = false;
        for tab in tabs {
            if self.tab(*tab).is_none() {
                continue;
            }
            self.detach(Node::Tab(*tab));
            if let Some(tab) = self.tab_mut(*tab) {
                tab.set_section(section);
            }
            self.container_mut(section, Some(folder))
                .push(Node::Tab(*tab));
            moved = true;
        }
        if moved {
            self.folders_changed();
        }
    }

    /// Takes `tabs` out of their folder, one level up, just past the folder, in their order.
    pub(crate) fn move_out_of_folder(&mut self, tabs: &[TabId]) {
        let mut previous: Option<(Node, FolderId)> = None;
        for &tab in tabs {
            let Some(folder) = self.parent_of(Node::Tab(tab)) else {
                continue;
            };
            let Some(section) = self.folder_section(folder) else {
                continue;
            };
            let parent = self.parent_of(Node::Folder(folder));
            let after = previous
                .filter(|(_, left)| *left == folder)
                .map_or(Node::Folder(folder), |(node, _)| node);
            self.detach(Node::Tab(tab));
            let container = self.container_mut(section, parent);
            let at = container
                .iter()
                .position(|node| *node == after)
                .map_or(container.len(), |at| at + 1);
            container.insert(at, Node::Tab(tab));
            previous = Some((Node::Tab(tab), folder));
        }
        if previous.is_some() {
            self.folders_changed();
        }
    }

    /// Orders `folder`'s own tabs by site or title. Its subfolders keep their places, and a split
    /// whose panes are all the folder's own tabs sorts by its first pane and lands together, in
    /// pane order.
    pub(crate) fn sort_folder(&mut self, folder: FolderId, sort: FolderSort) {
        let Some(children) = self.folder(folder).map(|folder| folder.children.clone()) else {
            return;
        };
        let own: Vec<TabId> = children
            .iter()
            .filter_map(|node| match node {
                Node::Tab(tab) => Some(*tab),
                Node::Folder(_) => None,
            })
            .collect();
        let slots: Vec<usize> = children
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(node, Node::Tab(_)))
            .map(|(slot, _)| slot)
            .collect();
        // A split is one unit, in pane order, only when every pane is the folder's own tab, as
        // the sidebar draws it; otherwise its panes sort alone.
        let mut units: Vec<Vec<TabId>> = Vec::new();
        for tab in &own {
            if units.iter().any(|unit| unit.contains(tab)) {
                continue;
            }
            let members = self.split_members(*tab);
            if members.iter().all(|member| own.contains(member)) {
                units.push(members);
            } else {
                units.push(vec![*tab]);
            }
        }
        let key = |tab: TabId| {
            let tab = self.tab(tab);
            let title = tab.map_or(String::new(), |tab| tab.display_title().to_lowercase());
            let url = tab.map_or(String::new(), |tab| tab.url.clone());
            match sort {
                FolderSort::Site => {
                    let host = PermissionStore::host(&url).unwrap_or_else(|| url.clone());
                    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
                    (host, title)
                }
                FolderSort::Title => (title, url),
            }
        };
        units.sort_by_cached_key(|unit| key(unit[0]));
        let mut sorted = children;
        for (slot, tab) in slots.into_iter().zip(units.into_iter().flatten()) {
            sorted[slot] = Node::Tab(tab);
        }
        if let Some(target) = self.folder_mut(folder)
            && target.children != sorted
        {
            target.children = sorted;
            self.folders_changed();
        }
    }

    /// Rebuilds folders and restores flat order from the tree after the window's tabs changed.
    /// Entries for closed tabs, tabs now in another section, missing folders, or a folder seen
    /// twice drop out; a folder left out of the tree, with what it holds, is forgotten. A tab the tree lacks joins
    /// the root just past where its flat neighbour before it sits, so new tabs keep their place
    /// and no tab is lost.
    pub(crate) fn relayout(&mut self) {
        let first = self.spaces.first();
        for tab in &mut self.tabs {
            if !self.spaces.contains(tab.space()) {
                tab.set_space(first);
            }
        }
        // Every space's roots are rebuilt together, so one that lost or gained a tab is
        // brought up to date wherever it is parked.
        let active = self.active_space;
        let mut roots = std::mem::take(&mut self.parked_roots);
        roots.insert(active, std::mem::take(&mut self.folder_roots));
        let space_ids: Vec<SpaceId> = self.spaces.all().iter().map(|space| space.id).collect();
        let mut pool: HashMap<FolderId, Folder> = std::mem::take(&mut self.folders)
            .into_iter()
            .map(|folder| (folder.id, folder))
            .collect();
        let mut kept_folders = Vec::new();
        let mut tracked = HashSet::new();
        for space in &space_ids {
            let live: HashMap<TabId, TabSection> = self
                .tabs
                .iter()
                .filter(|tab| tab.section() != TabSection::Favourite && tab.space() == *space)
                .map(|tab| (tab.id(), tab.section()))
                .collect();
            let space_roots = roots.entry(*space).or_default();
            for section in TREE_SECTIONS {
                let index = root_index(section).unwrap_or_default();
                let root = std::mem::take(&mut space_roots[index]);
                space_roots[index] = clean(
                    root,
                    section,
                    1,
                    &live,
                    &mut pool,
                    &mut tracked,
                    &mut kept_folders,
                );
            }
        }
        roots.retain(|space, _| space_ids.contains(space));
        self.folders = kept_folders;
        // A tab peeks only from the folders around it, so one that left or closed stops.
        for at in 0..self.folders.len() {
            let id = self.folders[at].id;
            let peeking = std::mem::take(&mut self.folders[at].peeking);
            let kept = peeking
                .into_iter()
                .filter(|tab| self.node_holds(Node::Folder(id), *tab))
                .collect();
            self.folders[at].peeking = kept;
        }

        let order: Vec<(TabId, TabSection, SpaceId)> = self
            .tabs
            .iter()
            .map(|tab| (tab.id(), tab.section(), tab.space()))
            .collect();
        for (position, (id, section, space)) in order.iter().enumerate() {
            let Some(root) = root_index(*section) else {
                continue;
            };
            if tracked.contains(id) {
                continue;
            }
            let previous = order[..position]
                .iter()
                .rev()
                .find(|(other, other_section, other_space)| {
                    other_section == section && other_space == space && tracked.contains(other)
                })
                .map(|(other, _, _)| *other);
            let space_roots = roots.entry(*space).or_default();
            let at = previous
                .and_then(|previous| {
                    space_roots[root]
                        .iter()
                        .position(|node| self.node_holds(*node, previous))
                })
                .map_or(0, |at| at + 1);
            space_roots[root].insert(at, Node::Tab(*id));
            tracked.insert(*id);
        }

        let mut tabs: HashMap<TabId, Tab> = std::mem::take(&mut self.tabs)
            .into_iter()
            .map(|tab| (tab.id(), tab))
            .collect();
        let mut flat: Vec<Tab> = order
            .iter()
            .filter(|(_, section, _)| *section == TabSection::Favourite)
            .filter_map(|(id, _, _)| tabs.remove(id))
            .map(|mut tab| {
                tab.set_folder(None);
                tab
            })
            .collect();
        // The active space comes first, then the others in switcher order.
        let ranked = std::iter::once(&active).chain(space_ids.iter().filter(|id| **id != active));
        for space in ranked {
            let Some(space_roots) = roots.get(space) else {
                continue;
            };
            for section in TREE_SECTIONS {
                let index = root_index(section).unwrap_or_default();
                self.flatten(&space_roots[index], None, &mut tabs, &mut flat);
            }
        }
        self.tabs = flat;
        self.folder_roots = roots.remove(&active).unwrap_or_default();
        self.parked_roots = roots;
    }

    /// [`Self::relayout`] for a window with no folders: the roots are just the flat list, so
    /// rebuilding them costs one pass and moves no tab. Callers keep the flat list in section
    /// order, and with no folder left every tab already has none.
    pub(super) fn sync_roots_without_folders(&mut self) {
        for root in &mut self.folder_roots {
            root.clear();
        }
        self.parked_roots.clear();
        for tab in &self.tabs {
            let Some(root) = root_index(tab.section()) else {
                continue;
            };
            let roots = if tab.space() == self.active_space {
                &mut self.folder_roots
            } else {
                self.parked_roots.entry(tab.space()).or_default()
            };
            roots[root].push(Node::Tab(tab.id()));
        }
    }

    fn flatten(
        &self,
        nodes: &[Node],
        folder: Option<FolderId>,
        tabs: &mut HashMap<TabId, Tab>,
        flat: &mut Vec<Tab>,
    ) {
        for node in nodes {
            match node {
                Node::Tab(id) => {
                    if let Some(mut tab) = tabs.remove(id) {
                        tab.set_folder(folder);
                        flat.push(tab);
                    }
                }
                Node::Folder(id) => {
                    if let Some(inner) = self.folder(*id) {
                        self.flatten(&inner.children, Some(*id), tabs, flat);
                    }
                }
            }
        }
    }

    fn node_holds(&self, node: Node, tab: TabId) -> bool {
        match node {
            Node::Tab(id) => id == tab,
            Node::Folder(folder) => self.folder(folder).is_some_and(|folder| {
                folder
                    .children
                    .iter()
                    .any(|child| self.node_holds(*child, tab))
            }),
        }
    }

    /// Rebuilds the folders of a restored session around its `restored` tabs, which must
    /// already be in session order. `keep_regular` is false when only pinned tabs came back.
    /// A tab named by two folders stays in the first; a folder whose parent is missing, later
    /// in the list, too deep, or in another section goes to the root; a folder's tabs that sit
    /// apart in flat order leave it after its first run, so flat order always survives.
    pub(crate) fn restore_folders(&mut self, saved: &[SavedFolder], keep_regular: bool) {
        let mut owner: HashMap<TabId, usize> = HashMap::new();
        for (index, folder) in saved.iter().enumerate() {
            for tab in &folder.tabs {
                if self
                    .tab(*tab)
                    .is_some_and(|tab| tab.section() != TabSection::Favourite)
                {
                    owner.entry(*tab).or_insert(index);
                }
            }
        }
        // A folder sits in the space its tabs do, else the one it was saved in, else the first.
        let first = self.spaces.first();
        let folder_space: Vec<SpaceId> = saved
            .iter()
            .enumerate()
            .map(|(index, folder)| {
                folder
                    .tabs
                    .iter()
                    .find(|tab| owner.get(tab) == Some(&index))
                    .and_then(|tab| self.tab(*tab))
                    .map(Tab::space)
                    .or_else(|| folder.space.filter(|space| self.spaces.contains(*space)))
                    .unwrap_or(first)
            })
            .collect();
        // `None` for a saved folder that is dropped.
        let mut kept: Vec<Option<Kept>> = Vec::new();
        for (index, folder) in saved.iter().enumerate() {
            let section = match folder.pinned {
                Some(true) => Some(TabSection::Pinned),
                Some(false) => Some(TabSection::Regular),
                None => folder
                    .tabs
                    .iter()
                    .find(|tab| owner.get(tab) == Some(&index))
                    .and_then(|tab| self.tab(*tab))
                    .map(Tab::section),
            };
            let section = section.filter(|section| {
                (keep_regular || *section != TabSection::Regular)
                    && !(self.private && *section != TabSection::Regular)
            });
            let entry = section.map(|section| {
                let parent = folder
                    .parent
                    .filter(|parent| *parent < index)
                    .and_then(|parent| kept[parent].map(|kept| (parent, kept)))
                    .filter(|(parent, (parent_section, _, _, depth))| {
                        *parent_section == section
                            && *depth < MAX_FOLDER_DEPTH
                            && folder_space[*parent] == folder_space[index]
                    });
                let depth = parent.map_or(1, |(_, (_, _, _, depth))| depth + 1);
                (
                    section,
                    parent.map(|(parent, _)| parent),
                    FolderId::next(),
                    depth,
                )
            });
            kept.push(entry);
        }
        let path = |index: usize| {
            let mut path = vec![index];
            while let Some((_, Some(parent), _, _)) = kept[*path.last().unwrap()] {
                path.push(parent);
            }
            path.reverse();
            path
        };

        let mut folders: Vec<Folder> = Vec::new();
        let mut all_roots: HashMap<SpaceId, [Vec<Node>; 2]> = HashMap::new();
        let mut opened = vec![false; saved.len()];
        let space_ids: Vec<SpaceId> = self.spaces.all().iter().map(|space| space.id).collect();
        for (space, section) in space_ids
            .iter()
            .flat_map(|space| TREE_SECTIONS.map(|section| (*space, section)))
        {
            let root = root_index(section).unwrap_or_default();
            let roots = all_roots.entry(space).or_default();
            let mut stack: Vec<usize> = Vec::new();
            let section_tabs: Vec<TabId> = self
                .tabs
                .iter()
                .filter(|tab| tab.section() == section && tab.space() == space)
                .map(Tab::id)
                .collect();
            for tab in section_tabs {
                let target = owner.get(&tab).copied().filter(|index| {
                    folder_space[*index] == space
                        && matches!(kept[*index], Some((kept, ..)) if kept == section)
                });
                let wanted = target.map(path).unwrap_or_default();
                let common = stack
                    .iter()
                    .zip(&wanted)
                    .take_while(|(open, wanted)| open == wanted)
                    .count();
                stack.truncate(common);
                for index in &wanted[common..] {
                    if opened[*index] {
                        break;
                    }
                    let (_, _, id, _) = kept[*index].expect("a kept folder");
                    opened[*index] = true;
                    folders.push(Folder {
                        id,
                        name: folder_name(&saved[*index].name),
                        collapsed: saved[*index].collapsed,
                        peeking: Vec::new(),
                        section,
                        children: Vec::new(),
                        icon: saved[*index].icon,
                        color: saved[*index].color,
                    });
                    push_child(
                        &mut folders,
                        &mut roots[root],
                        stack.last(),
                        &kept,
                        Node::Folder(id),
                    );
                    stack.push(*index);
                }
                push_child(
                    &mut folders,
                    &mut roots[root],
                    stack.last(),
                    &kept,
                    Node::Tab(tab),
                );
            }
        }
        for (index, entry) in kept.iter().enumerate() {
            let Some((section, parent, id, _)) = *entry else {
                continue;
            };
            if opened[index] {
                continue;
            }
            opened[index] = true;
            folders.push(Folder {
                id,
                name: folder_name(&saved[index].name),
                collapsed: saved[index].collapsed,
                peeking: Vec::new(),
                section,
                children: Vec::new(),
                icon: saved[index].icon,
                color: saved[index].color,
            });
            let root = root_index(section).unwrap_or_default();
            let container = match parent.and_then(|parent| kept[parent]) {
                Some((_, _, parent, _)) => {
                    &mut folders
                        .iter_mut()
                        .find(|folder| folder.id == parent)
                        .expect("a parent comes first")
                        .children
                }
                None => &mut all_roots.entry(folder_space[index]).or_default()[root],
            };
            let slot = saved[index]
                .slot
                .unwrap_or(container.len())
                .min(container.len());
            container.insert(slot, Node::Folder(id));
        }
        self.folders = folders;
        self.folder_roots = all_roots.remove(&self.active_space).unwrap_or_default();
        self.parked_roots = all_roots;
        self.relayout();
        self.bump_tabs_revision();
    }
}

/// Adds `node` to the folder at the top of a restore's open stack, or to the root.
fn push_child(
    folders: &mut [Folder],
    root: &mut Vec<Node>,
    top: Option<&usize>,
    kept: &[Option<Kept>],
    node: Node,
) {
    match top.and_then(|top| kept[*top]) {
        Some((_, _, id, _)) => {
            if let Some(folder) = folders.iter_mut().find(|folder| folder.id == id) {
                folder.children.push(node);
            }
        }
        None => root.push(node),
    }
}

/// Keeps the entries of `nodes` that still belong in `section` at `depth`, moving each kept
/// folder from `pool` to `kept` so none is visited twice.
fn clean(
    nodes: Vec<Node>,
    section: TabSection,
    depth: usize,
    live: &HashMap<TabId, TabSection>,
    pool: &mut HashMap<FolderId, Folder>,
    tracked: &mut HashSet<TabId>,
    kept: &mut Vec<Folder>,
) -> Vec<Node> {
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        match node {
            Node::Tab(id) => {
                if live.get(&id) == Some(&section) && tracked.insert(id) {
                    out.push(node);
                }
            }
            Node::Folder(id) => {
                let Some(mut folder) = pool.remove(&id) else {
                    continue;
                };
                if folder.section != section || depth > MAX_FOLDER_DEPTH {
                    continue;
                }
                let children = std::mem::take(&mut folder.children);
                let slot = kept.len();
                kept.push(folder);
                let children = clean(children, section, depth + 1, live, pool, tracked, kept);
                kept[slot].children = children;
                out.push(node);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Browser, Node};
    use crate::tab::{FolderId, Tab, TabId, TabSection};

    fn browser(count: usize) -> (Browser, Vec<TabId>) {
        let mut browser = Browser::default();
        let tabs = (0..count)
            .map(|index| browser.open_tab(&format!("{index}.example")).unwrap())
            .collect();
        (browser, tabs)
    }

    fn ids(browser: &Browser) -> Vec<TabId> {
        browser.tabs().iter().map(Tab::id).collect()
    }

    fn order(browser: &Browser) -> Vec<(TabId, Option<FolderId>)> {
        browser
            .tabs()
            .iter()
            .map(|tab| (tab.id(), tab.folder()))
            .collect()
    }

    /// Without folders, each section's root is exactly its flat tabs.
    fn assert_roots_match_flat(browser: &Browser) {
        for section in super::TREE_SECTIONS {
            let flat: Vec<_> = browser
                .section_tabs(section)
                .map(|tab| Node::Tab(tab.id()))
                .collect();
            assert_eq!(browser.section_root(section), flat);
        }
        assert!(browser.tabs().iter().all(|tab| tab.folder().is_none()));
    }

    #[test]
    fn a_new_folder_holds_a_split_where_its_first_tab_was() {
        let (mut browser, tabs) = browser(4);
        let folder = browser
            .create_folder(&[tabs[1], tabs[2]], "  Work  ")
            .unwrap();
        assert_eq!(browser.folder(folder).unwrap().name, "Work");
        assert_eq!(
            order(&browser),
            [
                (tabs[0], None),
                (tabs[1], Some(folder)),
                (tabs[2], Some(folder)),
                (tabs[3], None)
            ]
        );
        assert!(browser.create_folder(&[TabId::next()], "x").is_none());
        assert_eq!(browser.folders().len(), 1);
    }

    #[test]
    fn moves_inside_a_section_keep_membership_and_stay_in_the_folder() {
        let (mut browser, tabs) = browser(5);
        let folder = browser.create_folder(&[tabs[1]], "").unwrap();
        browser.move_into_folder(&[tabs[2]], folder);
        assert_eq!(
            browser.folder(folder).unwrap().name,
            super::DEFAULT_FOLDER_NAME
        );

        // Asked for the end of the list, the member stops at its folder's end.
        browser
            .move_tab_to(tabs[1], TabSection::Regular, 4)
            .unwrap();
        assert_eq!(ids(&browser), [tabs[0], tabs[2], tabs[1], tabs[3], tabs[4]]);
        assert_eq!(browser.tab(tabs[1]).unwrap().folder(), Some(folder));

        // A tab outside asked into the middle of the folder lands at an edge, here the start.
        browser
            .move_tab_to(tabs[4], TabSection::Regular, 2)
            .unwrap();
        assert_eq!(ids(&browser), [tabs[0], tabs[4], tabs[2], tabs[1], tabs[3]]);
        assert_eq!(browser.tab(tabs[4]).unwrap().folder(), None);
    }

    #[test]
    fn a_membership_change_at_the_same_place_still_applies() {
        let (mut browser, tabs) = browser(3);
        let folder = browser.create_folder(&[tabs[1]], "F").unwrap();
        let revision = browser.session_revision();
        // Index 2 is just past the folder: joining it there keeps the same flat order.
        browser
            .place_tab(tabs[2], TabSection::Regular, 2, Some(folder))
            .unwrap();
        assert_eq!(browser.tab(tabs[2]).unwrap().folder(), Some(folder));
        assert_eq!(ids(&browser), tabs);
        assert_ne!(browser.session_revision(), revision);
        browser
            .place_tab(tabs[2], TabSection::Regular, 2, None)
            .unwrap();
        assert_eq!(browser.tab(tabs[2]).unwrap().folder(), None);
        assert_eq!(ids(&browser), tabs);
    }

    #[test]
    fn leaving_the_section_ends_membership_and_favourites_join_no_folder() {
        let (mut browser, tabs) = browser(3);
        let folder = browser.create_folder(&[tabs[0], tabs[1]], "F").unwrap();
        browser.move_tab_to(tabs[0], TabSection::Pinned, 0).unwrap();
        assert_eq!(browser.tab(tabs[0]).unwrap().folder(), None);
        // A pinned tab cannot join a regular folder.
        browser
            .place_tab(tabs[0], TabSection::Pinned, 0, Some(folder))
            .unwrap();
        assert_eq!(browser.tab(tabs[0]).unwrap().folder(), None);
        // Nor can a favourite join any folder; the pinned folder it left stays, empty.
        let pinned = browser.create_folder(&[tabs[0]], "P").unwrap();
        browser
            .place_tab(tabs[0], TabSection::Favourite, 0, Some(pinned))
            .unwrap();
        assert_eq!(browser.tab(tabs[0]).unwrap().folder(), None);
        assert_eq!(browser.folder_tabs(pinned).count(), 0);
        assert_eq!(ids(&browser), [tabs[0], tabs[1], tabs[2]]);

        // Back out of favourites, it lands where asked and the folders keep their tabs.
        browser
            .move_tab_to(tabs[0], TabSection::Regular, 2)
            .unwrap();
        assert_eq!(ids(&browser), [tabs[1], tabs[2], tabs[0]]);
        assert_eq!(browser.folder_tabs(folder).count(), 1);
    }

    #[test]
    fn tabs_opened_from_a_regular_folder_join_it_but_not_from_a_pinned_one() {
        let (mut browser, tabs) = browser(3);
        let folder = browser.create_folder(&[tabs[0]], "F").unwrap();
        let copy = browser.duplicate_tab(tabs[0]).unwrap();
        assert_eq!(ids(&browser), [tabs[0], copy, tabs[1], tabs[2]]);
        assert_eq!(browser.tab(copy).unwrap().folder(), Some(folder));

        browser.move_tab_to(tabs[1], TabSection::Pinned, 0).unwrap();
        browser.create_folder(&[tabs[1]], "P").unwrap();
        let copy = browser.duplicate_tab(tabs[1]).unwrap();
        assert_eq!(browser.tab(copy).unwrap().section(), TabSection::Regular);
        assert_eq!(browser.tab(copy).unwrap().folder(), None);
        assert_eq!(browser.tabs().last().unwrap().id(), copy);
    }

    #[test]
    fn a_new_tab_after_a_folder_lands_past_it_at_the_root() {
        let (mut browser, tabs) = browser(2);
        let folder = browser.create_folder(&[tabs[1]], "F").unwrap();
        let fresh = browser.open_tab("fresh.example").unwrap();
        assert_eq!(ids(&browser), [tabs[0], tabs[1], fresh]);
        assert_eq!(browser.tab(fresh).unwrap().folder(), None);
        assert_eq!(
            browser.section_root(TabSection::Regular),
            [Node::Tab(tabs[0]), Node::Folder(folder), Node::Tab(fresh)]
        );
    }

    #[test]
    fn a_tab_from_another_window_lands_past_the_folder_before_it() {
        let (mut source, from) = browser(1);
        let (mut destination, tabs) = browser(3);
        let folder = destination.create_folder(&tabs, "F").unwrap();
        source
            .hand_over_tab(&mut destination, from[0], TabSection::Regular, 1)
            .unwrap();
        assert_eq!(ids(&destination), [tabs[0], tabs[1], tabs[2], from[0]]);
        assert_eq!(destination.tab(from[0]).unwrap().folder(), None);
        assert_eq!(destination.folder_tabs(folder).count(), 3);
        assert_roots_match_flat(&source);
    }

    #[test]
    fn sorting_keeps_a_scattered_split_whole_but_not_one_crossing_folders() {
        use super::FolderSort;
        let (mut browser, tabs) = browser(3);
        let [a, b, c] = [tabs[0], tabs[1], tabs[2]];
        for (tab, title) in [(a, "c"), (b, "b"), (c, "a")] {
            browser.tab_mut(tab).unwrap().title = title.to_owned();
        }
        let folder = browser.create_folder(&tabs, "F").unwrap();
        let sub = browser
            .create_empty_folder(TabSection::Regular, Some(folder), "Sub")
            .unwrap();
        assert!(browser.move_folder(sub, Some(folder), 1));
        browser.activate_tab(a);
        browser.place_split(a, 0);
        browser.place_split(c, 1);
        let children = |browser: &Browser| browser.folder(folder).unwrap().children.clone();
        assert_eq!(
            children(&browser),
            [Node::Tab(a), Node::Folder(sub), Node::Tab(b), Node::Tab(c)]
        );

        browser.sort_folder(folder, FolderSort::Title);
        assert_eq!(
            children(&browser),
            [Node::Tab(b), Node::Folder(sub), Node::Tab(a), Node::Tab(c)],
            "the split sorts by its first pane and lands in pane order"
        );

        browser.move_into_folder(&[c], sub);
        browser.sort_folder(folder, FolderSort::Title);
        assert_eq!(
            children(&browser),
            [Node::Tab(b), Node::Folder(sub), Node::Tab(a)],
            "a split crossing folders sorts pane by pane"
        );
    }

    #[test]
    fn duplicating_copies_the_tree_after_itself_as_new_deferred_tabs() {
        let (mut browser, tabs) = browser(4);
        browser.activate_tab(tabs[3]);
        browser.tab_mut(tabs[1]).unwrap().title = "One".to_owned();
        let folder = browser.create_folder(&tabs[1..3], "Work").unwrap();
        let sub = browser
            .create_empty_folder(TabSection::Regular, Some(folder), "Sub")
            .unwrap();
        let empty = browser
            .create_empty_folder(TabSection::Regular, Some(sub), "Empty")
            .unwrap();
        browser.move_into_folder(&[tabs[2]], sub);
        browser.set_folder_collapsed(folder, true);

        let (copy, _) = browser.duplicate_folder(folder).unwrap();
        assert_eq!(
            browser.section_root(TabSection::Regular),
            [
                Node::Tab(tabs[0]),
                Node::Folder(folder),
                Node::Folder(copy),
                Node::Tab(tabs[3])
            ]
        );
        let copied = browser.folder(copy).unwrap().clone();
        assert_eq!((copied.name.as_str(), copied.collapsed), ("Work", true));
        let [Node::Tab(one), Node::Folder(copied_sub)] = copied.children[..] else {
            panic!(
                "the copy keeps the original's entries: {:?}",
                copied.children
            );
        };
        let copied_sub = browser.folder(copied_sub).unwrap().clone();
        assert_eq!(copied_sub.name, "Sub");
        assert_ne!(copied_sub.id, sub);
        let [Node::Folder(copied_empty), Node::Tab(two)] = copied_sub.children[..] else {
            panic!("the subfolder keeps its entries: {:?}", copied_sub.children);
        };
        assert_ne!(copied_empty, empty);
        assert!(browser.folder(copied_empty).unwrap().children.is_empty());

        assert!(!tabs.contains(&one) && !tabs.contains(&two));
        for (copy, original) in [(one, tabs[1]), (two, tabs[2])] {
            let copy = browser.tab(copy).unwrap();
            assert_eq!(copy.url, browser.tab(original).unwrap().url);
            assert!(copy.engine.deferred_load && !copy.engine.opened);
        }
        assert_eq!(browser.tab(one).unwrap().title, "One");
        assert_eq!(browser.active_tab().map(Tab::id), Some(tabs[3]));
        assert_eq!(browser.tabs().len(), 6);
    }

    #[test]
    fn a_duplicated_pinned_folder_keeps_each_tabs_pinned_page() {
        let (mut browser, tabs) = browser(1);
        browser.move_tab_to(tabs[0], TabSection::Pinned, 0).unwrap();
        let home = browser.tab(tabs[0]).unwrap().url.clone();
        browser.tab_mut(tabs[0]).unwrap().url = "https://moved.example/".to_owned();
        let folder = browser.create_folder(&tabs, "Pins").unwrap();

        let (copy, _) = browser.duplicate_folder(folder).unwrap();
        let [Node::Tab(tab)] = browser.folder(copy).unwrap().children[..] else {
            panic!("the copy holds one tab");
        };
        let tab = browser.tab(tab).unwrap();
        assert_eq!(tab.section(), TabSection::Pinned);
        assert_eq!(tab.url, "https://moved.example/");
        assert_eq!(
            tab.pinned_page().map(|page| page.url.as_str()),
            Some(home.as_str())
        );
    }

    #[test]
    fn duplicating_copies_only_splits_wholly_inside_the_folder() {
        let (mut browser, tabs) = browser(4);
        let [a, b, c, d] = [tabs[0], tabs[1], tabs[2], tabs[3]];
        let split = |tabs: &[TabId]| crate::browser::split::Split::of(tabs, 0.3).unwrap();
        browser.parked_splits.push(split(&[b, a]));
        browser.split = Some(split(&[c, d]));
        browser.activate_tab(c);
        let folder = browser.create_folder(&[a, b, c], "F").unwrap();
        let splits = browser.splits().count();

        let (copy, _) = browser.duplicate_folder(folder).unwrap();
        let copies: Vec<TabId> = browser.folder_tabs(copy).map(Tab::id).collect();
        assert_eq!(browser.splits().count(), splits + 1);
        assert_eq!(browser.split_members(copies[0]), [copies[1], copies[0]]);
        let copied = browser.splits().last().unwrap();
        assert_eq!(copied.dividers[0], 0.3);
        assert_eq!(browser.split_members(copies[2]), [copies[2]]);
        assert_eq!(browser.active_tab().map(Tab::id), Some(c));
        assert_eq!(browser.split_members(c), [c, d]);
    }

    #[test]
    fn duplicating_never_copies_an_empty_pane_or_a_one_tab_split() {
        use crate::browser::split::{MAX_PANES, Split};
        let (mut browser, tabs) = browser(4);
        let [a, b, c, d] = [tabs[0], tabs[1], tabs[2], tabs[3]];
        let with_picker = |members: &[TabId]| {
            let mut panes = [None; MAX_PANES];
            for (pane, tab) in panes.iter_mut().zip(members) {
                *pane = Some(*tab);
            }
            Split {
                panes,
                pane_count: members.len() + 1,
                dividers: std::array::from_fn(|i| if i == 0 { 0.4 } else { 0.0 }),
                rows: None,
            }
        };
        browser.split = Some(with_picker(&[a]));
        browser.parked_splits.push(with_picker(&[b, c]));
        browser.activate_tab(a);
        let folder = browser.create_folder(&[a, b, c, d], "F").unwrap();
        let parked = browser.parked_splits.len();

        let (copy, _) = browser.duplicate_folder(folder).unwrap();
        let copies: Vec<TabId> = browser.folder_tabs(copy).map(Tab::id).collect();
        assert_eq!(browser.parked_splits.len(), parked + 1);
        let copied = browser.parked_splits.last().unwrap();
        assert_eq!(copied.panes(), [Some(copies[1]), Some(copies[2])]);
        assert_eq!(copied.dividers[0], 0.4);
        assert_eq!(browser.split_members(copies[0]), [copies[0]]);
        assert!(
            browser
                .splits()
                .filter(|split| split.tabs().any(|tab| copies.contains(&tab)))
                .all(|split| split.tabs().count() >= 2 && split.panes().iter().all(Option::is_some))
        );
    }

    #[test]
    fn a_duplicate_leaves_out_only_the_tab_it_cannot_copy() {
        let (mut browser, tabs) = browser(3);
        browser.activate_tab(tabs[2]);
        let folder = browser.create_folder(&tabs[..2], "F").unwrap();
        browser.tab_mut(tabs[1]).unwrap().url = "blob:https://a.example/1".into();

        let (copy, left) = browser.duplicate_folder(folder).unwrap();
        assert_eq!(left, 1);
        let copied: Vec<String> = browser
            .folder_tabs(copy)
            .map(|tab| tab.url.clone())
            .collect();
        assert_eq!(copied, [browser.tab(tabs[0]).unwrap().url.clone()]);
        assert_eq!(browser.active_tab().map(Tab::id), Some(tabs[2]));
    }

    #[test]
    fn a_window_showing_no_tab_still_shows_none_after_a_duplicate() {
        let (mut browser, tabs) = browser(2);
        let folder = browser.create_folder(&tabs, "F").unwrap();
        browser.show_no_tab();
        let (copy, _) = browser.duplicate_folder(folder).unwrap();
        assert!(browser.active_tab().is_none());
        assert_eq!(browser.folder_tabs(copy).count(), 2);
    }

    #[test]
    fn without_folders_the_roots_follow_every_open_close_and_move() {
        let (mut browser, tabs) = browser(4);
        assert_roots_match_flat(&browser);
        browser.move_tab_to(tabs[2], TabSection::Pinned, 0).unwrap();
        browser
            .move_tab_to(tabs[3], TabSection::Favourite, 0)
            .unwrap();
        browser
            .move_tab_to(tabs[0], TabSection::Regular, 1)
            .unwrap();
        let fresh = browser.open_tab("fresh.example").unwrap();
        let copy = browser.duplicate_tab(tabs[2]).unwrap();
        browser.close_tab(tabs[1]);
        assert_eq!(ids(&browser), [tabs[3], tabs[2], tabs[0], fresh, copy]);
        assert_roots_match_flat(&browser);

        // A tab moved within the flat order stays there when the next one opens.
        browser.move_tab_to(copy, TabSection::Regular, 0).unwrap();
        let last = browser.open_tab("last.example").unwrap();
        assert_eq!(
            ids(&browser),
            [tabs[3], tabs[2], copy, tabs[0], fresh, last]
        );
        assert_roots_match_flat(&browser);
    }

    #[test]
    fn ungrouping_the_last_folder_leaves_a_plain_tree() {
        let (mut browser, tabs) = browser(3);
        let folder = browser.create_folder(&[tabs[0], tabs[1]], "F").unwrap();
        browser.ungroup_folder(folder);
        assert!(browser.folders().is_empty());
        assert_roots_match_flat(&browser);
        let fresh = browser.open_tab("fresh.example").unwrap();
        browser.move_tab_to(fresh, TabSection::Regular, 1).unwrap();
        assert_eq!(ids(&browser), [tabs[0], fresh, tabs[1], tabs[2]]);
        assert_roots_match_flat(&browser);
    }
}
