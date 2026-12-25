// SPDX-License-Identifier: GPL-3.0-only

use super::layout;
use super::overlay::header_above_page;
use super::toolbar;
use crate::app::AppState;
use crate::ui::theme::Theme;
use elaris_ui::El;

pub(in crate::ui) fn top_inset(state: &AppState) -> f32 {
    if state.browser.fullscreen_tab().is_some() {
        0.0
    } else if state.horizontal_tabs() {
        if state.settings.bookmarks_bar
            || state.compact_tabs()
            || !crate::ui::horizontal_tabs::tab_bar_visible(state)
        {
            0.0
        } else {
            state.page_inset()
        }
    } else if !state.compact_toolbar() && header_above_page(state) {
        crate::ui::sidebar::header::height(state)
    } else {
        state.page_inset()
    }
}

/// The container's padding holds the page in from the window's edges, the sidebar being the
/// edge it sits against; the page's own element clips to rounded corners and takes input in the page's
/// coordinates.
pub(crate) fn view(
    state: &AppState,
    cx: &mut elaris_ui::Cx<AppState>,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced_motion: bool,
) -> El {
    let compact = state.compact_toolbar() && state.browser.fullscreen_tab().is_none();
    let fullscreen = state.browser.fullscreen_tab().is_some();
    let right = state.sidebar_on_right();
    let inset = if fullscreen { 0.0 } else { state.page_inset() };
    let radius = if fullscreen { 0.0 } else { state.page_radius() };
    let viewport = elaris_ui::col()
        .key("viewport-container")
        .diagnostic_animation_source(elaris_ui::MotionSource::Viewport)
        .grow(1.0)
        // Its size comes from the window, never from the frame inside: otherwise the last
        // frame holds it open and a narrower window never reaches the page.
        .min_w(0.0)
        .min_h(0.0)
        // With the sidebar hidden, the page sits below the header and in from the left edge too.
        .pt(top_inset(state))
        .pl(
            if state.horizontal_tabs() || state.sidebar.collapsed || right {
                inset
            } else {
                0.0
            },
        )
        .pr(if right && !state.sidebar.collapsed {
            0.0
        } else {
            inset
        })
        .pb(inset)
        .h_full();
    if state.toolbar_customize.is_some() && !fullscreen {
        return viewport.child(crate::ui::toolbar::workbench(state, theme, overlays));
    }
    let floating = toolbar::floating(state);
    let viewport = if compact && !floating {
        viewport.child(toolbar::docked_strip(state, theme, radius))
    } else {
        viewport
    };
    let layout = layout::view(state, cx, theme, overlays, reduced_motion, radius);
    viewport.child(if floating && !toolbar::overlays_pane(state) {
        toolbar::floating_panel(state, theme, radius, layout)
    } else {
        layout
    })
}
