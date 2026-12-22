// SPDX-License-Identifier: GPL-3.0-only

//! Application state and the hooks Rune calls: starting the engine, each frame's poll, window
//! focus and shutdown. What the interface does with tabs goes through the [`crate::browser::Browser`].

#[cfg(all(target_os = "linux", feature = "linux-updates"))]
pub(crate) mod linux_updates;

mod construction;
pub(crate) mod downloads_page;
mod history;
mod idle;
mod linux_frame;
mod registry;
mod shared;
mod state;
mod window_sessions;

// The test modules glob-import this module, so these names stay in scope for them.
#[cfg(test)]
use crate::storage::{self, Storage};
#[cfg(test)]
use crate::tab::{Tab, TabId, TabSection};
#[cfg(test)]
use crate::ui::VIEWPORT;
#[cfg(test)]
use elaris_core::settings::StartupMode;
#[cfg(test)]
use elaris_session::Session;
#[cfg(test)]
use elaris_ui::{Key, KeyEvent, Tx};
pub(crate) use history::HistoryConfirm;
#[cfg(elaris_ui = "linux")]
pub(crate) use linux_frame::{LinuxDecorations, LinuxTitlebar};
pub(crate) use mini::{MiniStart, is_mini_window, open_external_url, open_in_browser};
use registry::WINDOW_REGISTRY;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) use registry::native_window;
#[cfg(target_os = "linux")]
pub(crate) use registry::open_window_count;
pub(crate) use registry::{
    PerformanceSource, performance_sources, register_performance_handle, with_performance_recorder,
};
pub(crate) use registry::{
    activate_window, focus_window_of, is_private_window, open_windows_of, private_window_count,
    register_window, reopen_or_create_window, unregister_window,
};

#[cfg(target_os = "macos")]
pub(crate) fn quit_confirmation_enabled() -> bool {
    crate::profiles::quit_confirmation_enabled()
}
pub(crate) use state::{APP_NAME, AppState, PressRipple};
use state::{RECENTLY_CLOSED_LIMIT, RecentlyClosedTab};
#[cfg(test)]
use std::path::PathBuf;
use window_sessions::{remove_window_session, save_closed_final_session, store_window_session};

mod clear_data;
pub(crate) use clear_data::{ClearDataDialog, ClearRange};
mod content_blocking;
pub(crate) use content_blocking::Dialog as ContentBlockingDialog;
mod bookmark_import;
pub(crate) mod bookmarks;
pub(crate) mod cross_window_drag;
pub(crate) mod detach;
mod extensions;
pub(crate) mod feedback;
mod find;
mod folder_close;
pub(crate) mod folders;
mod keyboard;
mod lifecycle;
mod memory_saver;
pub(crate) use memory_saver::freed as memory_saver_freed;
mod fonts;
mod fullscreen;
mod mini;
mod omnibox_actions;
pub(crate) mod passport;
mod performance_inspector;
mod profile_actions;
mod search_engines;
mod session;
mod settings_actions;
mod settings_search;
mod site_exceptions;
pub(crate) mod space_actions;
pub(crate) mod space_swipe;
mod startup;
pub(crate) mod tab_rename;
mod tab_rescue;
mod tabs;
mod task_manager;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod termination;
#[cfg(windows)]
pub(crate) use crate::platform::windows::termination;
mod transfer;

#[cfg(all(test, elaris_session_probes))]
mod profile_harness;
#[cfg(test)]
mod tests;

pub(crate) use bookmarks::{BookmarkEditorOrigin, open_bookmarks};
pub(crate) use extensions::open_extensions;
pub(crate) use lifecycle::{
    new_tab, omnibox_input_change, omnibox_input_key, on_reopen, on_window_focus,
    open_from_launcher, open_history, open_new_tab_omnibox, open_privacy_notice, open_settings,
    poll, search_bookmarks, setup_headless, shut_down, start_workers, submit_omnibox,
    window_closed,
};
pub(crate) use performance_inspector::open as open_performance_inspector;
pub(crate) use task_manager::open_task_manager;
