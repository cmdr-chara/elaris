// SPDX-License-Identifier: GPL-3.0-only

//! Pointer handling for dragging a tab: pressing, moving, and releasing it into a new place.

use elaris_ui::El;

use crate::app::AppState;
use crate::platform::haptics::{self, Haptic};
use crate::tab::{FolderId, Tab, TabId};
use crate::ui::TabDragMoveResult;
use crate::ui::sidebar::hover;
use crate::ui::theme;

pub(in crate::ui) fn tab_drag_handler(
    row: El,
    id: TabId,
    members: impl Fn(&AppState) -> Vec<TabId> + 'static,
) -> El {
    row.on_drag(move |state: &mut AppState, drag, tx| match drag.phase {
        elaris_ui::Phase::Down => {
            let members = members(state);
            hover::dismiss(state);
            state.sync_folder_outline();
            let favourite_splits = crate::ui::split_tabs::favourite_splits(state);
            state.tab_drag.set_favourite_splits(favourite_splits);
            // A split drags as one card the size of its item, held where the pointer pressed it.
            let group = (members.len() > 1)
                .then(|| {
                    let item = state.tab_drag.group_rect(members[0])?;
                    let own = state.tab_drag.tab_rect(id)?;
                    Some((item, own))
                })
                .flatten();
            let (grab, size) = match group {
                Some((item, own)) => (
                    [
                        drag.start_x + own[0] - item[0],
                        drag.start_y + own[1] - item[1],
                    ],
                    [item[2], item[3]],
                ),
                None => ([drag.start_x, drag.start_y], [drag.w, drag.h]),
            };
            state.tab_drag.press_members(
                id,
                members,
                state.browser.tabs(),
                drag.window_point(),
                grab,
                size,
            );
        }
        elaris_ui::Phase::Move => {
            let result = state
                .tab_drag
                .move_to(state.browser.tabs(), drag.window_point());
            let active = state.tab_drag.is_dragging();
            // The card, not this row, says whether a split moves: a split that loses a tab
            // mid-drag rebuilds the held row as a lone tab.
            let grouped = state.tab_drag.card_members().len() > 1;
            let external =
                active && crate::app::cross_window_drag::track(state, id, grouped, drag, false);
            let outside_changed = state.tab_drag.set_outside(external);
            if !active {
                crate::app::cross_window_drag::clear(state.window_id);
            }
            let preview = (active && !external)
                .then(|| crate::ui::viewport::drop_preview(state, id, grouped, drag.window_point()))
                .flatten();
            if state.split_preview != preview {
                state.split_preview = preview;
                tx.motion(theme::TAB_REORDER_MOTION);
            }
            if state.tab_drag.is_dragging() || result == TabDragMoveResult::Cancelled {
                tx.animated();
            }
            if outside_changed
                || matches!(
                    result,
                    TabDragMoveResult::PreviewChanged | TabDragMoveResult::Cancelled
                )
            {
                tx.motion(theme::TAB_REORDER_MOTION);
            }
        }
        elaris_ui::Phase::Up => {
            #[cfg(elaris_ui = "macos")]
            crate::platform::macos::drag_overlay::hide(state.window_id);

            if !state.tab_drag.is_dragging()
                && crate::app::cross_window_drag::release_pending(state.window_id)
            {
                return;
            }

            let grouped = state.tab_drag.card_members().len() > 1;
            // A card that no longer matches its tabs, such as a split that broke up or was
            // reordered under it, drops nothing.
            let stale = state.tab_drag.is_dragging()
                && !state.browser.carries(id, state.tab_drag.card_members());
            let cancelled = drag.cancelled() || stale;
            let active = !cancelled && state.tab_drag.is_dragging();
            if active && !grouped {
                state
                    .tab_drag
                    .move_to(state.browser.tabs(), drag.window_point());
            }
            let external =
                active && crate::app::cross_window_drag::track(state, id, grouped, drag, true);
            if !external {
                crate::app::cross_window_drag::clear(state.window_id);
            }
            let detached = !external && active && crate::app::detach::release(state, id, grouped);
            state.tab_drag.set_outside(external);
            let local = active && !external && !detached;
            let point = drag.window_point();
            let target = local
                .then(|| crate::ui::viewport::drop_preview(state, id, grouped, point))
                .flatten();
            // Dropping a split on its own pages does not change the layout, but the page
            // still consumes the drop. Don't animate a duplicate split card over the pages.
            let page_owns_drop = target.is_some()
                || (local && grouped && crate::ui::viewport::over_page(state, point));
            state.split_preview = None;
            let (was_dragging, drop) = state.tab_drag.end(
                state.browser.tabs(),
                cancelled || external || detached || page_owns_drop,
            );
            if page_owns_drop {
                state.tab_drag.cancel();
            }
            if let Some(target) = target {
                match target {
                    crate::ui::viewport::DropPreview::Side(side) => {
                        state.place_split_tab(id, side);
                    }
                    // A whole split dropped on the page comes on screen as it is. Parking
                    // first closes an open picker, which would otherwise take just this tab.
                    crate::ui::viewport::DropPreview::Page => {
                        state.browser.park_split();
                        state.browser.activate_tab(id);
                        state.refresh_active_page();
                    }
                }
                haptics::play(Haptic::Snap);
                tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
            }
            if let Some(drop) = drop {
                match state.commit_tab_move_group(
                    &drop.tabs,
                    drop.target.section,
                    drop.target.index,
                    drop.target.folder,
                    drop.target.slot,
                ) {
                    Ok(()) => haptics::play(Haptic::Tap),
                    Err(error) => {
                        elaris_core::log::warn!("browser", "tab drop failed: {error}");
                        state.tab_drag.cancel();
                    }
                }
            }
            if was_dragging {
                if page_owns_drop {
                    tx.instant();
                } else {
                    tx.animated();
                    tx.motion(theme::TAB_REORDER_MOTION);
                }
                tx.wake_after(std::time::Duration::ZERO);
            } else if drag.clicks == 2
                && !cancelled
                && state
                    .browser
                    .tab(id)
                    .is_some_and(crate::ui::tab_name::inline)
            {
                // A double click on a tab that shows its title opens its name field.
                state.start_tab_rename(id, tx);
            }
        }
    })
}

/// Drags a folder whole by its header, into another folder or between pinned and regular
/// tabs. It does not leave the window.
pub(in crate::ui) fn folder_drag_handler(row: El, folder: FolderId) -> El {
    row.on_drag(move |state: &mut AppState, drag, tx| match drag.phase {
        elaris_ui::Phase::Down => {
            hover::dismiss(state);
            state.sync_folder_outline();
            let Some(section) = state.browser.folder_section(folder) else {
                return;
            };
            let members = state.browser.folder_tabs(folder).map(Tab::id).collect();
            state.tab_drag.press_folder(
                folder,
                section,
                members,
                state.browser.tabs(),
                drag.window_point(),
                [drag.start_x, drag.start_y],
                [drag.w, drag.h],
            );
        }
        elaris_ui::Phase::Move => {
            let result = state
                .tab_drag
                .move_to(state.browser.tabs(), drag.window_point());
            if state.tab_drag.is_dragging() || result == TabDragMoveResult::Cancelled {
                tx.animated();
            }
            if matches!(
                result,
                TabDragMoveResult::PreviewChanged | TabDragMoveResult::Cancelled
            ) {
                tx.motion(theme::TAB_REORDER_MOTION);
            }
        }
        elaris_ui::Phase::Up => {
            let cancelled = drag.cancelled();
            if !cancelled && state.tab_drag.is_dragging() {
                state
                    .tab_drag
                    .move_to(state.browser.tabs(), drag.window_point());
            }
            let (was_dragging, drop) = state.tab_drag.end(state.browser.tabs(), cancelled);
            if let Some(drop) = drop
                && let Some(folder) = drop.folder
            {
                let target = drop.target;
                let slot = target.slot.unwrap_or(usize::MAX);
                if state
                    .browser
                    .move_folder_to(folder, target.section, target.folder, slot)
                {
                    haptics::play(Haptic::Tap);
                    state.persist_session_if_changed();
                }
            }
            if was_dragging {
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
                tx.wake_after(std::time::Duration::ZERO);
            }
        }
    })
}
