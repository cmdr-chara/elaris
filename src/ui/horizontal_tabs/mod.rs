// SPDX-License-Identifier: GPL-3.0-only

//! Two-row browser chrome using the shared browser, tab actions and drag gesture.

mod folders;
mod tab;
mod toolbar;
mod widths;

use elaris_ui::{Cx, El, Transition, col, el, row};

use super::sidebar::drag::PreviewItem;
use super::sidebar::header;
use super::theme::{self, Theme};
use crate::app::AppState;
use crate::tab::{TabId, TabSection};
use crate::ui::toolbar::{self as areas, Bar};
use elaris_core::settings::{ToolbarArea, ToolbarItem};
pub(in crate::ui) use tab::{active_tab, icon_only};
use tab::{divider, section_view};
use toolbar::{navigation, navigation_contents, new_tab_button, overflow_menu};
pub(in crate::ui) use widths::full_tab;
use widths::{fixed_width, joined, regular_widths, unit_width};

pub(crate) const SCROLL: &str = "horizontal-tabs-scroll";

pub(crate) fn tab_bar_visible(state: &AppState) -> bool {
    !state.browser.shown_tabs().is_empty() || state.settings.show_tab_strip_when_empty
}

pub(super) fn chrome_height(state: &AppState) -> f32 {
    let mut height = theme::HORIZONTAL_STRIP_HEIGHT;
    if tab_bar_visible(state) && !state.compact_tabs() {
        height += navigation_height(state);
    }
    if state.settings.bookmarks_bar {
        height += theme::BOOKMARKS_BAR_HEIGHT;
    }
    height
}

fn navigation_height(state: &AppState) -> f32 {
    if state.connected_tabs() {
        theme::HORIZONTAL_NAV_HEIGHT + 2.0 * theme::NAV_GAP
    } else {
        theme::HORIZONTAL_NAV_HEIGHT
    }
}

pub(crate) fn key(id: TabId) -> String {
    format!("horizontal-tab-{}", id.raw())
}

/// A row level with the window controls, which both rows of the chrome that sit in the title bar
/// start from: the strip of tabs and, with no tabs, the toolbar.
fn titlebar_row(key: &'static str, inset: f32, theme: &Theme) -> El {
    let bar = row()
        .key(key)
        .w_full()
        .h(theme::HORIZONTAL_STRIP_HEIGHT)
        .pr(theme::HORIZONTAL_VIEWPORT_INSET)
        .gap(theme::NAV_GAP)
        .center_y()
        .window_drag()
        .on_secondary_press(|state: &mut AppState, press, _| {
            state.open_context_menu(None, press);
        });
    // macOS reserves the traffic lights' room; elsewhere the row starts at the sidebar padding.
    #[cfg(not(elaris_ui = "linux"))]
    if inset > 0.0 {
        return bar.child(header::window_controls(inset, theme));
    }
    let _ = (inset, theme);
    bar.pl(theme::HORIZONTAL_VIEWPORT_INSET)
}

/// The toolbar a hidden vertical sidebar leaves above the page: this layout's toolbar in the title
/// bar, without the tabs, led by the sidebar's toggle.
pub(super) fn collapsed_bar(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced: bool,
) -> El {
    #[cfg(elaris_ui = "macos")]
    let inset = cx.titlebar_inset();
    #[cfg(not(elaris_ui = "macos"))]
    let inset = 0.0;
    let mut bar = titlebar_row("header", inset, theme)
        .role("toolbar")
        .label("Browser controls")
        .absolute(0.0, 0.0)
        // The field ends level with the page below it.
        .pr(theme::VIEWPORT_INSET);
    if header::lacks_toggle(state) {
        bar = header::with_toggle(bar, state, theme);
    }
    bar = bar
        .children(header::private_label(state, theme))
        .children(navigation_contents(state, cx, theme, overlays, reduced));
    #[cfg(elaris_ui = "linux")]
    {
        bar = bar.children(header::linux_window_controls(state, theme));
    }
    bar
}

pub(super) fn view(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced: bool,
) -> El {
    let motion = theme::spatial_motion(reduced, theme::TAB_REORDER_MOTION);
    #[cfg(elaris_ui = "macos")]
    let inset = cx.titlebar_inset();
    #[cfg(not(any(elaris_ui = "macos", elaris_ui = "linux")))]
    let inset = 0.0;
    #[cfg(elaris_ui = "linux")]
    let window_controls = header::linux_window_controls(state, theme);
    #[cfg(elaris_ui = "linux")]
    let inset = (theme::ICON_BUTTON + theme::NAV_GAP) * window_controls.len() as f32;
    let mut strip = titlebar_row("horizontal-tab-strip", inset, theme).on_layout_tx(
        |state: &mut AppState, rect, tx| {
            if state.sidebar.horizontal_strip_width == Some(rect[2]) {
                tx.live_only();
            } else {
                state.sidebar.horizontal_strip_width = Some(rect[2]);
            }
        },
    );

    // Compact tabs share their row with the toolbar: its start area and the address bar lead,
    // the tabs follow, and its end area trails.
    let compact = state.compact_tabs();
    if !tab_bar_visible(state) {
        let navigation_width = areas::area_width(state, ToolbarArea::Start);
        let navigation = areas::area(state, theme, ToolbarArea::Start, Bar::Horizontal, overlays);
        let address = super::omnibox::address_bar(state, cx, theme, reduced, overlays);
        // Without a tab strip, the row keeps a New Tab button unless the toolbar has one.
        let mut trailing = Vec::new();
        if !state.toolbar().contains(ToolbarItem::NewTab) {
            trailing.push(new_tab_button(theme));
        }
        let button = theme::ICON_BUTTON + theme::NAV_GAP;
        let trailing_buttons =
            trailing.len() as f32 * button + areas::area_width(state, ToolbarArea::End);
        trailing.extend(areas::area(
            state,
            theme,
            ToolbarArea::End,
            Bar::Horizontal,
            overlays,
        ));
        #[cfg(elaris_ui = "linux")]
        let trailing_buttons = trailing_buttons + window_controls.len() as f32 * button;
        #[cfg(not(elaris_ui = "linux"))]
        let leading_width = if inset > 0.0 {
            inset
        } else {
            theme::HORIZONTAL_VIEWPORT_INSET
        };
        #[cfg(elaris_ui = "linux")]
        let leading_width = theme::HORIZONTAL_VIEWPORT_INSET;
        let trailing_width = trailing_buttons + theme::HORIZONTAL_VIEWPORT_INSET;
        let window_width = cx.window_size().0;
        let minimum_left = leading_width + navigation_width + theme::NAV_GAP;
        let maximum_right = window_width - trailing_width - theme::NAV_GAP;
        let available = (maximum_right - minimum_left).max(0.0);
        // Editing spans the whole toolbar, like the suggestions that hang from it.
        let address_width =
            if state.settings.horizontal_address_bar_full_width || super::omnibox::editing(state) {
                available
            } else {
                theme::COMPACT_ADDRESS_WIDTH.min(available)
            };
        let address_left = ((window_width - address_width) / 2.0).clamp(
            minimum_left,
            (maximum_right - address_width).max(minimum_left),
        );
        let address = if state.settings.horizontal_address_bar_full_width {
            address.grow(1.0)
        } else {
            address
                .absolute(
                    address_left,
                    (theme::HORIZONTAL_STRIP_HEIGHT - theme::HORIZONTAL_FIELD_HEIGHT) / 2.0,
                )
                .w(address_width)
                .min_w(address_width)
                .grow(0.0)
        };
        let mut top_row = titlebar_row("horizontal-navigation", inset, theme);
        top_row = top_row.children(navigation);
        let full_width = state.settings.horizontal_address_bar_full_width;
        if full_width {
            top_row = top_row.child(address).children(trailing);
            #[cfg(elaris_ui = "linux")]
            {
                top_row = top_row.children(window_controls);
            }
        } else {
            top_row = top_row
                .child(
                    el().key("horizontal-empty-drag-space")
                        .grow(1.0)
                        .min_w(0.0)
                        .h_full()
                        .window_drag(),
                )
                .children(trailing);
            #[cfg(elaris_ui = "linux")]
            {
                top_row = top_row.children(window_controls);
            }
            top_row = top_row.child(address);
        }
        return col()
            .key("horizontal-chrome")
            .w_full()
            .transition(if reduced {
                Transition::none()
            } else {
                Transition::opacity()
            })
            .child(top_row);
    }

    let mut toolbar = Vec::new();
    let mut trailing = Vec::new();
    // Each button takes its width and the gap after it.
    let button = theme::ICON_BUTTON + theme::NAV_GAP;
    let (mut toolbar_buttons, mut trailing_buttons) = (0.0, 0.0);
    if compact {
        toolbar_buttons = areas::area_width(state, ToolbarArea::Start);
        toolbar.extend(areas::area(
            state,
            theme,
            ToolbarArea::Start,
            Bar::Horizontal,
            overlays,
        ));
        trailing_buttons = areas::area_width(state, ToolbarArea::End);
        trailing.extend(areas::area(
            state,
            theme,
            ToolbarArea::End,
            Bar::Horizontal,
            overlays,
        ));
    }
    let strip_width = state
        .sidebar
        .horizontal_strip_width
        .unwrap_or_else(|| cx.window_size().0);
    #[cfg(not(elaris_ui = "linux"))]
    let leading = if inset > 0.0 {
        inset + theme::NAV_GAP
    } else {
        theme::HORIZONTAL_VIEWPORT_INSET
    };
    #[cfg(elaris_ui = "linux")]
    let leading = theme::HORIZONTAL_VIEWPORT_INSET;
    let right = theme::HORIZONTAL_VIEWPORT_INSET + trailing_buttons;
    #[cfg(elaris_ui = "linux")]
    let right = right + inset;
    let mut viewport_width = strip_width
        - leading
        - right
        - toolbar_buttons
        - button
        - theme::NAV_GAP
        - theme::ROW_PADDING;
    let mut editing_address = None;
    if compact {
        let width = (viewport_width
            - button
            - theme::ROW_HEIGHT
            - theme::HORIZONTAL_TAB_MIN
            - theme::NAV_GAP)
            .clamp(theme::TOOLBAR_ADDRESS_MIN, theme::COMPACT_ADDRESS_WIDTH);
        let address = super::omnibox::address_bar(state, cx, theme, reduced, overlays);
        if super::omnibox::editing(state) {
            // The tabs keep their place while the field spans the strip above them.
            editing_address = Some(address);
            toolbar.push(el().w(width).min_w(width).grow(0.0));
        } else {
            toolbar.push(address.w(width).min_w(width).grow(0.0));
        }
        viewport_width -= width + theme::NAV_GAP;
    }

    // Pinned tabs show only once there are some; tabs join them from the context menu. Private
    // windows keep no favourites, so they show no empty spot for them either.
    let regular = state.folder_outline(TabSection::Regular);
    let pinned = state.folder_outline(TabSection::Pinned);
    let mut hidden = folders::hidden_tabs(&regular);
    hidden.extend(folders::hidden_tabs(&pinned));
    let regular = folders::strip(state, TabSection::Regular, &regular);
    let pinned = folders::strip(state, TabSection::Pinned, &pinned);
    let strip_for = |section| {
        if section == TabSection::Pinned {
            &pinned
        } else {
            &regular
        }
    };
    let sections: Vec<_> = TabSection::ORDER
        .into_iter()
        .map(|section| {
            (
                section,
                state
                    .tab_drag
                    .preview_items(state.browser.shown_tabs(), section),
            )
        })
        .filter(|(section, items)| {
            *section == TabSection::Regular
                || !items.is_empty()
                || *section == TabSection::Pinned && !pinned.lines.is_empty()
                || *section == TabSection::Favourite && !state.browser.private
        })
        .collect();
    let populated = |(section, items): &(TabSection, Vec<PreviewItem>)| {
        if *section == TabSection::Favourite {
            !items.is_empty()
        } else {
            !strip_for(*section).lines.is_empty()
        }
    };
    let dividers = sections
        .windows(2)
        .filter(|pair| populated(&pair[0]) && populated(&pair[1]))
        .count();
    let joined = joined(state);
    let edge = if state.connected_tabs() {
        theme::ICON_BUTTON_RADIUS
    } else {
        0.0
    };
    let leading_edge = if sections
        .first()
        .is_some_and(|(section, items)| *section == TabSection::Favourite && items.is_empty())
    {
        (edge - theme::HORIZONTAL_EMPTY_SECTION).max(0.0)
    } else {
        edge
    };
    let measure = |widths: &std::collections::HashMap<TabId, f32>| {
        let mut total = dividers as f32 * theme::HORIZONTAL_DIVIDER_SPACE + leading_edge + edge;
        for (section, items) in &sections {
            let width = if *section == TabSection::Favourite {
                crate::ui::split_tabs::units(state, *section, items)
                    .iter()
                    .map(|unit| unit_width(state, *section, unit, widths) + theme::TAB_GAP)
                    .sum::<f32>()
            } else {
                folders::strip_width(state, strip_for(*section), widths)
                    + if *section == TabSection::Pinned {
                        theme::TAB_GAP
                    } else {
                        0.0
                    }
            };
            total += width.max(theme::HORIZONTAL_EMPTY_SECTION);
        }
        total
    };
    let fixed = state
        .browser
        .shown_tabs()
        .iter()
        .filter_map(|tab| fixed_width(joined.get(&tab.id()), tab).map(|width| (tab.id(), width)))
        .collect();
    let minimum = measure(&fixed);
    let overflow = minimum > viewport_width + 0.5;
    let reserve = if overflow {
        theme::ICON_BUTTON + theme::NAV_GAP + theme::ROW_HEIGHT
    } else {
        0.0
    };
    let widths = regular_widths(state, &joined, &hidden, viewport_width - reserve - minimum);
    let content_width = measure(&widths);
    let mut content = row()
        .key("horizontal-tab-sections")
        .pl(leading_edge)
        .pr(edge)
        .role("tablist")
        .label("Tabs")
        .h(theme::HORIZONTAL_TAB_HEIGHT)
        .center_y();
    for (index, (section, items)) in sections.iter().enumerate() {
        if index > 0 && populated(&sections[index]) && populated(&sections[index - 1]) {
            content = content.child(divider(*section, theme));
        }
        content = content.child(section_view(
            state,
            *section,
            items,
            strip_for(*section),
            &widths,
            motion,
            theme,
        ));
    }
    let scroll = state.tab_drag.scroll_live();
    let mut new_tab = new_tab_button(theme);
    if state.connected_tabs() && !overflow {
        let inset = (theme::HORIZONTAL_STRIP_HEIGHT - theme::ICON_BUTTON) / 2.0;
        new_tab = new_tab.ml(inset - edge - theme::NAV_GAP);
    }
    strip = strip
        .children(toolbar)
        .child(
            row()
                .key(SCROLL)
                .w(content_width.min((viewport_width - reserve).max(0.0)))
                .min_w(0.0)
                .shrink()
                .h_full()
                .center_y()
                .window_drag()
                .scroll_x()
                .scroll_margin(edge)
                .on_scroll_offset(move |position| {
                    scroll.set(if overflow {
                        [position.offset[0], position.max[0]]
                    } else {
                        [0.0; 2]
                    });
                })
                .clip_soft(0.0)
                .on_layout_tx(move |state: &mut AppState, rect, tx| {
                    state.tab_drag.set_horizontal_viewport(rect);
                    if !overflow && state.sidebar.overflow_menu_open {
                        state.sidebar.overflow_menu_open = false;
                    } else {
                        tx.live_only();
                    }
                })
                .on_secondary_press(|state: &mut AppState, press, _| {
                    state.open_context_menu(None, press)
                })
                .child(content),
        )
        .child(new_tab);
    if overflow {
        strip = strip.child(overflow_menu(state, cx, theme, overlays, &hidden));
    }
    strip = strip.child(
        el().key("horizontal-window-drag")
            .grow(1.0)
            .min_w(theme::ROW_PADDING)
            .h_full()
            .window_drag()
            .on_secondary_press(|state: &mut AppState, press, _| {
                state.open_context_menu(None, press);
            }),
    );
    strip = strip.children(trailing);
    #[cfg(elaris_ui = "linux")]
    {
        strip = strip.children(window_controls);
    }

    if let Some(address) = editing_address {
        let left = leading + toolbar_buttons;
        strip = strip.child(
            address
                .absolute(
                    left,
                    (theme::HORIZONTAL_STRIP_HEIGHT - theme::HORIZONTAL_FIELD_HEIGHT) / 2.0,
                )
                .w((strip_width - right - left).max(0.0))
                .min_w(0.0)
                .grow(0.0),
        );
    }

    let chrome = col()
        .key("horizontal-chrome")
        .w_full()
        .transition(if reduced {
            Transition::none()
        } else {
            Transition::opacity()
        })
        .child(strip.arrives_whole());
    if compact {
        chrome
    } else {
        chrome.child(navigation(state, cx, theme, overlays, reduced))
    }
}
