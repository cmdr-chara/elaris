// SPDX-License-Identifier: GPL-3.0-only

//! Per-frame view helpers: the displayed order of each section and the floating drag visual.

use crate::browser::folders::{Line, LineKind};
use crate::tab::{Tab, TabSection};

use super::outline;
use super::state::{Gesture, TabDragState};
use super::types::{DragVisual, PreviewItem, PreviewRow, RowKind, TabDropTarget};

/// The slot row for `item` where `target` lands in `lines`, and the position it goes in: at its
/// exact slot, or before the tab its index names.
fn slot_row(lines: &[Line], target: TabDropTarget, item: PreviewItem) -> (usize, PreviewRow) {
    let (at, depth) = match target.slot {
        Some(slot) => (
            outline::position(lines, target.folder, slot),
            outline::inner_depth(lines, target.folder),
        ),
        None => {
            let at = lines
                .iter()
                .enumerate()
                .filter(|(_, line)| matches!(line.kind, LineKind::Tab(_)))
                .nth(target.index)
                .map_or(lines.len(), |(at, _)| at);
            (at, lines.get(at).map_or(0, |line| line.depth))
        }
    };
    let row = PreviewRow {
        kind: RowKind::Item(item),
        depth,
        hidden: false,
    };
    (at, row)
}

impl TabDragState {
    /// The displayed order for a sidebar section, with distinct source and destination slots.
    pub(crate) fn preview_items(&self, tabs: &[Tab], section: TabSection) -> Vec<PreviewItem> {
        let mut items: Vec<_> = tabs
            .iter()
            .filter(|tab| tab.section() == section)
            .map(|tab| PreviewItem::Tab(tab.id()))
            .collect();
        let Some(Gesture::Dragging(dragging)) = &self.gesture else {
            if self.outside
                && let Some(settling) = &self.settling
            {
                items.retain(|item| *item != PreviewItem::Tab(settling.tab));
            }
            if let Some((id, target)) = self
                .incoming
                .filter(|(_, target)| target.section == section)
            {
                items.insert(
                    target.index.min(items.len()),
                    PreviewItem::DropSlot(id, false),
                );
            }
            return items;
        };
        if dragging.pressed.source.section == section {
            items.retain(|item| {
                !matches!(item, PreviewItem::Tab(id) if dragging.pressed.members.contains(id))
            });
        }
        if self.outside {
            return items;
        }
        let target = dragging.target.filter(|_| dragging.valid);
        if dragging.pressed.source.section == section {
            let moving_within_section = target.is_some_and(|target| target.section == section);
            let slot = if moving_within_section {
                target.expect("checked target").index
            } else {
                dragging.pressed.source.index
            };
            let item = if moving_within_section {
                PreviewItem::DropSlot(dragging.pressed.tab, true)
            } else {
                PreviewItem::SourceSlot(dragging.pressed.tab)
            };
            items.insert(slot.min(items.len()), item);
        } else if let Some(target) = target.filter(|target| target.section == section) {
            items.insert(
                target.index.min(items.len()),
                PreviewItem::DropSlot(dragging.pressed.tab, false),
            );
        }
        items
    }

    /// The displayed rows of a pinned or regular list: `lines`, its folder outline, without what
    /// is dragged, plus distinct source and destination slots.
    pub(crate) fn preview_rows(&self, section: TabSection, lines: &[Line]) -> Vec<PreviewRow> {
        let mut lines = lines.to_vec();
        let slot = match &self.gesture {
            Some(Gesture::Dragging(dragging)) => {
                let pressed = &dragging.pressed;
                let same = pressed.source.section == section;
                if same {
                    lines = outline::prune(&lines, &pressed.members, pressed.folder);
                }
                let target = dragging
                    .shown
                    .filter(|target| dragging.valid && target.section == section);
                match target {
                    _ if self.outside => None,
                    // Keep the held row in place while the header alone marks the drop.
                    Some(target) if dragging.header.is_some() => {
                        same.then_some((target, PreviewItem::SourceSlot(pressed.tab)))
                    }
                    Some(target) => Some((target, PreviewItem::DropSlot(pressed.tab, same))),
                    None if same => Some((pressed.source, PreviewItem::SourceSlot(pressed.tab))),
                    None => None,
                }
            }
            None | Some(Gesture::Pressed(_)) => {
                if self.outside
                    && let Some(settling) = &self.settling
                {
                    lines.retain(|line| line.kind != LineKind::Tab(settling.tab));
                }
                self.incoming
                    .filter(|(_, target)| target.section == section)
                    .map(|(id, target)| (target, PreviewItem::DropSlot(id, false)))
            }
        };
        let mut rows: Vec<PreviewRow> = lines
            .iter()
            .map(|line| PreviewRow {
                kind: match line.kind {
                    LineKind::Header(folder) => RowKind::Header(folder),
                    LineKind::Tab(tab) => RowKind::Item(PreviewItem::Tab(tab)),
                },
                depth: line.depth,
                hidden: line.hidden,
            })
            .collect();
        if let Some((target, item)) = slot {
            let (at, row) = slot_row(&lines, target, item);
            rows.insert(at, row);
        }
        rows
    }

    /// The tab card the native overlay draws past the window edge. A folder drag has none: its
    /// inline preview stays, since a folder can't move to another window.
    #[cfg(target_os = "macos")]
    pub(crate) fn dragged_card(&self) -> Option<(DragVisual, [f32; 2])> {
        let Some(Gesture::Dragging(drag)) = &self.gesture else {
            return None;
        };
        if drag.pressed.folder.is_some() {
            return None;
        }
        Some((self.visual()?, drag.pressed.grab))
    }

    pub(crate) fn visual(&self) -> Option<DragVisual> {
        match &self.gesture {
            Some(Gesture::Dragging(dragging)) => Some(DragVisual {
                tab: dragging.pressed.tab,
                section: dragging.pressed.source.section,
                to: [
                    dragging.pressed.pointer[0] - dragging.pressed.grab[0],
                    dragging.pressed.pointer[1] - dragging.pressed.grab[1],
                ],
                to_size: dragging.pressed.size,
                settling: false,
            }),
            _ => self.settling.as_ref().map(|settling| DragVisual {
                tab: settling.tab,
                section: if settling.start_pending {
                    settling.source_section
                } else {
                    settling.target_section
                },
                to: if settling.start_pending {
                    settling.from
                } else {
                    settling.to
                },
                to_size: if settling.start_pending {
                    settling.from_size
                } else {
                    settling.to_size
                },
                settling: !settling.start_pending,
            }),
        }
    }
}
