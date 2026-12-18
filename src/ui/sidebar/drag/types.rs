// SPDX-License-Identifier: GPL-3.0-only

//! Drop targets, preview slots, and move results shared by the tab drags.

use crate::tab::{FolderId, TabId, TabSection};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TabDropTarget {
    pub(crate) section: TabSection,
    /// Counts the section's tabs other than the dragged ones.
    pub(crate) index: usize,
    /// The folder the dropped tabs join, or none.
    pub(crate) folder: Option<FolderId>,
    /// The exact entry slot in `folder`, or the root, counted without the dragged entries. The
    /// strip and the favourites leave it out and place by `index`.
    pub(crate) slot: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PreviewItem {
    Tab(TabId),
    SourceSlot(TabId),
    DropSlot(TabId, bool),
}

/// A row of a pinned or regular list as a drag shows it: a folder header or a tab or slot,
/// `depth` folders deep. Hidden rows sit in collapsed folders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreviewRow {
    pub(crate) kind: RowKind,
    pub(crate) depth: usize,
    pub(crate) hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowKind {
    Header(FolderId),
    Item(PreviewItem),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct DragVisual {
    pub(crate) tab: TabId,
    pub(crate) section: TabSection,
    pub(crate) to: [f32; 2],
    pub(crate) to_size: [f32; 2],
    pub(crate) settling: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MoveResult {
    NoChange,
    PreviewChanged,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drop {
    pub(crate) tabs: Vec<TabId>,
    pub(crate) target: TabDropTarget,
    /// The folder dragged whole by its header, whose tabs are `tabs`.
    pub(crate) folder: Option<FolderId>,
}
