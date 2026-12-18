// SPDX-License-Identifier: GPL-3.0-only

//! Tabs & sidebar: the browser layout, where the sidebar and the address bar sit, pinned
//! tabs and Split View. Each choice with a shape is drawn as a miniature window. The page style
//! is in Appearance.

use elaris_ui::El;
use elaris_ui_kit::SegmentedControl;

use crate::app::AppState;
use crate::ui::components::menu::Dropdown;
use crate::ui::internal::PageContext;
use crate::ui::theme;
use elaris_core::settings::{
    AddressBarPosition, CompactToolbarStyle, LAYOUT_PRESETS, NewTabPosition, PinnedClose,
    SidebarSide,
};

use super::entry::Entry;
use super::row::{preference, setting};
use super::{section, visual};

const LAYOUT: Entry = Entry::new(
    "browser-layout",
    "Browser layout",
    "Where the tabs and the address bar sit.",
)
.keywords(&["toolbar", "compact", "vertical", "preset"]);
const NEW_TAB_BUTTON: Entry = Entry::new(
    "new-tab-button",
    "New Tab button",
    "Choose where New Tab sits in the sidebar, or hide the button.",
)
.keywords(&["plus", "add tab", "top", "bottom"]);
const PINNED_CLOSE: Entry = Entry::new(
    "pinned-close",
    "When closing a pinned tab",
    "Unless set to close the tab, favourites and pinned tabs stay in the sidebar. Resetting goes back to the page you pinned, with fresh history.",
)
.keywords(&["favourite", "favorite", "hibernate", "reset"]);
const PINNED_RESTORE: Entry = Entry::new(
    "pinned-restore-home",
    "Open pinned pages on launch",
    "Restore favourites and pinned tabs on the page you pinned instead of the last one you saw.",
)
.keywords(&["favourite", "restore", "session", "startup"]);
const PINNED_NEW_TAB: Entry = Entry::new(
    "pinned-other-sites",
    "Open other sites in a new tab",
    "An address for another site, typed into a favourite or pinned tab, opens in a new tab.",
)
.keywords(&["favourite", "navigate"]);
const FOLDER_DELETE: Entry = Entry::new(
    "confirm-folder-delete",
    "Ask before deleting a folder with tabs",
    "Delete Folder asks first when the folder holds tabs. An empty folder always goes at once.",
)
.keywords(&["folder", "delete", "confirm", "close"]);
const SPACE_NAME: Entry = Entry::new(
    "show-space-name",
    "Show current space name",
    "Show the space name and its menu above the sidebar tabs.",
);
const SIDEBAR_SIDE: Entry = Entry::new(
    "sidebar-position",
    "Sidebar position",
    "Choose which side of the window the sidebar sits on.",
)
.keywords(&["left", "right", "edge"]);
const ADDRESS_BAR: Entry = Entry::new(
    "address-bar",
    "Address bar",
    "Place the address bar in the sidebar, above the page, or in a compact toolbar inside the page.",
)
.keywords(&["omnibox", "url", "compact", "toolbar", "sidebar"]);
const HIDDEN_SIDEBAR: Entry = Entry::new(
    "hidden-sidebar",
    "When the sidebar is hidden",
    "Keep a toolbar with the address bar above the page, or let the page fill the window.",
)
.keywords(&["collapse", "toolbar", "full window", "reveal"])
.when(hidden_sidebar_choice);
const COMPACT_TOOLBAR_STYLE: Entry = Entry::new(
    "compact-toolbar-style",
    "Compact toolbar",
    "Keep the toolbar in a row above the page, or float it over the page, shrinking as you scroll.",
)
.keywords(&["floating", "docked", "address bar", "scroll", "shrink"])
.when(compact_toolbar_choice);
const SPLIT_LIMIT: Entry = Entry::new(
    "split-view-limit",
    "Maximum panes",
    "Choose how many pages can appear in the split view grid. Higher limits are available in config.toml.",
)
.keywords(&["split view", "grid", "side by side"]);
const SPLIT_ALL_TITLES: Entry = Entry::new(
    "split-all-titles",
    "Pane titles",
    "Each tab in a split keeps its title until the sidebar runs out of room. Or only the focused tab keeps its title and the rest show their icons.",
)
.keywords(&["split view", "pane", "icons", "every", "focused"]);

fn hidden_sidebar_choice(state: &AppState) -> bool {
    state.settings.address_bar == AddressBarPosition::Sidebar
}

fn compact_toolbar_choice(state: &AppState) -> bool {
    state.compact_toolbar()
}

pub(super) const ENTRIES: &[&Entry] = &[
    &LAYOUT,
    &NEW_TAB_BUTTON,
    &FOLDER_DELETE,
    &PINNED_CLOSE,
    &PINNED_RESTORE,
    &PINNED_NEW_TAB,
    &SIDEBAR_SIDE,
    &SPACE_NAME,
    &ADDRESS_BAR,
    &HIDDEN_SIDEBAR,
    &COMPACT_TOOLBAR_STYLE,
    &SPLIT_LIMIT,
    &SPLIT_ALL_TITLES,
];

pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    vec![tabs(cx), pinned_tabs(cx), sidebar(cx), split_view(cx)]
}

/// The layout presets, then the new-tab button and folder choices.
fn tabs(cx: &mut PageContext) -> El {
    let state = cx.state;
    let theme = cx.theme;
    let settings = &state.settings;
    let presets = LAYOUT_PRESETS
        .iter()
        .map(|preset| {
            let sketch =
                visual::layout_sketch(theme, preset, settings.sidebar_side, settings.page_style);
            (preset.id, preset.label, sketch)
        })
        .collect();
    let current = state.layout_preset();
    // Rows below can arrange a layout no preset matches, and then none is marked.
    let custom = current
        .is_none()
        .then_some("Custom: the choices below match no preset.");
    let mut rows = vec![visual::pictures(
        cx,
        &LAYOUT,
        custom,
        current,
        presets,
        AppState::set_layout_preset,
        None,
    )];
    rows.push(visual::pictures(
        cx,
        &NEW_TAB_BUTTON,
        None,
        Some(settings.new_tab_position),
        NewTabPosition::ALL
            .map(|position| {
                let sketch = visual::new_tab_sketch(state, theme, position);
                (position, position.label(), sketch)
            })
            .into(),
        AppState::set_new_tab_position,
        Some(theme::TAB_REORDER_MOTION),
    ));
    rows.push(preference(
        cx,
        &FOLDER_DELETE,
        |s| s.settings.confirm_folder_delete,
        AppState::set_confirm_folder_delete,
    ));
    section("Tabs", theme, rows)
}

/// What favourites and pinned tabs do on close, on launch, and when the address bar leaves their site.
fn pinned_tabs(cx: &mut PageContext) -> El {
    let supports_sleep = cx.state.browser.supports_sleep();
    let close = Dropdown::new("settings-pinned-close", "When closing a pinned tab")
        .options(
            PinnedClose::ALL
                .into_iter()
                .filter(|option| supports_sleep || !option.sleeps())
                .map(|option| (option, option.label())),
        )
        .current(cx.state.pinned_close())
        .on_choose(AppState::set_pinned_close)
        .build(cx.state, cx.theme, cx.overlays);
    section(
        "Pinned tabs",
        cx.theme,
        [
            setting(cx, &PINNED_CLOSE, close),
            preference(
                cx,
                &PINNED_RESTORE,
                |s| s.settings.pinned_restore_home,
                AppState::set_pinned_restore_home,
            ),
            preference(
                cx,
                &PINNED_NEW_TAB,
                |s| s.settings.pinned_other_sites_in_new_tab,
                AppState::set_pinned_other_sites_in_new_tab,
            ),
        ],
    )
}

/// The sidebar's side, where the address bar lives and what a hidden sidebar leaves.
fn sidebar(cx: &mut PageContext) -> El {
    let state = cx.state;
    let theme = cx.theme;
    let settings = &state.settings;
    let mut rows = vec![visual::pictures(
        cx,
        &SIDEBAR_SIDE,
        None,
        Some(settings.sidebar_side),
        SidebarSide::ALL
            .map(|side| {
                let sketch = visual::sidebar_sketch(state, theme, side, settings.address_bar);
                (side, side.label(), sketch)
            })
            .into(),
        AppState::set_sidebar_side,
        Some(theme::SIDEBAR_TOGGLE),
    )];
    rows.push(preference(
        cx,
        &SPACE_NAME,
        |s| s.settings.show_space_name,
        AppState::set_show_space_name,
    ));
    rows.push(visual::pictures(
        cx,
        &ADDRESS_BAR,
        None,
        Some(settings.address_bar),
        AddressBarPosition::ALL
            .map(|address| {
                let sketch = visual::sidebar_sketch(state, theme, settings.sidebar_side, address);
                (address, address.label(), sketch)
            })
            .into(),
        AppState::set_address_bar,
        None,
    ));
    if hidden_sidebar_choice(state) {
        rows.push(visual::pictures(
            cx,
            &HIDDEN_SIDEBAR,
            None,
            Some(settings.collapsed_toolbar),
            [(true, "Keep toolbar"), (false, "Fill window")]
                .map(|(kept, label)| {
                    (
                        kept,
                        label,
                        visual::hidden_sidebar_sketch(state, theme, kept),
                    )
                })
                .into(),
            AppState::set_collapsed_toolbar,
            Some(theme::SIDEBAR_TOGGLE),
        ));
    }
    if compact_toolbar_choice(state) {
        let style = SegmentedControl::new(
            &CompactToolbarStyle::ALL.map(CompactToolbarStyle::label),
            CompactToolbarStyle::ALL
                .iter()
                .position(|style| *style == settings.compact_toolbar_style),
        )
        .width(Some(theme::PAGE_CONTROL_WIDTH))
        .label("Compact toolbar")
        .on_pick(|state: &mut AppState, index, tx| {
            state.set_compact_toolbar_style(CompactToolbarStyle::ALL[index]);
            tx.instant();
        })
        .build(&cx.kit);
        rows.push(setting(cx, &COMPACT_TOOLBAR_STYLE, style));
    }
    section("Sidebar", theme, rows)
}

fn split_view(cx: &mut PageContext) -> El {
    const OPTIONS: [usize; 3] = [2, 3, 4];
    let selected = OPTIONS
        .iter()
        .position(|limit| *limit == cx.state.settings.split_view_limit);
    let limit = SegmentedControl::new(&["2", "3", "4"], selected)
        .width(Some(theme::PAGE_CONTROL_WIDTH))
        .label("Maximum split panes")
        .on_pick(|state: &mut AppState, index, _| state.set_split_view_limit(OPTIONS[index]))
        .build(&cx.kit);
    let state = cx.state;
    let theme = cx.theme;
    section(
        "Split view",
        theme,
        [
            setting(cx, &SPLIT_LIMIT, limit),
            visual::pictures(
                cx,
                &SPLIT_ALL_TITLES,
                None,
                Some(state.settings.split_all_titles),
                [(true, "All titles"), (false, "Focused title only")]
                    .map(|(all, label)| {
                        (all, label, visual::split_titles_sketch(state, theme, all))
                    })
                    .into(),
                AppState::set_split_all_titles,
                None,
            ),
        ],
    )
}
