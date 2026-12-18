// SPDX-License-Identifier: GPL-3.0-only

//! Tab ownership while neither window holds the moved pages. Extraction records all
//! positions before the first move. Commit and rollback share that same snapshot.

use crate::app::AppState;
use crate::browser::{Browser, folders::Node, split::Split};
use crate::tab::{FolderId, TabId, TabSection};
use elaris_session::{PinnedPage, Session};

pub(super) struct InTransit {
    browser: Browser,
    pub(super) source_session: Session,
    /// Where each moved tab sat in the source, by index within its section.
    origins: Vec<Origin>,
    active: Option<TabId>,
    split: Option<Split>,
    /// The parked split the tabs left, to put back if the move fails.
    parked: Option<Split>,
    /// The split a group move carries, rebuilt in the destination.
    group: Option<Split>,
    /// The pane the group shows as focused: the active tab when it is one, else the one used last.
    focus: Option<TabId>,
}

struct Origin {
    tab: TabId,
    section: TabSection,
    index: usize,
    /// Its place in the source's last-used order, which picks a split's lead pane.
    recent: Option<usize>,
    deferred_load: bool,
    pinned_page: Option<PinnedPage>,
    /// The folder it left (none at the root) and its entry slot there, so a failed transfer
    /// puts it back exactly, even beside an empty folder. None for favourites.
    place: Option<(Option<FolderId>, usize)>,
}

impl Origin {
    fn capture(browser: &Browser, id: TabId) -> Option<Self> {
        let tab = browser.tab(id)?;
        let section = tab.section();
        let index = browser
            .section_tabs(section)
            .position(|tab| tab.id() == id)?;
        Some(Self {
            tab: id,
            section,
            index,
            recent: browser.selection.recent_index(id),
            deferred_load: tab.engine.deferred_load,
            pinned_page: tab.pinned_page().cloned(),
            place: Self::tree_position(browser, id, section, tab.folder()),
        })
    }

    fn tree_position(
        browser: &Browser,
        id: TabId,
        section: TabSection,
        parent: Option<FolderId>,
    ) -> Option<(Option<FolderId>, usize)> {
        if section == TabSection::Favourite {
            return None;
        }
        let entries = match parent {
            Some(folder) => &browser.folder(folder)?.children[..],
            None => browser.section_root(section),
        };
        let slot = entries.iter().position(|node| *node == Node::Tab(id))?;
        Some((parent, slot))
    }
}

/// Gathers `tabs` right after the first of them. Each landed by index alone, which beside a
/// folder can put a later tab before an earlier one.
fn keep_together(
    browser: &mut Browser,
    tabs: &[TabId],
    section: TabSection,
) -> Result<(), crate::browser::Error> {
    let parent = browser.parent_of(Node::Tab(tabs[0]));
    let entries = match parent {
        Some(folder) => browser
            .folder(folder)
            .map_or(&[][..], |found| &found.children[..]),
        None => browser.section_root(section),
    };
    let slot = entries
        .iter()
        .take_while(|node| **node != Node::Tab(tabs[0]))
        .filter(|node| !matches!(node, Node::Tab(tab) if tabs.contains(tab)))
        .count();
    browser.place_tabs_at(tabs, section, parent, slot)
}

impl InTransit {
    /// Takes `tabs` out of the source. A group must be exactly one split's tabs in pane order.
    pub(super) fn extract(source: &mut AppState, tabs: &[TabId]) -> Option<Self> {
        let mut origins = tabs
            .iter()
            .map(|&id| Origin::capture(&source.browser, id))
            .collect::<Option<Vec<_>>>()?;
        // Restoring in index order puts each tab back before the ones that followed it.
        origins.sort_by_key(|origin| origin.index);
        let group = match tabs {
            [_] => None,
            _ => Some(
                source
                    .browser
                    .splits()
                    .find(|split| split.tabs().eq(tabs.iter().copied()))
                    .copied()?,
            ),
        };
        let active = source.browser.active_tab().map(crate::tab::Tab::id);
        let focus = group.and_then(|group| {
            active.filter(|tab| group.contains(*tab)).or_else(|| {
                source
                    .browser
                    .recent_tabs()
                    .into_iter()
                    .find(|tab| group.contains(*tab))
            })
        });
        let mut moved = Self {
            browser: source.browser.transfer_buffer(),
            source_session: source.session_snapshot(),
            origins,
            active,
            split: source.browser.split,
            parked: source
                .browser
                .parked_splits
                .iter()
                .find(|split| tabs.iter().any(|tab| split.contains(*tab)))
                .copied(),
            group,
            focus,
        };
        // The active tab leaves last, so the source never shows another pane of the group.
        let mut order: Vec<_> = moved
            .origins
            .iter()
            .map(|origin| (origin.tab, origin.section))
            .collect();
        order.sort_by_key(|(tab, _)| Some(*tab) == moved.active);
        for (tab, section) in order {
            if move_tab(
                &mut source.browser,
                &mut moved.browser,
                tab,
                section,
                0,
                moved.group.is_none(),
            )
            .is_err()
            {
                moved.restore(source);
                return None;
            }
        }
        moved.source_session = source.session_snapshot();
        Some(moved)
    }

    pub(super) fn commit(
        &mut self,
        destination: &mut AppState,
        source: u64,
        tabs: &[TabId],
        section: TabSection,
        index: usize,
        slot: Option<usize>,
    ) -> Result<(), String> {
        let active = destination.browser.active_tab().map(crate::tab::Tab::id);
        let split = destination.browser.split;
        let parked = destination.browser.parked_splits.clone();
        if self.group.is_some() {
            // An open split picker would otherwise take the first arriving tab.
            destination.browser.park_split();
        }
        let result = tabs
            .iter()
            .enumerate()
            .try_for_each(|(offset, tab)| {
                move_tab(
                    &mut self.browser,
                    &mut destination.browser,
                    *tab,
                    section,
                    index + offset,
                    self.group.is_none(),
                )
            })
            .and_then(|()| match slot {
                Some(slot) => destination.browser.place_tabs_at(tabs, section, None, slot),
                None if tabs.len() > 1 && section != TabSection::Favourite => {
                    keep_together(&mut destination.browser, tabs, section)
                }
                None => Ok(()),
            })
            .map_err(|error| error.to_string())
            .and_then(|()| {
                let shown = self.group.map(|group| {
                    let shown = self
                        .focus
                        .filter(|tab| group.contains(*tab))
                        .unwrap_or(tabs[0]);
                    destination.browser.receive_split(group, shown);
                    shown
                });
                destination.persist_transfer(source, &self.source_session)?;
                // Pages wake only once the move is saved, so a failed one leaves them asleep.
                if let Some(shown) = shown {
                    destination.browser.activate_tab(shown);
                }
                Ok(())
            });
        if let Err(error) = result {
            // The old selection comes back first, so taking the tabs out never shows one of
            // them, which would wake a sleeping page.
            destination.browser.split = split;
            destination.browser.parked_splits = parked;
            destination.browser.mark_session_changed();
            if let Some(id) = active {
                destination.browser.activate_tab(id);
            } else {
                destination.browser.clear_active_tab();
            }
            for &tab in tabs {
                if destination.browser.tab(tab).is_some()
                    && let Err(error) = move_tab(
                        &mut destination.browser,
                        &mut self.browser,
                        tab,
                        section,
                        0,
                        self.group.is_none(),
                    )
                {
                    elaris_core::log::error!(
                        "browser",
                        "could not put a tab back after a failed transfer: {error:?}"
                    );
                }
            }
            return Err(error);
        }
        Ok(())
    }

    /// Puts every tab still in transit back in the source, with the splits they left.
    pub(super) fn restore(&mut self, source: &mut AppState) {
        for origin in &self.origins {
            if self.browser.tab(origin.tab).is_none() {
                continue;
            }
            let index = origin
                .index
                .min(source.browser.section_tabs(origin.section).count());
            if let Err(error) = move_tab(
                &mut self.browser,
                &mut source.browser,
                origin.tab,
                origin.section,
                index,
                self.group.is_none(),
            ) {
                elaris_core::log::error!(
                    "browser",
                    "could not restore a tab after a failed transfer: {error:?}"
                );
                continue;
            }
            // Arriving tabs land by index at the root, so each goes back to the exact entry it
            // left: inside its folder, or beside an empty one. A folder gone meanwhile keeps the
            // index placement.
            if let Some((parent, slot)) = origin.place {
                let _ = source
                    .browser
                    .place_tabs_at(&[origin.tab], origin.section, parent, slot);
            }
        }
        let tabs: Vec<TabId> = self.origins.iter().map(|origin| origin.tab).collect();
        if let Some(split) = self
            .split
            .filter(|split| tabs.iter().any(|tab| split.contains(*tab)))
        {
            put_back(&mut source.browser, split, true);
        }
        if let Some(parked) = self.parked {
            put_back(&mut source.browser, parked, false);
        }
        let mut used: Vec<_> = self
            .origins
            .iter()
            .filter_map(|origin| Some((origin.recent?, origin.tab)))
            .collect();
        used.sort_by_key(|(index, _)| *index);
        for (index, tab) in used {
            if source.browser.tab(tab).is_some() {
                source.browser.selection.insert_recent(tab, index);
            }
        }
        if let Some(active) = self.active {
            source.browser.activate_tab(active);
        } else {
            source.browser.clear_active_tab();
        }
        for origin in &self.origins {
            if let Some(tab) = source.browser.tab_mut(origin.tab) {
                tab.engine.deferred_load = origin.deferred_load;
                tab.set_pinned_page(origin.pinned_page.clone());
            }
        }
    }
}

/// Moves `tab` between windows. A single tab is shown where it lands. A split's tabs are not:
/// showing each pane would wake pages the split's own activation or trim may leave asleep.
fn move_tab(
    from: &mut Browser,
    to: &mut Browser,
    tab: TabId,
    section: TabSection,
    index: usize,
    activate: bool,
) -> Result<(), crate::browser::Error> {
    if activate {
        from.transfer_tab(to, tab, section, index)
    } else {
        from.hand_over_tab(to, tab, section, index)
    }
}

/// Puts back the split `saved` that moved tabs left, as the current split or a parked one. It
/// replaces the splits made only of its tabs while they were away, such as the remainder they
/// left or a parked copy, and leaves out tabs that closed or joined an unrelated split.
fn put_back(browser: &mut Browser, saved: Split, current: bool) {
    let within = |split: &Split| split.tabs().all(|tab| saved.contains(tab));
    if browser.split.as_ref().is_some_and(within) {
        browser.split = None;
    }
    browser.parked_splits.retain(|split| !within(split));
    if current {
        browser.park_split();
    }
    let mut original = saved;
    let mut lost = false;
    for pane in &mut original.panes {
        if pane.is_some_and(|tab| {
            browser.tab(tab).is_none() || browser.splits().any(|split| split.contains(tab))
        }) {
            *pane = None;
            lost = true;
        }
    }
    // With every tab back, an open pane picker stays open.
    let restored = if lost {
        original.compacted(None)
    } else {
        Some(original)
    };
    if current {
        browser.split = restored;
    } else {
        browser.parked_splits.extend(restored);
    }
    // The limit can drop while the tabs are away.
    browser.trim_splits();
    browser.mark_session_changed();
}
