// SPDX-License-Identifier: GPL-3.0-only

//! Pointer gestures: pressing a tab, crossing the drag threshold, and settling on release or cancel.
use crate::platform::haptics::{self, Haptic};

use crate::browser::folders::{Line, LineKind};
use crate::tab::{FolderId, Tab, TabId, TabSection};

use super::geometry::{contains, past_drag_threshold};
use super::outline;
use super::state::{Dragging, Gesture, Pressed, Settling, TabDragState};
use super::target::Placement;
use super::types::{Drop, MoveResult, TabDropTarget};

impl TabDragState {
    #[cfg(test)]
    pub(super) fn press(
        &mut self,
        tab: TabId,
        tabs: &[Tab],
        pointer: [f32; 2],
        grab: [f32; 2],
        size: [f32; 2],
    ) {
        self.press_members(tab, vec![tab], tabs, pointer, grab, size);
    }

    pub(crate) fn press_members(
        &mut self,
        tab: TabId,
        members: Vec<TabId>,
        tabs: &[Tab],
        pointer: [f32; 2],
        grab: [f32; 2],
        size: [f32; 2],
    ) {
        self.gesture = None;
        self.settling = None;
        self.outside = false;
        self.last_scroll_tick = None;
        let Some(tab_index) = tabs.iter().position(|candidate| candidate.id() == tab) else {
            return;
        };
        let section = tabs[tab_index].section();
        let folder = tabs[tab_index].folder();
        let first_member_index = tabs
            .iter()
            .position(|candidate| members.contains(&candidate.id()))
            .unwrap_or(tab_index);
        let index = tabs[..first_member_index]
            .iter()
            .filter(|candidate| candidate.section() == section)
            .count();
        let origin = [pointer[0] - grab[0], pointer[1] - grab[1]];
        let slot = source_slot(&self.outline(section, tabs), &members, None, folder);
        self.gesture = Some(Gesture::Pressed(Pressed {
            tab,
            members,
            folder: None,
            source: TabDropTarget {
                section,
                index,
                folder,
                slot,
            },
            order: tabs
                .iter()
                .map(|candidate| (candidate.id(), candidate.section(), candidate.folder()))
                .collect(),
            start: pointer,
            pointer,
            grab,
            origin,
            size,
        }));
    }

    /// Presses `folder`'s header, which sits in `section`: a drag moves the folder whole, with
    /// `members` as its tabs, to pinned or regular tabs. An empty folder drags under a fresh id
    /// that no tab holds.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn press_folder(
        &mut self,
        folder: FolderId,
        section: TabSection,
        members: Vec<TabId>,
        tabs: &[Tab],
        pointer: [f32; 2],
        grab: [f32; 2],
        size: [f32; 2],
    ) {
        self.gesture = None;
        self.settling = None;
        self.outside = false;
        self.last_scroll_tick = None;
        let lines = self.outline(section, tabs);
        let Some(at) = outline::header(&lines, folder) else {
            return;
        };
        let parent = lines[at].parent;
        let index = outline::tabs_before(&lines, at);
        let slot = source_slot(&lines, &[], Some(folder), parent);
        self.gesture = Some(Gesture::Pressed(Pressed {
            tab: members.first().copied().unwrap_or(TabId::NONE),
            members,
            folder: Some(folder),
            source: TabDropTarget {
                section,
                index,
                folder: parent,
                slot,
            },
            order: tabs
                .iter()
                .map(|candidate| (candidate.id(), candidate.section(), candidate.folder()))
                .collect(),
            start: pointer,
            pointer,
            grab,
            origin: [pointer[0] - grab[0], pointer[1] - grab[1]],
            size,
        }));
    }

    /// Updates the preview while preserving browser membership and order until release.
    pub(crate) fn move_to(&mut self, tabs: &[Tab], pointer: [f32; 2]) -> MoveResult {
        let Some(gesture) = self.gesture.take() else {
            return MoveResult::NoChange;
        };
        match gesture {
            Gesture::Pressed(mut pressed) => {
                if !self.matches_order(&pressed.order, tabs) {
                    return MoveResult::Cancelled;
                }
                pressed.pointer = pointer;
                if !past_drag_threshold(pressed.start, pointer) {
                    self.gesture = Some(Gesture::Pressed(pressed));
                    return MoveResult::NoChange;
                }
                let mut dragging = Dragging {
                    pressed,
                    target: None,
                    valid: false,
                    header: None,
                    open_at: None,
                    shown: None,
                };
                let changed = self.update_target(&mut dragging, tabs);
                self.gesture = Some(Gesture::Dragging(dragging));
                if changed {
                    MoveResult::PreviewChanged
                } else {
                    MoveResult::NoChange
                }
            }
            Gesture::Dragging(mut dragging) => {
                if !self.matches_order(&dragging.pressed.order, tabs) {
                    return MoveResult::Cancelled;
                }
                dragging.pressed.pointer = pointer;
                let changed = self.update_target(&mut dragging, tabs);
                self.gesture = Some(Gesture::Dragging(dragging));
                if changed {
                    MoveResult::PreviewChanged
                } else {
                    MoveResult::NoChange
                }
            }
        }
    }

    pub(crate) fn refresh_target(&mut self, tabs: &[Tab]) -> MoveResult {
        let Some(Gesture::Dragging(mut dragging)) = self.gesture.take() else {
            return MoveResult::NoChange;
        };
        if !self.matches_order(&dragging.pressed.order, tabs) {
            return MoveResult::Cancelled;
        }
        let changed = self.update_target(&mut dragging, tabs);
        self.gesture = Some(Gesture::Dragging(dragging));
        if changed {
            MoveResult::PreviewChanged
        } else {
            MoveResult::NoChange
        }
    }

    pub(crate) fn end(&mut self, tabs: &[Tab], cancelled: bool) -> (bool, Option<Drop>) {
        self.last_scroll_tick = None;
        let Some(gesture) = self.gesture.take() else {
            return (false, None);
        };
        let Gesture::Dragging(dragging) = gesture else {
            return (false, None);
        };
        let current = [
            dragging.pressed.pointer[0] - dragging.pressed.grab[0],
            dragging.pressed.pointer[1] - dragging.pressed.grab[1],
        ];
        let is_current = self.matches_order(&dragging.pressed.order, tabs)
            && (dragging.pressed.folder.is_some()
                || tabs.iter().any(|tab| tab.id() == dragging.pressed.tab));
        let target = dragging.target.filter(|target| {
            target.index
                <= tabs
                    .iter()
                    .filter(|tab| tab.section() == target.section)
                    .count()
                    .saturating_sub(
                        dragging
                            .pressed
                            .members
                            .iter()
                            .filter(|id| {
                                tabs.iter()
                                    .any(|tab| tab.id() == **id && tab.section() == target.section)
                            })
                            .count(),
                    )
        });
        let placeholder = target.and_then(|target| {
            self.placeholder
                .filter(|(section, _)| *section == target.section)
        });
        if let Some(target) = target.filter(|_| !cancelled && dragging.valid && is_current) {
            let cross_section = dragging.pressed.source.section != target.section;
            let rect = placeholder.map_or_else(
                || self.target_rect(tabs, &dragging.pressed.members, target),
                |(_, rect)| rect,
            );
            // A drop into a folder that shows nothing inside has no slot on screen, so the card
            // rests where it was dropped, unless the tab peeks out and its row takes it.
            let hidden = dragging.shown != Some(target);
            let (to, to_size) = if hidden {
                (current, dragging.pressed.size)
            } else {
                ([rect[0], rect[1]], [rect[2], rect[3]])
            };
            self.settling = Some(Settling {
                tab: dragging.pressed.tab,
                members: dragging.pressed.members.clone(),
                source_section: dragging.pressed.source.section,
                target_section: target.section,
                from: current,
                to,
                from_size: dragging.pressed.size,
                to_size,
                start_pending: cross_section,
                incoming: false,
            });
            if dragging.pressed.folder.is_some() {
                self.settling = None;
            }
            return (
                true,
                Some(Drop {
                    tabs: dragging.pressed.members.clone(),
                    target,
                    folder: dragging.pressed.folder,
                }),
            );
        }
        if dragging.pressed.folder.is_some() {
            return (true, None);
        }

        self.settling = Some(Settling {
            tab: dragging.pressed.tab,
            members: dragging.pressed.members.clone(),
            source_section: dragging.pressed.source.section,
            target_section: dragging.pressed.source.section,
            from: current,
            to: dragging.pressed.origin,
            from_size: dragging.pressed.size,
            to_size: dragging.pressed.size,
            start_pending: false,
            incoming: false,
        });
        (true, None)
    }

    pub(crate) fn cancel(&mut self) -> bool {
        self.last_scroll_tick = None;
        let Some(gesture) = self.gesture.take() else {
            let changed = self.settling.is_some();
            self.settling = None;
            return changed;
        };
        match gesture {
            Gesture::Pressed(_) => false,
            Gesture::Dragging(dragging) if dragging.pressed.folder.is_some() => true,
            Gesture::Dragging(dragging) => {
                self.settling = Some(Settling {
                    tab: dragging.pressed.tab,
                    members: dragging.pressed.members.clone(),
                    source_section: dragging.pressed.source.section,
                    target_section: dragging.pressed.source.section,
                    from: [
                        dragging.pressed.pointer[0] - dragging.pressed.grab[0],
                        dragging.pressed.pointer[1] - dragging.pressed.grab[1],
                    ],
                    to: dragging.pressed.origin,
                    from_size: dragging.pressed.size,
                    to_size: dragging.pressed.size,
                    start_pending: false,
                    incoming: false,
                });
                true
            }
        }
    }

    fn update_target(&self, dragging: &mut Dragging, tabs: &[Tab]) -> bool {
        let previous = (dragging.target, dragging.valid);
        let pointer = dragging.pressed.pointer;
        // A folder moves between pinned and regular tabs, never into favourites.
        let Some(section) = self.section_at(pointer).filter(|section| {
            dragging.pressed.folder.is_none() || *section != TabSection::Favourite
        }) else {
            dragging.header = None;
            dragging.open_at = None;
            dragging.target = None;
            dragging.valid = false;
            dragging.shown = None;
            return previous != (dragging.target, dragging.valid);
        };
        let (index, folder, slot) = self.insertion_target(
            tabs,
            &dragging.pressed.members,
            section,
            pointer,
            dragging.target,
            Placement {
                top_level: false,
                folder: dragging.pressed.folder,
            },
        );
        let target = TabDropTarget {
            section,
            index,
            folder,
            slot,
        };
        let header = folder.filter(|id| {
            self.folder_rects
                .get(id)
                .is_some_and(|rect| contains(*rect, pointer))
        });
        let header_changed = dragging.header != header;
        if header_changed {
            dragging.header = header;
            dragging.open_at = None;
        }
        dragging.target = Some(target);
        dragging.valid = true;
        let pressed = &dragging.pressed;
        if folder.is_none_or(|folder| {
            let lines = outline::prune(
                &self.outline(section, tabs),
                &pressed.members,
                pressed.folder,
            );
            outline::shows_inside(&lines, folder)
        }) {
            dragging.shown = Some(target);
        }
        // Tap firmly on entering another section, such as favourites, and tick as the slot
        // moves within one; not when the drag first picks a target.
        if let Some(before) = previous.0 {
            if before.section != section {
                haptics::play(Haptic::Snap);
            } else if before != target {
                haptics::play(Haptic::Tick);
            }
        }
        header_changed || previous != (dragging.target, dragging.valid)
    }

    fn matches_order(
        &self,
        expected: &[(TabId, TabSection, Option<FolderId>)],
        tabs: &[Tab],
    ) -> bool {
        expected.len() == tabs.len()
            && expected.iter().copied().eq(tabs
                .iter()
                .map(|tab| (tab.id(), tab.section(), tab.folder())))
    }
}

/// The entry slot in `container` that the dragged tabs or folder leave, counted without them.
fn source_slot(
    lines: &[Line],
    tabs: &[TabId],
    folder: Option<FolderId>,
    container: Option<FolderId>,
) -> Option<usize> {
    let first = lines.iter().position(|line| match line.kind {
        LineKind::Tab(tab) => tabs.contains(&tab),
        LineKind::Header(header) => Some(header) == folder,
    })?;
    Some(outline::entries(&lines[..first], container).len())
}
