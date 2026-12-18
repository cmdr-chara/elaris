// SPDX-License-Identifier: GPL-3.0-only

//! One item per split in every tab bar: which tabs it holds, which one leads it, how far it folds,
//! and the parts the sidebar and the strip share: the badges on a pane's icon.

use elaris_ui::{Anim, El, Tx, el, icon};

use crate::app::AppState;
use crate::tab::{Tab, TabId, TabSection};
use crate::ui::icons;
use crate::ui::sidebar::drag::PreviewItem;
use crate::ui::sidebar::tabs::{close_pressed, tab_icon};
use crate::ui::theme::{self, Theme};

/// A split shown as one item: its tabs in pane order, the one that leads it, and whether it is
/// on screen.
pub(crate) struct SplitItem {
    pub(crate) panes: Vec<TabId>,
    pub(crate) focus: TabId,
    pub(crate) shown: bool,
}

impl SplitItem {
    /// The focused pane is the active tab while shown, otherwise the one used last.
    fn from_panes(
        active: Option<TabId>,
        recent: &std::collections::HashMap<TabId, usize>,
        panes: Vec<TabId>,
    ) -> Self {
        let active = active.filter(|active| panes.contains(active));
        let focus = active
            .or_else(|| {
                panes
                    .iter()
                    .min_by_key(|id| recent.get(id).copied().unwrap_or(usize::MAX))
                    .copied()
            })
            .unwrap_or(panes[0]);
        Self {
            shown: active.is_some(),
            focus,
            panes,
        }
    }

    pub(crate) fn key(&self) -> String {
        group_key(self.panes[0])
    }
}

/// One entry in a tab list: a tab or a drop slot, or a split shown whole.
pub(crate) enum Unit {
    Item(PreviewItem),
    Split(SplitItem),
}

/// Joins each split whose tabs all show in `section`, in one folder or none, into one unit, where
/// its first tab is.
pub(crate) fn units(state: &AppState, section: TabSection, items: &[PreviewItem]) -> Vec<Unit> {
    use std::collections::{HashMap, HashSet};
    if state.browser.splits().next().is_none() {
        return items.iter().copied().map(Unit::Item).collect();
    }
    let tabs: HashMap<_, _> = state
        .browser
        .shown_tabs()
        .iter()
        .map(|tab| (tab.id(), tab))
        .collect();
    let present: HashSet<_> = items
        .iter()
        .filter_map(|item| match item {
            PreviewItem::Tab(id) => Some(*id),
            _ => None,
        })
        .collect();
    let mut groups = Vec::new();
    let mut group_of = HashMap::new();
    for split in state.browser.splits() {
        let panes: Vec<_> = split.tabs().collect();
        let folder = tabs.get(&panes[0]).and_then(|tab| tab.folder());
        if panes.len() < 2
            || !panes.iter().all(|id| {
                present.contains(id)
                    && tabs
                        .get(id)
                        .is_some_and(|tab| tab.section() == section && tab.folder() == folder)
            })
        {
            continue;
        }
        for id in &panes {
            group_of.insert(*id, groups.len());
        }
        groups.push(Some(panes));
    }
    let active = state.browser.active_tab().map(Tab::id);
    let recent: HashMap<_, _> = state
        .browser
        .recent_tabs()
        .into_iter()
        .enumerate()
        .map(|(index, id)| (id, index))
        .collect();
    let mut units = Vec::new();
    for item in items.iter().copied() {
        if let PreviewItem::Tab(id) = item
            && let Some(&group) = group_of.get(&id)
        {
            if let Some(panes) = groups[group].take() {
                units.push(Unit::Split(SplitItem::from_panes(active, &recent, panes)));
            }
        } else {
            units.push(Unit::Item(item));
        }
    }
    units
}

/// The tabs of the split holding `id`, in pane order, when every one of them sits in `section`
/// and in `id`'s folder or none.
pub(crate) fn members(state: &AppState, section: TabSection, id: TabId) -> Option<Vec<TabId>> {
    let split = state.browser.splits().find(|split| split.contains(id))?;
    let panes: Vec<_> = split.tabs().collect();
    let folder = state.browser.tab(id).and_then(Tab::folder);
    let in_section = panes.iter().all(|pane| {
        state
            .browser
            .tab(*pane)
            .is_some_and(|tab| tab.section() == section && tab.folder() == folder)
    });
    (panes.len() >= 2 && in_section).then_some(panes)
}

/// Every split whose tabs are all favourites, each in pane order: the grid shows each as one tile.
pub(crate) fn favourite_splits(state: &AppState) -> Vec<Vec<TabId>> {
    state
        .browser
        .splits()
        .filter_map(|split| members(state, TabSection::Favourite, split.tabs().next()?))
        .collect()
}

/// Whether `id` is a tab of the split on screen that no joined item shows, because its panes sit
/// in different sections or folders.
pub(crate) fn scattered(state: &AppState, id: TabId) -> bool {
    state
        .browser
        .displayed_split()
        .is_some_and(|split| split.panes().iter().all(Option::is_some) && split.contains(id))
        && state
            .browser
            .tab(id)
            .is_some_and(|tab| members(state, tab.section(), id).is_none())
}

/// Keys a split's item by its first tab, so each split keeps its own place in the tree.
pub(crate) fn group_key(first: TabId) -> String {
    format!("split-tab-group-{}", first.raw())
}

/// How much of a split's panes show their titles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fold {
    /// Every pane keeps its title.
    Open,
    /// Only the focused pane keeps its title; the others show their icon.
    Folded,
    /// Every pane shows only its icon.
    Resting,
}

impl Fold {
    /// Whether `pane` shows only its icon.
    pub(crate) fn folds(self, pane: TabId, focus: TabId) -> bool {
        match self {
            Self::Open => false,
            Self::Folded => pane != focus,
            Self::Resting => true,
        }
    }
}

/// How a split folds. With `all_titles` it folds only when `width`, the room its item has, gets
/// too narrow for titles, and rests off screen to bare icons unless `awake`, as in the sidebar,
/// which has room. Otherwise only the focused pane keeps its title, on screen or off.
pub(crate) fn fold(all_titles: bool, shown: bool, awake: bool, width: f32, panes: usize) -> Fold {
    if !all_titles {
        Fold::Folded
    } else if !shown && !awake {
        Fold::Resting
    } else if width / (panes.max(1) as f32) < theme::SPLIT_FOLD_WIDTH {
        Fold::Folded
    } else {
        Fold::Open
    }
}

fn hover_anim(state: &AppState) -> Anim {
    if state.reduced_motion() {
        Anim::INSTANT
    } else {
        theme::HOVER_EXIT
    }
}

/// Tracks the pointer over one part of a split's item, keyed `key`.
fn track_part(part: El, key: String) -> El {
    part.on_hover_change(move |state: &mut AppState, inside, tx: &mut Tx| {
        let current = state.sidebar.split_hover_part.as_deref() == Some(key.as_str());
        if inside != current {
            state.sidebar.split_hover_part = inside.then(|| key.clone());
            tx.animated();
        }
    })
}

fn part_hovered(state: &AppState, key: &str) -> bool {
    state.sidebar.split_hover_part.as_deref() == Some(key)
}

/// The hairline before a pane, which hides beside the focused or hovered pane.
pub(crate) fn separator(state: &AppState, visible: bool, inset: f32, theme: &Theme) -> El {
    el().pin(Some(-1.5), Some(inset), None, Some(inset))
        .w(1.0)
        .fill(theme.separator)
        .opacity(if visible { 1.0 } else { 0.0 })
        .opacity_motion(hover_anim(state))
        .inert()
        .a11y_hidden()
}

/// The width of `tab`'s pane folded to its icon, with room for its audio button when it has one.
pub(crate) fn folded_width(tab: &Tab) -> f32 {
    if tab.playing_audio || tab.muted {
        theme::SPLIT_FOLDED_PANE + theme::AUDIO_GAP + theme::AUDIO_BUTTON
    } else {
        theme::SPLIT_FOLDED_PANE
    }
}

/// The close badge a pane folded to its icon shows, where closing its tab is allowed. A pinned
/// tab away from its pinned page shows its back badge instead, on the icon.
pub(crate) fn folded_close(state: &AppState, tab: &Tab, theme: &Theme) -> Option<El> {
    let section = tab.section();
    let closable = section == TabSection::Regular
        || state.settings.pinned_close == elaris_core::settings::PinnedClose::Close;
    (closable && !(section == TabSection::Pinned && tab.left_pinned_page()))
        .then(|| close_badge(state, tab.id(), theme))
}

/// A small close button on a folded pane's top corner; it shows when the pane is hovered.
pub(crate) fn close_badge(state: &AppState, id: TabId, theme: &Theme) -> El {
    let key = format!("close-{}", id.raw());
    let hovered =
        crate::ui::components::hover_highlight::hovered(state, &format!("tab-{}", id.raw()));
    let size = theme::SPLIT_CLOSE_BADGE;
    let reach = -5.0;
    el().key(key)
        .pin(None, Some(reach), Some(reach), None)
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(theme.overlay_control)
        .border(theme::SPLIT_BADGE_RING, theme.window)
        .child(icon(&icons::CLOSE, 9.0).color(theme.text))
        .label("Close tab")
        .help("Close tab")
        .scale(if hovered { 1.0 } else { 0.6 })
        .scale_motion(theme::spatial_motion(
            state.reduced_motion(),
            theme::TAB_REORDER_MOTION,
        ))
        .group_opacity(0.0, 1.0)
        .on_press_tx(move |state: &mut AppState, tx| close_pressed(state, id, tx))
}

/// The accent badge on a pinned pane's icon that takes the tab back to its pinned page.
pub(crate) fn back_badge(state: &AppState, id: TabId, size: f32, theme: &Theme) -> El {
    let key = format!("pinned-back-{}", id.raw());
    let grown = part_hovered(state, &key);
    let badge = el()
        .key(key.clone())
        .pin(None, None, Some(-4.0), Some(-4.0))
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(theme.accent)
        .border(theme::SPLIT_BADGE_RING, theme.window)
        .child(icon(&icons::RETURN, size * 0.6).color(theme.window))
        .label("Back to pinned page")
        .help("Back to pinned page")
        .scale(if grown { 1.2 } else { 1.0 })
        .scale_motion(theme::spatial_motion(
            state.reduced_motion(),
            theme::TAB_REORDER_MOTION,
        ))
        .on_press(move |state: &mut AppState| state.reset_pinned(id));
    track_part(badge, key)
}

/// A tab's icon with what belongs on it when only the icon shows.
pub(crate) fn badged_icon(
    state: &AppState,
    tab: &Tab,
    active: bool,
    size: f32,
    theme: &Theme,
) -> El {
    let icon = tab_icon(state, tab, active, size, theme);
    if tab.section() == TabSection::Pinned && tab.left_pinned_page() {
        el().size(size, size).child(icon).child(back_badge(
            state,
            tab.id(),
            theme::SPLIT_BACK_BADGE,
            theme,
        ))
    } else {
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_splits_keep_every_preview_item_in_order() {
        let mut state = AppState::new(Some("https://first.example/"));
        let first = state.browser.shown_tabs()[0].id();
        let second = state.browser.open_tab("second.example").unwrap();
        let items = [
            PreviewItem::DropSlot(second, true),
            PreviewItem::Tab(second),
            PreviewItem::SourceSlot(first),
            PreviewItem::Tab(first),
            PreviewItem::DropSlot(first, false),
            PreviewItem::Tab(second),
        ];
        for section in TabSection::ORDER {
            assert!(units(&state, section, &[]).is_empty());
            let rows: Vec<_> = units(&state, section, &items)
                .into_iter()
                .map(|unit| match unit {
                    Unit::Item(item) => item,
                    Unit::Split(_) => panic!("a normal row became a split"),
                })
                .collect();
            assert_eq!(rows, items);
        }
    }

    #[test]
    fn grouped_units_keep_preview_order_and_leave_drag_slots_separate() {
        let mut state = AppState::new(Some("https://first.example/"));
        let first = state.browser.shown_tabs()[0].id();
        let second = state.browser.open_tab("second.example").unwrap();
        let third = state.browser.open_tab("third.example").unwrap();
        state.browser.begin_split(first, 0);
        state.browser.place_split(second, 1);
        let grouped = units(
            &state,
            TabSection::Regular,
            &[
                PreviewItem::Tab(third),
                PreviewItem::Tab(second),
                PreviewItem::Tab(first),
            ],
        );
        assert!(matches!(&grouped[0], Unit::Item(PreviewItem::Tab(id)) if *id == third));
        assert!(matches!(&grouped[1], Unit::Split(split) if split.panes == [first, second]));
        assert_eq!(grouped.len(), 2);
        let dragging = units(
            &state,
            TabSection::Regular,
            &[
                PreviewItem::SourceSlot(first),
                PreviewItem::Tab(second),
                PreviewItem::Tab(third),
            ],
        );
        assert_eq!(dragging.len(), 3);
        assert!(dragging.iter().all(|unit| matches!(unit, Unit::Item(_))));

        let split = state.browser.split.take().unwrap();
        state.browser.parked_splits.push(split);
        let parked = units(
            &state,
            TabSection::Regular,
            &[PreviewItem::Tab(second), PreviewItem::Tab(first)],
        );
        assert_eq!(parked.len(), 1);
        assert!(matches!(&parked[0], Unit::Split(split) if split.panes == [first, second]));
    }

    #[test]
    fn each_setting_folds_as_it_says() {
        use Fold::*;
        // Focused title keeps only the focused pane's title, on screen or off.
        for shown in [false, true] {
            assert_eq!(fold(false, shown, false, 400.0, 2), Folded);
        }
        assert_eq!(fold(true, true, false, 400.0, 2), Open);
        assert_eq!(fold(true, true, false, 180.0, 2), Folded);
        // Off screen, all titles rest unless the split is awake, as in the sidebar.
        assert_eq!(fold(true, false, false, 400.0, 2), Resting);
        assert_eq!(fold(true, false, true, 400.0, 2), Open);
    }
}
