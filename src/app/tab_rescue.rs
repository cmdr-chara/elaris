// SPDX-License-Identifier: GPL-3.0-only

//! Reopen the last approved close as one action, even after switching Spaces.
//! This lives on one AppState, alongside the individual reopen entries. No
//! session data, live views or callbacks are shared between windows.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use elaris_session::spaces::SpaceId;
use elaris_ui::Tx;

use super::folder_close::ClosedFolder;
use super::{AppState, RECENTLY_CLOSED_LIMIT, RecentlyClosedTab};
use crate::browser::split::SplitUndo;
use crate::tab::{Tab, TabId, TabSection};

pub(super) enum ClosedLayout {
    Folder(Rc<ClosedFolder>),
    Tabs {
        entries: Vec<(TabId, RecentlyClosedTab)>,
        splits: Vec<SplitUndo>,
        active: Option<TabId>,
    },
}

impl ClosedLayout {
    fn first(&self) -> Option<&RecentlyClosedTab> {
        match self {
            Self::Folder(folder) => &folder.remembered,
            Self::Tabs { entries, .. } => entries,
        }
        .first()
        .map(|(_, entry)| entry)
    }
}

impl AppState {
    pub(super) fn remember_layout(&mut self, layout: ClosedLayout) {
        // Match the existing history's lifetime; the toast may temporarily
        // hold older entries in overflow and restore them later.
        let overflow = self.closed_overflow.upgrade();
        self.closed_layouts.retain(|old| {
            old.first().is_some_and(|first| {
                self.recently_closed.iter().any(|entry| entry.is(first))
                    || overflow
                        .as_ref()
                        .is_some_and(|saved| saved.borrow().iter().any(|entry| entry.is(first)))
            })
        });
        self.closed_layouts.insert(0, layout);
        self.closed_layouts.truncate(RECENTLY_CLOSED_LIMIT);
    }

    pub(super) fn close_with_layout(&mut self, targets: Vec<TabId>, started: Instant) {
        if targets.is_empty() {
            return;
        }
        // Ordinary single-tab closes don't need a set or a layout of their own.
        let ids = (targets.len() > 1).then(|| targets.iter().copied().collect::<HashSet<_>>());
        let active = self.browser.active_tab().map(Tab::id);
        let before: Vec<_> = self
            .browser
            .splits()
            .filter(|split| {
                split.tabs().any(|id| {
                    ids.as_ref()
                        .map_or(id == targets[0], |ids| ids.contains(&id))
                })
            })
            .filter_map(|split| split.compacted(None))
            .collect();
        let entries = self.close_approved(targets, started);
        if entries.len() == 1 && before.is_empty() && self.closed_layouts.is_empty() {
            return;
        }
        let splits = before
            .into_iter()
            .map(|split| self.browser.closed_split_undo(split))
            .collect();
        if !entries.is_empty() {
            self.remember_layout(ClosedLayout::Tabs {
                entries,
                splits,
                active,
            });
        }
    }

    /// Newly created tabs may have been surviving panes of an earlier close.
    pub(super) fn rebind_closed_tabs(&mut self, copies: &HashMap<TabId, TabId>) {
        for layout in &mut self.closed_layouts {
            if let ClosedLayout::Tabs { splits, active, .. } = layout {
                for split in splits {
                    split.rebind(copies);
                }
                if let Some(id) = active
                    && let Some(&copy) = copies.get(id)
                {
                    *id = copy;
                }
            }
        }
    }

    pub(super) fn enter_reopen_space(&mut self, space: SpaceId, tx: &mut Tx) -> bool {
        if !self.browser.spaces().contains(space) {
            self.toasts.show(tx, "The original Space was deleted");
            self.recently_closed.retain(|entry| entry.space != space);
            self.closed_layouts
                .retain(|layout| layout.first().is_some_and(|first| first.space != space));
            return false;
        }
        if self.browser.active_space() != space {
            self.switch_space(space, tx);
        }
        true
    }

    pub(crate) fn reopen_last_close(&mut self, tx: &mut Tx) -> bool {
        let Some(latest) = self.recently_closed.first() else {
            return false;
        };
        // Don't fill an unrelated pane picker with a restored page.
        if self.has_split_picker() {
            self.toasts
                .show(tx, "Finish choosing a split pane before reopening tabs");
            return false;
        }
        let index = self
            .closed_layouts
            .iter()
            .position(|layout| layout.first().is_some_and(|entry| entry.is(latest)));
        let space = latest.space;
        if !self.enter_reopen_space(space, tx) {
            return false;
        }
        let Some(index) = index else {
            return self.reopen_recently_closed(0).is_some();
        };
        match self.closed_layouts.remove(index) {
            ClosedLayout::Folder(closed) => {
                let overflow = self.closed_overflow.upgrade().unwrap_or_default();
                self.undo_folder_close(&closed, &overflow, true, tx)
            }
            ClosedLayout::Tabs {
                entries,
                mut splits,
                active,
            } => {
                let mut copies = HashMap::with_capacity(entries.len());
                let mut first = None;
                let mut missed = 0;
                for (id, entry) in entries {
                    if entry.reopened.get() {
                        continue;
                    }
                    if let Some(copy) = self.restore_closed_entry(&entry) {
                        copies.insert(id, copy);
                        first.get_or_insert(copy);
                        entry.reopened.set(true);
                    } else {
                        missed += 1;
                    }
                }
                self.recently_closed.retain(|entry| !entry.reopened.get());
                if missed > 0 {
                    self.toasts
                        .show(tx, "Some closed pages could not be reopened");
                }
                let Some(first) = first else { return false };
                self.rebind_closed_tabs(&copies);
                for undo in &mut splits {
                    undo.rebind(&copies);
                    self.browser.undo_split_change(*undo);
                }
                // Keep focus on a surviving pane only when its original split
                // was actually rebuilt. Unrelated tabs are not part of this undo.
                let id = active
                    .and_then(|id| {
                        copies.get(&id).copied().or_else(|| {
                            self.browser
                                .splits()
                                .any(|s| {
                                    s.contains(id) && copies.values().any(|copy| s.contains(*copy))
                                })
                                .then_some(id)
                        })
                    })
                    .unwrap_or(first);
                self.omnibox.close();
                self.activate(id);
                tx.animated();
                true
            }
        }
    }

    /// Reopens an individual history entry without duplicating it at folder Undo.
    pub(crate) fn reopen_recently_closed(&mut self, index: usize) -> Option<TabId> {
        let closed = self.recently_closed.get(index)?.clone();
        let tab = self.restore_closed_entry(&closed)?;
        self.recently_closed.remove(index).reopened.set(true);
        self.omnibox.close();
        self.activate(tab);
        Some(tab)
    }

    fn restore_closed_entry(&mut self, closed: &RecentlyClosedTab) -> Option<TabId> {
        if self.browser.active_space() != closed.space {
            return None;
        }
        let tab = self
            .browser
            .restore_tab_in_section(&closed.url, &closed.title, true, closed.section)
            .ok()?;
        let reopened = self.browser.tab_mut(tab)?;
        if closed.pinned_page.is_some() {
            reopened.set_pinned_page(closed.pinned_page.clone());
        }
        reopened.set_custom_title(closed.custom_title.as_deref());
        let section = closed.section;
        if section == TabSection::Favourite {
            let last = self.browser.section_tabs(section).count().saturating_sub(1);
            let _ = self
                .browser
                .move_tab_to(tab, section, closed.slot.min(last));
        } else {
            let parent = closed.folder.filter(|&folder| {
                self.browser.folder_section(folder) == Some(section)
                    && self.browser.folder_space(folder) == closed.space
            });
            let slot = if parent == closed.folder {
                closed.slot
            } else {
                usize::MAX
            };
            let _ = self.browser.place_tabs_at(&[tab], section, parent, slot);
        }
        Some(tab)
    }
}
