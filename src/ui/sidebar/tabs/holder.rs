// SPDX-License-Identifier: GPL-3.0-only

//! What holds a row of the pinned or regular list: the gap above it, its indent, and the blocks of
//! the folders it sits in.

use std::hash::{Hash, Hasher};

use elaris_ui::{El, Transition, col, el, memo};

use super::row::TabLook;
use crate::tab::FolderId;
use crate::ui::theme::{self, Theme};

#[cfg(test)]
mod tests;

#[cfg(test)]
thread_local! {
    /// Off, every row is drawn again on every change, for the tests to compare the kept rows with.
    static KEEPS_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// How many rows of tabs on their own this thread has drawn.
    static ROWS_DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Everything that holds a row, apart from the theme. [`Holder::hold`] gets nothing else to draw
/// from, for the reason [`TabLook`] gives.
pub(super) struct Holder {
    pub(super) key: String,
    /// The list's first row, with no gap above it.
    pub(super) first: bool,
    pub(super) in_folder: bool,
    /// How far in the row starts, and how wide that leaves it.
    pub(super) inset: Option<[f32; 2]>,
    pub(super) tints: Vec<Tint>,
    pub(super) reduced_motion: bool,
}

/// The part of a folder's block behind one of its rows.
pub(super) struct Tint {
    pub(super) folder: FolderId,
    pub(super) indent: f32,
    /// The row is the folder's own, where the block starts.
    pub(super) header: bool,
    /// The row is the folder's last, where the block ends.
    pub(super) last: bool,
    pub(super) lit: bool,
}

impl Hash for Holder {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self {
            key,
            first,
            in_folder,
            inset,
            tints,
            reduced_motion,
        } = self;
        let inset = inset.map(|inset| inset.map(f32::to_bits));
        (key, first, in_folder, inset, tints, reduced_motion).hash(state);
    }
}

impl Hash for Tint {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self {
            folder,
            indent,
            header,
            last,
            lit,
        } = self;
        (folder, indent.to_bits(), header, last, lit).hash(state);
    }
}

impl Holder {
    /// `row` in its place in the list. It carries the gap above it, so a row folding shut takes
    /// its gap along and the rows below never jump by it.
    pub(super) fn hold(&self, row: El, theme: &Theme) -> El {
        self.hold_placed(self.place(row), theme, true)
    }

    /// A grid tile keeps its own key when it crosses a row or a folder. Do not put
    /// another key above it: the pointer can follow only an unkeyed ancestor's move.
    pub(super) fn hold_grid(&self, row: El, theme: &Theme) -> El {
        self.hold_placed(self.place(row), theme, false)
    }

    /// `row` where it sits across its holder. It depends on nothing but `inset` and `in_folder`,
    /// so a kept row can be placed before it is kept.
    fn place(&self, row: El) -> El {
        let row = match self.inset {
            Some([indent, width]) => row.w(width).ml(indent),
            None => row,
        };
        // A partly folded row slides behind the top of its holder.
        if self.in_folder {
            row.ride_bottom(f32::NEG_INFINITY)
        } else {
            row
        }
    }

    fn hold_placed(&self, row: El, theme: &Theme, keyed: bool) -> El {
        let gap = if self.first { 0.0 } else { theme::TAB_GAP };
        let holder = if keyed {
            col().key(self.key.as_str())
        } else {
            col()
        };
        let holder = holder
            .w_full()
            .pt(gap)
            .children(
                self.tints
                    .iter()
                    .map(|tint| tint.show(&self.key, gap, theme)),
            )
            .child(row)
            .fold_glide(theme::spatial_motion(
                self.reduced_motion,
                theme::TAB_FOLD_MOTION,
            ));
        if self.in_folder && !self.reduced_motion {
            holder
                .fold_feather(0.0)
                .clip_soft(0.0)
                .transition(Transition::identity().fade_last(0.01))
        } else {
            holder
        }
    }

    /// The row of a tab on its own. It stays as it was drawn until the tab or its place looks
    /// different, or `colours`, the hash that stands for `theme`, is another. In a folder the tab
    /// is kept apart from its holder too, so lighting the folder draws only the tints again.
    pub(super) fn hold_tab(&self, tab: &TabLook, theme: &Theme, colours: u64) -> El {
        let draw = || {
            #[cfg(test)]
            ROWS_DRAWN.set(ROWS_DRAWN.get() + 1);
            self.place(tab.row(theme))
        };
        #[cfg(test)]
        if !KEEPS_ROWS.get() {
            return self.hold_placed(draw(), theme, true);
        }
        memo(self.key.as_str(), (self, tab, colours), || {
            let row = if self.in_folder {
                let inset = self.inset.map(|inset| inset.map(f32::to_bits));
                memo(tab.key(), (inset, tab, colours), draw)
            } else {
                draw()
            };
            self.hold_placed(row, theme, true)
        })
    }
}

impl Tint {
    /// From the folder's indent over the `gap` above, except at the header, rounded at the
    /// block's ends. It takes no layout, so hovering moves nothing, and only its colour changes.
    fn show(&self, line: &str, gap: f32, theme: &Theme) -> El {
        let round = |end| if end { theme::ROW_RADIUS } else { 0.0 };
        let (top, bottom) = (round(self.header), round(self.last));
        let alpha = if self.lit { theme.hover.a * 0.75 } else { 0.0 };
        el().key(format!("{line}-tint-{}", self.folder.raw()))
            .pin(
                Some(self.indent),
                Some(if self.header { gap } else { 0.0 }),
                Some(0.0),
                Some(0.0),
            )
            .fill(theme.hover.alpha(alpha))
            .corners([top, top, bottom, bottom])
            .continuous_corners()
    }
}
