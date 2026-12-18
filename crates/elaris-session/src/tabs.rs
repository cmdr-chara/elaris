// SPDX-License-Identifier: GPL-3.0-only
//! Tab identity, section ordering and selection.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

/// A tab's position in the sidebar. Tabs remain the same live objects when this changes.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TabSection {
    Favourite,
    Pinned,
    #[default]
    Regular,
}

impl TabSection {
    /// The contiguous range in a section-ordered list. An empty range marks the insertion point.
    pub fn range<T>(self, tabs: &[T], section: impl Fn(&T) -> Self) -> std::ops::Range<usize> {
        let start = tabs.partition_point(|tab| section(tab) < self);
        let count = tabs[start..].partition_point(|tab| section(tab) == self);
        start..start + count
    }

    pub const ORDER: [Self; 3] = [Self::Favourite, Self::Pinned, Self::Regular];
}

/// A tab's identity, stable for as long as the tab is open and never reused afterwards, so a
/// stale id can only miss, never reach another tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(u64);

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_FOLDER_ID: AtomicU64 = AtomicU64::new(1);

/// A tab folder's identity, unique across windows and never reused, so a folder put back after
/// a failed move cannot collide with one made since.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FolderId(u64);

impl FolderId {
    pub fn next() -> Self {
        Self(NEXT_FOLDER_ID.fetch_add(1, Ordering::Relaxed))
    }

    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Live identities and popup relationships span windows, including during handoff.
#[derive(Default)]
struct LiveTabs {
    ids: HashSet<TabId>,
    openers: Vec<(TabId, TabId)>,
}

fn live_tabs() -> std::sync::MutexGuard<'static, LiveTabs> {
    static LIVE: LazyLock<Mutex<LiveTabs>> = LazyLock::new(Mutex::default);
    LIVE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl TabId {
    pub const NONE: Self = Self(0);

    pub fn raw(self) -> u64 {
        self.0
    }

    /// Decode an event identity without registering a new live tab.
    pub fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    pub fn next() -> Self {
        let id = Self(NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed));
        live_tabs().ids.insert(id);
        id
    }

    pub fn release(self) {
        let mut live = live_tabs();
        live.openers
            .retain(|&(popup, opener)| popup != self && opener != self);
        live.ids.remove(&self);
    }

    pub fn set_opener(self, opener: TabId) {
        live_tabs().openers.push((self, opener));
    }

    pub fn has_open_popup(self) -> bool {
        live_tabs()
            .openers
            .iter()
            .any(|&(_, opener)| opener == self)
    }

    pub fn is_live(self) -> bool {
        live_tabs().ids.contains(&self)
    }
}

/// Per-window selection. A blank viewport can retain its last-used order.
#[derive(Default)]
pub struct Selection {
    active: Option<TabId>,
    recent: Vec<TabId>,
}

impl Selection {
    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    pub fn hide(&mut self) {
        self.active = None;
    }

    pub fn select(&mut self, id: TabId) -> bool {
        let changed = self.active.replace(id) != Some(id);
        if self.recent.first() != Some(&id) {
            self.insert_recent(id, 0);
        }
        changed
    }

    pub fn remove(&mut self, id: TabId) -> bool {
        self.recent.retain(|&tab| tab != id);
        self.active.take_if(|active| *active == id).is_some()
    }

    /// Where `id` sits in the order tabs were last used, if it was used.
    pub fn recent_index(&self, id: TabId) -> Option<usize> {
        self.recent.iter().position(|&tab| tab == id)
    }

    /// Puts `id` back at `index` in the last-used order without showing it.
    pub fn insert_recent(&mut self, id: TabId, index: usize) {
        self.recent.retain(|&tab| tab != id);
        self.recent.insert(index.min(self.recent.len()), id);
    }

    pub fn ordered(&self, tabs: impl Iterator<Item = TabId>) -> Vec<TabId> {
        // Recency is window-wide, but the caller may supply just one space.
        let tabs: Vec<_> = tabs.collect();
        let mut remaining: HashSet<_> = tabs.iter().copied().collect();
        let mut ordered = Vec::with_capacity(tabs.len());
        ordered.extend(
            self.recent
                .iter()
                .copied()
                .filter(|id| remaining.remove(id)),
        );
        ordered.extend(tabs.into_iter().filter(|id| remaining.contains(id)));
        ordered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_boundaries_include_empty_groups() {
        use TabSection::*;
        let sections = [Favourite, Regular, Regular];
        assert_eq!(Favourite.range(&sections, |s| *s), 0..1);
        assert_eq!(Pinned.range(&sections, |s| *s), 1..1);
        assert_eq!(Regular.range(&sections, |s| *s), 1..3);
    }

    #[test]
    fn blank_selection_keeps_order_and_closing_forgets_identity() {
        let [a, b, c] = [1, 2, 3].map(TabId::from_raw);
        let mut selection = Selection::default();
        assert!(selection.select(b));
        assert!(!selection.select(b));
        selection.select(a);
        selection.hide();
        assert_eq!(selection.active(), None);
        assert_eq!(selection.ordered([a, b, c].into_iter()), [a, b, c]);
        selection.insert_recent(b, 0);
        assert_eq!(selection.ordered([a, b, c].into_iter()), [b, a, c]);
        selection.select(b);
        assert!(selection.remove(b));
        assert_eq!(selection.active(), None);
        assert_eq!(selection.ordered([a, c].into_iter()), [a, c]);
    }

    #[test]
    fn recency_orders_only_the_supplied_tabs_without_forgetting_others() {
        let [a, b, c] = [1, 2, 3].map(TabId::from_raw);
        let mut selection = Selection::default();
        selection.select(c);
        selection.select(b);
        assert_eq!(selection.ordered([a, c].into_iter()), [c, a]);
        assert_eq!(selection.ordered([a, b, c].into_iter()), [b, c, a]);
    }

    #[test]
    fn closing_popup_releases_opener() {
        let parent = TabId::next();
        let popup = TabId::next();
        popup.set_opener(parent);
        assert!(parent.has_open_popup());
        popup.release();
        assert!(!popup.is_live());
        assert!(!parent.has_open_popup());
        parent.release();
    }
}
