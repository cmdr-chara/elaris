// SPDX-License-Identifier: GPL-3.0-only

//! Where the page sits in the window, and the overlays drawn over it.

use crate::app::AppState;
use crate::ui::theme::Theme;
use elaris_ui::tok::type_;
use elaris_ui::{El, el, text};

pub(super) fn indicator(theme: &Theme, radius: f32) -> El {
    el().w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        .fill(theme.selection)
        .radius(radius)
}

/// The chip in the middle of a drop highlight saying what the drop does.
pub(super) fn drop_label(theme: &Theme, label: &str) -> El {
    text(label)
        .font(type_::LABEL)
        .color(theme.text)
        .single_line()
        .truncate()
        .max_w(260.0)
        .fill(theme.overlay_panel)
        .radius(11.0)
        .px(10.0)
        .py(3.0)
}

/// [`indicator`] with a [`drop_label`] in its middle.
pub(super) fn labeled_indicator(theme: &Theme, radius: f32, label: &str) -> El {
    indicator(theme, radius)
        .center()
        .child(drop_label(theme, label))
}

/// Whether the header row sits over the page's column, so the page starts below it: with the
/// sidebar hidden or on the right on macOS, unless the hidden sidebar took the row along, or on
/// Linux while the row is revealed.
pub(super) fn header_above_page(state: &AppState) -> bool {
    #[cfg(elaris_ui = "linux")]
    {
        crate::ui::sidebar::header::header_revealed(state)
    }
    #[cfg(not(elaris_ui = "linux"))]
    {
        !state.toolbar_hidden()
            && (state.sidebar.collapsed || state.sidebar_on_right() || state.toolbar_address_bar())
    }
}

/// The webpage's top-left origin in the window, used to anchor its native find overlay.
pub(crate) fn page_origin(state: &AppState) -> [f32; 2] {
    if state.browser.fullscreen_tab().is_some() {
        return [0.0, 0.0];
    }
    let inset = state.page_inset();
    let left = if state.sidebar.collapsed || state.sidebar_on_right() {
        inset
    } else {
        state.sidebar.width
    };
    let top = if state.compact_toolbar() {
        inset + super::toolbar::reserved_height(state)
    } else if header_above_page(state) {
        crate::ui::sidebar::header::height(state)
    } else {
        inset
    };
    let offset = state.browser.displayed_split().map_or([0.0, 0.0], |split| {
        let [x, y, _, _] = split.pane_rect(
            [0.0, 0.0, state.split_rect[2], state.split_rect[3]],
            state.browser.focused_side(),
        );
        [x, y]
    });
    if state.horizontal_tabs() {
        [
            inset + offset[0],
            crate::ui::horizontal_tabs::chrome_height(state)
                + super::shell::top_inset(state)
                + offset[1],
        ]
    } else {
        [left + offset[0], top + offset[1]]
    }
}

/// Distance from the window's right edge to the focused pane, including any docked sidebar.
pub(crate) fn pane_right_gap(state: &AppState) -> f32 {
    if state.browser.fullscreen_tab().is_some() {
        return 0.0;
    }
    let margin = if state.sidebar_on_right() && !state.sidebar.collapsed {
        state.sidebar.width
    } else {
        state.page_inset()
    };
    margin
        + state.browser.displayed_split().map_or(0.0, |split| {
            let [width, height] = [state.split_rect[2], state.split_rect[3]];
            let [x, _, pane, _] =
                split.pane_rect([0.0, 0.0, width, height], state.browser.focused_side());
            width - x - pane
        })
}
