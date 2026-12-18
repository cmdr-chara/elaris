// SPDX-License-Identifier: GPL-3.0-only

//! A match carries its destination along with its title. Keep keyboard ordering
//! identical to the matcher so Enter opens the first visible result.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, icon, row, text};
use elaris_ui_kit::Button;

use super::search::{self, Hit};
use super::{CATEGORIES, settings_rows, shell};
use crate::app::AppState;
use crate::ui::components::widgets;
use crate::ui::internal::PageContext;
use crate::ui::{icons, theme};

const MAX_RESULTS: usize = 30;

pub(super) fn results(cx: &PageContext, query: &str) -> El {
    let hits = search::search(query, cx.state, CATEGORIES);
    let list = col()
        .key("settings-search-results")
        .w_full()
        .gap(theme::PAGE_SECTION_GAP);
    if hits.is_empty() {
        return list.child(empty(cx));
    }
    let summary = match hits.len() {
        1 => "1 match".to_owned(),
        n if n > MAX_RESULTS => {
            format!("Showing the first {MAX_RESULTS} of {n} matches. Try a more specific search.")
        }
        n => format!("{n} matches"),
    };
    list.child(shell::heading("Search results", &summary, cx))
        .child(settings_rows(
            cx.theme,
            hits.into_iter()
                .take(MAX_RESULTS)
                .map(|hit| result(cx, hit)),
        ))
}

fn empty(cx: &PageContext) -> El {
    let clear = Button::new("Clear search")
        .on_press_tx(|state: &mut AppState, tx| {
            state.settings_search.clear();
            tx.focus(shell::SEARCH_FIELD, true);
        })
        .build(&cx.kit)
        .key("settings-empty-clear");
    widgets::message(
        &icons::SEARCH,
        "No matching settings",
        "Try “zoom”, “tabs” or “cookies”, or search for a keyboard shortcut.",
        cx.theme,
    )
    .key("settings-search-empty")
    .child(clear)
}

fn result(cx: &PageContext, hit: Hit) -> El {
    let theme = cx.theme;
    let Hit {
        category,
        category_title,
        title,
        detail,
        target,
    } = hit;
    let destination = text(category_title)
        .font(type_::LABEL)
        .color(theme.text_muted)
        .single_line()
        .truncate()
        .a11y_hidden();
    let mut copy = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(theme::PAGE_ROW_COPY_GAP)
        .child(widgets::row_title(title, theme).wrap());
    let mut entry = row()
        .key(format!("result-{target}"))
        .w_full()
        .role("button")
        .label(format!("{title}, {category_title}"))
        .radius(theme::FIELD_RADIUS)
        .hover(theme.hover)
        .press(theme.press)
        .center_y()
        .gap(space::S2)
        .focusable(true)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .on_press_tx(move |state: &mut AppState, tx| {
            state.open_setting(category, target.clone(), tx)
        });
    if cx.compact {
        copy = copy.child(destination);
        entry = entry.child(copy);
    } else {
        if !detail.is_empty() {
            copy = copy.child(
                text(detail)
                    .help_when_truncated(detail)
                    .font(type_::BODY)
                    .color(theme.text_muted)
                    .single_line()
                    .truncate(),
            );
        }
        entry = entry.child(copy).child(destination);
    }
    entry.child(
        icon(&icons::CHEVRON_RIGHT, theme::ICON)
            .color(theme.icon)
            .a11y_hidden(),
    )
}
