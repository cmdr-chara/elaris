// SPDX-License-Identifier: GPL-3.0-only

//! Folder snapshots: a folder's subtree, its place and what its tabs show, enough to build it
//! again from new tabs. Duplicate Folder builds one just past the original, and Delete Folder
//! keeps one for its Undo, so both share one way of copying folders.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Folder, MAX_FOLDER_DEPTH, Node};
use crate::browser::Browser;
use crate::browser::split::{MAX_PANES, Split};
use crate::tab::{FolderId, TabId, TabSection};
use elaris_session::{PinnedPage, SessionFavicon};

/// What a folder's tab shows: enough for a new tab to load the same page once shown.
#[derive(Clone)]
struct TabCopy {
    url: String,
    title: String,
    favicon: Option<Arc<SessionFavicon>>,
    pinned: Option<PinnedPage>,
    custom_title: Option<String>,
}

/// A copy of a folder, taken by [`Browser::snapshot_folder`]. It names the original tabs and
/// folders, which may be gone by the time it is built again.
#[derive(Clone)]
pub(crate) struct FolderSnapshot {
    section: TabSection,
    parent: Option<FolderId>,
    /// The folder's entry index in `parent`, or in the section's root.
    slot: usize,
    root: FolderId,
    /// The folder and every folder inside it.
    folders: Vec<Folder>,
    /// The tabs inside, in sidebar order.
    tabs: Vec<(TabId, TabCopy)>,
    /// Splits whose tabs all sit inside, without empty panes.
    splits: Vec<Split>,
    /// The active tab, when it was inside.
    active: Option<TabId>,
}

impl FolderSnapshot {
    pub(crate) fn name(&self) -> &str {
        self.folders
            .iter()
            .find(|folder| folder.id == self.root)
            .map_or("", |folder| folder.name.as_str())
    }

    /// This snapshot without `tabs`, and without the splits they were in.
    pub(crate) fn without(&self, tabs: &[TabId]) -> Self {
        let mut snapshot = self.clone();
        snapshot.tabs.retain(|(tab, _)| !tabs.contains(tab));
        snapshot
            .splits
            .retain(|split| !split.tabs().any(|tab| tabs.contains(&tab)));
        snapshot.active = snapshot.active.filter(|tab| !tabs.contains(tab));
        snapshot
    }

    pub(crate) fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The tab that was active, when it was inside the folder.
    pub(crate) fn active(&self) -> Option<TabId> {
        self.active
    }

    fn height(&self, folder: FolderId) -> usize {
        1 + self
            .folders
            .iter()
            .find(|candidate| candidate.id == folder)
            .map_or(0, |folder| {
                folder
                    .children
                    .iter()
                    .filter_map(|child| match child {
                        Node::Folder(inner) => Some(self.height(*inner)),
                        Node::Tab(_) => None,
                    })
                    .max()
                    .unwrap_or(0)
            })
    }
}

impl Browser {
    /// Copies `folder`'s subtree, place, tabs and the splits wholly inside it. A split with a
    /// tab outside, or one left with a single tab once its empty panes go, is not copied.
    pub(crate) fn snapshot_folder(&self, folder: FolderId) -> Option<FolderSnapshot> {
        let section = self.folder_section(folder)?;
        let parent = self.parent_of(Node::Folder(folder));
        let slot = self
            .container(section, parent)
            .iter()
            .position(|node| *node == Node::Folder(folder))?;
        let folders = self
            .folders
            .iter()
            .filter(|candidate| self.folder_within(candidate.id, folder))
            .cloned()
            .collect();
        let tabs: Vec<(TabId, TabCopy)> = self
            .folder_tabs(folder)
            .map(|tab| {
                let copy = TabCopy {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    favicon: tab.favicon_data.clone(),
                    pinned: tab.pinned_page().cloned(),
                    custom_title: tab.custom_title().map(str::to_owned),
                };
                (tab.id(), copy)
            })
            .collect();
        let inside = |tab: TabId| tabs.iter().any(|(id, _)| *id == tab);
        let splits = self
            .splits()
            .filter_map(|split| split.compacted(None))
            .filter(|split| split.tabs().all(inside))
            .collect();
        let active = self.selection.active().filter(|tab| inside(*tab));
        Some(FolderSnapshot {
            section,
            parent,
            slot,
            root: folder,
            folders,
            tabs,
            splits,
            active,
        })
    }

    /// Duplicate Folder: builds `folder`'s snapshot just past it. Returns the copy and how many
    /// tabs it could not copy.
    pub(crate) fn duplicate_folder(&mut self, folder: FolderId) -> Option<(FolderId, usize)> {
        let mut snapshot = self.snapshot_folder(folder)?;
        snapshot.slot += 1;
        let (id, copies) = self.build_folder(&snapshot)?;
        Some((id, snapshot.tabs.len() - copies.len()))
    }

    /// Builds `snapshot` again from new tabs that load only once shown, so the active tab stays,
    /// and returns the new folder with each original tab's copy. The folder lands at its saved
    /// slot when its parent is still open and deep enough room is left, else at the end of the
    /// section's root. Copied splits come back parked. A tab whose address cannot load again,
    /// such as a `blob:` URL, is left out, along with any split it was in.
    pub(crate) fn build_folder(
        &mut self,
        snapshot: &FolderSnapshot,
    ) -> Option<(FolderId, HashMap<TabId, TabId>)> {
        let section = snapshot.section;
        if self.private && section != TabSection::Regular {
            return None;
        }
        let active = self.selection.active();
        let mut copies: HashMap<TabId, TabId> = HashMap::new();
        for (original, copy) in &snapshot.tabs {
            let Ok(tab) = self.restore_tab_in_section(&copy.url, &copy.title, true, section) else {
                continue;
            };
            if let Some(tab) = self.tab_mut(tab) {
                tab.set_favicon(copy.favicon.clone());
                tab.set_pinned_page(copy.pinned.clone());
                tab.set_custom_title(copy.custom_title.as_deref());
            }
            copies.insert(*original, tab);
        }
        // A window showing no tab makes the first new tab active; it stays showing none.
        if active.is_none() {
            for &copy in copies.values() {
                self.selection.remove(copy);
            }
        }
        for copy in copies.values() {
            self.detach(Node::Tab(*copy));
        }
        let id = self.build_folder_tree(snapshot, snapshot.root, &copies);
        let parent = snapshot.parent.filter(|parent| {
            self.folder_section(*parent) == Some(section)
                && self.folder_space(*parent) == self.active_space()
                && self.folder_depth(*parent) + snapshot.height(snapshot.root) <= MAX_FOLDER_DEPTH
        });
        let container = self.container_mut(section, parent);
        let slot = if parent == snapshot.parent {
            snapshot.slot.min(container.len())
        } else {
            container.len()
        };
        container.insert(slot, Node::Folder(id));
        // Maximum panes may have dropped since the close. Panes past it stay where the folder
        // put them, as plain tabs.
        let limit = self.split_view_limit.min(MAX_PANES);
        self.parked_splits
            .extend(snapshot.splits.iter().filter_map(|split| {
                let mut split = *split;
                for pane in split.panes.iter_mut().flatten() {
                    *pane = *copies.get(pane)?;
                }
                split.trimmed(limit).0
            }));
        self.folders_changed();
        Some((id, copies))
    }

    /// Adds `folder` from `snapshot`, with its subfolders, outside the tree, its tabs swapped for
    /// their `copies`, and returns the new folder.
    fn build_folder_tree(
        &mut self,
        snapshot: &FolderSnapshot,
        folder: FolderId,
        copies: &HashMap<TabId, TabId>,
    ) -> FolderId {
        let source = snapshot
            .folders
            .iter()
            .find(|candidate| candidate.id == folder)
            .cloned()
            .expect("a snapshot holds every folder its tree names");
        let mut children = Vec::with_capacity(source.children.len());
        for child in source.children {
            match child {
                Node::Tab(tab) => children.extend(copies.get(&tab).map(|copy| Node::Tab(*copy))),
                Node::Folder(inner) => {
                    children.push(Node::Folder(
                        self.build_folder_tree(snapshot, inner, copies),
                    ));
                }
            }
        }
        let id = FolderId::next();
        self.folders.push(Folder {
            id,
            children,
            peeking: Vec::new(),
            ..source
        });
        id
    }
}
