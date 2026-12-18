// SPDX-License-Identifier: GPL-3.0-only

//! Settings navigation. The same ordered destinations form a grouped rail or a compact strip.

use elaris_ui::tok::{space, type_};
use elaris_ui::{Color, El, Icon, Spring, col, el, icon, row, text};

use crate::app::AppState;
use crate::ui::internal::PageContext;
use crate::ui::theme;

use super::entry::Category;

pub(crate) struct NavItem {
    pub(crate) key: &'static str,
    pub(crate) title: &'static str,
    pub(crate) icon: &'static Icon,
    /// Starts a new group on wide screens. The compact strip omits group captions.
    pub(super) group: Option<&'static str>,
}

pub(super) fn nav(categories: &[Category], selected: &str, cx: &PageContext) -> El {
    let count = categories.len();
    let browsing = cx.state.settings_search.text.trim().is_empty();
    let height = theme::FIELD_HEIGHT;
    let mut list = if cx.side_nav {
        col().w_full()
    } else {
        row()
            .w_full()
            .min_w(count as f32 * theme::PAGE_NAV_ROW_HEIGHT)
            .equal_columns(count)
    }
    .gap(theme::PAGE_NAV_GAP);

    for (index, category) in categories.iter().enumerate() {
        let item = &category.nav;
        if cx.side_nav
            && let Some(group) = item.group
        {
            list = list.child(
                text(group)
                    .role("heading")
                    .font(type_::SECTION)
                    .color(cx.theme.text_muted)
                    .px(theme::PAGE_NAV_ROW_PADDING)
                    .pt(if index == 0 { 0.0 } else { space::S3 })
                    .pb(space::S1),
            );
        }
        let entry = destination(cx, item, browsing && item.key == selected)
            .h(height)
            .position_in_set(index + 1, count);
        list = list.child(if cx.side_nav {
            entry
        } else {
            entry.grid_cell(index)
        });
    }

    let list = if cx.side_nav {
        list
    } else {
        row()
            .w_full()
            .h(height)
            .scroll_x()
            .scroll_edge_fade(space::S2)
            .child(list)
    };
    col()
        .key("page-nav")
        .w_full()
        .label("Settings categories")
        .child(list)
}

fn destination(cx: &PageContext, item: &NavItem, selected: bool) -> El {
    let theme = cx.theme;
    let key = item.key;
    let radius = theme::FIELD_RADIUS;
    // Anchor the highlight to the item itself. Group captions, text metrics and scroll
    // position can change without any index-to-pixel calculation getting out of sync.
    let selection = selected.then(|| {
        el().key("page-nav-selection")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(radius)
            .continuous_corners()
            .fill(theme.tab_active)
            .border(1.0, theme.separator)
            .paint_order(-2)
            .motion(Spring::NONE)
            .inert()
            .a11y_hidden()
    });
    let mut entry = row()
        .key(format!("{key}-nav"))
        .min_w(0.0)
        .gap(space::S2 + space::S1 / 2.0)
        .center_y()
        .radius(radius)
        .continuous_corners()
        .motion(Spring::NONE)
        .role("button")
        .label(item.title)
        .help(item.title)
        .checked(selected)
        .focusable(true)
        .focus_ring(theme::FOCUS_WIDTH, 0.0, theme.focus)
        .hover(if selected {
            Color::TRANSPARENT
        } else {
            theme.hover
        })
        .press(theme.press)
        .on_press_tx(move |state: &mut AppState, tx| {
            state.select_settings_category(key, tx);
            tx.scroll_to_instant(super::SCROLL, 0.0, 0.0);
        })
        .children(selection)
        .child(
            icon(item.icon, theme::ICON + space::S1)
                .key(format!("{key}-nav-icon"))
                .color(if selected { theme.accent } else { theme.icon })
                .a11y_hidden(),
        );
    if !cx.reduced_motion {
        entry = entry.hover_motion(theme::HOVER_ENTER, theme::HOVER_EXIT);
    }
    if !cx.side_nav {
        return entry.justify_center();
    }
    entry = entry.w_full().px(theme::PAGE_NAV_ROW_PADDING).child(
        text(item.title)
            .key(format!("{key}-nav-title"))
            .font(theme::row_type(selected))
            .grow(1.0)
            .min_w(0.0)
            .color(if selected {
                theme.text
            } else {
                theme.text_muted
            })
            .single_line()
            .truncate()
            .a11y_hidden(),
    );
    crate::ui::press_ripple::attach(entry, key, cx.state, theme, radius, cx.reduced_motion)
}
