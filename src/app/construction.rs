// SPDX-License-Identifier: GPL-3.0-only

//! Building an `AppState`: where storage, config and saved sessions come from, and which pages open
//! first.

use super::AppState;
#[cfg(elaris_ui = "linux")]
use super::LinuxTitlebar;
use super::history::HistoryPage;
use super::registry::mark_private_window;
use super::window_sessions::seed_window_session;
use crate::browser::Browser;
use crate::omnibox;
use crate::storage;
use crate::ui::SidebarState;
#[cfg(test)]
use elaris_core::config::ConfigLoad;
use elaris_core::context::ProfileId;
use elaris_core::permissions::PermissionStore;
use elaris_core::settings::{Settings, StartupMode};
use elaris_session::Session;
use elaris_session::internal::InternalPage;
use elaris_ui::TextEdit;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_WINDOW_ID: AtomicU64 = AtomicU64::new(1);

impl AppState {
    /// Opens the supplied page, or shows the omnibox in an empty window.
    pub(crate) fn new(start: Option<&str>) -> Self {
        Self::build(start, true)
    }

    /// A window of the profile that owns `shared`, as production builds one.
    #[cfg(test)]
    pub(crate) fn new_in(
        shared: &Arc<crate::profiles::ProfileShared>,
        start: Option<&str>,
    ) -> Self {
        Self::build_inner(start, true, ProfileId::DEFAULT, Some(Arc::clone(shared)))
    }

    pub(super) fn build(start: Option<&str>, restore: bool) -> Self {
        crate::startup_perf::measure_once("application_state_construction", || {
            Self::build_inner(start, restore, ProfileId::DEFAULT, None)
        })
    }

    fn build_inner(
        start: Option<&str>,
        restore: bool,
        #[cfg_attr(test, allow(unused_variables))] profile_id: ProfileId,
        #[cfg_attr(not(test), allow(unused_variables))] provided: Option<
            Arc<crate::profiles::ProfileShared>,
        >,
    ) -> Self {
        #[cfg(test)]
        let (storage, _profile_dir, config_file, config_load, sessions, _storage_error, profile) = (
            None,
            None::<PathBuf>,
            None,
            None::<Result<ConfigLoad, String>>,
            Vec::new(),
            None::<String>,
            None::<Arc<crate::profiles::ProfileServices>>,
        );
        #[cfg(not(test))]
        let (storage, _profile_dir, config_file, config_load, sessions, _storage_error, profile) =
            match crate::startup_perf::measure_once("profile_path_resolution", resolve_paths) {
                Ok(paths) => {
                    // The engine is one per process and starts in the default profile's directory,
                    // whichever profile this window belongs to.
                    let profile_dir = Some(paths.profile_dir.clone());
                    match crate::startup_perf::measure_once("storage_initialization", || {
                        crate::profiles::host(paths)
                            .and_then(|profiles| profiles.services(profile_id))
                    }) {
                        Ok(services) => {
                            let storage = Arc::clone(services.storage());
                            let sessions = if restore {
                                storage.take_sessions().unwrap_or_default()
                            } else {
                                Vec::new()
                            };
                            let config_load = storage.take_config_load();
                            let config_file = Some(services.paths().config_file.clone());
                            (
                                Some(storage),
                                profile_dir,
                                config_file,
                                config_load,
                                sessions,
                                None,
                                Some(services),
                            )
                        }
                        Err(error) => {
                            let message = format!("Cannot open browser storage: {error}");
                            elaris_core::log::error!("storage", "{message}");
                            (None, None, None, None, Vec::new(), Some(message), None)
                        }
                    }
                }
                Err(error) => {
                    let message = format!("Cannot locate browser storage: {error}");
                    elaris_core::log::error!("storage", "{message}");
                    (None, None, None, None, Vec::new(), Some(message), None)
                }
            };
        let permission_store = config_load
            .as_ref()
            .and_then(|load| load.as_ref().ok())
            .map_or_else(PermissionStore::default, |load| load.permissions.clone());
        let shared = profile.as_ref().map_or_else(
            || {
                #[cfg(test)]
                {
                    provided.unwrap_or_else(crate::profiles::ProfileShared::for_test_window)
                }
                #[cfg(not(test))]
                Arc::default()
            },
            |profile| Arc::clone(profile.shared()),
        );
        let (permission_store, shared_permissions_revision) = shared.permissions(permission_store);
        let (settings, mut configuration_issue) = match config_load.as_ref() {
            Some(Ok(load)) => (
                load.settings.clone(),
                (!load.issues.is_empty()).then(|| load.issues.join("\n")),
            ),
            Some(Err(error)) => (Settings::default(), Some(error.clone())),
            None => (Settings::default(), None),
        };
        let (settings, shared_settings_revision) = shared.settings(settings);
        let sidebar = SidebarState::remembered(&settings);
        let keybinding_issues = crate::shortcuts::apply_keybindings(&settings.keybindings);
        if !keybinding_issues.is_empty() {
            configuration_issue = Some(
                configuration_issue
                    .into_iter()
                    .chain(keybinding_issues)
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        let initial_session = sessions.first().cloned();
        let restored_windows =
            if restore && start.is_none() && settings.startup != StartupMode::BlankWindow {
                sessions.into_iter().skip(1).collect()
            } else {
                Vec::new()
            };
        let default_download_directory = storage::default_download_directory();
        #[cfg_attr(test, allow(unused_mut))]
        let mut download_directory_override = None;
        #[cfg(not(test))]
        if let Some(path) = std::env::var_os("ELARIS_DOWNLOAD_DIR").map(PathBuf::from) {
            if path.is_absolute() {
                download_directory_override = Some(path);
            } else {
                configuration_issue = Some("ELARIS_DOWNLOAD_DIR must be an absolute path".into());
            }
        }
        let mut state = Self {
            window_id: NEXT_WINDOW_ID.fetch_add(1, Ordering::Relaxed),
            load_progress_before: Vec::new(),
            omnibox: omnibox::State::default(),
            bookmark_hint_cache: std::cell::RefCell::new(None),
            suggestion_cache: std::cell::RefCell::new(None),
            page_guards: Default::default(),
            fullscreen: Default::default(),
            clear_data: None,
            clear_data_status: None,
            clear_data_pending: false,
            content_blocking_dialog: None,
            content_blocking_error: None,
            filter_file_import: elaris_ui::Latest::default(),
            content_blocking_url: TextEdit::default(),
            custom_content_blocker_filters: TextEdit::default(),
            custom_content_blocker_lists: Vec::new(),
            custom_filter_validation: elaris_ui::Latest::default(),
            find_open: false,
            tab_switcher: None,
            find_input: TextEdit::default(),
            applied_font: None,
            font_search: TextEdit::default(),
            installed_fonts: Vec::new(),
            folder_move_search: TextEdit::default(),
            find_tab: None,
            omnibox_tab: None,
            find_selection_request: 0,
            settings,
            shared,
            _profile: profile,
            shared_settings_revision,
            shared_permissions_revision,
            browsing_data_size_bytes: None,
            browsing_data_refresh_at: 0.0,
            address_error: None,
            browser: Browser::default(),
            downloads_open: false,
            feedback: Default::default(),
            shortcut_cheatsheet_open: false,
            shortcut_cheatsheet_selected: 0,
            downloads_shelf: Default::default(),
            site_permissions_open: false,
            #[cfg(elaris_ui = "macos")]
            site_controls_anchor: None,
            customize: None,
            customize_color_input: TextEdit::default(),
            site_controls_page: crate::site_controls::SiteControlsPage::Main,
            site_action_done: None,
            permission_store,
            page_menu: Default::default(),
            // `start_workers` gives it the window's waker.
            images: elaris_ui::ImageCache::new(std::sync::Arc::new(|| {})),
            copying_image: None,
            form_picker: None,
            system_reduced_motion: Default::default(),
            sidebar,
            hover_highlight: None,
            animated_icon_hover: None,
            animated_icon_pressed: None,
            animated_icon_runs: Default::default(),
            animated_icon_sequence: 0,
            context_menu_hover: None,
            context_menu_highlight: None,
            open_menu_submenu: None,
            context_menu_focus: None,
            split_rect: [0.0; 4],
            peek_presentation: Default::default(),
            split_preview: None,
            pane_grip: None,
            pane_handle: Default::default(),
            pane_menu: None,
            pane_drag: None,
            pane_drag_card: elaris_ui::Live::new([0.0, 0.0]),
            split_selection: 0,
            tab_selection: Vec::new(),
            tab_drag: crate::ui::TabDragState::default(),
            settings_search: TextEdit::default(),
            site_filter: TextEdit::default(),
            spaces_ui: Default::default(),
            profile_editor: false,
            profile_picker_open: false,
            profile_target: None,
            profile_color: None,
            profile_icon: None,
            profile_actions_menu: None,
            profile_name: TextEdit::default(),
            profile_delete_confirm: None,
            profile_directory: Vec::new(),
            profile_directory_revision: 0,
            profile_error: None,
            shortcut_filter: TextEdit::default(),
            settings_reset_confirm: false,
            settings_highlight: None,
            press_ripples: Vec::new(),
            press_ripple_id: 0,
            open_dropdown: None,
            dropdown_generation: 0,
            #[cfg(elaris_ui = "linux")]
            restart_notice: false,
            quit_confirmation: false,
            #[cfg(elaris_ui = "linux")]
            titlebar: LinuxTitlebar::default(),
            storage,
            workers_started: false,
            #[cfg(any(
                all(feature = "update-preview", debug_assertions),
                all(target_os = "linux", feature = "linux-updates"),
                all(target_os = "macos", feature = "sparkle")
            ))]
            update_revision: 0,
            update_outline_trim: elaris_ui::Live::new([0.0, 0.0]),
            window_was_closed: false,
            pending_detach: false,
            merged_away: false,
            saved_session_revision: 0,
            mini: false,
            mini_start: None,
            #[cfg(feature = "ladybird-bridge")]
            profile_dir: _profile_dir,
            config_file,
            default_download_directory,
            download_directory_override,
            configuration_issue,
            default_browser: None,
            default_browser_error: None,
            #[cfg(feature = "ladybird-bridge")]
            storage_error: _storage_error,
            last_saved_session: initial_session.clone(),
            restored_windows,
            history_revision: 0,
            history_page: HistoryPage::default(),
            downloads_page: Default::default(),
            task_manager: Default::default(),
            extensions_page: Default::default(),
            memory_saver: Default::default(),
            window_active: None,
            search_engine_form: Default::default(),
            keyword_form: Default::default(),
            shortcut_recorder: Default::default(),
            window_title: None,
            zoom_menu: None,
            translate_menu: None,
            bookmarks: Default::default(),
            bookmark_import: Default::default(),
            passport: Default::default(),
            zoom_chip: None,
            toasts: Default::default(),
            close_prompt: None,
            cpu_notice_shown: false,
            navigation_menu: None,
            reload_menu: None,
            context_menu: None,
            context_folder: None,
            folder_style_picker: None,
            folder_close_prompt: None,
            folder_close_dont_ask: false,
            folder_closed_toasts: Vec::new(),
            renaming_folder: None,
            folder_name_input: TextEdit::default(),
            renaming_tab: None,
            tab_name_input: TextEdit::default(),
            tab_name_start: String::new(),
            closed_layouts: Vec::new(),
            recently_closed: Vec::new(),
            closed_overflow: std::rc::Weak::new(),
            next_closed_order: 0,
            closing_tabs: Vec::new(),
            toolbar_customize: None,
        };
        state.browser.split_view_limit = state.settings.split_view_limit;
        state
            .browser
            .set_zoom_preferences(state.settings.page_zoom, &state.settings.site_zoom);
        #[cfg(not(test))]
        state.browser.share_downloads(state.shared.downloads());
        {
            let has_storage = state.storage.is_some();
            state.bookmarks =
                super::bookmarks::BookmarksState::with_list(state.shared.bookmarks(has_storage));
            state.passport =
                super::passport::PassportState::with_shared(state.shared.passport(has_storage));
        }
        state.open_start_page(start, initial_session.as_ref());
        if start.is_none()
            && let Some(session) = initial_session
        {
            seed_window_session(&state.shared, state.window_id, session);
        }
        super::registry::note_window_profile(state.window_id, state.engine_owner().profile);
        state
    }

    /// Restore the profile on first use. A missing, deleted or fenced profile never falls
    /// back to another profile's storage.
    pub(crate) fn new_window_for_profile(profile: ProfileId) -> Result<Self, String> {
        let mut state = crate::startup_perf::measure_once("application_state_construction", || {
            Self::build_inner(None, super::open_windows_of(profile) == 0, profile, None)
        });
        if state._profile.as_ref().map(|services| services.id()) != Some(profile) {
            #[cfg(feature = "ladybird-bridge")]
            if let Some(error) = state.storage_error.take() {
                return Err(error);
            }
            return Err("the profile could not be opened".into());
        }
        if state.browser.active_tab().is_none() {
            state
                .open_tab_in_front(InternalPage::NewTab.address())
                .map_err(|error| error.to_string())?;
            state.open_omnibox(omnibox::Mode::New);
        }
        Ok(state)
    }

    pub(crate) fn new_window() -> Self {
        let mut state = Self::build(None, false);
        if !state
            .browser
            .active_tab()
            .is_some_and(|tab| tab.url == InternalPage::NewTab.address())
        {
            state
                .open_tab_in_front(InternalPage::NewTab.address())
                .expect("valid built-in New Tab route");
        }
        state.open_omnibox(omnibox::Mode::New);
        state
    }

    /// A full browser window that opens `url` in its first tab.
    pub(crate) fn new_window_with_url(url: &str) -> Self {
        let mut state = Self::build(None, false);
        state.omnibox.close();
        state.discard_startup_tab();
        if let Err(error) = state.browser.open_tab(url) {
            state.open_omnibox(omnibox::Mode::New);
            state.address_error = Some(error.to_string());
        }
        state
    }

    /// A window whose pages share the private session and leave no history or saved session.
    pub(crate) fn new_private_window() -> Self {
        let mut state = Self::build(None, false);
        state.discard_startup_tab();
        state.make_private();
        state
            .open_tab_in_front(InternalPage::NewTab.address())
            .expect("valid built-in New Tab route");
        state.open_omnibox(omnibox::Mode::New);
        state
    }

    /// A private window that opens `url` in its first tab.
    pub(crate) fn new_private_window_with_url(url: &str) -> Self {
        let mut state = Self::build(None, false);
        state.omnibox.close();
        state.discard_startup_tab();
        state.make_private();
        if let Err(error) = state.browser.open_tab(url) {
            state.open_omnibox(omnibox::Mode::New);
            state.address_error = Some(error.to_string());
        }
        state
    }

    /// Drops the startup new tab `build` may have opened, so a window that
    /// opens its own URL starts empty.
    pub(super) fn discard_startup_tab(&mut self) {
        let startup: Vec<_> = self
            .browser
            .tabs()
            .iter()
            .map(crate::tab::Tab::id)
            .collect();
        for tab in startup {
            self.browser.close_tab(tab);
        }
    }

    /// Marks an empty window as private before any page opens in it.
    pub(crate) fn make_private(&mut self) {
        debug_assert!(self.browser.tabs().is_empty());
        self.browser.enter_private_mode();
        mark_private_window(self.window_id);
    }

    /// A detached tab must land in an empty window of its own profile and privacy mode.
    pub(super) fn new_window_for_detach(&self) -> Option<Self> {
        let mut state = Self::build_inner(
            None,
            false,
            self.window_profile(),
            Some(Arc::clone(&self.shared)),
        );
        if !Arc::ptr_eq(&self.shared, &state.shared) {
            super::unregister_window(state.window_id);
            return None;
        }
        state.discard_startup_tab();
        state.omnibox.close();
        if self.browser.private {
            state.make_private();
        }
        Some(state)
    }

    /// An additional restored window inherits its owner from the window that read the
    /// session file. Never use a saved identity to choose storage.
    pub(crate) fn new_window_from_session(&self, session: Session) -> Option<Self> {
        if !self.owns_session(&session) {
            return None;
        }
        let mut state = Self::build_inner(None, false, self.window_profile(), None);
        if state.window_profile() != self.window_profile() || !state.owns_session(&session) {
            return None;
        }
        state.omnibox.close();
        state.restore_session(&session);
        state.last_saved_session = Some(session.clone());
        seed_window_session(&state.shared, state.window_id, session);
        Some(state)
    }

    pub(crate) fn take_restored_windows(&mut self) -> Vec<Session> {
        std::mem::take(&mut self.restored_windows)
    }

    pub(super) fn open_start_page(&mut self, start: Option<&str>, session: Option<&Session>) {
        if let Some(start) = start {
            match self.browser.open_tab(start) {
                Ok(_) => {}
                Err(error) => {
                    if let Some(session) = session {
                        self.restore_session(session);
                    }
                    self.open_omnibox(omnibox::Mode::New);
                    self.address_error = Some(error.to_string());
                }
            }
        } else if self.settings.startup == StartupMode::BlankWindow {
            // Keep the viewport blank while restoring live persistent tabs in the sidebar.
            if let Some(session) = session {
                self.restore_persistent_tabs(session);
            }
        } else if let Some(session) = session {
            self.restore_session(session);
        }
    }
}

#[cfg(not(test))]
fn resolve_paths() -> std::io::Result<storage::Paths> {
    #[cfg(all(target_os = "macos", feature = "sparkle-test-feed"))]
    {
        let executable = std::env::current_exe()?;
        let install_dir = executable.ancestors().nth(4).ok_or_else(|| {
            std::io::Error::other("Sparkle fixture requires an application bundle")
        })?;
        if executable
            .ancestors()
            .nth(3)
            .and_then(std::path::Path::file_name)
            != Some(std::ffi::OsStr::new("Elaris Sparkle Fixture.app"))
        {
            return Err(std::io::Error::other(
                "Sparkle fixture requires an isolated application bundle",
            ));
        }
        storage::Paths::resolve_with(
            elaris_core::paths::Platform::MacOs,
            Some(&install_dir.join("profile")),
            None,
            None,
            None,
            None,
            true,
        )
    }
    #[cfg(not(all(target_os = "macos", feature = "sparkle-test-feed")))]
    storage::Paths::resolve()
}
