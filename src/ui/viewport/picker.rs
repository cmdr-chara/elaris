// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::{
    El, Key, ScrollSpec, col, el, row, text,
    tok::{radius, space, type_},
};

use super::focus_key;
use crate::{
    app::AppState,
    tab::{Tab, TabSection},
    ui::{
        tab_switcher::{ROW, tab_entry, tab_panel},
        theme::{self, Theme},
    },
};

pub(crate) const PICKER: &str = "split-tab-picker";
/// The narrowest pane whose picker footer fits its key hints; narrower ones show only buttons.
const HINTS_WIDTH: f32 = 440.0;

fn candidates(state: &AppState) -> Vec<&Tab> {
    let visible = state.browser.visible_tabs();
    state
        .browser
        .space_tabs()
        .filter(|tab| !visible.contains(&Some(tab.id())))
        .collect()
}

fn choice_key(tab: &Tab) -> String {
    format!("split-choice-{}", tab.id().raw())
}

pub(super) fn view(state: &AppState, theme: &Theme, side: usize) -> El {
    let tabs = candidates(state);
    let mut list = col()
        .key("split-picker-results")
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let mut previous = None;
    let mut groups = 0;
    let count = tabs.len();
    for (index, tab) in tabs.into_iter().enumerate() {
        let section = tab.section();
        if previous != Some(section) {
            previous = Some(section);
            groups += 1;
            let name = match section {
                TabSection::Favourite => "Favourites",
                TabSection::Pinned => "Pinned Tabs",
                TabSection::Regular => "Tabs",
            };
            list = list.child(
                text(name)
                    .font(type_::LABEL)
                    .color(theme.text_muted)
                    .px(space::S3)
                    .h(theme::ROW_HEIGHT / 2.0),
            );
        }
        let id = tab.id();
        let selected = state.split_selection == index;
        let entry = tab_entry(choice_key(tab), tab, selected, theme).on_pointer_move_local(
            move |state: &mut AppState, _, _| {
                state.split_selection = index;
            },
        );
        list = list.child(entry.on_press_tx(move |state: &mut AppState, tx| {
            state.place_split_tab(id, side);
            tx.focus(focus_key(&state.browser), false);
        }));
    }
    let key = if state.split_picker_side() == Some(side) {
        PICKER.to_owned()
    } else {
        format!("{PICKER}-{side}")
    };
    let mut panel = tab_panel(&key, theme)
        .gap(space::S2)
        .focusable(true)
        .no_focus_ring()
        .label("Choose a tab for Split View")
        .on_key(move |state: &mut AppState, event, tx| {
            match event.key {
                Key::Escape => {
                    state.browser.cancel_split_picker(side);
                    tx.focus(focus_key(&state.browser), false);
                    tx.animated();
                }
                Key::Up | Key::Down => {
                    let tabs = candidates(state);
                    if !tabs.is_empty() {
                        let index = if event.key == Key::Up {
                            state.split_selection.saturating_sub(1).min(tabs.len() - 1)
                        } else {
                            (state.split_selection + 1).min(tabs.len() - 1)
                        };
                        tx.scroll_into_view(choice_key(tabs[index]));
                        state.split_selection = index;
                    }
                }
                Key::Enter => {
                    let tabs = candidates(state);
                    if let Some(tab) = tabs.get(state.split_selection) {
                        state.place_split_tab(tab.id(), side);
                        tx.focus(focus_key(&state.browser), false);
                    } else if tabs.is_empty() {
                        crate::app::new_tab(state, tx);
                    }
                }
                _ => return false,
            }
            true
        });
    if count > 0 {
        let height =
            (count as f32 * ROW + groups as f32 * (theme::ROW_HEIGHT / 2.0)).min(6.0 * ROW);
        panel = panel.child(list.h(height));
    }
    let caps = |keys: &[&str]| {
        crate::ui::components::keycap::keycaps(
            theme,
            &keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>(),
        )
    };
    let button = |label: &str, color, keys: Option<&[&str]>| {
        row()
            .gap(space::S2)
            .center_y()
            .px(space::S3)
            .py(space::S2)
            .radius(radius::MD)
            .hover(theme.hover)
            .child(text(label).font(type_::LABEL).color(color))
            .children(keys.map(caps))
    };
    let hints = state
        .browser
        .displayed_split()
        .is_some_and(|split| split.pane_rect(state.split_rect, side)[2] >= HINTS_WIDTH);
    // Enter places the selected tab, or opens a new one when there is nothing to choose.
    let mut footer = row()
        .w_full()
        .gap(space::S2)
        .center_y()
        .child(
            button(
                "New Tab",
                theme.text,
                (hints && count == 0).then_some(&["Enter"][..]),
            )
            .on_press_tx(crate::app::new_tab),
        )
        .child(
            button("Cancel", theme.text_muted, hints.then_some(&["Esc"][..])).on_press_tx(
                move |state: &mut AppState, tx| {
                    state.browser.cancel_split_picker(side);
                    tx.focus(focus_key(&state.browser), false);
                    tx.animated();
                },
            ),
        );
    if hints && count > 0 {
        footer = footer.child(el().grow(1.0)).child(
            row()
                .gap(space::S2)
                .center_y()
                .px(space::S3)
                .child(caps(&["Enter"]))
                .child(text("to place").font(type_::LABEL).color(theme.text_muted)),
        );
    }
    let panel = panel.child(footer);
    col()
        .w_full()
        .h_full()
        .min_w(0.0)
        .padding(space::S3)
        .center()
        .child(panel)
}
