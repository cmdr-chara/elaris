// SPDX-License-Identifier: GPL-3.0-only

//! Tab rows and favourite tiles: the rendered element for one tab in either section.

use elaris_core::settings::PinnedClose;
use elaris_ui::{El, Spring, el, row};

use super::context_menu::open_tab_menu;
use super::drag_handler::tab_drag_handler;
use super::icon::{dim_if_asleep, tab_icon, with_audio};
use super::split::{self, TabRowStyle};
use crate::app::AppState;
use crate::tab::{Tab, TabId, TabSection};
use crate::ui::components::controls::{
    current_row_title, icon_button_style, keyboard_reachable, row_button_titled,
};
use crate::ui::components::surface;
use crate::ui::icons;
use crate::ui::sidebar::hover;
use crate::ui::split_tabs::{self, SplitItem};
use crate::ui::tab_name;
use crate::ui::theme::{self, Theme};

/// Shows the pressed tab, or toggles it in the selection under Ctrl (Cmd on macOS). Web pages
/// switch instantly because their surface may not be ready; internal pages render in this frame.
pub(in crate::ui) fn activate_pressed(state: &mut AppState, id: TabId, tx: &mut elaris_ui::Tx) {
    if !state.browser.tab(id).is_some_and(Tab::is_internal) {
        tx.instant();
    }
    tx.color_motion(theme::SELECTION_MOTION);
    state.press_tab(id, tx);
}

/// The viewport already replaces its pane without a transition. Let a removed
/// sidebar row fold as it does when the engine approves the close asynchronously.
fn close_motion(state: &AppState, id: TabId, tx: &mut elaris_ui::Tx) {
    if state.browser.tab(id).is_some() {
        tx.instant();
    } else {
        tx.animated();
    }
}

pub(in crate::ui) fn close_pressed(state: &mut AppState, id: TabId, tx: &mut elaris_ui::Tx) {
    state.close(id);
    close_motion(state, id, tx);
}

/// The buttons at the end of a tab in `section`, shown on hover or when the tab is active. A
/// pinned tab away from its pinned page always shows a back arrow, so the list tells which ones
/// have wandered off; the action button sits right of it, as [`end_action`] picks.
pub(in crate::ui) fn end_button(
    state: &AppState,
    tab: &Tab,
    section: TabSection,
    active: bool,
    theme: &Theme,
) -> Option<El> {
    let id = tab.id();
    let away = section == TabSection::Pinned && tab.left_pinned_page();
    let button = end_action(state, tab, section).map(|action| {
        let (label, glyph) = match action {
            EndAction::Close | EndAction::CloseNow => ("Close tab", &icons::CLOSE),
            EndAction::Unload(label) => (label, &icons::MINIMIZE),
        };
        let key = format!("close-{}", id.raw());
        let button = icon_button_style(&key, label, glyph, theme::CLOSE_BUTTON, theme)
            .hover(theme.hover)
            // Closing is Cmd+W or the tab's menu; a stop on every row would bury the tab list.
            // Taking no focus, it would draw its ring whenever the row draws its own.
            .focusable(false)
            .no_focus_ring()
            .on_press_tx(move |state: &mut AppState, tx| {
                if action == EndAction::CloseNow {
                    state.close_now(id);
                    close_motion(state, id, tx);
                } else {
                    close_pressed(state, id, tx);
                }
            });
        if active {
            button
        } else {
            button.group_opacity(0.0, 1.0)
        }
    });
    if away {
        Some(
            row()
                .center_y()
                .child(pinned_back(tab, theme))
                .children(button),
        )
    } else {
        button
    }
}

/// What the action button at the end of a tab does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EndAction {
    /// Closes as the pinned close setting says, which for this tab closes it.
    Close,
    /// Closes a hibernated pinned tab for good, without waking or resetting it.
    CloseNow,
    /// A "-" that does what the pinned close setting says, named by its label.
    Unload(&'static str),
}

/// The action button a tab in `section` shows. A regular tab, or any tab when the pinned close
/// setting closes, gets a close button. A hibernated pinned tab has nothing left to unload, so it
/// gets one that closes it for good. An awake one gets a "-" that does what the setting says, and
/// none when the setting would do nothing to it: switching away from a tab not on screen.
fn end_action(state: &AppState, tab: &Tab, section: TabSection) -> Option<EndAction> {
    let behaviour = state.settings.pinned_close;
    if section == TabSection::Regular || behaviour == PinnedClose::Close {
        return Some(EndAction::Close);
    }
    if tab.asleep {
        return Some(EndAction::CloseNow);
    }
    // Resetting a tab away from its pinned page is what the back arrow does, and resetting one on
    // it changes nothing it shows, so a reset alone earns no "-".
    let resets = behaviour.resets() && tab.left_pinned_page();
    let label = if behaviour.sleeps() {
        if resets {
            "Reset and hibernate tab"
        } else {
            "Hibernate tab"
        }
    } else if behaviour.switches() && state.browser.visible_tabs().contains(&Some(tab.id())) {
        if resets {
            "Reset and switch away"
        } else {
            "Switch away"
        }
    } else {
        return None;
    };
    Some(EndAction::Unload(label))
}

/// Takes a pinned tab back to its pinned page, named in the button's tooltip.
pub(in crate::ui) fn pinned_back(tab: &Tab, theme: &Theme) -> El {
    let id = tab.id();
    let label = match tab.pinned_page() {
        Some(page) if !page.title.is_empty() => format!("Back to {}", page.title),
        _ => "Back to pinned page".to_owned(),
    };
    icon_button_style(
        &format!("pinned-back-{}", id.raw()),
        &label,
        &icons::RETURN,
        theme::CLOSE_BUTTON,
        theme,
    )
    .hover(theme.hover)
    .on_press(move |state: &mut AppState| {
        state.reset_pinned(id);
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn favourite_tile(
    state: &AppState,
    tab: &Tab,
    active: bool,
    index: usize,
    count: usize,
    width: f32,
    motion: Spring,
    theme: &Theme,
) -> El {
    let id = tab.id();
    let label = tab.label();
    let hidden = state.tab_drag.is_hidden(id);
    let mut tile = keyboard_reachable(el())
        .key(format!("favourite-{}", id.raw()))
        .w(width)
        .h(theme::FAVOURITE_TILE_HEIGHT)
        .center()
        .radius(theme::FAVOURITE_TILE_RADIUS)
        .continuous_corners()
        .motion(motion)
        .hover(theme.hover)
        .press(theme.press)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .press_scale(theme::PRESS_SCALE)
        .label(label)
        .role("tab")
        .checked(active)
        .focus_selected(active)
        .child(
            tab_icon(state, tab, active, theme::FAVOURITE_ICON, theme)
                .key(format!("favourite-icon-{}", id.raw())),
        )
        .position_in_set(index + 1, count)
        .on_press_tx(move |state: &mut AppState, tx| activate_pressed(state, id, tx))
        .on_middle_press(move |state: &mut AppState, tx| close_pressed(state, id, tx))
        .on_secondary_press(move |state: &mut AppState, press, tx| {
            open_tab_menu(state, id, press, &format!("favourite-{}", id.raw()), tx);
        })
        .on_layout_tx(move |state: &mut AppState, rect, tx| {
            let target_ready = state
                .tab_drag
                .record_tab_rect(TabSection::Favourite, id, rect);
            if target_ready {
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
                tx.wake_after(std::time::Duration::ZERO);
            } else {
                tx.live_only();
            }
        });
    tile = tab_drag_handler(tile, id, move |_| vec![id]);
    if active {
        tile = surface::current_tab(tile, theme);
    } else if state.tab_selected(id) {
        tile = tile.fill(theme.tab_drag);
    } else {
        tile = tile.fill(theme.hover.alpha(theme::SIDEBAR_TILE_TINT));
    }
    if split::marked(state, id) {
        tile = tile.child(split::marker(id, active, true, theme));
    }
    if tab.asleep {
        tile = tile.description_static("Hibernated");
    }
    tile = dim_if_asleep(tile, tab);
    if hidden {
        tile = tile.opacity(0.0).opacity_motion(elaris_ui::Anim::INSTANT);
    }
    hover::attach(tile, id)
}

/// A favourite split: one tile holding each pane's icon, any of which shows that pane.
pub(super) fn favourite_split_tile(
    state: &AppState,
    item: &SplitItem,
    index: usize,
    count: usize,
    width: f32,
    motion: Spring,
    theme: &Theme,
) -> El {
    let panes = item.panes.clone();
    let tile = row()
        .key(item.key())
        .w(width)
        .h(theme::FAVOURITE_TILE_HEIGHT)
        .center()
        .gap(theme::SPLIT_TILE_GAP)
        .radius(theme::FAVOURITE_TILE_RADIUS)
        .continuous_corners()
        .motion(motion)
        .position_in_set(index + 1, count)
        .on_layout_tx(move |state: &mut AppState, rect, tx| {
            if state
                .tab_drag
                .record_group_rect(TabSection::Favourite, &panes, rect)
            {
                tx.animated();
                tx.motion(theme::TAB_REORDER_MOTION);
                tx.wake_after(std::time::Duration::ZERO);
            } else {
                tx.live_only();
            }
        });
    let mut tile = surface::split_tab(tile, item.shown, theme);
    if item.panes.iter().all(|id| state.tab_drag.is_hidden(*id)) {
        tile = tile.opacity(0.0).opacity_motion(elaris_ui::Anim::INSTANT);
    }
    let active = state.browser.active_tab().map(|tab| tab.id());
    for id in item.panes.iter().copied() {
        let Some(tab) = state.browser.tab(id) else {
            continue;
        };
        let mut pane = keyboard_reachable(el())
            .key(format!("favourite-{}", id.raw()))
            .size(theme::SPLIT_TILE_PANE, theme::SPLIT_TILE_PANE)
            .center()
            .radius(theme::SPLIT_TILE_PANE_RADIUS)
            .press_scale(theme::PRESS_SCALE)
            .label(tab.label())
            .role("tab")
            .checked(Some(id) == active)
            .child(
                split_tabs::badged_icon(
                    state,
                    tab,
                    Some(id) == active,
                    theme::FAVOURITE_ICON,
                    theme,
                )
                .key(format!("favourite-icon-{}", id.raw())),
            )
            .on_press_tx(move |state: &mut AppState, tx| activate_pressed(state, id, tx))
            .on_middle_press(move |state: &mut AppState, tx| close_pressed(state, id, tx))
            .on_secondary_press(move |state: &mut AppState, press, tx| {
                open_tab_menu(state, id, press, &format!("favourite-{}", id.raw()), tx);
            })
            .on_layout_tx(move |state: &mut AppState, rect, tx| {
                state
                    .tab_drag
                    .record_tab_rect(TabSection::Favourite, id, rect);
                tx.live_only();
            });
        if Some(id) != active && state.tab_selected(id) {
            pane = pane.fill(theme.tab_drag);
        } else if item.shown && id == item.focus {
            pane = pane.fill(theme.address_field);
        }
        if tab.asleep {
            pane = pane.description_static("Hibernated");
        }
        let members = item.panes.clone();
        pane = tab_drag_handler(dim_if_asleep(pane, tab), id, move |_| members.clone());
        tile = tile.child(hover::attach(pane, id));
    }
    tile
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tab_row(
    state: &AppState,
    tab: &Tab,
    section: TabSection,
    active: bool,
    index: usize,
    count: usize,
    theme: &Theme,
    style: TabRowStyle,
) -> El {
    let id = tab.id();
    let label = tab.label();
    let hidden = state.tab_drag.is_hidden(id);
    let folded = matches!(style, TabRowStyle::Grouped { folded: true, .. });
    let icon = if folded {
        split_tabs::badged_icon(state, tab, active, theme::ICON, theme)
    } else {
        tab_icon(state, tab, active, theme::ICON, theme)
    };
    let leading = with_audio(icon, tab, active, theme);
    let renaming = tab_name::renaming(state, id);
    let mut title = if renaming {
        tab_name::field(state, id, theme)
    } else {
        current_row_title(tab.sidebar_title(), active, theme.text)
    };
    if let TabRowStyle::Grouped { folded, .. } = style {
        title = title
            .opacity(if folded { 0.0 } else { 1.0 })
            .opacity_motion(theme::spatial_motion(
                state.reduced_motion(),
                theme::TAB_PRESENCE_MOTION,
            ));
    }
    let end = if folded {
        split_tabs::folded_close(state, tab, theme)
    } else {
        end_button(state, tab, section, active, theme)
    };
    let mut row = row_button_titled(&format!("tab-{}", id.raw()), leading, label, title, theme)
        .role("tab")
        .checked(active)
        .focus_selected(active)
        .hover_group()
        .children(end)
        .position_in_set(index + 1, count);
    if !renaming {
        row = row.on_press_tx(move |state: &mut AppState, tx| activate_pressed(state, id, tx));
    }
    row = row
        .on_middle_press(move |state: &mut AppState, tx| close_pressed(state, id, tx))
        .on_secondary_press(move |state: &mut AppState, press, tx| {
            open_tab_menu(state, id, press, &format!("tab-{}", id.raw()), tx);
        });
    match style {
        TabRowStyle::Standalone if active => {
            row = surface::current_tab(row, theme);
            if state.has_spaces() && theme.separator.a < theme::SIDEBAR_SELECTION_EDGE {
                let accent = crate::ui::sidebar::spaces::active_color(state, theme);
                row = row.border(1.0, accent.alpha(theme::SIDEBAR_SELECTION_EDGE));
            }
        }
        TabRowStyle::Standalone if state.tab_drag.is_hidden(id) || state.tab_selected(id) => {
            row = row.fill(theme.tab_drag);
        }
        TabRowStyle::Standalone if section == TabSection::Pinned => {
            row = row.fill(theme.hover);
        }
        TabRowStyle::Grouped {
            shown,
            focused: true,
            ..
        } => {
            row = row.fill(if shown {
                theme.address_field
            } else {
                theme.tab_drag
            });
        }
        TabRowStyle::Standalone | TabRowStyle::Grouped { .. } => {}
    }
    if matches!(style, TabRowStyle::Standalone) && split::marked(state, id) {
        row = row.child(split::marker(id, active, false, theme));
    }
    row = dim_if_asleep(row, tab);
    if hidden {
        row = row.opacity(0.0).opacity_motion(elaris_ui::Anim::INSTANT);
    }
    if !renaming {
        row = tab_drag_handler(row, id, move |state| {
            split_tabs::members(state, section, id).unwrap_or_else(|| vec![id])
        });
    }
    let row = row.on_layout_tx(move |state: &mut AppState, rect, tx| {
        let target_ready = state.tab_drag.record_tab_rect(section, id, rect);
        if target_ready {
            tx.animated();
            tx.motion(theme::TAB_REORDER_MOTION);
            tx.wake_after(std::time::Duration::ZERO);
        } else {
            tx.live_only();
        }
    });
    hover::attach(row, id)
}
