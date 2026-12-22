// SPDX-License-Identifier: GPL-3.0-only

//! Persistent favourites and the scrollable pinned and regular tab lists.

use elaris_ui::{El, GrowthSpec, MotionSource, ScrollSpec, col};

use crate::app::AppState;
use crate::tab::{Tab, TabSection};
use crate::ui::theme::{self, Theme};
use elaris_core::settings::NewTabPosition;

mod context_menu;
mod drag_handler;
mod folder;
mod icon;
mod overlay;
mod placeholder;
mod row;
mod sections;
mod split;

pub(crate) use context_menu::context_menu;
pub(in crate::ui) use folder::{folder_glyph, folder_key};
pub(in crate::ui) use icon::{dim_if_asleep, tab_icon};
pub(in crate::ui) use overlay::drag_overlay;
#[cfg(target_os = "macos")]
pub(crate) use overlay::floating_drag_preview;
pub(in crate::ui) use row::close_pressed;
use sections::{divider, favourites, new_tab_button, section_rows, shows_pin_spot};

#[cfg(test)]
pub(crate) fn folder_icon_open(
    runtime: &elaris_ui::Runtime<AppState>,
    folder: crate::tab::FolderId,
) -> bool {
    let key = format!("{}-icon", folder_key(folder));
    let elements = runtime.elements();
    let mut icons = elements.iter().filter(|el| el.key.as_ref() == Some(&key));
    let icon = icons.next().expect("folder icon");
    assert!(icons.next().is_none());
    assert_eq!(icon.opacity, 1.0);
    match icon.test_id.as_deref() {
        Some("open") => true,
        Some("shut") => false,
        other => panic!("unknown folder icon state {other:?}"),
    }
}

/// The tab list of `space` as it will look once a swipe brings it in: the same rows, without
/// their buttons, drawn beside the page the swipe is carrying away. Folders show flat, which the
/// real list replaces when the swipe lands.
pub(super) fn ghost_page(
    state: &AppState,
    theme: &Theme,
    space: elaris_session::spaces::SpaceId,
) -> El {
    use crate::ui::components::controls::{current_row_title, row_button_titled};
    let tabs = |section| {
        state
            .browser
            .tabs()
            .iter()
            .filter(move |tab| tab.space() == space && tab.section() == section)
    };
    let row_of = |tab: &Tab| {
        let label = tab.label();
        let leading = tab_icon(state, tab, false, theme::ICON, theme);
        row_button_titled(
            &format!("ghost-{}", tab.id().raw()),
            leading,
            label,
            current_row_title(label, false, theme.text_muted),
            theme,
        )
        .inert()
        .a11y_hidden()
    };
    let pinned: Vec<_> = tabs(TabSection::Pinned).map(row_of).collect();
    let regular: Vec<_> = tabs(TabSection::Regular).map(row_of).collect();
    let mut page = col()
        .key("space-ghost")
        .w_full()
        .h_full()
        .gap(theme::TAB_GAP)
        .inert()
        .a11y_hidden();
    if let Some(header) = super::spaces::heading(state, theme, space, None) {
        page = page.child(header);
    }
    let new_tab = state.settings.new_tab_position;
    let has_favourites = tabs(TabSection::Favourite).next().is_some();
    // The real list opens with this divider when nothing is above its tabs.
    if pinned.is_empty() && !has_favourites && !regular.is_empty() {
        page = page.child(divider("ghost-regular-divider", true, theme));
    }
    if !pinned.is_empty() {
        page = page.children(pinned).child(divider(
            "ghost-pinned-divider",
            !regular.is_empty(),
            theme,
        ));
    }
    if new_tab == NewTabPosition::Top {
        page = page.child(new_tab_button(theme));
    }
    page = page.children(regular);
    if new_tab == NewTabPosition::Bottom {
        page = page.child(new_tab_button(theme));
    }
    page
}

/// The key of the element that shows tab `id` and takes its focus.
pub(in crate::ui) fn tab_key(id: crate::tab::TabId, section: TabSection) -> String {
    if section == TabSection::Favourite {
        format!("favourite-{}", id.raw())
    } else {
        format!("tab-{}", id.raw())
    }
}

pub(super) fn view(
    state: &AppState,
    theme: &Theme,
    reduced_motion: bool,
    overlays: &mut Vec<El>,
) -> El {
    let active = state.browser.active_tab().map(Tab::id);
    let favourite_items = state
        .tab_drag
        .preview_items(state.browser.shown_tabs(), TabSection::Favourite);
    let has_favourites = !favourite_items.is_empty();
    let has_pinned = !state
        .tab_drag
        .preview_items(state.browser.shown_tabs(), TabSection::Pinned)
        .is_empty()
        || !state.browser.section_root(TabSection::Pinned).is_empty();
    let private = state.browser.private;
    let pin_spot = shows_pin_spot(state);
    // The spot stands in for the section without its divider, so the list does not shift again
    // as a dragged tab reaches it.
    let pinned_divider = has_pinned && !pin_spot;
    let has_regular_tabs = state
        .browser
        .section_tabs(TabSection::Regular)
        .next()
        .is_some();
    let reorder_motion = theme::spatial_motion(reduced_motion, theme::TAB_REORDER_MOTION);
    let new_tab_position = state.settings.new_tab_position;
    let fold = theme::spatial_motion(reduced_motion, theme::TAB_FOLD_MOTION);
    let mut scroll_content = col()
        .key("tabs-scroll-content")
        .w_full()
        .growth(GrowthSpec {
            spring: theme::spatial_motion(reduced_motion, theme::TAB_PRESENCE_MOTION),
            edge: theme::TAB_PRESENCE_EDGE,
        })
        .motion(reorder_motion);
    if let Some(header) =
        super::spaces::heading(state, theme, state.browser.active_space(), Some(overlays))
    {
        scroll_content = scroll_content.child(header);
    }
    // Grow each section with its spacing. A stack gap would survive the fold and
    // snap shut only once the departing row disappeared.
    let block = |key: &'static str, item: El| col().key(key).w_full().child(item).fold_glide(fold);
    // There is only one divider above regular tabs. Keep it when the last pin
    // closes instead of growing a second divider while the first one leaves.
    let section_divider = || {
        block(
            "tabs-divider",
            divider("tabs-divider-content", has_regular_tabs, theme),
        )
        .pb(theme::TAB_GAP)
    };
    if !pinned_divider && !has_favourites && has_regular_tabs {
        scroll_content = scroll_content.child(section_divider());
    }
    if has_pinned || pin_spot {
        scroll_content = scroll_content.child(
            section_rows(state, TabSection::Pinned, active, theme, reduced_motion)
                .pb(theme::TAB_GAP)
                .fold_glide(fold),
        );
    }
    if pinned_divider {
        scroll_content = scroll_content.child(section_divider());
    }
    if new_tab_position == NewTabPosition::Top {
        scroll_content =
            scroll_content.child(block("new-tab-slot", new_tab_button(theme)).pb(theme::TAB_GAP));
    }
    scroll_content = scroll_content.child(
        section_rows(state, TabSection::Regular, active, theme, reduced_motion).fold_glide(fold),
    );
    if new_tab_position == NewTabPosition::Bottom {
        scroll_content =
            scroll_content.child(block("new-tab-slot", new_tab_button(theme)).pt(theme::TAB_GAP));
    }

    let scroll_live = state.tab_drag.scroll_live();
    let scroll = col()
        .key("tabs-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_layout_tx(move |state: &mut AppState, rect, tx| {
            state.tab_drag.set_viewport(rect);
            // Without the section, its last place takes no drops.
            if !has_pinned && !pin_spot {
                state.tab_drag.forget_section_rect(TabSection::Pinned);
            }
            // Private windows keep no favourites, so their empty spot takes no drops.
            if !has_favourites && !private {
                state.tab_drag.set_empty_favourites_anchor(rect);
            }
            tx.live_only();
        })
        .on_scroll_offset(move |position| {
            scroll_live.set([position.offset[1], position.max[1]]);
        })
        .on_secondary_press(|state: &mut AppState, press, _| {
            state.open_context_menu(None, press);
        })
        .child(scroll_content);

    let mut sidebar_tabs = col()
        .key("tab-sections")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_secondary_press(|state: &mut AppState, press, _| {
            state.open_context_menu(None, press);
        });
    if has_favourites {
        sidebar_tabs = sidebar_tabs
            .child(favourites(
                state,
                active,
                &favourite_items,
                theme,
                reduced_motion,
            ))
            .child(divider(
                "favourites-divider",
                has_regular_tabs && !pinned_divider,
                theme,
            ))
            .gap(theme::SIDEBAR_GAP);
    }
    sidebar_tabs = sidebar_tabs.child(super::spaces::pager(state, theme, scroll));
    sidebar_tabs.diagnostic_animation_source(MotionSource::Tabs)
}
