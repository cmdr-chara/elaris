// SPDX-License-Identifier: GPL-3.0-only

//! Cascading submenus for the in-window context menu. The submenu lives beside the parent
//! panel in the overlay layer so the parent's scrolling viewport cannot clip it.

use std::time::Duration;

use elaris_ui::tok::type_;
use elaris_ui::{Align, El, HasPopup, Key, KeyEvent, Side, Tx, el, icon, row, text};

use super::{Entry, Submenu, surface};
use crate::app::AppState;
use crate::ui::{
    icons,
    theme::{self, Theme},
};

const SWITCH_DELAY: Duration = Duration::from_millis(50);

fn row_key(menu: &str, index: usize) -> String {
    format!("{menu}-item{index}")
}

fn panel_key(menu: &str, index: usize) -> String {
    format!("{menu}-submenu{index}")
}

fn is_open(state: &AppState, menu: &str, index: usize) -> bool {
    state
        .open_menu_submenu
        .as_ref()
        .is_some_and(|(open, row)| open == menu && *row == index)
}

pub(super) fn active(
    state: &AppState,
    menu: &str,
    entries: &mut [Entry],
) -> Option<(usize, Submenu)> {
    let (open, index) = state.open_menu_submenu.as_ref()?;
    if open != menu {
        return None;
    }
    match entries.get_mut(*index)? {
        Entry::Submenu(nested) => Some((
            *index,
            Submenu {
                title: nested.title.clone(),
                entries: std::mem::take(&mut nested.entries),
                search: nested.search.take(),
            },
        )),
        _ => None,
    }
}

fn leave(state: &mut AppState, menu: &str, index: usize, destination: &str, tx: &mut Tx) {
    if is_open(state, menu, index) && !tx.is_hovered(destination) {
        state.open_menu_submenu = None;
        tx.animated();
    }
}

fn open(state: &mut AppState, menu: &str, index: usize, focus: bool, tx: &mut Tx) {
    if !is_open(state, menu, index) {
        state.open_menu_submenu = Some((menu.to_owned(), index));
        tx.animated();
    }
    // The panel hands focus to its search field, else its first row that can be picked.
    if focus {
        tx.focus(format!("{}-menu", panel_key(menu, index)), true);
    }
}

pub(super) fn trigger_row(
    menu: &str,
    index: usize,
    nested: &Submenu,
    reserve_icon: bool,
    state: &AppState,
    theme: &Theme,
) -> El {
    let title = nested.title.clone();
    let expanded = is_open(state, menu, index);
    let menu = menu.to_owned();
    let hover = menu.clone();
    let press = menu.clone();
    let target = format!("{}-menu", panel_key(&menu, index));
    // Crossing another trigger on the way to the open panel shouldn't switch menus.
    let mut trigger = row().hover_safe_corridor(target.clone());
    if !expanded && state.open_menu_submenu.is_some() {
        trigger = trigger.hover_delays(SWITCH_DELAY, Duration::ZERO);
    }
    trigger
        .key(row_key(&menu, index))
        .role("menuitem")
        .label(title.clone())
        .has_popup(HasPopup::Menu)
        .expanded(expanded)
        .h(theme::MENU_ROW_HEIGHT)
        .px(theme::MENU_ROW_PADDING)
        .gap(theme::MENU_ICON_GAP)
        .center_y()
        .radius(theme::MENU_ITEM_RADIUS)
        .continuous_corners()
        .fill(if expanded {
            theme.hover
        } else {
            elaris_ui::Color::TRANSPARENT
        })
        .hover(theme.hover)
        .focus_highlight(theme.hover)
        .focusable(true)
        .children(reserve_icon.then(|| el().w(theme::MENU_ICON).a11y_hidden()))
        .child(
            text(title)
                .font(type_::BODY)
                .color(theme.text)
                .single_line()
                .a11y_hidden(),
        )
        .child(el().grow(1.0))
        .child(
            icon(&icons::CHEVRON_RIGHT, theme::MENU_ICON)
                .color(theme.text_muted)
                .a11y_hidden(),
        )
        .on_hover_change(move |state: &mut AppState, inside, tx| {
            if inside {
                open(state, &hover, index, false, tx);
            } else {
                leave(state, &hover, index, &target, tx);
            }
        })
        .on_press_tx(move |state: &mut AppState, tx| open(state, &press, index, true, tx))
        .on_key(move |state: &mut AppState, event: &KeyEvent, tx| {
            if event.key != Key::Right {
                return false;
            }
            open(state, &menu, index, true, tx);
            true
        })
}

pub(super) fn panel(
    menu: &str,
    index: usize,
    nested: Submenu,
    state: &AppState,
    theme: &Theme,
) -> El {
    let anchor = row_key(menu, index);
    let return_to = anchor.clone();
    let hover = menu.to_owned();
    let key = panel_key(menu, index);
    let side = Side::Right;
    super::panel(
        nested.entries,
        (None, nested.search),
        &key,
        theme::MENU_MIN_WIDTH,
        state,
        theme,
        (surface::origin(side, Align::Start), side),
    )
    .anchored_fit(anchor.clone(), side, Align::Start, 0.0)
    .hover_safe_corridor(anchor.clone())
    .on_hover_change(move |state: &mut AppState, inside, tx| {
        if !inside {
            leave(state, &hover, index, &anchor, tx);
        }
    })
    .on_key(move |state: &mut AppState, event: &KeyEvent, tx| {
        if !matches!(event.key, Key::Left | Key::Escape) {
            return false;
        }
        state.open_menu_submenu = None;
        tx.focus(&return_to, true);
        tx.animated();
        true
    })
}
