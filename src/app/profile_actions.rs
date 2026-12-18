// SPDX-License-Identifier: GPL-3.0-only

//! Creating, renaming, deleting and opening windows of profiles, from Settings.
//!
//! Every operation goes through the process's profiles.

use elaris_core::context::ProfileId;
use elaris_core::profiles::ProfileInfo;

use super::AppState;
use crate::profiles;

impl AppState {
    /// Every profile, the default first, as last read. Empty when profiles are not open.
    pub(crate) fn profile_list(&self) -> &[ProfileInfo] {
        &self.profile_directory
    }

    /// Reads the profiles again when any window changed them. Cheap when nothing did.
    pub(crate) fn sync_profile_directory(&mut self) -> bool {
        let revision = profiles::directory_revision();
        if revision == self.profile_directory_revision && !self.profile_directory.is_empty() {
            return false;
        }
        self.profile_directory_revision = revision;
        let Some(listed) = profiles::opened().and_then(|host| host.list().ok()) else {
            return false;
        };
        let changed = listed != self.profile_directory;
        if changed {
            let present = |id| listed.iter().any(|profile| profile.id == id);
            self.profile_actions_menu = self.profile_actions_menu.filter(|id| present(*id));
            self.profile_delete_confirm = self.profile_delete_confirm.filter(|id| present(*id));
            if self.profile_editor && self.profile_target.is_some_and(|id| !present(id)) {
                self.close_profile_editor();
                self.profile_error = Some("This profile was removed in another window.".into());
            }
        }
        self.profile_directory = listed;
        changed
    }

    /// The registry's record of this window's own profile.
    pub(crate) fn window_profile_info(&self) -> Option<&ProfileInfo> {
        let own = self.window_profile();
        self.profile_directory
            .iter()
            .find(|profile| profile.id == own)
    }

    /// Whether `id` has an ordinary window open now.
    pub(crate) fn profile_has_windows(&self, id: ProfileId) -> bool {
        super::open_windows_of(id) > 0
    }

    /// Brings a window of `id` forward, or opens one when it has none. No window changes
    /// profile: a window keeps the identity it was made with.
    pub(crate) fn switch_to_profile(&mut self, id: ProfileId) {
        if super::focus_window_of(id) {
            self.profile_error = None;
        } else {
            self.open_profile_window(id);
        }
    }

    /// The profile this window belongs to for life.
    pub(crate) fn window_profile(&self) -> ProfileId {
        self.engine_owner().profile
    }

    pub(crate) fn edit_profile(&mut self, profile: Option<ProfileInfo>) {
        self.profile_picker_open = profile.is_some();
        self.profile_actions_menu = None;
        self.profile_delete_confirm = None;
        self.profile_error = None;
        self.profile_target = profile.as_ref().map(|p| p.id);
        self.profile_name = elaris_ui::TextEdit::new(profile.as_ref().map_or("", |p| &p.name));
        self.profile_color = profile.as_ref().and_then(|p| p.color.clone());
        self.profile_icon = profile.and_then(|p| p.icon);
        if self.profile_target.is_none() {
            let palette = elaris_core::appearance::AccentColor::ALL;
            self.profile_color = Some(
                palette[self.profile_directory.len() % palette.len()]
                    .config_key()
                    .into(),
            );
        }
        self.profile_editor = true;
    }

    pub(crate) fn close_profile_editor(&mut self) {
        self.profile_editor = false;
        self.profile_error = None;
        self.profile_name.clear();
    }

    pub(crate) fn save_profile(&mut self) {
        let name = self.profile_name.text.trim();
        if name.is_empty() {
            self.profile_error = Some("Enter a profile name.".into());
            return;
        }
        let result = profiles::opened()
            .ok_or_else(|| "Profiles are unavailable.".to_owned())
            .and_then(|host| {
                host.save_details(
                    self.profile_target,
                    name,
                    self.profile_color.as_deref(),
                    self.profile_icon.as_deref(),
                )
                .map_err(|error| error.to_string())
            });
        if result.is_ok() {
            self.close_profile_editor();
        }
        self.profile_error = result.err();
        self.sync_profile_directory();
    }

    /// Asks to delete `id`: the settings page then says what goes and waits for confirmation.
    pub(crate) fn ask_delete_profile(&mut self, id: ProfileId) {
        self.profile_error = None;
        self.profile_actions_menu = None;
        self.profile_delete_confirm = Some(id);
    }

    pub(crate) fn cancel_delete_profile(&mut self) {
        self.profile_delete_confirm = None;
    }

    /// Deletes `id` once nothing holds it. A profile with an open window says so and stays.
    pub(crate) fn delete_profile(&mut self, id: ProfileId) {
        self.profile_delete_confirm = None;
        let result = profiles::opened()
            .ok_or_else(|| "profiles are not open".to_owned())
            .and_then(|host| host.delete(id).map_err(|error| error.to_string()));
        self.profile_error = result.err();
        self.sync_profile_directory();
    }

    /// Opens a window of `id`, whose settings, history and website data are its own.
    pub(crate) fn open_profile_window(&mut self, id: ProfileId) {
        let result = crate::open_browser_window_for_profile(id);
        self.profile_error = result.err();
    }
}
