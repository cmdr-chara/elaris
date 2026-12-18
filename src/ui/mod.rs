// SPDX-License-Identifier: GPL-3.0-only

//! The window's interface: a sidebar beside the active tab's page. Each part is its own module;
//! colours and measurements live in `theme`.

mod bookmarks;
pub(crate) mod components;
pub(crate) mod customize;
mod downloads;
pub(crate) mod extensions;
mod feedback;
mod find;
pub(crate) mod focus_regions;
mod folder_close;
pub(crate) mod folder_style;
pub(crate) mod form_picker;
#[cfg(any(test, debug_assertions))]
pub(crate) mod gallery;
pub(crate) mod icons;
pub(crate) mod internal;
mod loading_bar;
mod mini;
mod omnibox;
mod page_dialog;
mod passkey_prompt;
pub(crate) mod passport;
pub(crate) mod peek;
pub(crate) mod performance_inspector;
pub(crate) mod permission_prompt;
pub(crate) mod press_ripple;
mod profiles;
mod prompt_card;
mod quit_dialog;
mod shortcuts_panel;
mod sidebar;
#[cfg(test)]
pub(crate) use sidebar::spaces::backdrop as space_backdrop;
mod spaces;
mod tab_name;
mod tab_preview;
mod toast;
pub(crate) mod toolbar;
mod translate;
pub(crate) mod updates;
pub(crate) use sidebar::folder_panel::poll as poll_folder_panel;
pub(crate) use sidebar::hover::{
    dismiss as dismiss_tab_preview, displayed as displayed_tab_preview, poll as poll_tab_preview,
};
pub(crate) mod site_control_style;
pub(crate) mod site_permissions;
pub(crate) mod split_tabs;
pub(crate) mod tab_switcher;
pub(crate) mod theme;
pub(crate) mod viewport;
pub(crate) use viewport::menu::PageMenuState;

pub(crate) use downloads::{
    Shelf as DownloadsShelf, settle_shelf as settle_downloads_shelf, toggle as toggle_downloads,
};
pub(crate) use shortcuts_panel::toggle as toggle_shortcut_cheatsheet;
pub(crate) use sidebar::drag::{
    DragVisual, MoveResult as TabDragMoveResult, TabDragState, TabDropTarget,
};
pub(crate) use sidebar::header::settle_zoom_chip;
pub(crate) use sidebar::resize::{settle as settle_sidebar, widen as widen_sidebar};
pub(crate) use sidebar::{SidebarState, flip as flip_sidebar, toggle as toggle_sidebar};
pub(crate) use sidebar::{settle_copy_link, settle_peek as settle_sidebar_peek};
pub(crate) use site_permissions::settle_site_action;
pub(crate) use theme::{TAB_REORDER_MOTION, WINDOW_MIN_SIZE, traffic_lights_origin};

mod window;
pub(crate) use window::view;

/// The focus key of the page viewport.
pub(crate) const VIEWPORT: &str = "viewport";
pub(crate) const HISTORY_SEARCH: &str = "history-search";
pub(crate) const HISTORY_SCROLL: &str = "history-scroll";
pub(crate) const TASK_MANAGER_SEARCH: &str = "task-manager-search";
pub(crate) const DOWNLOADS_SCROLL: &str = "downloads-scroll";
pub(crate) const DOWNLOADS_SEARCH: &str = "downloads-search";
pub(crate) const BOOKMARKS_SEARCH: &str = "bookmarks-search";
pub(crate) const BOOKMARKS_SCROLL: &str = "bookmarks-scroll";
pub(crate) const TASK_MANAGER_SCROLL: &str = "task-manager-scroll";
pub(crate) const FIND_INPUT: &str = "find-input";
#[cfg(target_os = "macos")]
pub(crate) use sidebar::tabs::floating_drag_preview;
#[cfg(test)]
pub(crate) use sidebar::tabs::folder_icon_open;
pub(crate) use theme::FIND_MOTION;
