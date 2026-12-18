// SPDX-License-Identifier: GPL-3.0-only

use super::*;

pub(super) fn active_url(state: &AppState) -> &str {
    &state.browser.active_tab().unwrap().url
}

/// Serializes tests that read or write the process-wide session registry. Hold the guard for the
/// whole test: it resets the registry on entry and again on drop, even after a panic.
pub(crate) fn session_registry_guard() -> SessionRegistryGuard {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let lock = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::profiles::ProfileShared::reset_test_windows();
    SessionRegistryGuard { _lock: lock }
}

pub(crate) struct SessionRegistryGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for SessionRegistryGuard {
    fn drop(&mut self) {
        crate::profiles::ProfileShared::reset_test_windows();
    }
}

mod accessibility;
mod bookmarks;
mod chrome;
mod customize;
mod extensions;
mod file_drop;
mod find;
mod folder_close;
mod folder_motion;
mod folder_states;
mod folders;
mod history;
mod memory_saver;
mod omnibox;
mod omnibox_cache;
mod omnibox_keywords;
mod page_menu;
mod page_paste;
mod page_undo;
mod pages;
mod passkey_sheet;
mod passkey_shots;
mod passport;
mod pinned_tabs;
mod pointer_lock;
mod profiles;
mod session;
mod settings;
mod settings_shots;
mod shot_diff;
mod sidebar;
mod site_controls;
mod space_swipe;
mod split_drag_card;
mod split_marker;
mod split_view;
mod startup;
mod tab_rename;
mod tab_rescue;
mod tabs;
mod task_manager;
mod themes;
mod toolbar;
