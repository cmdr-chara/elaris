// SPDX-License-Identifier: GPL-3.0-only

//! The shared tab drag state, its gesture model, and the setters the sidebar writes each frame.

use std::collections::HashMap;

use elaris_ui::{Live, Tx};

use super::geometry::{section_index, valid_rect};
use super::types::{DragVisual, TabDropTarget};
use std::borrow::Cow;

use crate::browser::folders::{Folder, Line, LineKind};
use crate::tab::{FolderId, Tab, TabId, TabSection};
use crate::ui::theme;

pub(crate) struct TabDragState {
    pub(super) gesture: Option<Gesture>,
    pub(super) incoming: Option<(TabId, TabDropTarget)>,
    pub(super) outside: bool,
    pub(super) incoming_visual: Option<DragVisual>,
    pub(super) settling: Option<Settling>,
    pub(super) tab_rects: HashMap<TabId, [f32; 4]>,
    group_rects: HashMap<TabId, [f32; 4]>,
    pub(super) folder_rects: HashMap<FolderId, [f32; 4]>,
    pub(super) collapsed: Vec<FolderId>,
    /// Each section's folder outline, synced when a drag starts or enters the window.
    pub(super) outlines: [Vec<Line>; TabSection::ORDER.len()],
    /// Splits the favourites grid shows as one tile each.
    pub(super) favourite_splits: Vec<Vec<TabId>>,
    pub(super) section_rects: [Option<[f32; 4]>; TabSection::ORDER.len()],
    pub(super) favourite_grid: Option<[f32; 4]>,
    pub(super) empty_favourite_area: Option<[f32; 4]>,
    pub(super) placeholder: Option<(TabSection, [f32; 4])>,
    pub(super) viewport: Option<[f32; 4]>,
    /// The scroll viewport publishes its current offset and range without rebuilding the view.
    pub(super) scroll: Live<[f32; 2]>,
    pub(super) last_scroll_tick: Option<f64>,
}

impl Default for TabDragState {
    fn default() -> Self {
        Self {
            gesture: None,
            incoming: None,
            outside: false,
            incoming_visual: None,
            settling: None,
            tab_rects: HashMap::new(),
            group_rects: HashMap::new(),
            folder_rects: HashMap::new(),
            collapsed: Vec::new(),
            outlines: Default::default(),
            favourite_splits: Vec::new(),
            section_rects: [None; TabSection::ORDER.len()],
            favourite_grid: None,
            empty_favourite_area: None,
            placeholder: None,
            viewport: None,
            scroll: Live::new([0.0; 2]),
            last_scroll_tick: None,
        }
    }
}

pub(super) enum Gesture {
    Pressed(Pressed),
    Dragging(Dragging),
}

pub(super) struct Pressed {
    pub(super) tab: TabId,
    pub(super) members: Vec<TabId>,
    /// The folder pressed by its header, which drags whole with `members` as its tabs.
    pub(super) folder: Option<FolderId>,
    pub(super) source: TabDropTarget,
    pub(super) order: Vec<(TabId, TabSection, Option<FolderId>)>,
    pub(super) start: [f32; 2],
    pub(super) pointer: [f32; 2],
    pub(super) grab: [f32; 2],
    pub(super) origin: [f32; 2],
    pub(super) size: [f32; 2],
}

pub(super) struct Dragging {
    pub(super) pressed: Pressed,
    pub(super) target: Option<TabDropTarget>,
    pub(super) valid: bool,
    pub(super) header: Option<FolderId>,
    pub(super) open_at: Option<f64>,
    /// The slot the list shows. A drop into a folder that shows nothing inside, shut or empty,
    /// keeps the last one, so the header stays under the pointer instead of sliding away.
    pub(super) shown: Option<TabDropTarget>,
}

pub(super) struct Settling {
    pub(super) tab: TabId,
    /// Every tab the landing card stands for, kept hidden in the list until it lands.
    pub(super) members: Vec<TabId>,
    pub(super) source_section: TabSection,
    pub(super) target_section: TabSection,
    pub(super) from: [f32; 2],
    pub(super) to: [f32; 2],
    pub(super) from_size: [f32; 2],
    pub(super) to_size: [f32; 2],
    pub(super) start_pending: bool,
    pub(super) incoming: bool,
}

impl TabDragState {
    pub(crate) fn set_viewport(&mut self, rect: [f32; 4]) {
        self.viewport = Some(rect);
    }

    pub(crate) fn set_section_rect(&mut self, section: TabSection, rect: [f32; 4]) {
        if rect.into_iter().all(f32::is_finite) && rect[2] > 0.0 && rect[3] >= 0.0 {
            self.section_rects[section_index(section)] = Some(rect);
            if section == TabSection::Favourite
                && rect[3] > 0.0
                && !self.is_dragging()
                && self.incoming.is_none()
            {
                self.empty_favourite_area = None;
            }
        }
    }

    /// Stops `section`'s last recorded place from taking drops, once the section is gone.
    pub(crate) fn forget_section_rect(&mut self, section: TabSection) {
        self.section_rects[section_index(section)] = None;
    }

    pub(crate) fn set_favourite_splits(&mut self, splits: Vec<Vec<TabId>>) {
        self.favourite_splits = splits;
    }

    /// Forgets the Pinned section's last place once no tab is pinned. Its layout callbacks miss
    /// this when the list keeps its size. A drag over the window shows the pin spot, which
    /// records its own place.
    pub(crate) fn forget_empty_pinned(&mut self, tabs: &[Tab]) {
        if !self.drag_over() && !tabs.iter().any(|tab| tab.section() == TabSection::Pinned) {
            self.forget_section_rect(TabSection::Pinned);
        }
    }

    /// Drops the places of tabs and folders that left the window. Ids are never reused, so
    /// without this the maps grow with every tab and folder the window ever held.
    pub(crate) fn forget_closed(&mut self, tabs: &[Tab], folders: &[Folder]) {
        if self.tab_rects.len() <= tabs.len()
            && self.group_rects.len() <= tabs.len()
            && self.folder_rects.len() <= folders.len()
        {
            return;
        }
        let open = |id: &TabId| tabs.iter().any(|tab| tab.id() == *id);
        self.tab_rects.retain(|id, _| open(id));
        self.group_rects.retain(|id, _| open(id));
        self.folder_rects
            .retain(|id, _| folders.iter().any(|folder| folder.id == *id));
    }

    /// Where `folder`'s header row last laid out.
    /// Whether it moved or resized since the last layout.
    pub(crate) fn record_folder_rect(&mut self, folder: FolderId, rect: [f32; 4]) -> bool {
        valid_rect(rect)
            && self
                .folder_rects
                .insert(folder, rect)
                .is_some_and(|old| old != rect)
    }

    /// `section`'s folder outline, which drops land in and count hidden tabs from.
    pub(crate) fn set_outline(&mut self, section: TabSection, lines: Vec<Line>) {
        self.outlines[section_index(section)] = lines;
    }

    /// `section`'s outline for `tabs`. One that no longer lists exactly the section's tabs, in
    /// order, gives way to a flat list of them, so a stale outline never misplaces a drop.
    pub(super) fn outline(&self, section: TabSection, tabs: &[Tab]) -> Cow<'_, [Line]> {
        let stored = &self.outlines[section_index(section)];
        let listed = stored.iter().filter_map(|line| match line.kind {
            LineKind::Tab(tab) => Some(tab),
            LineKind::Header(_) => None,
        });
        let current = tabs
            .iter()
            .filter(|tab| tab.section() == section)
            .map(Tab::id);
        if listed.eq(current.clone()) {
            return Cow::Borrowed(stored);
        }
        Cow::Owned(
            current
                .map(|tab| Line {
                    kind: LineKind::Tab(tab),
                    parent: None,
                    depth: 0,
                    hidden: false,
                })
                .collect(),
        )
    }

    /// The folder dragged whole by its header.
    pub(crate) fn dragged_folder(&self) -> Option<FolderId> {
        match &self.gesture {
            Some(Gesture::Dragging(dragging)) => dragging.pressed.folder,
            _ => None,
        }
    }

    pub(crate) fn set_collapsed_folders(&mut self, folders: &[Folder]) {
        self.collapsed = folders
            .iter()
            .filter(|folder| folder.collapsed)
            .map(|folder| folder.id)
            .collect();
    }

    pub(crate) fn drop_header(&self) -> Option<FolderId> {
        match &self.gesture {
            Some(Gesture::Dragging(drag)) if !self.outside => drag.header,
            _ => None,
        }
    }

    pub(crate) fn folder_to_open(&mut self, now: f64, tx: &mut Tx) -> Option<FolderId> {
        let folder = self
            .drop_header()
            .filter(|id| self.collapsed.contains(id))?;
        let Some(Gesture::Dragging(drag)) = &mut self.gesture else {
            return None;
        };
        let due = *drag
            .open_at
            .get_or_insert(now + super::super::hover::OPEN_DELAY);
        if now < due {
            tx.wake_at(due);
            return None;
        }
        Some(folder)
    }

    /// The folder a drag over this window would drop into, from this window or another.
    pub(crate) fn drop_folder(&self) -> Option<FolderId> {
        match &self.gesture {
            Some(Gesture::Dragging(dragging)) if dragging.valid && !self.outside => {
                dragging.target.and_then(|target| target.folder)
            }
            _ => self.incoming.and_then(|(_, target)| target.folder),
        }
    }

    pub(crate) fn set_favourite_grid(&mut self, rect: [f32; 4]) {
        if rect.into_iter().all(f32::is_finite) && rect[2] > 0.0 && rect[3] >= 0.0 {
            self.favourite_grid = Some(rect);
        }
    }

    pub(crate) fn set_empty_favourites_anchor(&mut self, scroll_viewport: [f32; 4]) {
        if !valid_rect(scroll_viewport) {
            return;
        }
        let grid_top = scroll_viewport[1];
        let drop_top = grid_top - theme::SIDEBAR_GAP - theme::FAVOURITE_TILE_HEIGHT;
        let area = [
            scroll_viewport[0],
            drop_top,
            scroll_viewport[2],
            grid_top - drop_top,
        ];
        self.empty_favourite_area = Some(area);
        self.favourite_grid = Some([area[0], grid_top, area[2], 0.0]);
        self.section_rects[section_index(TabSection::Favourite)] =
            Some([area[0], area[1], area[2], 0.0]);
    }

    pub(crate) fn record_tab_rect(
        &mut self,
        section: TabSection,
        tab: TabId,
        rect: [f32; 4],
    ) -> bool {
        if !valid_rect(rect) {
            return false;
        }
        self.tab_rects.insert(tab, rect);
        self.land(section, &[tab], rect)
    }

    /// A split's joined item: the card dragged as the split lands on the whole item.
    pub(crate) fn record_group_rect(
        &mut self,
        section: TabSection,
        members: &[TabId],
        rect: [f32; 4],
    ) -> bool {
        let Some(first) = members.first() else {
            return false;
        };
        if !valid_rect(rect) {
            return false;
        }
        self.group_rects.insert(*first, rect);
        self.land(section, members, rect)
    }

    /// Where the split item led by `first` last laid out.
    pub(crate) fn group_rect(&self, first: TabId) -> Option<[f32; 4]> {
        self.group_rects.get(&first).copied()
    }

    /// Points the landing card at `rect` once the tabs it stands for show there.
    fn land(&mut self, section: TabSection, members: &[TabId], rect: [f32; 4]) -> bool {
        let Some(settling) = self.settling.as_mut() else {
            return false;
        };
        if settling.members != members
            || settling.target_section != section
            || !(settling.start_pending
                || settling.to != [rect[0], rect[1]]
                || settling.to_size != [rect[2], rect[3]])
        {
            return false;
        }
        settling.to = [rect[0], rect[1]];
        settling.to_size = [rect[2], rect[3]];
        settling.start_pending = false;
        true
    }

    pub(crate) fn tab_rect(&self, tab: TabId) -> Option<[f32; 4]> {
        self.tab_rects.get(&tab).copied()
    }

    pub(crate) fn record_placeholder(&mut self, section: TabSection, rect: [f32; 4]) {
        if valid_rect(rect) {
            self.placeholder = Some((section, rect));
        }
    }

    pub(crate) fn scroll_live(&self) -> Live<[f32; 2]> {
        self.scroll.clone()
    }

    /// Whether a tab is being dragged over this window, from this window or another.
    pub(crate) fn drag_over(&self) -> bool {
        self.is_dragging() || self.incoming_visual.is_some()
    }

    pub(crate) fn is_dragging(&self) -> bool {
        matches!(self.gesture, Some(Gesture::Dragging(_)))
    }

    /// The tabs the live drag of `tab` moves: both of a split pair when one of them was pressed.
    pub(crate) fn members(&self, tab: TabId) -> Vec<TabId> {
        match &self.gesture {
            Some(Gesture::Dragging(dragging)) if dragging.pressed.tab == tab => {
                dragging.pressed.members.clone()
            }
            _ => vec![tab],
        }
    }

    /// The tabs the floating card stands for, in pane order, while it is dragged or lands.
    pub(crate) fn card_members(&self) -> &[TabId] {
        match &self.gesture {
            Some(Gesture::Dragging(dragging)) => &dragging.pressed.members,
            _ => self
                .settling
                .as_ref()
                .map_or(&[], |settling| &settling.members),
        }
    }

    pub(crate) fn is_hidden(&self, tab: TabId) -> bool {
        matches!(&self.gesture, Some(Gesture::Dragging(dragging)) if dragging.pressed.members.contains(&tab))
            || self
                .settling
                .as_ref()
                .is_some_and(|settling| settling.members.contains(&tab))
    }

    pub(crate) fn set_outside(&mut self, outside: bool) -> bool {
        let changed = self.outside != outside;
        if outside && let Some(Gesture::Dragging(drag)) = &mut self.gesture {
            drag.open_at = None;
        }
        self.outside = outside;
        changed
    }

    pub(crate) fn set_incoming(&mut self, incoming: Option<(TabId, TabDropTarget)>) -> bool {
        let changed = self.incoming != incoming;
        self.incoming = incoming;
        changed
    }

    pub(crate) fn set_incoming_visual(&mut self, visual: Option<DragVisual>) -> bool {
        let changed = self.incoming_visual != visual;
        self.incoming_visual = visual;
        changed
    }
}
