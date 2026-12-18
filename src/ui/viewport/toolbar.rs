// SPDX-License-Identifier: GPL-3.0-only

//! The compact toolbar over the page, in one of two styles. Docked, it has a row of its own
//! carrying the card's top corners. Floating, the page card owns all four corners and the toolbar
//! sits on it, shrinking as the page scrolls down and returning when it scrolls up or the pointer
//! reaches it.

use crate::app::AppState;
use crate::tab::{Tab, TabId};
use crate::ui::theme::{self, Theme};
use elaris_core::settings::CompactToolbarStyle;
use elaris_ui::{El, Spring, Tx, col, el};

/// Whether the toolbar floats on the active page. Internal pages always float it, as their
/// translucent surface has no top edge for a docked row to carry; web pages and empty spaces do when the
/// setting says so. Splits and fullscreen keep the docked row, as they have no single page to
/// float on.
pub(in crate::ui) fn floating(state: &AppState) -> bool {
    state.compact_toolbar()
        && state.browser.fullscreen_tab().is_none()
        && state.browser.displayed_split().is_none()
        && (state.settings.compact_toolbar_style == CompactToolbarStyle::Floating
            || state.browser.active_tab().is_some_and(Tab::is_internal))
}

/// Keep the same full-height pane when switching between a web page and an empty space.
pub(super) fn overlays_pane(state: &AppState) -> bool {
    floating(state) && !state.browser.active_tab().is_some_and(Tab::is_internal)
}

pub(super) fn reserved_height(state: &AppState) -> f32 {
    if overlays_pane(state) {
        0.0
    } else {
        theme::COMPACT_TOOLBAR_HEIGHT
    }
}

/// Whether the floating toolbar is a small pill with only the address: the page has scrolled
/// down and nothing has called the toolbar back.
pub(in crate::ui) fn shrunk(state: &AppState) -> bool {
    floating(state)
        && !state.omnibox.open
        && state
            .browser
            .active_tab()
            .is_some_and(|tab| tab.toolbar_fold.shrunk && !tab.toolbar_fold.hovered)
}

/// The widest the toolbar's field gets.
pub(in crate::ui) fn field_width(state: &AppState) -> f32 {
    if shrunk(state) {
        theme::COMPACT_PILL_WIDTH
    } else {
        theme::COMPACT_TOOLBAR_WIDTH
    }
}

/// The page's corner radii under the toolbar. Internal pages use the surrounding panel;
/// docked, the toolbar's row carries the top ones.
pub(super) fn page_corners(state: &AppState, radius: f32, single_pane: bool) -> [f32; 4] {
    if overlays_pane(state) {
        [radius; 4]
    } else if floating(state) {
        [0.0; 4]
    } else if state.compact_toolbar() && single_pane {
        [0.0, 0.0, radius, radius]
    } else {
        [radius; 4]
    }
}

/// `fill` as an opaque colour over `background`, for a field floating where nothing blurs the
/// page behind it.
pub(in crate::ui) fn opaque_over(
    fill: elaris_ui::Color,
    background: elaris_ui::Color,
) -> elaris_ui::Color {
    background.mix(fill.alpha(1.0), fill.a)
}

fn background(state: &AppState, theme: &Theme) -> elaris_ui::Color {
    state
        .browser
        .active_tab()
        .filter(|tab| !tab.is_internal())
        .map_or(theme.internal_page, |tab| {
            tab.surface.toolbar_background(theme.page)
        })
}

/// The row the docked toolbar sits in, carrying the card's top corners above the page. Its fill
/// follows the colour the page paints at its top edge, and the fill's own colour motion eases each
/// change.
pub(super) fn docked_strip(state: &AppState, theme: &Theme, radius: f32, single_pane: bool) -> El {
    let web_page = state.browser.active_tab().filter(|tab| !tab.is_internal());
    // A web page's native surface can still round its own top corners. Backing them with the
    // row's colour keeps the toolbar and page one panel. A translucent internal page would show
    // a dark band through the same backing, so it gets none.
    let backing = if web_page.is_some() && single_pane {
        radius
    } else {
        0.0
    };
    el().key("compact-toolbar-background")
        .w_full()
        .h(theme::COMPACT_TOOLBAR_HEIGHT)
        .child(
            el().key("compact-toolbar-fill")
                .w_full()
                .h(theme::COMPACT_TOOLBAR_HEIGHT + backing)
                .absolute(0.0, 0.0)
                .corners([radius, radius, 0.0, 0.0])
                .continuous_corners()
                .fill(background(state, theme))
                .inert(),
        )
}

/// The card a floating toolbar sits on: one clip with all four corners around a band the page
/// starts below, then the page itself. Only internal pages need this panel.
pub(super) fn floating_panel(state: &AppState, theme: &Theme, radius: f32, page: El) -> El {
    let background = background(state, theme);
    col()
        .key("compact-toolbar-panel")
        .transition(elaris_ui::Transition::none())
        .w_full()
        .h_full()
        .min_h(0.0)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(background)
        .child(
            el().key("compact-toolbar-band")
                .w_full()
                .h(reserved_height(state))
                .fill(background)
                .token_motion(Spring::NONE)
                .inert(),
        )
        .child(page.token_motion(Spring::NONE))
}

/// Scales the toolbar to its new size on its own spring, or at once under reduced motion. The
/// page stays in place beneath it.
fn animate(state: &AppState, tx: &mut Tx) {
    if state.reduced_motion() {
        tx.instant();
    } else {
        tx.animated();
        tx.motion(theme::TOOLBAR_FLOAT_MOTION);
    }
}

fn active_fold(state: &mut AppState, id: TabId) -> Option<&mut Tab> {
    state.browser.tab_mut(id).filter(|tab| !tab.is_internal())
}

/// Follows a vertical wheel step over tab `id`'s page. Whether it moved the toolbar.
pub(in crate::ui) fn scrolled(state: &mut AppState, id: TabId, dy: f32, tx: &mut Tx) -> bool {
    if !floating(state) {
        return false;
    }
    let moved = active_fold(state, id).is_some_and(|tab| {
        tab.toolbar_fold
            .scrolled(dy, &theme::TOOLBAR_SCROLL, std::time::Instant::now())
    });
    if moved {
        animate(state, tx);
    }
    moved
}

/// The page jumped to its start, where nothing is under the toolbar.
pub(in crate::ui) fn jumped_to_top(state: &mut AppState, id: TabId, tx: &mut Tx) {
    if let Some(tab) = active_fold(state, id) {
        let before = tab.toolbar_fold;
        tab.toolbar_fold.reset();
        if tab.toolbar_fold != before {
            animate(state, tx);
        }
    }
}

/// The pointer reached or left the toolbar's field. Whether that changed the toolbar.
///
/// A hover change is queued, so a commit it causes lands at once. The field and the page also
/// report the pointer moving over them, which is input and animates.
pub(in crate::ui) fn hovered(state: &mut AppState, hovered: bool, tx: &mut Tx) -> bool {
    let Some(id) = state.browser.active_tab().map(Tab::id) else {
        return false;
    };
    let changed = active_fold(state, id).is_some_and(|tab| {
        let moved = tab.toolbar_fold.hovered != hovered;
        tab.toolbar_fold.hovered = hovered;
        moved
    });
    if changed {
        animate(state, tx);
    }
    changed
}
