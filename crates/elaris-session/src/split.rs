// SPDX-License-Identifier: GPL-3.0-only

//! Split topology, pane movement and hit testing in logical coordinates.
use crate::tabs::TabId;
pub const DIVIDER: f32 = 8.0;
const MIN_PANE: f32 = 240.0;
pub const MAX_PANES: usize = 64;

#[derive(Clone, Copy, PartialEq)]
pub struct Split {
    pub panes: [Option<TabId>; MAX_PANES],
    pub pane_count: usize,
    /// Fraction of row space before the divider after each pane, excluding gaps.
    /// Zero leaves that boundary at its evenly spaced position.
    pub dividers: [f32; MAX_PANES],
    /// The row each pane sits in, never decreasing along `panes`, once panes were moved by
    /// hand. `None` lays them out as an even grid.
    pub rows: Option<[u8; MAX_PANES]>,
}

/// Where a pane dragged over another lands: in its place, beside it in its row, or in a new row
/// above or below that row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneDrop {
    Swap,
    Before,
    After,
    Above,
    Below,
}

impl PaneDrop {
    /// The drop for `point` as fractions of the pane under it: the nearest edge within a quarter
    /// of the pane, else the middle.
    pub fn at(point: [f32; 2]) -> Self {
        let [x, y] = point;
        [
            (x, Self::Before),
            (1.0 - x, Self::After),
            (y, Self::Above),
            (1.0 - y, Self::Below),
        ]
        .into_iter()
        .filter(|(distance, _)| *distance < 0.25)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Self::Swap, |(_, drop)| drop)
    }
}

impl Split {
    /// The split's panes, empty ones included. A split never holds more than the Maximum panes
    /// limit: the browser turns the rest into normal tabs.
    pub fn panes(&self) -> &[Option<TabId>] {
        &self.panes[..self.pane_count.min(MAX_PANES)]
    }

    /// This split cut to its first `limit` tabs, without empty panes, and the tabs past them.
    /// The split is gone when fewer than two tabs remain.
    pub fn trimmed(&self, limit: usize) -> (Option<Self>, Vec<TabId>) {
        let Some(mut split) = self.compacted(None) else {
            return (None, Vec::new());
        };
        let limit = limit.min(split.pane_count);
        let leaving = split.panes[limit..split.pane_count]
            .iter_mut()
            .filter_map(Option::take)
            .collect();
        (split.compacted(None), leaving)
    }

    pub fn tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.panes().iter().flatten().copied()
    }

    pub fn contains(&self, id: TabId) -> bool {
        self.tabs().any(|tab| tab == id)
    }

    /// The split's tabs in order without `drop` or empty panes, while at least two remain.
    pub fn compacted(&self, drop: Option<TabId>) -> Option<Self> {
        let mut panes = [None; MAX_PANES];
        let mut rows = [0; MAX_PANES];
        let mut pane_count = 0;
        for (index, pane) in self.panes().iter().enumerate() {
            let Some(tab) = *pane else { continue };
            if Some(tab) != drop && !panes[..pane_count].contains(&Some(tab)) {
                panes[pane_count] = Some(tab);
                rows[pane_count] = self.rows.map_or(0, |rows| rows[index]);
                pane_count += 1;
            }
        }
        (pane_count >= 2).then(|| {
            Self {
                panes,
                pane_count,
                dividers: [0.0; MAX_PANES],
                rows: self.rows.map(|_| rows),
            }
            .keep_dividers(self)
        })
    }

    /// A split of `tabs` in this order, laid out as an even grid.
    pub fn of(tabs: &[TabId], ratio: f32) -> Option<Self> {
        let mut panes = [None; MAX_PANES];
        for (pane, tab) in panes.iter_mut().zip(tabs) {
            *pane = Some(*tab);
        }
        let mut split = Self {
            panes,
            pane_count: tabs.len().min(MAX_PANES),
            dividers: [0.0; MAX_PANES],
            rows: None,
        }
        .compacted(None)?;
        split.apply_ratio(ratio);
        Some(split)
    }

    pub(crate) fn apply_ratio(&mut self, ratio: f32) {
        if ratio == 0.5 {
            return;
        }
        for row in self.row_ranges() {
            let n = row.len();
            if n < 2 {
                continue;
            }
            let equal = 1.0 / n as f32;
            let first = if self.pane_count == 2 {
                ratio.max(0.0001)
            } else {
                (equal + ratio - 0.5).clamp(equal * 0.5, 1.0 - (n - 1) as f32 * equal * 0.5)
            };
            for i in 0..n - 1 {
                self.dividers[row.start + i] = first + (1.0 - first) * i as f32 / (n - 1) as f32;
            }
        }
    }

    /// Keep boundaries with intact rows, even when earlier rows disappeared.
    pub fn keep_dividers(mut self, old: &Self) -> Self {
        self.dividers.fill(0.0);
        if old.is_even() {
            return self;
        }
        let previous = old.row_ranges();
        for row in self.row_ranges() {
            if let Some(source) = previous
                .iter()
                .find(|r| old.panes[(*r).clone()] == self.panes[row.clone()])
            {
                self.dividers[row.clone()].copy_from_slice(&old.dividers[source.clone()]);
                // A standalone pair used a pixel minimum. In a grid each pane
                // must have at least half its equal share.
                if old.pane_count == 2 && self.pane_count > 2 && row.len() == 2 {
                    self.dividers[row.start] = self.dividers[row.start].clamp(0.25, 0.75);
                }
            }
        }
        self
    }

    pub fn is_even(&self) -> bool {
        self.dividers == [0.0; MAX_PANES]
    }

    fn boundary(&self, row: &std::ops::Range<usize>, column: usize) -> f32 {
        if column == 0 {
            return 0.0;
        }
        if column == row.len() {
            return 1.0;
        }
        let position = self.dividers[row.start + column - 1];
        if position == 0.0 {
            column as f32 / row.len() as f32
        } else {
            position
        }
    }

    pub(crate) fn valid_dividers(&self) -> bool {
        self.row_ranges().into_iter().all(|row| {
            // Adjacent saved positions can each round by half a ten-thousandth.
            let min = if self.pane_count == 2 {
                0.0
            } else {
                0.5 / row.len() as f32 - 0.000101
            };
            self.dividers[row.end - 1] == 0.0
                && (0..row.len())
                    .all(|i| self.boundary(&row, i + 1) - self.boundary(&row, i) >= min)
        })
    }

    fn divider_row(&self, index: usize) -> Option<std::ops::Range<usize>> {
        self.row_ranges()
            .into_iter()
            .find(|r| r.contains(&index) && index + 1 < r.end)
    }

    /// Position excluding divider gaps, in pixels from the start of the row.
    pub fn divider_position(&self, width: f32, index: usize) -> Option<f32> {
        let row = self.divider_row(index)?;
        let share = self.boundary(&row, index + 1 - row.start);
        Some(if self.pane_count == 2 {
            widths(width, share)[0]
        } else {
            share * available(width, row.len())
        })
    }

    /// Move just the boundary after pane `index`. Returns true on reaching a limit.
    pub fn resize(&mut self, width: f32, index: usize, position: f32) -> bool {
        let Some(row) = self.divider_row(index) else {
            return false;
        };
        let space = available(width, row.len());
        if space == 0.0 || !position.is_finite() {
            return false;
        }
        let column = index + 1 - row.start;
        let (left, right) = if self.pane_count == 2 {
            let min = MIN_PANE.min(space / 2.0);
            (min, space - min)
        } else {
            let min = space / (2 * row.len()) as f32;
            let left = self.boundary(&row, column - 1) * space + min;
            let right = self.boundary(&row, column + 1) * space - min;
            (left, right.max(left))
        };
        let next = position.clamp(left, right);
        let share = next / space;
        let old = self.dividers[index];
        self.dividers[index] = if share == column as f32 / row.len() as f32 {
            0.0
        } else {
            share
        };
        self.dividers[index] != old && (next == left || next == right)
    }

    /// The panes of each row, in order.
    pub fn row_ranges(&self) -> Vec<std::ops::Range<usize>> {
        let count = self.panes().len();
        let Some(rows) = self.rows else {
            let columns = (count as f32).sqrt().ceil().max(1.0) as usize;
            return (0..count)
                .step_by(columns)
                .map(|start| start..(start + columns).min(count))
                .collect();
        };
        let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
        for index in 0..count {
            match ranges.last_mut() {
                Some(range) if rows[range.start] == rows[index] => range.end = index + 1,
                _ => ranges.push(index..index + 1),
            }
        }
        ranges
    }

    /// Rows share height evenly. Edges sit on whole pixels from
    /// `rect`'s origin, since a page drawn off the pixel grid is resampled and blurs.
    pub fn pane_rect(&self, rect: [f32; 4], index: usize) -> [f32; 4] {
        let [x, y, width, height] = self.exact_rect(rect, index);
        let left = (x - rect[0]).round();
        let top = (y - rect[1]).round();
        [
            rect[0] + left,
            rect[1] + top,
            (x + width - rect[0]).round() - left,
            (y + height - rect[1]).round() - top,
        ]
    }

    fn exact_rect(&self, rect: [f32; 4], index: usize) -> [f32; 4] {
        let [x, y, width, height] = rect;
        let ranges = self.row_ranges();
        let Some(row) = ranges.iter().position(|range| range.contains(&index)) else {
            return [x, y, 0.0, 0.0];
        };
        let rows = ranges.len();
        let cell_height = (height - DIVIDER * (rows - 1) as f32).max(0.0) / rows as f32;
        let top = y + row as f32 * (cell_height + DIVIDER);
        let columns = ranges[row].len();
        let column = index - ranges[row].start;
        if columns == 1 {
            return [x, top, width, cell_height];
        }
        if rows == 1 && columns == 2 {
            let [left, right] = widths(width, self.boundary(&ranges[row], 1));
            return if column == 0 {
                [x, top, left, cell_height]
            } else {
                [x + left + DIVIDER, top, right, cell_height]
            };
        }
        let space = available(width, columns);
        let left = self.boundary(&ranges[row], column) * space;
        let right = self.boundary(&ranges[row], column + 1) * space;
        [
            x + left + column as f32 * DIVIDER,
            top,
            right - left,
            cell_height,
        ]
    }

    /// The pane under `point`, outside the gaps between panes.
    pub fn pane_at(&self, rect: [f32; 4], point: [f32; 2]) -> Option<usize> {
        (0..self.panes().len()).find(|index| {
            let [x, y, width, height] = self.pane_rect(rect, *index);
            point[0] >= x && point[0] < x + width && point[1] >= y && point[1] < y + height
        })
    }

    /// This split with one more empty pane, at the end of the last row.
    pub fn grown(&self) -> Self {
        let mut split = *self;
        if split.pane_count < MAX_PANES {
            if let (Some(rows), Some(last)) = (&mut split.rows, split.pane_count.checked_sub(1)) {
                rows[split.pane_count] = rows[last];
            }
            split.panes[split.pane_count] = None;
            split.pane_count += 1;
        }
        split.keep_dividers(self)
    }

    /// The pane `step` places from pane `at` in the same row, if the row has one there.
    pub fn row_neighbor(&self, at: usize, step: isize) -> Option<usize> {
        let to = at.checked_add_signed(step)?;
        self.row_ranges()
            .into_iter()
            .any(|row| row.contains(&at) && row.contains(&to))
            .then_some(to)
    }

    /// This split with one more empty pane in a new row below the others.
    pub fn grown_below(&self) -> Self {
        let mut split = *self;
        if split.pane_count < MAX_PANES {
            let mut rows = [0; MAX_PANES];
            for (row, range) in self.row_ranges().into_iter().enumerate() {
                rows[range].fill(row as u8);
            }
            rows[split.pane_count] = self.row_ranges().len() as u8;
            split.rows = Some(rows);
            split.panes[split.pane_count] = None;
            split.pane_count += 1;
        }
        split.keep_dividers(self)
    }

    /// Takes out pane `index`; the panes after it move up, keeping their rows.
    pub fn remove_pane(&mut self, index: usize) {
        let count = self.pane_count.min(MAX_PANES);
        if index >= count {
            return;
        }
        let old = *self;
        self.panes.copy_within(index + 1..count, index);
        if let Some(rows) = &mut self.rows {
            rows.copy_within(index + 1..count, index);
            rows[count - 1] = 0;
        }
        self.pane_count = count - 1;
        self.panes[self.pane_count] = None;
        *self = self.keep_dividers(&old);
    }

    /// This split with pane `from` dropped on pane `to`, or `None` when that changes nothing.
    pub fn moved(&self, from: usize, to: usize, drop: PaneDrop) -> Option<Self> {
        let count = self.panes().len();
        if from == to || from >= count || to >= count {
            return None;
        }
        let mut split = *self;
        if drop == PaneDrop::Swap {
            split.panes.swap(from, to);
            return Some(split);
        }
        // Rows are numbered with gaps, so a new row fits between two others.
        let mut row = vec![0; count];
        for (index, range) in self.row_ranges().into_iter().enumerate() {
            row[range].fill(index * 2 + 1);
        }
        let mut panes: Vec<_> = self.panes().iter().copied().zip(row).collect();
        let target = panes[to];
        let (pane, _) = panes.remove(from);
        let to = if from < to { to - 1 } else { to };
        let (index, row) = match drop {
            PaneDrop::Before => (to, target.1),
            PaneDrop::After => (to + 1, target.1),
            PaneDrop::Above => (
                panes
                    .iter()
                    .position(|entry| entry.1 == target.1)
                    .unwrap_or(to),
                target.1 - 1,
            ),
            PaneDrop::Below => (
                panes
                    .iter()
                    .rposition(|entry| entry.1 == target.1)
                    .unwrap_or(to)
                    + 1,
                target.1 + 1,
            ),
            PaneDrop::Swap => unreachable!(),
        };
        panes.insert(index, (pane, row));
        let mut rows = [0; MAX_PANES];
        let mut number = 0;
        for (index, (pane, row)) in panes.iter().enumerate() {
            if index > 0 && *row != panes[index - 1].1 {
                number += 1;
            }
            split.panes[index] = *pane;
            rows[index] = number;
        }
        split.rows = Some(rows);
        (split.panes() != self.panes() || split.row_ranges() != self.row_ranges())
            .then(|| split.keep_dividers(self))
    }
}

pub fn widths(width: f32, ratio: f32) -> [f32; 2] {
    let available = (width - DIVIDER).max(0.0);
    let min = MIN_PANE.min(available / 2.0);
    let left = (available * ratio).clamp(min, available - min);
    [left, available - left]
}

fn available(width: f32, columns: usize) -> f32 {
    (width - DIVIDER * (columns - 1) as f32).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_hit_testing_finds_each_cell_and_ignores_gaps() {
        let split = Split::of(
            &[
                TabId::from_raw(1),
                TabId::from_raw(2),
                TabId::from_raw(3),
                TabId::from_raw(4),
            ],
            0.5,
        )
        .unwrap();
        let rect = [0.0, 0.0, 408.0, 408.0];
        assert_eq!(split.pane_at(rect, [100.0, 100.0]), Some(0));
        assert_eq!(split.pane_at(rect, [300.0, 100.0]), Some(1));
        assert_eq!(split.pane_at(rect, [100.0, 300.0]), Some(2));
        assert_eq!(split.pane_at(rect, [300.0, 300.0]), Some(3));
        assert_eq!(split.pane_at(rect, [204.0, 100.0]), None);
    }

    fn tabs(count: u64) -> Vec<TabId> {
        (1..=count).map(TabId::from_raw).collect()
    }

    #[test]
    fn second_divider_only_resizes_its_neighbors_and_snaps_once_per_limit() {
        let mut split = Split::of(&tabs(3), 0.5)
            .unwrap()
            .moved(2, 1, PaneDrop::After)
            .unwrap();
        let widths =
            |split: &Split| [0, 1, 2].map(|i| split.pane_rect([0.0, 0.0, 916.0, 400.0], i)[2]);
        assert_eq!(widths(&split), [300.0; 3]);
        assert!(!split.resize(916.0, 1, 660.0));
        assert_eq!(widths(&split), [300.0, 360.0, 240.0]);
        assert!(split.resize(916.0, 1, 950.0));
        assert!(!split.resize(916.0, 1, 951.0));
        assert_eq!(widths(&split), [300.0, 450.0, 150.0]);
        assert!(split.resize(916.0, 1, 0.0));
        assert_eq!(widths(&split), [300.0, 150.0, 450.0]);
        assert!(split.resize(916.0, 0, 0.0));
        assert_eq!(widths(&split), [150.0, 300.0, 450.0]);
    }

    #[test]
    fn adding_a_row_applies_the_grid_minimum_to_a_narrow_pair() {
        let pair = Split::of(&tabs(2), 0.15).unwrap();
        for grid in [pair.grown(), pair.grown_below()] {
            assert_eq!(grid.divider_position(2008.0, 0), Some(500.0));
            assert!(grid.valid_dividers());
        }
    }

    #[test]
    fn removing_a_row_preserves_the_next_rows_dividers() {
        let mut split = Split::of(&tabs(4), 0.5).unwrap();
        split.resize(1008.0, 2, 400.0);
        split.remove_pane(0);
        // An automatic grid reflows, changing both rows.
        assert!(split.is_even());
        let mut split = Split::of(&tabs(4), 0.5).unwrap();
        let mut rows = [0; MAX_PANES];
        rows[2..4].fill(1);
        split.rows = Some(rows);
        split.resize(1008.0, 2, 400.0);
        split.remove_pane(0);
        split.remove_pane(0);
        assert_eq!(split.divider_position(1008.0, 0), Some(400.0));
    }

    #[test]
    fn dropping_panes_beside_each_other_turns_a_grid_into_one_row() {
        let grid = Split::of(&tabs(4), 0.5).unwrap();
        assert_eq!(grid.row_ranges(), [0..2, 2..4]);
        let row = grid
            .moved(2, 1, PaneDrop::After)
            .and_then(|split| split.moved(3, 2, PaneDrop::After))
            .unwrap();
        assert_eq!(row.row_ranges(), vec![0..4]);
        assert_eq!(row.panes(), grid.panes());
        assert_eq!(
            row.pane_rect([0.0, 0.0, 1032.0, 600.0], 3),
            [780.0, 0.0, 252.0, 600.0]
        );
    }

    #[test]
    fn dropping_on_a_top_or_bottom_edge_starts_a_new_row() {
        let pair = Split::of(&tabs(2), 0.5).unwrap();
        let below = pair.moved(1, 0, PaneDrop::Below).unwrap();
        assert_eq!(below.panes(), pair.panes());
        assert_eq!(below.row_ranges(), [0..1, 1..2]);
        assert_eq!(
            below.pane_rect([0.0, 0.0, 800.0, 608.0], 1),
            [0.0, 308.0, 800.0, 300.0]
        );
        let above = pair.moved(1, 0, PaneDrop::Above).unwrap();
        assert_eq!(above.panes()[0], pair.panes()[1]);
        assert_eq!(above.row_ranges(), [0..1, 1..2]);

        let column = Split::of(&tabs(3), 0.5)
            .and_then(|split| split.moved(0, 2, PaneDrop::Above))
            .unwrap();
        assert_eq!(column.row_ranges(), [0..1, 1..2, 2..3]);
        assert_eq!(
            column.panes(),
            [2, 1, 3].map(|id| Some(TabId::from_raw(id)))
        );
    }

    #[test]
    fn swapping_keeps_the_layout_and_a_drop_in_place_changes_nothing() {
        let grid = Split::of(&tabs(4), 0.5).unwrap();
        let swapped = grid.moved(0, 3, PaneDrop::Swap).unwrap();
        assert_eq!(
            swapped.panes(),
            [4, 2, 3, 1].map(|id| Some(TabId::from_raw(id)))
        );
        assert!(swapped.rows.is_none());
        assert!(grid.moved(0, 0, PaneDrop::Swap).is_none());
        assert!(grid.moved(0, 1, PaneDrop::Before).is_none());
        assert!(grid.moved(1, 0, PaneDrop::After).is_none());
    }

    #[test]
    fn a_drop_lands_on_the_nearest_edge_or_swaps_in_the_middle() {
        assert_eq!(PaneDrop::at([0.5, 0.5]), PaneDrop::Swap);
        assert_eq!(PaneDrop::at([0.1, 0.5]), PaneDrop::Before);
        assert_eq!(PaneDrop::at([0.9, 0.5]), PaneDrop::After);
        assert_eq!(PaneDrop::at([0.5, 0.05]), PaneDrop::Above);
        assert_eq!(PaneDrop::at([0.2, 0.95]), PaneDrop::Below);
    }
}
