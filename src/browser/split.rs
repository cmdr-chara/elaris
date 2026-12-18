// SPDX-License-Identifier: GPL-3.0-only

use super::{Browser, TabId};

pub(crate) use elaris_session::split::{DIVIDER, MAX_PANES, PaneDrop, Split, widths};
/// A split as it was before Remove Pane or Exit Split View, for Undo. See
/// [`Browser::split_change`].
#[derive(Clone, Copy)]
pub(crate) struct SplitUndo {
    before: Split,
    after: Option<Split>,
    current: bool,
    active: Option<TabId>,
}

impl SplitUndo {
    /// Replace identities of tabs recreated by Reopen Closed Tab. Earlier closes
    /// may still name them as survivors of an earlier, larger split.
    pub(crate) fn rebind(&mut self, copies: &std::collections::HashMap<TabId, TabId>) {
        for split in std::iter::once(&mut self.before).chain(&mut self.after) {
            for id in split.panes.iter_mut().flatten() {
                if let Some(&copy) = copies.get(id) {
                    *id = copy;
                }
            }
        }
        if let Some(active) = &mut self.active
            && let Some(&copy) = copies.get(active)
        {
            *active = copy;
        }
    }
}

impl Browser {
    /// Restore these as parked splits first. The command activates the chosen
    /// pane only after every tab and every valid split is back in place.
    pub(crate) fn closed_split_undo(&self, before: Split) -> SplitUndo {
        let after = self
            .splits()
            .find(|s| before.tabs().any(|tab| s.contains(tab)))
            .copied();
        SplitUndo {
            before,
            after,
            current: false,
            active: None,
        }
    }

    /// Sets the Maximum panes limit and trims every split down to it.
    pub(crate) fn set_split_view_limit(&mut self, limit: usize) {
        if self.split_view_limit != limit {
            self.split_view_limit = limit;
            self.mark_session_changed();
            self.trim_splits();
        }
    }

    /// Makes every split fit the Maximum panes limit. Panes past it leave as normal tabs, placed
    /// right after the split's other tabs in their section, and a split left with one tab ends.
    /// An active tab that leaves the split on screen stays active and shows alone.
    pub(crate) fn trim_splits(&mut self) {
        let limit = self.split_view_limit.min(MAX_PANES);
        let mut groups = Vec::new();
        let mut trim = |split: Split| {
            if split.pane_count <= limit {
                return Some(split);
            }
            let (kept, leaving) = split.trimmed(limit);
            groups.push((split, leaving));
            kept
        };
        let active_was_shown = self.displayed_split().is_some();
        let current = self.split.take().and_then(&mut trim);
        let parked: Vec<_> = std::mem::take(&mut self.parked_splits)
            .into_iter()
            .filter_map(&mut trim)
            .collect();
        self.split = current;
        self.parked_splits = parked;
        if groups.is_empty() {
            return;
        }
        for (split, leaving) in groups {
            let mut placed = Vec::new();
            for &tab in &leaving {
                let section = self.tab(tab).map(|tab| tab.section());
                // The last tab of the split in this tab's section: kept, or one placed already.
                // With none, the tab stays where it is and the next ones follow it.
                let anchor = split
                    .tabs()
                    .filter(|other| !leaving.contains(other) || placed.contains(other))
                    .filter(|other| self.tab(*other).map(|tab| tab.section()) == section)
                    .max_by_key(|other| self.tabs.iter().position(|tab| tab.id() == *other));
                if anchor.is_none_or(|after| self.place_after(tab, after)) {
                    placed.push(tab);
                }
            }
        }
        if active_was_shown && self.displayed_split().is_none() {
            self.park_split();
        }
        self.mark_session_changed();
    }

    /// Puts `split`, whose tabs just arrived from another window, on screen with `shown` focused,
    /// without waking any page: [`Self::activate_tab`] shows it once the move is kept. It is
    /// trimmed to the Maximum panes limit first, so a pane that leaves keeps sleeping as a
    /// normal tab.
    pub(crate) fn receive_split(&mut self, split: Split, shown: TabId) {
        self.split = Some(split);
        self.mark_session_changed();
        if self.selection.active() != Some(shown) {
            self.reset_input();
            self.set_active(shown);
        }
        self.trim_splits();
    }

    /// Moves `id` right after `after` when both sit in the same section, into `after`'s folder
    /// when it has one. True when it moved.
    fn place_after(&mut self, id: TabId, after: TabId) -> bool {
        use super::folders::Node;

        let Some(section) = self.tab(id).map(|tab| tab.section()) else {
            return false;
        };
        if section != crate::tab::TabSection::Favourite {
            if self.tab(after).map(|tab| tab.section()) != Some(section) {
                return false;
            }
            let parent = self.parent_of(Node::Tab(after));
            let entries = match parent {
                Some(folder) => self
                    .folder(folder)
                    .map_or(&[][..], |found| &found.children[..]),
                None => self.section_root(section),
            };
            let Some(slot) = entries
                .iter()
                .filter(|node| **node != Node::Tab(id))
                .position(|node| *node == Node::Tab(after))
            else {
                return false;
            };
            return self.place_tabs_at(&[id], section, parent, slot + 1).is_ok();
        }
        let Some(index) = self
            .section_tabs(section)
            .filter(|tab| tab.id() != id)
            .position(|tab| tab.id() == after)
        else {
            return false;
        };
        self.move_tab_to(id, section, index + 1).is_ok()
    }

    pub(crate) fn focused_side(&self) -> usize {
        self.displayed_split()
            .and_then(|split| {
                split
                    .panes()
                    .iter()
                    .position(|pane| *pane == self.selection.active())
            })
            .unwrap_or(0)
    }

    pub(crate) fn visible_tabs(&self) -> Vec<Option<TabId>> {
        self.displayed_split().map_or_else(
            || vec![self.selection.active(), None],
            |split| {
                let visible = split.panes();
                if visible.contains(&None) || visible.contains(&self.selection.active()) {
                    visible.to_vec()
                } else {
                    vec![self.selection.active(), None]
                }
            },
        )
    }

    pub(crate) fn displayed_split(&self) -> Option<Split> {
        self.split.filter(|split| {
            if self.fullscreen_tab().is_some() {
                return false;
            }
            let panes = split.panes();
            panes.contains(&None) || panes.contains(&self.selection.active())
        })
    }

    pub(crate) fn begin_split(&mut self, id: TabId, side: usize) {
        if self.tab(id).is_none() {
            return;
        }
        self.park_split();
        self.release_parked(id);
        let mut panes = [None; MAX_PANES];
        let pane_count = 2;
        panes[side.min(pane_count - 1)] = Some(id);
        self.split = Some(Split {
            panes,
            pane_count,
            dividers: [0.0; MAX_PANES],
            rows: None,
        });
        self.mark_session_changed();
        self.activate_tab(id);
    }

    pub(crate) fn place_split(&mut self, id: TabId, side: usize) {
        if self.tab(id).is_none() {
            return;
        }
        if self.displayed_split().is_none() {
            let Some(partner) = self.split_partner(id) else {
                self.activate_tab(id);
                return;
            };
            self.begin_split(partner, usize::from(side == 0));
        }
        if let Some(split) = &mut self.split {
            while side >= split.pane_count && side < self.split_view_limit.min(MAX_PANES) {
                *split = split.grown();
            }
            let side = side.min(split.pane_count.saturating_sub(1));
            if let Some(existing) = split.panes.iter().position(|pane| *pane == Some(id)) {
                split.panes.swap(existing, side);
            } else {
                split.panes[side] = Some(id);
            }
        }
        self.release_parked(id);
        self.mark_session_changed();
        self.activate_tab(id);
    }

    /// Split Left and Split Right on a split that is full on screen: moves `id` to its first or
    /// last pane, adding a pane below the Maximum panes limit and replacing that edge's page at it.
    /// Without a split on screen, `id` pairs with the page there as [`Self::place_split`] does.
    pub(crate) fn split_to_edge(&mut self, id: TabId, left: bool) {
        if self.tab(id).is_none() {
            return;
        }
        let limit = self.split_view_limit.min(MAX_PANES);
        let Some(split) = self.displayed_split() else {
            self.place_split(id, usize::from(!left));
            return;
        };
        let edge = if left {
            split.panes().first()
        } else {
            split.panes().last()
        };
        // A tab already at that edge keeps the layout, rows included.
        if edge == Some(&Some(id)) {
            self.activate_tab(id);
            return;
        }
        // A pane added at an edge joins the first or last row of a split arranged by hand.
        let mut panes: Vec<_> = (0..split.panes().len())
            .filter_map(|index| {
                let tab = split.panes[index].filter(|tab| *tab != id)?;
                Some((tab, split.rows.map_or(0, |rows| rows[index])))
            })
            .collect();
        // A replaced pane hands its row to `id`.
        let replaced = if panes.len() < limit {
            None
        } else if left {
            Some(panes.remove(0))
        } else {
            panes.pop()
        };
        if left {
            let row = replaced.or(panes.first().copied()).map_or(0, |pane| pane.1);
            panes.insert(0, (id, row));
        } else {
            let row = replaced.or(panes.last().copied()).map_or(0, |pane| pane.1);
            panes.push((id, row));
        }
        let tabs: Vec<_> = panes.iter().map(|pane| pane.0).collect();
        self.split = Split::of(&tabs, 0.5).map(|mut new| {
            if split.rows.is_some() {
                let mut rows = [0; MAX_PANES];
                for (row, pane) in rows.iter_mut().zip(&panes) {
                    *row = pane.1;
                }
                new.rows = Some(rows);
            }
            new.keep_dividers(&split)
        });
        self.release_parked(id);
        self.mark_session_changed();
        self.activate_tab(id);
    }

    /// The tab a new split pairs with `id`: the page on screen, or the last one used when `id`
    /// is that page.
    pub(crate) fn split_partner(&self, id: TabId) -> Option<TabId> {
        self.recent_tabs().into_iter().find(|tab| *tab != id)
    }

    /// Opens the link a page menu was opened on in tab `source` in a new tab beside it in split
    /// view. The new tab loads the navigation Ladybird prepared, keeping its referrer and origin
    /// as a middle click does. A page outside the split on screen starts a split of its own.
    pub(crate) fn split_context_link(
        &mut self,
        source: TabId,
        url: String,
        request: u64,
    ) -> Option<TabId> {
        if !self.tab(source).is_some_and(|tab| !tab.is_internal())
            || elaris_session::internal::InternalRoute::is_internal_address(&url)
        {
            return None;
        }
        let in_split = self
            .displayed_split()
            .is_some_and(|split| split.contains(source));
        if !in_split {
            self.begin_split(source, 0);
        }
        let side = self.link_side(source);
        self.send(source, super::ViewCommand::PrepareContext(request));
        let tab = self.insert_tab(url);
        if let Some(page) = self.tab_mut(tab) {
            page.engine.pending_load = None;
        }
        self.send(tab, super::ViewCommand::LoadPrepared { source, request });
        self.place_split(tab, side);
        Some(tab)
    }

    /// The pane a page opened from `source` takes in the split on screen: an empty pane, else a
    /// new pane below the Maximum panes limit, else the neighbour of `source`, which stays. A
    /// neighbour in `source`'s own row goes first.
    pub(crate) fn link_side(&self, source: TabId) -> usize {
        self.displayed_split()
            .map_or(1, |split| self.link_side_in(&split, source))
    }

    /// [`Self::link_side`] in `split`.
    pub(super) fn link_side_in(&self, split: &Split, source: TabId) -> usize {
        let limit = self.split_view_limit.min(MAX_PANES);
        let panes = split.panes();
        let at = panes.iter().position(|pane| *pane == Some(source));
        if let Some(empty) = panes.iter().position(Option::is_none) {
            empty
        } else if split.pane_count < limit {
            split.pane_count
        } else {
            let Some(at) = at else { return 1 };
            let row = split
                .row_ranges()
                .into_iter()
                .find(|row| row.contains(&at))
                .unwrap_or(at..at + 1);
            if at + 1 < row.end {
                at + 1
            } else if at > row.start {
                at - 1
            } else if at + 1 < panes.len() {
                at + 1
            } else {
                at.saturating_sub(1)
            }
        }
    }

    /// Adds an empty pane for the split picker, at the end of the last row or in a new row
    /// below, unless one already waits for a tab.
    pub(crate) fn add_split_pane(&mut self, below: bool) -> bool {
        let Some(split) = &mut self.split else {
            return false;
        };
        if split.pane_count >= self.split_view_limit.min(MAX_PANES) || split.panes().contains(&None)
        {
            return false;
        }
        let before = *split;
        *split = if below {
            split.grown_below()
        } else {
            split.grown()
        };
        let added = *split;
        self.added_pane = Some((added, before));
        self.mark_session_changed();
        true
    }

    pub(crate) fn cancel_split_picker(&mut self, side: usize) {
        let added = self.added_pane.take();
        let Some(split) = &mut self.split else { return };
        let count = split.panes().len();
        if split.panes().get(side) != Some(&None) {
            return;
        }
        if count == 2 {
            self.exit_split(None);
        } else {
            let before = *split;
            split.remove_pane(side);
            if let Some((after, original)) = added
                && after == before
                && side + 1 == count
            {
                *split = original;
            }
            self.mark_session_changed();
        }
    }

    pub(crate) fn swap_split(&mut self) {
        if let Some(split) = &mut self.split {
            split.panes.swap(0, 1);
            self.mark_session_changed();
        }
    }

    /// Swaps `id`'s pane with the next one, or the one before when it is last, in the split
    /// holding it, on screen or put away.
    pub(crate) fn swap_split_of(&mut self, id: TabId) {
        let Some(split) = self
            .split
            .iter_mut()
            .chain(&mut self.parked_splits)
            .find(|split| split.contains(id))
        else {
            return;
        };
        let count = split.panes().len();
        let Some(at) = split.panes().iter().position(|pane| *pane == Some(id)) else {
            return;
        };
        split
            .panes
            .swap(at, if at + 1 < count { at + 1 } else { at - 1 });
        self.mark_session_changed();
    }

    /// The tab of the pane `step` places after the active one in the split on screen, wrapping
    /// around and skipping an empty pane.
    pub(crate) fn pane_tab_after(&self, step: isize) -> Option<TabId> {
        let split = self.displayed_split()?;
        let tabs: Vec<_> = split.tabs().collect();
        let at = tabs
            .iter()
            .position(|tab| Some(*tab) == self.selection.active())?;
        let next = (at as isize + step).rem_euclid(tabs.len() as isize) as usize;
        (next != at).then(|| tabs[next])
    }

    /// Swaps the active pane of the split on screen with the one `step` places from it in its
    /// row, so Move Left and Move Right never jump to another row. True when it moved.
    pub(crate) fn move_active_pane(&mut self, step: isize) -> bool {
        let at = self.focused_side();
        let Some(to) = self
            .displayed_split()
            .filter(|split| split.panes().get(at) == Some(&self.selection.active()))
            .and_then(|split| split.row_neighbor(at, step))
        else {
            return false;
        };
        self.move_pane(at, to, PaneDrop::Swap)
    }

    /// Gives the panes of the split on screen even widths.
    pub(crate) fn even_split(&mut self) {
        if let Some(split) = &mut self.split
            && !split.is_even()
        {
            split.dividers.fill(0.0);
            self.mark_session_changed();
        }
    }

    /// Drops pane `from` of the split on screen on pane `to`. True when the layout changed.
    pub(crate) fn move_pane(&mut self, from: usize, to: usize, drop: PaneDrop) -> bool {
        let Some(moved) = self
            .displayed_split()
            .and_then(|split| split.moved(from, to, drop))
        else {
            return false;
        };
        self.split = Some(moved);
        self.mark_session_changed();
        true
    }

    /// Ends the split holding `id`, on screen or put away.
    pub(crate) fn exit_split_of(&mut self, id: TabId) {
        if self.split.is_some_and(|split| split.contains(id)) {
            self.exit_split(None);
        } else if let Some(index) = self
            .parked_splits
            .iter()
            .position(|split| split.contains(id))
        {
            self.parked_splits.remove(index);
            self.mark_session_changed();
        }
    }

    /// Runs `edit` on the split holding `id`, and returns what puts it back as it was: the split
    /// before, what the edit left of it, and whether it was the current split. None when no split
    /// holds `id` or the edit left it as it was.
    pub(crate) fn split_change(
        &mut self,
        id: TabId,
        edit: impl FnOnce(&mut Self),
    ) -> Option<SplitUndo> {
        let before = *self.splits().find(|split| split.contains(id))?;
        let current = self.split == Some(before);
        let active = self.selection.active();
        edit(self);
        let after = self
            .splits()
            .find(|split| before.tabs().any(|tab| split.contains(tab)))
            .copied();
        (after != Some(before)).then_some(SplitUndo {
            before,
            after,
            current,
            active,
        })
    }

    /// Puts back the split `undo` saved, unless its tabs moved on since: one closed, joined
    /// another split, left this space, or the split changed or no longer fits the pane limit.
    /// A split shown now stays shown. True when it did.
    pub(crate) fn undo_split_change(&mut self, undo: SplitUndo) -> bool {
        let SplitUndo {
            before,
            after,
            current,
            active,
        } = undo;
        if before.tabs().any(|id| {
            self.tab(id)
                .is_none_or(|tab| !tab.in_space(self.active_space))
        }) || before.panes().len() > self.split_view_limit.min(MAX_PANES)
        {
            return false;
        }
        let parked = after.and_then(|after| self.parked_splits.iter().position(|s| *s == after));
        let in_current = after.is_some() && self.split == after;
        if after.is_some() && !in_current && parked.is_none() {
            return false;
        }
        let elsewhere = self
            .splits()
            .any(|split| Some(*split) != after && before.tabs().any(|tab| split.contains(tab)));
        if elsewhere {
            return false;
        }
        if in_current {
            self.split = Some(before);
        } else if let Some(index) = parked {
            self.parked_splits.remove(index);
        }
        if in_current {
            if let Some(active) = active.filter(|id| current && before.contains(*id)) {
                self.activate_tab(active);
            }
        } else if current {
            self.park_split();
            self.split = Some(before);
            if let Some(active) = active.filter(|id| before.contains(*id)) {
                self.activate_tab(active);
            }
        } else {
            self.parked_splits.push(before);
        }
        self.mark_session_changed();
        true
    }

    /// Takes `id` out of the split holding it. The split stays while two tabs remain. When `id`
    /// was the active page of the split on screen, the pane that takes its place becomes active;
    /// otherwise the active tab is kept.
    pub(crate) fn remove_from_split(&mut self, id: TabId) {
        self.release_parked(id);
        let Some(mut split) = self.split.filter(|split| split.contains(id)) else {
            return;
        };
        let shown = self.selection.active() == Some(id) && self.displayed_split().is_some();
        let count = split.pane_count.min(MAX_PANES);
        let at = split.panes[..count]
            .iter()
            .position(|pane| *pane == Some(id))
            .unwrap_or(0);
        split.remove_pane(at);
        let remaining = split.tabs().count();
        self.split = (remaining >= 2).then_some(split);
        self.mark_session_changed();
        if shown {
            let visible = split.panes();
            let next = visible
                .get(at.min(visible.len().saturating_sub(1)))
                .copied()
                .flatten()
                .or_else(|| split.tabs().next());
            if let Some(next) = next {
                self.activate_tab(next);
            }
        }
    }

    pub(crate) fn exit_split(&mut self, keep: Option<TabId>) {
        if self.split.take().is_some() {
            self.mark_session_changed();
        }
        if let Some(id) = keep {
            self.activate_tab(id);
        }
    }

    /// Puts the split away without its empty panes, to come back when one of its tabs is shown.
    pub(crate) fn park_split(&mut self) {
        if let Some(split) = self.split.take() {
            self.parked_splits.extend(split.compacted(None));
            self.mark_session_changed();
        }
    }

    /// Brings back the parked split that holds `id`, parking the split it replaces.
    pub(super) fn restore_parked_split(&mut self, id: TabId) {
        if self.split.is_some_and(|split| split.contains(id)) {
            return;
        }
        let Some(index) = self
            .parked_splits
            .iter()
            .position(|split| split.contains(id))
        else {
            return;
        };
        let split = self.parked_splits.remove(index);
        self.park_split();
        self.split = Some(split);
        self.mark_session_changed();
    }

    /// Takes `id` out of the parked splits, forgetting one it leaves with a single tab.
    pub(super) fn release_parked(&mut self, id: TabId) {
        let Some(index) = self
            .parked_splits
            .iter()
            .position(|split| split.contains(id))
        else {
            return;
        };
        match self.parked_splits[index].compacted(Some(id)) {
            Some(split) => self.parked_splits[index] = split,
            None => {
                self.parked_splits.remove(index);
            }
        }
        self.mark_session_changed();
    }

    /// Every split the window keeps: the current one, shown or not, then the parked ones.
    pub(crate) fn splits(&self) -> impl Iterator<Item = &Split> {
        self.split.iter().chain(&self.parked_splits)
    }

    /// The tabs split with `id`, itself included, in pane order; only `id` outside a split.
    pub(crate) fn split_members(&self, id: TabId) -> Vec<TabId> {
        self.splits()
            .find(|split| split.contains(id))
            .map_or_else(|| vec![id], |split| split.tabs().collect())
    }

    /// Whether `card`, the tabs a drag of `id` carries, still move as one: `id` alone, or the
    /// split `id` is in, pane for pane in the card's order. A config reload lowering the pane
    /// limit can break a split up, and a pane drop can reorder it.
    pub(crate) fn carries(&self, id: TabId, card: &[TabId]) -> bool {
        if card.len() <= 1 {
            return card == [id];
        }
        self.split_members(id) == card
    }

    /// Moves the divider to `left`, within the panes' minimum widths. True when this move
    /// newly pinned the divider against one of those limits.
    pub(crate) fn resize_split(&mut self, index: usize, left: f32) -> bool {
        let width = self.window.viewport[0];
        let Some(split) = &mut self.split else {
            return false;
        };
        let Some(&before) = split.dividers.get(index) else {
            return false;
        };
        let arrived = split.resize(width, index, left);
        if before != split.dividers[index] {
            self.mark_session_changed();
        }
        arrived
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_testing_checks_bounds_and_the_actual_divider() {
        let split = Split::of(&[TabId::from_raw(1), TabId::from_raw(2)], 0.5).unwrap();
        let rect = [100.0, 10.0, 800.0, 400.0];
        assert_eq!(split.pane_at(rect, [99.0, 10.0]), None);
        assert_eq!(split.pane_at(rect, [200.0, 200.0]), Some(0));
        assert_eq!(split.pane_at(rect, [700.0, 200.0]), Some(1));
        assert_eq!(split.pane_at(rect, [899.0, 410.0]), None);
    }

    #[test]
    fn clamps_resize_and_shares_space_when_the_window_is_narrow() {
        assert_eq!(widths(1008.0, 0.0), [240.0, 760.0]);
        assert_eq!(widths(1008.0, 1.0), [760.0, 240.0]);
        assert_eq!(widths(408.0, 0.9), [200.0, 200.0]);
    }

    #[test]
    fn picker_cancellation_and_pane_removal_leave_tabs_open() {
        let mut browser = Browser::default();
        let first = browser.open_tab("one.example").unwrap();
        let second = browser.open_tab("two.example").unwrap();
        browser.begin_split(first, 1);
        assert_eq!(browser.visible_tabs(), [None, Some(first)]);
        browser.exit_split(None);
        assert_eq!(browser.visible_tabs(), [Some(first), None]);
        browser.begin_split(first, 1);
        browser.activate_tab(second);
        assert_eq!(browser.visible_tabs(), [Some(second), Some(first)]);
        browser.exit_split(Some(first));
        assert_eq!(browser.visible_tabs(), [Some(first), None]);
        assert_eq!(browser.tabs().len(), 2);
    }

    #[test]
    fn undo_puts_back_a_removed_pane_or_an_exited_split() {
        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let a = browser.open_tab("a.example").unwrap();
        let b = browser.open_tab("b.example").unwrap();
        let c = browser.open_tab("c.example").unwrap();
        let d = browser.open_tab("d.example").unwrap();
        browser.split = Split::of(&[a, b, c], 0.3);
        browser.activate_tab(b);
        let split = browser.split;

        let undo = browser
            .split_change(b, |browser| browser.remove_from_split(b))
            .unwrap();
        assert_eq!(browser.visible_tabs(), [Some(a), Some(c)]);
        assert!(browser.undo_split_change(undo));
        assert!(browser.split == split);
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(b));

        // A parked split comes back parked, behind the page now on screen.
        browser.park_split();
        browser.activate_tab(d);
        let parked = browser.parked_splits.clone();
        let undo = browser
            .split_change(a, |browser| browser.exit_split_of(a))
            .unwrap();
        assert!(browser.parked_splits.is_empty());
        assert!(browser.undo_split_change(undo));
        assert!(browser.parked_splits == parked);
        assert!(browser.split.is_none());
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(d));
    }

    #[test]
    fn undo_finds_a_split_parked_after_a_pane_left_its_rows() {
        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let a = browser.open_tab("a.example").unwrap();
        let b = browser.open_tab("b.example").unwrap();
        let c = browser.open_tab("c.example").unwrap();
        let d = browser.open_tab("d.example").unwrap();
        let mut panes = [None; MAX_PANES];
        panes[..3].copy_from_slice(&[Some(a), Some(b), Some(c)]);
        let mut rows = [0; MAX_PANES];
        rows[..3].copy_from_slice(&[0, 1, 2]);
        browser.split = Some(Split {
            panes,
            pane_count: 3,
            dividers: [0.0; MAX_PANES],
            rows: Some(rows),
        });
        browser.activate_tab(b);

        let undo = browser
            .split_change(a, |browser| browser.remove_from_split(a))
            .unwrap();
        browser.park_split();
        browser.activate_tab(d);
        assert!(browser.undo_split_change(undo));
    }

    #[test]
    fn undo_does_nothing_once_the_tabs_moved_on() {
        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let a = browser.open_tab("a.example").unwrap();
        let b = browser.open_tab("b.example").unwrap();
        let c = browser.open_tab("c.example").unwrap();
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);

        // A tab of the old split closed.
        let undo = browser
            .split_change(a, |browser| browser.exit_split_of(a))
            .unwrap();
        browser.close_tab(c);
        assert!(!browser.undo_split_change(undo));
        assert!(browser.split.is_none());

        // A tab of the old split joined another.
        let c = browser.open_tab("c.example").unwrap();
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);
        let undo = browser
            .split_change(a, |browser| browser.exit_split_of(a))
            .unwrap();
        browser.split = Split::of(&[b, c], 0.5);
        assert!(!browser.undo_split_change(undo));
        assert!(browser.split == Split::of(&[b, c], 0.5));

        // What the edit left of the split changed again.
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);
        let undo = browser
            .split_change(a, |browser| browser.remove_from_split(a))
            .unwrap();
        browser.swap_split_of(b);
        assert!(!browser.undo_split_change(undo));

        // The Maximum panes limit dropped below the old split.
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);
        let undo = browser
            .split_change(a, |browser| browser.remove_from_split(a))
            .unwrap();
        browser.split_view_limit = 2;
        assert!(!browser.undo_split_change(undo));
        assert!(browser.split == Split::of(&[b, c], 0.5));
    }

    #[test]
    fn undo_does_not_pull_a_pane_from_another_space() {
        let mut browser = Browser::default();
        let work = browser.create_space("Work", None, None).unwrap();
        let a = browser.open_tab("a.example").unwrap();
        let b = browser.open_tab("b.example").unwrap();
        browser.split = Split::of(&[a, b], 0.5);
        browser.activate_tab(a);
        let undo = browser
            .split_change(a, |browser| browser.exit_split_of(a))
            .unwrap();

        assert!(browser.move_tab_to_space(b, work));
        assert!(!browser.undo_split_change(undo));
        assert!(browser.split.is_none());
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(a));
    }

    #[test]
    fn undo_keeps_a_split_on_screen_that_was_put_away_when_edited() {
        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let [a, b, c, d] = ["a.example", "b.example", "c.example", "d.example"]
            .map(|url| browser.open_tab(url).unwrap());
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);
        browser.park_split();
        browser.activate_tab(d);
        let undo = browser
            .split_change(a, |browser| browser.remove_from_split(a))
            .unwrap();
        browser.activate_tab(b);
        assert_eq!(browser.visible_tabs(), [Some(b), Some(c)]);

        assert!(browser.undo_split_change(undo));
        assert!(browser.split == Split::of(&[a, b, c], 0.5));
        assert!(browser.parked_splits.is_empty());
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b), Some(c)]);
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(b));
    }

    #[test]
    fn activating_another_tab_preserves_the_split_group() {
        let mut browser = Browser::default();
        let left = browser.open_tab("left.example").unwrap();
        let right = browser.open_tab("right.example").unwrap();
        let other = browser.open_tab("other.example").unwrap();
        browser.place_split(left, 0);
        browser.place_split(right, 1);

        browser.activate_tab(other);
        assert_eq!(browser.visible_tabs(), [Some(other), None]);
        assert_eq!(
            browser.split.map(|split| split.panes[..2].to_vec()),
            Some(vec![Some(left), Some(right)])
        );

        browser.activate_tab(right);
        assert_eq!(browser.visible_tabs(), [Some(left), Some(right)]);
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(right));
    }

    #[test]
    fn swapping_preserves_the_group_when_another_tab_is_selected() {
        let mut browser = Browser::default();
        let first = browser.open_tab("one.example").unwrap();
        let second = browser.open_tab("two.example").unwrap();
        let third = browser.open_tab("three.example").unwrap();
        browser.place_split(second, 1);
        browser.place_split(first, 1);
        assert_eq!(browser.visible_tabs(), [Some(second), Some(first)]);
        assert_eq!(browser.focused_side(), 1);
        browser.swap_split();
        assert_eq!(browser.focused_side(), 0);
        browser.activate_tab(third);
        assert_eq!(browser.visible_tabs(), [Some(third), None]);
        assert!(browser.tab(first).is_some());
        browser.close_tab(third);
        assert_eq!(
            browser.split.map(|split| split.panes[..2].to_vec()),
            Some(vec![Some(first), Some(second)])
        );
        assert_eq!(browser.visible_tabs(), [Some(first), Some(second)]);
    }

    #[test]
    fn placing_the_page_on_screen_pairs_it_with_the_last_used_tab() {
        let mut browser = Browser::default();
        let first = browser.open_tab("one.example").unwrap();
        let second = browser.open_tab("two.example").unwrap();
        browser.open_tab("three.example").unwrap();
        browser.activate_tab(second);
        browser.activate_tab(first);
        browser.place_split(first, 1);
        assert_eq!(browser.visible_tabs(), [Some(second), Some(first)]);

        browser.exit_split(Some(first));
        browser.place_split(first, 0);
        assert_eq!(browser.visible_tabs(), [Some(first), Some(second)]);
    }

    #[test]
    fn a_new_split_parks_the_hidden_one_until_its_tab_is_shown() {
        let mut browser = Browser::default();
        let first = browser.open_tab("one.example").unwrap();
        let second = browser.open_tab("two.example").unwrap();
        let third = browser.open_tab("three.example").unwrap();
        let fourth = browser.open_tab("four.example").unwrap();
        browser.activate_tab(first);
        browser.place_split(second, 1);
        browser.activate_tab(third);
        browser.place_split(fourth, 1);
        assert_eq!(browser.visible_tabs(), [Some(third), Some(fourth)]);

        browser.activate_tab(first);
        assert_eq!(browser.visible_tabs(), [Some(first), Some(second)]);
        browser.activate_tab(fourth);
        assert_eq!(browser.visible_tabs(), [Some(third), Some(fourth)]);
        assert_eq!(browser.parked_splits.len(), 1);
    }

    #[test]
    fn a_tab_leaves_its_parked_split_when_closed_or_split_again() {
        let mut browser = Browser::default();
        let first = browser.open_tab("one.example").unwrap();
        let second = browser.open_tab("two.example").unwrap();
        let third = browser.open_tab("three.example").unwrap();
        browser.activate_tab(first);
        browser.place_split(second, 1);
        browser.park_split();
        browser.activate_tab(third);
        // Splitting a parked tab with another page takes it out of its old split.
        browser.place_split(first, 1);
        assert_eq!(browser.visible_tabs(), [Some(third), Some(first)]);
        assert!(browser.parked_splits.is_empty());
        browser.activate_tab(second);
        assert_eq!(browser.visible_tabs(), [Some(second), None]);

        // So does picking it for an open split picker.
        browser.place_split(first, 0);
        browser.park_split();
        browser.begin_split(third, 0);
        browser.activate_tab(second);
        assert_eq!(browser.visible_tabs(), [Some(third), Some(second)]);
        assert_eq!(browser.parked_splits.len(), 0);

        browser.park_split();
        browser.close_tab(second);
        assert!(browser.parked_splits.is_empty());
        browser.activate_tab(third);
        assert_eq!(browser.visible_tabs(), [Some(third), None]);
    }

    #[test]
    fn a_lone_tab_has_nothing_to_split_with() {
        let mut browser = Browser::default();
        let only = browser.open_tab("one.example").unwrap();
        browser.place_split(only, 1);
        assert!(browser.split.is_none());
        assert_eq!(browser.visible_tabs(), [Some(only), None]);
    }

    #[test]
    fn configured_split_limit_exposes_additional_grid_cells() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let tabs: Vec<_> = [
            "one.example",
            "two.example",
            "three.example",
            "four.example",
        ]
        .into_iter()
        .map(|url| browser.open_tab(url).unwrap())
        .collect();
        browser.place_split(tabs[0], 0);
        browser.place_split(tabs[1], 1);
        assert_eq!(browser.visible_tabs().len(), 2);
        assert!(browser.add_split_pane(false));
        browser.place_split(tabs[2], 2);
        assert_eq!(browser.visible_tabs().len(), 3);
        assert!(browser.add_split_pane(false));
        browser.place_split(tabs[3], 3);
        assert!(!browser.add_split_pane(false));
        assert_eq!(
            browser.visible_tabs(),
            tabs.into_iter().map(Some).collect::<Vec<_>>()
        );
    }

    #[test]
    fn only_one_empty_pane_waits_for_a_tab_at_a_time() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b, c] =
            ["a.example", "b.example", "c.example"].map(|url| browser.open_tab(url).unwrap());
        browser.activate_tab(a);
        browser.place_split(b, 1);
        assert!(browser.add_split_pane(false));
        assert!(!browser.add_split_pane(false));
        browser.activate_tab(c);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b), Some(c)]);
        assert!(browser.add_split_pane(false));
    }

    #[test]
    fn cancelling_an_added_pane_keeps_the_layout_it_had() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b] = ["a.example", "b.example"].map(|url| browser.open_tab(url).unwrap());
        browser.activate_tab(a);
        browser.place_split(b, 1);

        // An even grid stays even, so the next pane joins the grid.
        assert!(browser.add_split_pane(true));
        browser.cancel_split_picker(2);
        assert!(browser.split.unwrap().rows.is_none());
        assert!(browser.add_split_pane(false));
        assert_eq!(browser.split.unwrap().row_ranges(), [0..2, 2..3]);
        browser.cancel_split_picker(2);

        // A layout arranged by hand stays as it was.
        assert!(browser.move_pane(1, 0, PaneDrop::Below));
        let arranged = browser.split.unwrap().rows;
        assert_eq!(browser.split.unwrap().row_ranges(), [0..1, 1..2]);
        for below in [true, false] {
            assert!(browser.add_split_pane(below));
            browser.cancel_split_picker(2);
            assert!(browser.split.unwrap().rows == arranged, "below: {below}");
        }
    }

    #[test]
    fn lowering_the_pane_limit_turns_the_last_panes_into_normal_tabs() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b, x, c, d, e, f, g] = [
            "a.example",
            "b.example",
            "x.example",
            "c.example",
            "d.example",
            "e.example",
            "f.example",
            "g.example",
        ]
        .map(|url| browser.open_tab(url).unwrap());
        let split = |browser: &mut Browser, tabs: &[TabId]| {
            browser.activate_tab(tabs[0]);
            for (side, tab) in tabs.iter().enumerate().skip(1) {
                if side > 1 {
                    assert!(browser.add_split_pane(false));
                }
                browser.place_split(*tab, side);
            }
        };
        split(&mut browser, &[e, f, g]);
        browser.park_split();
        split(&mut browser, &[a, b, c, d]);
        browser.activate_tab(b);
        let revision = browser.session_revision();

        browser.set_split_view_limit(2);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b)]);
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(b));
        assert_eq!(browser.parked_splits[0].tabs().collect::<Vec<_>>(), [e, f]);
        // The panes that left sit right after the split's other tabs.
        assert_eq!(
            browser
                .tabs()
                .iter()
                .map(|tab| tab.id())
                .collect::<Vec<_>>(),
            [a, b, c, d, x, e, f, g]
        );
        assert_ne!(browser.session_revision(), revision);

        // Raising the limit does not pull them back in.
        browser.set_split_view_limit(4);
        assert_eq!(browser.split.unwrap().tabs().collect::<Vec<_>>(), [a, b]);
        assert!(!browser.splits().any(|split| split.contains(g)));
    }

    #[test]
    fn a_pane_past_the_limit_lands_after_the_split_in_its_own_section() {
        use crate::tab::TabSection;

        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let [q, p, a] =
            ["q.example", "p.example", "a.example"].map(|url| browser.open_tab(url).unwrap());
        browser.move_tab_to(q, TabSection::Pinned, 0).unwrap();
        browser.move_tab_to(p, TabSection::Pinned, 1).unwrap();
        browser.split = Split::of(&[p, a, q], 0.5);
        browser.activate_tab(p);

        browser.set_split_view_limit(2);
        assert_eq!(browser.visible_tabs(), [Some(p), Some(a)]);
        assert_eq!(
            browser
                .section_tabs(TabSection::Pinned)
                .map(|tab| tab.id())
                .collect::<Vec<_>>(),
            [p, q]
        );
    }

    #[test]
    fn a_pane_past_the_limit_leaves_its_folder_to_follow_the_kept_panes() {
        use crate::browser::folders::Node;
        use crate::tab::TabSection;

        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let [a, b, c] =
            ["a.example", "b.example", "c.example"].map(|url| browser.open_tab(url).unwrap());
        let folder = browser.create_folder(&[c], "F").unwrap();
        assert!(browser.move_folder(folder, None, 0));
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);

        browser.set_split_view_limit(2);
        assert_eq!(
            browser.section_root(TabSection::Regular),
            [
                Node::Folder(folder),
                Node::Tab(a),
                Node::Tab(b),
                Node::Tab(c)
            ]
        );
    }

    #[test]
    fn panes_past_the_limit_keep_their_order_without_a_kept_tab_to_follow() {
        use crate::tab::TabSection;

        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b, c, d, x] = [
            "a.example",
            "b.example",
            "c.example",
            "d.example",
            "x.example",
        ]
        .map(|url| browser.open_tab(url).unwrap());
        browser.move_tab_to(d, TabSection::Pinned, 0).unwrap();
        browser.move_tab_to(x, TabSection::Pinned, 1).unwrap();
        browser.move_tab_to(c, TabSection::Pinned, 2).unwrap();
        browser.split = Split::of(&[a, b, c, d], 0.5);
        browser.activate_tab(a);

        browser.set_split_view_limit(2);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b)]);
        assert_eq!(
            browser
                .section_tabs(TabSection::Pinned)
                .map(|tab| tab.id())
                .collect::<Vec<_>>(),
            [x, c, d]
        );
    }

    #[test]
    fn a_full_split_keeps_its_rows_when_an_edge_pane_is_replaced() {
        let mut browser = Browser {
            split_view_limit: 2,
            ..Browser::default()
        };
        let [a, b, c] =
            ["a.example", "b.example", "c.example"].map(|url| browser.open_tab(url).unwrap());
        let mut split = Split::of(&[a, b], 0.5).unwrap();
        let mut rows = [0; MAX_PANES];
        rows[1] = 1;
        split.rows = Some(rows);
        browser.split = Some(split);
        browser.activate_tab(a);

        browser.split_to_edge(c, false);
        let split = browser.split.unwrap();
        assert_eq!(split.tabs().collect::<Vec<_>>(), [a, c]);
        assert_eq!(split.row_ranges(), [0..1, 1..2]);
    }

    #[test]
    fn a_link_from_a_full_split_replaces_a_neighbour_in_its_own_row() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b, c, d] = ["a.example", "b.example", "c.example", "d.example"]
            .map(|url| browser.open_tab(url).unwrap());
        let mut split = Split::of(&[a, b, c, d], 0.5).unwrap();
        let mut rows = [0; MAX_PANES];
        rows[1..4].copy_from_slice(&[1, 1, 2]);
        split.rows = Some(rows);
        browser.split = Some(split);
        browser.activate_tab(c);

        assert_eq!(browser.link_side(c), 1);
        assert_eq!(browser.link_side(b), 2);
        // A tab alone in its row falls back to the next pane, else the one before.
        assert_eq!(browser.link_side(a), 1);
        assert_eq!(browser.link_side(d), 2);
    }

    #[test]
    fn splitting_a_tab_to_the_edge_it_holds_keeps_the_layout() {
        let mut browser = Browser {
            split_view_limit: 2,
            ..Browser::default()
        };
        let [a, b] = ["a.example", "b.example"].map(|url| browser.open_tab(url).unwrap());
        let mut split = Split::of(&[a, b], 0.5).unwrap();
        let mut rows = [0; MAX_PANES];
        rows[1] = 1;
        split.rows = Some(rows);
        browser.split = Some(split);
        browser.activate_tab(a);

        browser.split_to_edge(b, false);
        let split = browser.split.unwrap();
        assert_eq!(split.tabs().collect::<Vec<_>>(), [a, b]);
        assert_eq!(split.row_ranges(), [0..1, 1..2]);
        assert_eq!(browser.active_tab().unwrap().id(), b);
    }

    #[test]
    fn a_closed_tab_does_not_take_an_edge_of_a_full_split() {
        let mut browser = Browser {
            split_view_limit: 2,
            ..Browser::default()
        };
        let [a, b, c] =
            ["a.example", "b.example", "c.example"].map(|url| browser.open_tab(url).unwrap());
        browser.split = Split::of(&[a, b], 0.5);
        browser.activate_tab(a);
        browser.close_tab(c);

        browser.split_to_edge(c, true);
        assert_eq!(browser.split.unwrap().tabs().collect::<Vec<_>>(), [a, b]);
    }

    #[test]
    fn an_active_tab_that_leaves_the_split_shows_alone() {
        let mut browser = Browser {
            split_view_limit: 3,
            ..Browser::default()
        };
        let [a, b, c] =
            ["a.example", "b.example", "c.example"].map(|url| browser.open_tab(url).unwrap());
        browser.activate_tab(a);
        browser.place_split(b, 1);
        assert!(browser.add_split_pane(false));
        browser.place_split(c, 2);

        browser.set_split_view_limit(2);
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(c));
        assert_eq!(browser.visible_tabs(), [Some(c), None]);
        assert_eq!(
            browser
                .splits()
                .map(|split| split.tabs().collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            [vec![a, b]]
        );
        browser.activate_tab(a);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b)]);
    }

    #[test]
    fn panes_arranged_by_hand_keep_their_rows_as_tabs_come_and_go() {
        let mut browser = Browser {
            split_view_limit: 5,
            ..Browser::default()
        };
        let [a, b, c, d, e] = ["a", "b", "c", "d", "e"]
            .map(|host| browser.open_tab(&format!("{host}.example")).unwrap());
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(a);
        assert!(browser.move_pane(1, 0, PaneDrop::Below));
        let rows = |browser: &Browser| browser.split.unwrap().row_ranges();
        assert_eq!(rows(&browser), [0..1, 1..2, 2..3]);

        browser.split_to_edge(d, false);
        assert_eq!(rows(&browser), [0..1, 1..2, 2..4]);
        browser.split_to_edge(e, true);
        assert_eq!(browser.visible_tabs()[..2], [Some(e), Some(a)]);
        assert_eq!(rows(&browser), [0..2, 2..3, 3..5]);

        browser.remove_from_split(b);
        assert_eq!(rows(&browser), [0..2, 2..4]);
        assert!(browser.add_split_pane(false));
        assert_eq!(rows(&browser), [0..2, 2..5]);
    }

    #[test]
    fn swapping_a_pane_trades_places_with_its_neighbour() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b, c] =
            ["a", "b", "c"].map(|host| browser.open_tab(&format!("{host}.example")).unwrap());
        browser.split = Split::of(&[a, b, c], 0.5);
        browser.activate_tab(b);
        browser.swap_split_of(b);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(c), Some(b)]);
        browser.swap_split_of(b);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b), Some(c)]);
    }

    #[test]
    fn the_active_pane_moves_within_its_row_and_focus_steps_in_reading_order() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b, c, d] =
            ["a", "b", "c", "d"].map(|host| browser.open_tab(&format!("{host}.example")).unwrap());
        browser.split = Split::of(&[a, b, c, d], 0.5);
        browser.activate_tab(a);
        assert_eq!(browser.pane_tab_after(1), Some(b));
        assert_eq!(browser.pane_tab_after(-1), Some(d));
        assert!(!browser.move_active_pane(-1));
        assert!(browser.move_active_pane(1));
        assert_eq!(browser.visible_tabs(), [Some(b), Some(a), Some(c), Some(d)]);
        assert_eq!(browser.active_tab().map(|tab| tab.id()), Some(a));

        // The top right pane never lands at the bottom left, nor the other way round.
        assert!(!browser.move_active_pane(1));
        browser.activate_tab(c);
        assert!(!browser.move_active_pane(-1));
        assert_eq!(browser.visible_tabs(), [Some(b), Some(a), Some(c), Some(d)]);
    }

    #[test]
    fn a_pane_added_below_starts_a_row_and_evening_resets_the_ratio() {
        let mut browser = Browser {
            split_view_limit: 4,
            ..Browser::default()
        };
        let [a, b] = ["a", "b"].map(|host| browser.open_tab(&format!("{host}.example")).unwrap());
        browser.split = Split::of(&[a, b], 0.3);
        browser.activate_tab(a);
        assert!(browser.add_split_pane(true));
        assert_eq!(browser.split.unwrap().row_ranges(), [0..2, 2..3]);
        assert_eq!(browser.visible_tabs(), [Some(a), Some(b), None]);
        browser.even_split();
        assert!(browser.split.unwrap().is_even());
    }
}
