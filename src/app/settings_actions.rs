// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use crate::engine::{
    Command, PRIVATE_PERMISSION_KINDS, PrivateForceDarkChange, PrivatePermissionChange,
};
use crate::tab::TabId;
use elaris_core::address::SearchEngine;
#[cfg(not(elaris_ui = "linux"))]
use elaris_core::appearance::GlassStyle;
use elaris_core::config::ConfigLoad;
use elaris_core::permissions::{
    AutoplayPolicy, PermissionDecision, PermissionKind, PermissionState, PermissionStore,
};
#[cfg(elaris_ui = "linux")]
use elaris_core::settings::WindowDecorations;
use elaris_core::settings::{
    AddressBarPosition, CompactToolbarStyle, ContentBlockList, DownloadDirectory, LAYOUT_PRESETS,
    LayoutPresetId, NewTabPosition, PageStyle, PinnedClose, ProfileSwitchMode, Settings,
    SettingsChange, SidebarSide, SiteForceDark, StartupMode, TabLayout, Toolbar,
};
use elaris_session::internal::InternalPage;

impl super::AppState {
    pub(crate) fn set_confirm_quit(&mut self, enabled: bool) {
        if self.settings.confirm_quit != enabled {
            self.settings.confirm_quit = enabled;
            self.save_setting(SettingsChange::ConfirmQuit(enabled));
        }
    }

    pub(crate) fn set_confirm_folder_delete(&mut self, enabled: bool) {
        if self.settings.confirm_folder_delete != enabled {
            self.settings.confirm_folder_delete = enabled;
            self.save_setting(SettingsChange::ConfirmFolderDelete(enabled));
        }
    }
    pub(crate) fn set_show_space_name(&mut self, enabled: bool) {
        if self.settings.show_space_name != enabled {
            self.spaces_ui.menu_open = false;
            self.settings.show_space_name = enabled;
            self.save_setting(SettingsChange::ShowSpaceName(enabled));
        }
    }

    #[cfg(any(
        all(target_os = "linux", feature = "linux-updates"),
        all(target_os = "macos", feature = "sparkle")
    ))]
    pub(crate) fn save_automatic_update(&mut self, checks: bool, enabled: bool) {
        if checks {
            self.settings.automatic_update_checks = enabled;
        } else {
            self.settings.automatic_update_downloads = enabled;
        }
        self.save_setting(SettingsChange::AutomaticUpdate { checks, enabled });
    }

    pub(crate) fn compact_toolbar(&self) -> bool {
        !self.horizontal_tabs()
            && !self.is_mini()
            && self.toolbar_customize.is_none()
            && self.settings.address_bar == AddressBarPosition::CompactToolbar
    }

    pub(crate) fn horizontal_tabs(&self) -> bool {
        !self.is_mini() && self.settings.tab_layout == TabLayout::Horizontal
    }

    pub(crate) fn set_tab_layout(&mut self, layout: TabLayout) {
        if self.settings.tab_layout != layout {
            self.reset_chrome();
            self.settings.tab_layout = layout;
            self.save_setting(SettingsChange::TabLayout(layout));
        }
    }

    pub(crate) fn layout_preset(&self) -> Option<LayoutPresetId> {
        LAYOUT_PRESETS
            .iter()
            .find(|preset| {
                self.settings.tab_layout == preset.tab_layout
                    && self.settings.address_bar == preset.address_bar
                    && (preset.tab_layout == TabLayout::Vertical
                        || (self.settings.compact_tabs == preset.compact_tabs
                            && self.settings.show_tab_strip_when_empty
                                == preset.show_tab_strip_when_empty
                            && self.settings.horizontal_address_bar_full_width
                                == preset.horizontal_address_bar_full_width))
            })
            .map(|preset| preset.id)
    }

    pub(crate) fn set_layout_preset(&mut self, id: LayoutPresetId) {
        let preset = id.preset();
        self.set_tab_layout(preset.tab_layout);
        self.set_address_bar(preset.address_bar);
        if preset.tab_layout == TabLayout::Vertical {
            return;
        }
        self.set_compact_tabs(preset.compact_tabs);
        self.set_show_tab_strip_when_empty(preset.show_tab_strip_when_empty);
        self.set_horizontal_address_bar_full_width(preset.horizontal_address_bar_full_width);
        self.ensure_horizontal_start_tab();
    }

    /// The compact toolbar stays visible while its editor opens in the floating panel.
    pub(crate) fn inline_omnibox(&self) -> bool {
        self.toolbar_address_bar() && !self.compact_toolbar()
    }

    /// The horizontal layout always has its toolbar, and a hidden
    /// sidebar hands its address bar to the toolbar. Mini windows have no address bar.
    pub(crate) fn toolbar_address_bar(&self) -> bool {
        !self.is_mini()
            && (self.horizontal_tabs()
                || self.settings.address_bar != AddressBarPosition::Sidebar
                || (self.sidebar.collapsed && self.settings.collapsed_toolbar))
    }

    /// Whether a hidden sidebar leaves the horizontal layout's toolbar, without its tabs, in the
    /// title bar. The compact toolbar keeps its own style.
    pub(crate) fn collapsed_bar(&self) -> bool {
        self.sidebar.collapsed
            && !self.horizontal_tabs()
            && self.toolbar_address_bar()
            && !self.compact_toolbar()
    }

    /// Whether the address bar takes the horizontal layout's style.
    pub(crate) fn horizontal_bar(&self) -> bool {
        self.horizontal_tabs() || self.collapsed_bar()
    }

    /// Whether the hidden sidebar takes the toolbar with it, leaving the page the whole window.
    pub(crate) fn toolbar_hidden(&self) -> bool {
        self.sidebar.collapsed && !self.is_mini() && !self.toolbar_address_bar()
    }

    pub(crate) fn set_collapsed_toolbar(&mut self, kept: bool) {
        if self.settings.collapsed_toolbar != kept {
            self.reset_chrome();
            self.settings.collapsed_toolbar = kept;
            self.save_setting(SettingsChange::CollapsedToolbar(kept));
        }
    }

    pub(crate) fn set_address_bar(&mut self, position: AddressBarPosition) {
        if self.settings.address_bar != position {
            self.reset_chrome();
            self.settings.address_bar = position;
            self.save_setting(SettingsChange::AddressBar(position));
        }
    }

    /// Whether the horizontal layout folds its toolbar into the tab strip, as a single row.
    pub(crate) fn compact_tabs(&self) -> bool {
        self.horizontal_tabs() && self.settings.compact_tabs
    }

    pub(crate) fn set_compact_tabs(&mut self, compact: bool) {
        if self.settings.compact_tabs != compact {
            self.reset_chrome();
            self.settings.compact_tabs = compact;
            self.save_setting(SettingsChange::CompactTabs(compact));
        }
    }

    /// Gives the interface the font settings name, once per change.
    pub(crate) fn sync_font(&mut self, tx: &mut elaris_ui::Tx) -> bool {
        if self.applied_font.as_deref() == Some(self.settings.font.as_str()) {
            return false;
        }
        Self::apply_interface_font(tx, &self.settings.font);
        self.applied_font = Some(self.settings.font.clone());
        true
    }

    pub(crate) fn apply_interface_font(tx: &mut elaris_ui::Tx, font: &str) {
        let default = elaris_core::settings::DEFAULT_FONT;
        let sans = if font == default {
            default.to_owned()
        } else {
            format!("{font}, {default}")
        };
        tx.set_window_font_families(sans, default);
    }

    pub(crate) fn set_font(&mut self, font: &str) {
        if self.settings.set_font(font) {
            self.save_setting(SettingsChange::Font(font.to_owned()));
        }
    }

    pub(crate) const FONT_PICKER: &'static str = "settings-font";

    pub(crate) fn prepare_font_picker(&mut self) {
        self.font_search = elaris_ui::TextEdit::default();
        super::fonts::scan();
        self.poll_installed_fonts();
    }

    /// Takes in the installed families once the background scan has listed them, while the
    /// picker is open. Returns whether the list changed.
    pub(crate) fn poll_installed_fonts(&mut self) -> bool {
        if self.open_dropdown != Some(Self::FONT_PICKER) || !self.installed_fonts.is_empty() {
            return false;
        }
        let Some(families) = super::fonts::installed() else {
            return false;
        };
        self.installed_fonts = families.to_vec();
        !self.installed_fonts.is_empty()
    }

    /// The families the font picker offers for its search: the current font first, then the
    /// bundled one, then installed families containing the search text, ignoring case.
    pub(crate) fn font_choices(&self) -> Vec<String> {
        let needle = self.font_search.text.trim().to_lowercase();
        let current = self.settings.font.as_str();
        let default = elaris_core::settings::DEFAULT_FONT;
        let matches = |family: &str| needle.is_empty() || contains_ignoring_case(family, &needle);
        let mut choices = vec![current.to_owned()];
        if default != current && matches(default) {
            choices.push(default.to_owned());
        }
        choices.extend(
            self.installed_fonts
                .iter()
                .filter(|family| family.as_str() != current && family.as_str() != default)
                .filter(|family| matches(family))
                .cloned(),
        );
        choices
    }

    pub(crate) fn set_show_tab_strip_when_empty(&mut self, shown: bool) {
        if self.settings.show_tab_strip_when_empty != shown {
            self.reset_chrome();
            self.settings.show_tab_strip_when_empty = shown;
            self.save_setting(SettingsChange::ShowTabStripWhenEmpty(shown));
        }
    }

    pub(crate) fn set_horizontal_address_bar_full_width(&mut self, full_width: bool) {
        if self.settings.horizontal_address_bar_full_width != full_width {
            self.reset_chrome();
            self.settings.horizontal_address_bar_full_width = full_width;
            self.save_setting(SettingsChange::HorizontalAddressBarFullWidth(full_width));
        }
    }

    pub(crate) fn connected_tabs(&self) -> bool {
        self.horizontal_tabs() && !self.compact_tabs() && self.settings.horizontal_connected_tabs
    }

    pub(crate) fn set_horizontal_connected_tabs(&mut self, connected: bool) {
        if self.settings.horizontal_connected_tabs != connected {
            self.settings.horizontal_connected_tabs = connected;
            self.save_setting(SettingsChange::HorizontalConnectedTabs(connected));
        }
    }

    pub(crate) fn set_close_window_with_last_tab(&mut self, close: bool) {
        if self.settings.close_window_with_last_tab != close {
            self.settings.close_window_with_last_tab = close;
            self.save_setting(SettingsChange::CloseWindowWithLastTab(close));
        }
    }

    pub(crate) fn set_horizontal_full_pinned_tabs(&mut self, full: bool) {
        if self.settings.horizontal_full_pinned_tabs != full {
            self.reset_tab_chrome();
            self.settings.horizontal_full_pinned_tabs = full;
            self.save_setting(SettingsChange::HorizontalFullPinnedTabs(full));
        }
    }

    /// Whether the sidebar shows pinned tabs as a grid of icons.
    pub(crate) fn pinned_grid(&self) -> bool {
        !self.horizontal_tabs() && self.settings.pinned_tabs_grid
    }

    pub(crate) fn set_pinned_tabs_grid(&mut self, grid: bool) {
        if self.settings.pinned_tabs_grid != grid {
            self.reset_tab_chrome();
            self.settings.pinned_tabs_grid = grid;
            self.save_setting(SettingsChange::PinnedTabsGrid(grid));
        }
    }

    pub(crate) fn toggle_bookmarks_bar(&mut self) {
        if !self.horizontal_tabs() {
            return;
        }
        self.bookmarks.bar_context = None;
        if !self.bookmarks.sidebar_menu {
            self.bookmarks.open_folders.clear();
        }
        self.settings.bookmarks_bar = !self.settings.bookmarks_bar;
        self.save_setting(SettingsChange::BookmarksBar(self.settings.bookmarks_bar));
    }

    pub(crate) fn sidebar_on_right(&self) -> bool {
        !self.horizontal_tabs() && self.settings.sidebar_side == SidebarSide::Right
    }

    pub(crate) fn set_sidebar_side(&mut self, side: SidebarSide) {
        if self.settings.sidebar_side != side {
            self.reset_tab_chrome();
            self.settings.sidebar_side = side;
            self.save_setting(SettingsChange::SidebarSide(side));
        }
    }

    /// Saves the window frame. The open windows keep theirs, so a change that would give a
    /// different frame asks for a restart.
    #[cfg(elaris_ui = "linux")]
    pub(crate) fn set_window_decorations(&mut self, mode: WindowDecorations) {
        if self.settings.window_decorations == mode {
            return;
        }
        self.settings.window_decorations = mode;
        self.save_setting(SettingsChange::WindowDecorations(mode));
        let running = super::LinuxDecorations::current();
        let next = super::LinuxDecorations::for_setting(
            super::LinuxDecorations::override_setting().unwrap_or(mode),
        );
        self.restart_notice = next != running;
    }

    /// Draws Linux page frames in Rune's window GPU path instead of a Wayland layer.
    #[cfg(all(elaris_ui = "linux", not(target_os = "windows")))]
    pub(crate) fn set_rune_compositor(&mut self, enabled: bool) {
        if self.settings.rune_compositor != enabled {
            self.settings.rune_compositor = enabled;
            self.save_setting(SettingsChange::RuneCompositor(enabled));
        }
    }

    pub(crate) fn set_pinned_close(&mut self, behaviour: PinnedClose) {
        if self.settings.pinned_close != behaviour {
            self.forget_close_prompt();
            self.settings.pinned_close = behaviour;
            self.save_setting(SettingsChange::PinnedClose(behaviour));
        }
    }

    pub(crate) fn set_pinned_restore_home(&mut self, enabled: bool) {
        if self.settings.pinned_restore_home != enabled {
            self.settings.pinned_restore_home = enabled;
            self.save_setting(SettingsChange::PinnedRestoreHome(enabled));
        }
    }

    pub(crate) fn set_pinned_other_sites_in_new_tab(&mut self, enabled: bool) {
        if self.settings.pinned_other_sites_in_new_tab != enabled {
            self.settings.pinned_other_sites_in_new_tab = enabled;
            self.save_setting(SettingsChange::PinnedOtherSitesInNewTab(enabled));
        }
    }

    pub(crate) fn set_new_tab_position(&mut self, position: NewTabPosition) {
        if self.settings.new_tab_position != position {
            self.settings.new_tab_position = position;
            self.save_setting(SettingsChange::NewTabPosition(position));
        }
    }

    /// Opens Customize Toolbar, showing a hidden sidebar so its bottom row can take buttons. The
    /// settings still remember it hidden.
    pub(crate) fn open_toolbar_customize(&mut self, tx: &mut elaris_ui::Tx) {
        if self.toolbar_customize.is_some() {
            return;
        }
        let sidebar_was_hidden =
            !self.horizontal_tabs() && !self.is_mini() && self.sidebar.collapsed;
        if sidebar_was_hidden {
            crate::ui::flip_sidebar(self, tx);
        }
        self.toolbar_customize = Some(crate::ui::toolbar::Customizing::new(sidebar_was_hidden));
        tx.animated();
    }

    /// Ends Customize Toolbar, hiding the sidebar again if opening it showed it.
    pub(crate) fn close_toolbar_customize(&mut self, tx: &mut elaris_ui::Tx) {
        let Some(customizing) = self.toolbar_customize.take() else {
            return;
        };
        if customizing.sidebar_was_hidden && !self.sidebar.collapsed {
            crate::ui::flip_sidebar(self, tx);
        }
        tx.animated();
    }

    pub(crate) fn toolbar(&self) -> &Toolbar {
        if self.horizontal_tabs() {
            &self.settings.horizontal_toolbar
        } else {
            &self.settings.toolbar
        }
    }

    pub(crate) fn edit_toolbar(&mut self, edit: impl FnOnce(&mut Toolbar)) {
        // Another window may have moved buttons since this one last polled.
        self.sync_shared_settings();
        if self.horizontal_tabs() {
            edit(&mut self.settings.horizontal_toolbar);
            self.save_setting(SettingsChange::HorizontalToolbar(
                self.settings.horizontal_toolbar.clone(),
            ));
        } else {
            edit(&mut self.settings.toolbar);
            self.save_setting(SettingsChange::Toolbar(self.settings.toolbar.clone()));
        }
    }

    /// Puts the toolbar back to its default buttons and saves it.
    pub(crate) fn reset_toolbar(&mut self) {
        let defaults = if self.horizontal_tabs() {
            Toolbar::horizontal()
        } else {
            Toolbar::default()
        };
        self.edit_toolbar(|toolbar| *toolbar = defaults);
    }

    /// Remembers the sidebar's width for new windows and the next launch.
    pub(crate) fn remember_sidebar_width(&mut self, width: f32) {
        let width = width.round() as u16;
        if !self.is_mini() && self.settings.sidebar_width != Some(width) {
            self.settings.sidebar_width = Some(width);
            self.save_setting(SettingsChange::SidebarWidth(width));
        }
    }

    /// Remembers whether the sidebar is hidden, for new windows and the next launch.
    pub(crate) fn remember_sidebar_collapsed(&mut self) {
        let collapsed = self.sidebar.collapsed;
        if !self.is_mini() && self.settings.sidebar_collapsed != collapsed {
            self.settings.sidebar_collapsed = collapsed;
            self.save_setting(SettingsChange::SidebarCollapsed(collapsed));
        }
    }

    pub(crate) fn set_page_style(&mut self, style: PageStyle) {
        if self.settings.page_style != style {
            self.settings.page_style = style;
            self.save_setting(SettingsChange::PageStyle(style));
        }
    }

    pub(crate) fn set_compact_toolbar_style(&mut self, style: CompactToolbarStyle) {
        if self.settings.compact_toolbar_style != style {
            self.settings.compact_toolbar_style = style;
            self.save_setting(SettingsChange::CompactToolbarStyle(style));
        }
    }

    pub(crate) fn page_style(&self) -> PageStyle {
        if self.connected_tabs() {
            PageStyle::EdgeToEdge
        } else {
            self.settings.page_style
        }
    }

    /// How far the page sits in from the window and sidebar edges; nothing when edge to edge.
    pub(crate) fn page_inset(&self) -> f32 {
        match self.page_style() {
            PageStyle::Card if self.horizontal_tabs() => {
                crate::ui::theme::HORIZONTAL_VIEWPORT_INSET
            }
            PageStyle::Card => crate::ui::theme::VIEWPORT_INSET,
            PageStyle::EdgeToEdge => 0.0,
        }
    }

    /// The corner radius of the browser's own chrome (omnibox, hover surfaces, floating
    /// panels), which the page style does not change.
    pub(crate) fn chrome_radius(&self) -> f32 {
        if self.horizontal_tabs() {
            crate::ui::theme::HORIZONTAL_VIEWPORT_RADIUS
        } else {
            crate::ui::theme::VIEWPORT_RADIUS
        }
    }

    /// The page's corner radius; square when edge to edge.
    pub(crate) fn page_radius(&self) -> f32 {
        match self.page_style() {
            PageStyle::EdgeToEdge => 0.0,
            PageStyle::Card => self.chrome_radius(),
        }
    }

    /// Resets the chrome before `next` settings move the tabs or the address bar.
    pub(super) fn prepare_chrome(&mut self, next: &Settings) {
        let shape = |settings: &Settings| {
            (
                settings.tab_layout,
                settings.address_bar,
                settings.compact_tabs,
                settings.collapsed_toolbar,
                settings.horizontal_address_bar_full_width,
                settings.horizontal_full_pinned_tabs,
                settings.pinned_tabs_grid,
            )
        };
        if shape(&self.settings) != shape(next) {
            self.reset_chrome();
        }
        if self.settings.pinned_close != next.pinned_close {
            self.forget_close_prompt();
        }
    }

    /// Takes away the close shortcut's toast, which names what the old close setting would do.
    pub(crate) fn forget_close_prompt(&mut self) {
        if let Some((_, toast)) = self.close_prompt.take() {
            self.toasts.dismiss(toast);
        }
    }

    /// Drops the tab chrome and closes the address bar, which draws differently in its new place.
    fn reset_chrome(&mut self) {
        self.reset_tab_chrome();
        self.bookmarks.bar_context = None;
        self.bookmarks.open_folders.clear();
        self.bookmarks.sidebar_menu = false;
        self.omnibox.close();
    }

    /// Drops drags, menus and anchors that belong to where the tabs were drawn before a move.
    fn reset_tab_chrome(&mut self) {
        self.cancel_tab_drag();
        self.hover_highlight = None;
        self.tab_drag = Default::default();
        self.dismiss_context_menu();
        self.dismiss_page_menu();
        crate::ui::dismiss_tab_preview(self);
        self.sidebar.folder_panel.reset();
        self.sidebar.reset_strip();
        #[cfg(elaris_ui = "macos")]
        {
            self.site_controls_anchor = None;
        }
        self.site_permissions_open = false;
    }

    pub(crate) fn set_accent_color(&mut self, accent_color: elaris_core::appearance::AccentColor) {
        if self.settings.set_accent_color(accent_color) {
            self.save_setting(SettingsChange::AccentColor(accent_color));
        }
    }
    pub(crate) fn settings_tab(&mut self) -> TabId {
        self.refresh_default_browser();
        if let Some(tab) = self.browser.internal_tab(InternalPage::Settings) {
            return tab;
        }
        self.browser
            .open_tab(InternalPage::Settings.address())
            .expect("the built-in settings route is valid")
    }

    /// Reads whether Elaris is the default browser. On Linux that runs a shell script that can
    /// stall, so the answer arrives later through [`Self::poll_default_browser`].
    pub(crate) fn refresh_default_browser(&mut self) {
        use crate::platform::default_browser::is_default;
        if cfg!(target_os = "linux") {
            self.query_default_browser(is_default);
        } else {
            self.default_browser = is_default();
        }
    }

    pub(crate) fn make_default_browser(&mut self) {
        use crate::platform::default_browser::{is_default, make_default};
        if cfg!(target_os = "linux") {
            self.change_default_browser(make_default, is_default);
        } else {
            self.default_browser_error = make_default().err();
            self.refresh_default_browser();
        }
    }

    /// Runs `query` off the UI thread. One already running is left to answer, so reopening
    /// Settings over a hung helper takes up no more workers. A pending change ends with a query of
    /// its own.
    pub(super) fn query_default_browser(
        &mut self,
        query: impl FnOnce() -> Option<bool> + Send + 'static,
    ) {
        if self.default_browser_setting || self.default_browser_work.is_pending() {
            return;
        }
        self.default_browser_work
            .request(query, |query| (None, query()));
    }

    /// Runs `set` and then, if that worked, `query` in one job off the UI thread. It replaces a
    /// query still out, and nothing replaces it until its answer is taken, so the change is never
    /// dropped.
    pub(super) fn change_default_browser(
        &mut self,
        set: impl FnOnce() -> Result<(), String> + Send + 'static,
        query: impl FnOnce() -> Option<bool> + Send + 'static,
    ) {
        if self.default_browser_setting {
            return;
        }
        self.default_browser_setting = true;
        self.default_browser_work
            .request((set, query), |(set, query)| {
                let set = set();
                // A helper that failed may be hung, so it isn't waited for again.
                let is_default = if set.is_ok() { query() } else { None };
                (Some(set), is_default)
            });
    }

    pub(crate) fn poll_default_browser(&mut self) -> bool {
        let Some((set, is_default)) = self.default_browser_work.take() else {
            return false;
        };
        if let Some(result) = set {
            self.default_browser_error = result.err();
            self.default_browser_setting = false;
        }
        self.default_browser = is_default;
        true
    }

    /// Whether setup can rely on Elaris being the default. An answer still out counts as unknown.
    pub(crate) fn is_known_default_browser(&self) -> bool {
        self.default_browser == Some(true) && !self.default_browser_work.is_pending()
    }

    pub(crate) fn set_search_engine(&mut self, search_engine: SearchEngine) {
        if self.settings.search_engine == search_engine {
            return;
        }
        self.settings.set_search_engine(search_engine);
        self.save_setting(self.settings.search_engine_change());
    }

    pub(crate) fn choose_download_directory(&mut self, tx: &mut elaris_ui::Tx) {
        let options = elaris_ui::FileDialogOptions {
            title: "Choose Download Folder".into(),
            directory: Some(self.download_directory()),
            ..Default::default()
        };
        tx.open_folder(
            options,
            self.profile_dialog(|state: &mut Self, result, _| match result {
                Ok(Some(path)) => match DownloadDirectory::custom(path) {
                    Ok(directory) => state.set_download_directory(directory),
                    Err(error) => state.configuration_issue = Some(error),
                },
                Ok(None) => {}
                Err(error) => state.configuration_issue = Some(error.to_string()),
            }),
        );
    }

    pub(crate) fn set_download_directory(&mut self, directory: DownloadDirectory) {
        if let Err(error) = self.settings.set_download_directory(directory.clone()) {
            self.configuration_issue = Some(error);
            return;
        }
        self.browser
            .set_download_directory(self.engine_download_directory());
        self.save_setting(SettingsChange::DownloadDirectory(directory));
    }

    /// Hides the feedback button until the next launch without changing the saved setting.
    pub(crate) fn dismiss_feedback_bar(&mut self) {
        super::feedback::dismiss_bar();
    }

    pub(crate) fn set_show_feedback_bar(&mut self, enabled: bool) {
        self.settings.show_feedback_bar = enabled;
        self.save_setting(SettingsChange::ShowFeedbackBar(enabled));
    }

    pub(crate) fn set_hide_idle_downloads_button(&mut self, enabled: bool) {
        self.settings.hide_idle_downloads_button = enabled;
        self.save_setting(SettingsChange::HideIdleDownloadsButton(enabled));
    }

    pub(crate) fn download_directory(&self) -> PathBuf {
        self.engine_download_directory()
            .unwrap_or_else(|| self.default_download_directory.clone())
    }

    pub(super) fn engine_download_directory(&self) -> Option<PathBuf> {
        self.download_directory_override.clone().or_else(|| {
            match &self.settings.download_directory {
                DownloadDirectory::Default => None,
                DownloadDirectory::Custom(path) => Some(path.clone()),
            }
        })
    }

    pub(crate) fn set_startup(&mut self, startup: StartupMode) {
        if self.settings.startup == startup {
            return;
        }
        self.settings.set_startup(startup);
        self.save_setting(SettingsChange::Startup(startup));
    }

    pub(crate) fn set_profile_switch_mode(&mut self, mode: ProfileSwitchMode) {
        if self.settings.profile_switch_mode == mode {
            return;
        }
        self.settings.profile_switch_mode = mode;
        self.save_setting(SettingsChange::ProfileSwitchMode(mode));
    }

    pub(crate) fn set_close_previous_window(&mut self, enabled: bool) {
        if self.settings.close_previous_window != enabled {
            self.settings.close_previous_window = enabled;
            self.save_setting(SettingsChange::ClosePreviousWindow(enabled));
        }
    }

    #[cfg(elaris_ui = "macos")]
    pub(crate) fn set_show_dock_tag(&mut self, enabled: bool) {
        if self.settings.show_dock_tag == enabled {
            return;
        }
        self.settings.set_show_dock_tag(enabled);
        #[cfg(target_os = "macos")]
        crate::platform::macos::dock_tag::set_enabled(enabled);
        self.save_setting(SettingsChange::ShowDockTag(enabled));
    }

    pub(crate) fn set_glass_enabled(&mut self, enabled: bool) {
        if self.settings.glass_enabled == enabled {
            return;
        }
        self.settings.set_glass_enabled(enabled);
        self.save_setting(SettingsChange::GlassEnabled(enabled));
    }

    #[cfg(not(elaris_ui = "linux"))]
    pub(crate) fn set_glass_style(&mut self, style: GlassStyle) {
        if self.settings.glass_style == style {
            return;
        }
        self.settings.set_glass_style(style);
        self.save_setting(SettingsChange::GlassStyle(style));
    }

    pub(crate) fn set_tint_opacity(&mut self, opacity: u8) {
        let opacity = opacity.min(100);
        if self.settings.tint_opacity == opacity {
            return;
        }
        self.settings.set_tint_opacity(opacity);
        self.save_setting(SettingsChange::TintOpacity(opacity));
    }

    /// Opens the Customize popover beside the sidebar, docked or floating.
    pub(crate) fn open_customize(&mut self) {
        use crate::ui::customize::Customize;
        self.customize = Some(Customize {
            screen_anchor: None,
        });
        #[cfg(elaris_ui = "macos")]
        crate::platform::macos::customize::claim(self.window_id);
    }

    /// Applies and saves an edit from the Customize popover.
    pub(crate) fn apply_customize(&mut self, change: crate::ui::customize::Change) {
        let crate::ui::customize::Change::Blur(value) = change;
        self.set_tint_opacity(value);
    }

    pub(crate) fn set_grain_enabled(&mut self, enabled: bool) {
        if self.settings.grain_enabled == enabled {
            return;
        }
        self.settings.set_grain_enabled(enabled);
        self.save_setting(SettingsChange::GrainEnabled(enabled));
    }

    pub(crate) fn set_grain(&mut self, grain: u8) {
        let grain = grain.min(100);
        if self.settings.grain == grain {
            return;
        }
        self.settings.set_grain(grain);
        self.save_setting(SettingsChange::Grain(grain));
    }

    pub(crate) fn set_reduce_motion(&mut self, enabled: bool) {
        if self.settings.reduce_motion == enabled {
            return;
        }
        self.settings.set_reduce_motion(enabled);
        self.save_setting(SettingsChange::ReduceMotion(enabled));
    }

    pub(super) fn set_keep_awake_sites(&mut self, sites: Vec<String>) {
        self.settings.keep_awake_sites.clone_from(&sites);
        self.save_setting(SettingsChange::KeepAwakeSites(sites));
    }

    pub(crate) fn set_memory_saver(&mut self, mode: elaris_memory_saver::MemorySaver) {
        if self.settings.memory_saver == mode {
            return;
        }
        self.settings.memory_saver = mode;
        // The next poll checks at once under the new mode.
        self.memory_saver.check_now();
        self.save_setting(SettingsChange::MemorySaver(mode));
    }

    pub(crate) fn can_set_spare_renderer(&self) -> bool {
        self.engine_owner() == crate::engine::Owner::DEFAULT
    }

    pub(crate) fn set_keep_spare_renderer(&mut self, enabled: bool) {
        if !self.can_set_spare_renderer() || self.settings.keep_spare_renderer == enabled {
            return;
        }
        self.settings.keep_spare_renderer = enabled;
        self.sync_engine_spare_renderer();
        self.save_setting(SettingsChange::KeepSpareRenderer(enabled));
    }

    pub(super) fn sync_engine_spare_renderer(&self) {
        if self.can_set_spare_renderer() {
            self.browser
                .send_application(Command::SetSpareRenderer(self.settings.keep_spare_renderer));
        }
    }

    pub(crate) fn set_page_zoom(&mut self, zoom: u16) {
        self.sync_shared_settings();
        if self.settings.page_zoom != zoom {
            self.settings.page_zoom = zoom;
            self.browser
                .set_zoom_preferences(zoom, &self.settings.site_zoom);
            self.save_setting(SettingsChange::PageZoom(zoom));
        }
    }

    pub(crate) fn change_page_zoom(&mut self, id: TabId, delta: i16) {
        self.sync_shared_settings();
        if let Some((origin, zoom)) = self.browser.change_zoom(id, delta) {
            if let Some(zoom) = zoom {
                self.settings.site_zoom.insert(origin.clone(), zoom);
            } else {
                self.settings.site_zoom.remove(&origin);
            }
            self.save_setting(SettingsChange::SiteZoom(origin, zoom));
        }
    }

    pub(crate) fn set_autoplay_default(&mut self, policy: AutoplayPolicy) {
        if self.settings.autoplay != policy {
            self.settings.autoplay = policy;
            self.sync_engine_autoplay();
            self.save_setting(SettingsChange::Autoplay(policy));
        }
    }

    /// Sets the current site's autoplay exception; `None` follows the browser default.
    pub(crate) fn set_site_autoplay(&mut self, policy: Option<AutoplayPolicy>) {
        // Ladybird's autoplay site list is process-wide.
        if self.browser.private {
            return;
        }
        let Some(origin) = self.current_permission_origin() else {
            return;
        };
        self.permission_store.set_autoplay(&origin, policy);
        self.shared.publish_permissions(&self.permission_store);
        self.sync_engine_autoplay();
        if let Some(storage) = &self.storage
            && let Err(error) = storage.save_autoplay(origin, policy)
        {
            self.configuration_issue = Some(error);
        }
    }

    /// Turns force dark mode on or off, and sends the engine its state.
    pub(crate) fn set_force_dark(&mut self, enabled: bool) {
        if self.settings.force_dark == enabled {
            return;
        }
        self.settings.force_dark = enabled;
        self.sync_engine_force_dark();
        self.save_setting(SettingsChange::ForceDark(enabled));
    }

    pub(crate) fn sync_engine_force_dark(&self) {
        let sites = self
            .settings
            .site_force_dark
            .iter()
            .filter_map(|(host, choice)| choice.enabled().map(|enabled| (host.clone(), enabled)))
            .collect();
        self.browser
            .send_engine(Command::SetForceDark(self.settings.force_dark, sites));
    }

    pub(crate) fn set_site_force_dark(&mut self, choice: SiteForceDark) {
        let Some(origin) = self.current_permission_origin() else {
            return;
        };
        if self.browser.private {
            let Some(tab_id) = self.browser.active_tab().map(|tab| tab.id()) else {
                return;
            };
            if let Some(tab) = self.browser.tab_mut(tab_id) {
                tab.private_site_force_dark = choice;
            }
            self.browser.send_engine(Command::PrivateSiteForceDark(
                tab_id,
                origin,
                PrivateForceDarkChange::Set(choice),
            ));
            return;
        }
        let Some(host) = PermissionStore::host(&origin) else {
            return;
        };
        let previous = self
            .settings
            .site_force_dark
            .get(&host)
            .copied()
            .unwrap_or(SiteForceDark::FollowGlobal);
        if previous == choice {
            return;
        }
        match choice {
            SiteForceDark::FollowGlobal => {
                self.settings.site_force_dark.remove(&host);
            }
            SiteForceDark::ForceOn | SiteForceDark::ForceOff => {
                self.settings.site_force_dark.insert(host.clone(), choice);
            }
        }
        self.sync_engine_force_dark();
        self.save_setting(SettingsChange::SiteForceDark(host, choice));
    }

    /// Turns content blocking on or off, and sends the engine its state.
    pub(crate) fn set_content_blocking(&mut self, enabled: bool) {
        if self.browser.private || self.settings.content_blocking.enabled == enabled {
            return;
        }
        self.settings.content_blocking.enabled = enabled;
        self.sync_engine_content_blocking();
        self.save_setting(SettingsChange::ContentBlocking(enabled));
    }

    /// Enables or disables one built-in filter list, and sends the engine the change.
    pub(crate) fn set_content_blocking_list(&mut self, list: ContentBlockList, enabled: bool) {
        if self.browser.private {
            return;
        }
        let lists = &mut self.settings.content_blocking.lists;
        if lists.contains(&list) == enabled {
            return;
        }
        if enabled {
            lists.insert(list);
        } else {
            lists.remove(&list);
        }
        self.sync_engine_content_blocking();
        self.save_setting(SettingsChange::ContentBlockingList(list, enabled));
    }

    pub(crate) fn sync_engine_content_blocking(&self) {
        if self.browser.engine_ready()
            && let Some(profile) = &self._profile
        {
            self.shared.shields.configure(
                profile.lease(),
                &self.settings.content_blocking,
                self.browser.private,
            );
            self.send_shields_policy();
        }
    }

    /// Sends the engine the autoplay default and every site exception.
    pub(crate) fn sync_engine_autoplay(&self) {
        let sites = self
            .permission_store
            .autoplay_entries()
            .map(|(origin, policy)| (origin.to_owned(), policy))
            .collect();
        self.browser
            .send_engine(crate::engine::Command::SetAutoplay(
                self.settings.autoplay,
                sites,
            ));
    }

    pub(crate) fn set_split_all_titles(&mut self, enabled: bool) {
        if self.settings.split_all_titles != enabled {
            self.settings.split_all_titles = enabled;
            self.save_setting(SettingsChange::SplitAllTitles(enabled));
        }
    }

    pub(crate) fn set_split_view_limit(&mut self, limit: usize) {
        let limit = limit.clamp(2, 4);
        if self.settings.split_view_limit == limit {
            return;
        }
        self.settings.split_view_limit = limit;
        self.browser.set_split_view_limit(limit);
        self.save_setting(SettingsChange::SplitViewLimit(limit));
    }

    pub(super) fn save_setting(&mut self, change: SettingsChange) {
        self.shared.publish_settings(&self.settings);
        if let Some(storage) = &self.storage
            && let Err(error) = storage.save_setting(change)
        {
            self.configuration_issue = Some(error);
        }
    }

    pub(crate) fn reload_configuration(&mut self) {
        let result = self
            .storage
            .as_ref()
            .ok_or_else(|| "Configuration storage is unavailable".to_owned())
            .and_then(|storage| storage.reload_configuration());
        if let Err(error) = result {
            self.configuration_issue = Some(error);
        }
    }

    /// Puts every setting back to its default, keeping site permissions and custom search
    /// providers, then loads the result.
    pub(crate) fn reset_settings(&mut self) {
        self.settings_reset_confirm = false;
        let result = self
            .config_file
            .as_deref()
            .ok_or_else(|| "Configuration file path is unavailable".to_owned())
            .and_then(elaris_core::config::reset_settings);
        match result {
            Ok(()) => self.reload_configuration(),
            Err(error) => self.configuration_issue = Some(error),
        }
    }

    pub(crate) fn open_config_file(&mut self) {
        let Some(path) = &self.config_file else {
            self.configuration_issue = Some("Configuration file path is unavailable".into());
            return;
        };
        if let Err(error) = open_path(path) {
            self.configuration_issue = Some(format!("Cannot open config.toml: {error}"));
        }
    }

    /// Shows the folder holding `config.toml` in the file manager.
    pub(crate) fn open_config_folder(&mut self) {
        let Some(folder) = self
            .config_file
            .as_deref()
            .and_then(std::path::Path::parent)
        else {
            self.configuration_issue = Some("Configuration folder is unavailable".into());
            return;
        };
        if let Err(error) = open_path(folder) {
            self.configuration_issue =
                Some(format!("Cannot open the configuration folder: {error}"));
        }
    }

    pub(super) fn apply_config_load(&mut self, load: ConfigLoad, tx: &mut elaris_ui::Tx) {
        let previous_download_directory = self.engine_download_directory();
        let page_key = crate::ui::viewport::page_focus_key(&self.browser);
        #[cfg(target_os = "macos")]
        let dock_tag_changed = self.settings.show_dock_tag != load.settings.show_dock_tag;
        let settings = load.settings;
        self.prepare_chrome(&settings);
        self.settings = settings;
        #[cfg(target_os = "macos")]
        if dock_tag_changed {
            crate::platform::macos::dock_tag::set_enabled(self.settings.show_dock_tag);
        }
        self.browser
            .set_zoom_preferences(self.settings.page_zoom, &self.settings.site_zoom);
        self.browser
            .set_split_view_limit(self.settings.split_view_limit);
        self.keep_page_focus(page_key, tx);
        self.shared.publish_settings(&self.settings);
        self.sync_engine_permissions(&load.permissions);
        self.permission_store = load.permissions;
        self.shared.publish_permissions(&self.permission_store);
        self.sync_engine_autoplay();
        self.sync_engine_content_blocking();
        self.sync_engine_force_dark();
        self.sync_engine_spare_renderer();
        let download_directory = self.engine_download_directory();
        if previous_download_directory != download_directory {
            self.browser.set_download_directory(download_directory);
        }
        let mut issues = load.issues;
        issues.extend(crate::shortcuts::apply_keybindings(
            &self.settings.keybindings,
        ));
        self.configuration_issue = (!issues.is_empty()).then(|| issues.join("\n"));
    }

    /// Sends the engine every site decision and default that differs in `next`.
    fn sync_engine_permissions(&self, next: &PermissionStore) {
        let current = &self.permission_store;
        let changed_sites = current
            .entries()
            .chain(next.entries())
            .filter(|&(origin, kind, _)| current.state(origin, kind) != next.state(origin, kind))
            .map(|(origin, kind, _)| (origin, kind))
            .collect::<std::collections::BTreeSet<_>>();
        for (origin, kind) in changed_sites {
            self.browser
                .send_engine(crate::engine::Command::SetPermission(
                    origin.to_owned(),
                    kind,
                    next.state(origin, kind),
                ));
        }
        for kind in PermissionKind::ALL {
            let blocked = next.default_blocked(kind);
            if blocked != current.default_blocked(kind) {
                self.browser
                    .send_engine(crate::engine::Command::SetPermissionDefault(kind, blocked));
            }
        }
    }

    pub(crate) fn current_permission_origin(&self) -> Option<String> {
        self.browser
            .active_tab()
            .and_then(|tab| PermissionStore::origin(&tab.committed_url))
    }

    /// Returns the saved decision for a request; `Prompt` means the engine must ask the user.
    pub(crate) fn permission_decision(
        &self,
        origin: &str,
        kind: PermissionKind,
    ) -> PermissionDecision {
        self.permission_store.decision(origin, kind)
    }

    pub(crate) fn refresh_private_site_permissions(&mut self) {
        if !self.browser.private {
            return;
        }
        if let Some(id) = self.browser.active_tab().map(|tab| tab.id())
            && let Some(tab) = self.browser.tab_mut(id)
        {
            tab.private_site_permissions = None;
            tab.private_site_force_dark = SiteForceDark::FollowGlobal;
        }
        self.send_private_site_permissions(PrivatePermissionChange::Read);
        self.send_private_site_force_dark(PrivateForceDarkChange::Read);
    }

    fn send_private_site_permissions(&self, change: PrivatePermissionChange) {
        if let (Some(tab), Some(origin)) =
            (self.browser.active_tab(), self.current_permission_origin())
        {
            self.browser
                .send_engine(Command::PrivateSitePermissions(tab.id(), origin, change));
        }
    }

    fn send_private_site_force_dark(&self, change: PrivateForceDarkChange) {
        if let (Some(tab), Some(origin)) =
            (self.browser.active_tab(), self.current_permission_origin())
        {
            self.browser
                .send_engine(Command::PrivateSiteForceDark(tab.id(), origin, change));
        }
    }

    pub(crate) fn set_site_permission(
        &mut self,
        kind: PermissionKind,
        permission: PermissionState,
    ) {
        if self.browser.private {
            if PRIVATE_PERMISSION_KINDS.contains(&kind) {
                self.send_private_site_permissions(PrivatePermissionChange::Set(kind, permission));
            }
            return;
        }
        let Some(origin) = self.current_permission_origin() else {
            return;
        };
        self.browser
            .send_engine(crate::engine::Command::SetPermission(
                origin.clone(),
                kind,
                permission,
            ));
        self.save_permission_choice(origin, kind, permission);
    }

    /// Stores the choices the user asked to keep for sites that had none. A private window keeps
    /// its choices in its private session and stores nothing.
    pub(crate) fn keep_permission_choices(
        &mut self,
        choices: Vec<(String, PermissionKind, PermissionState)>,
    ) {
        if self.browser.private {
            return;
        }
        for (origin, kind, permission) in choices {
            if self.permission_store.state(&origin, kind) == PermissionState::Ask {
                self.save_permission_choice(origin, kind, permission);
            }
        }
    }

    pub(crate) fn save_permission_choice(
        &mut self,
        origin: String,
        kind: PermissionKind,
        permission: PermissionState,
    ) {
        self.permission_store.set(&origin, kind, permission);
        self.shared.publish_permissions(&self.permission_store);
        if let Some(storage) = &self.storage
            && let Err(error) = storage.save_permission(origin, kind, permission)
        {
            self.configuration_issue = Some(error);
        }
    }

    pub(crate) fn reset_site_permissions(&mut self) {
        if self.browser.private {
            self.send_private_site_permissions(PrivatePermissionChange::Reset);
            self.set_site_force_dark(SiteForceDark::FollowGlobal);
            return;
        }
        let Some(origin) = self.current_permission_origin() else {
            return;
        };
        self.reset_origin_permissions(origin);
        self.set_site_force_dark(SiteForceDark::FollowGlobal);
    }

    /// Returns every saved permission and the autoplay exception of `origin` to the defaults.
    pub(super) fn reset_origin_permissions(&mut self, origin: String) {
        let had_autoplay = self.permission_store.autoplay(&origin).is_some();
        self.permission_store.reset(&origin);
        self.shared.publish_permissions(&self.permission_store);
        if had_autoplay {
            self.sync_engine_autoplay();
            if let Some(storage) = &self.storage
                && let Err(error) = storage.save_autoplay(origin.clone(), None)
            {
                self.configuration_issue = Some(error);
            }
        }
        for kind in PermissionKind::ALL {
            self.browser
                .send_engine(crate::engine::Command::SetPermission(
                    origin.clone(),
                    kind,
                    PermissionState::Ask,
                ));
            if let Some(storage) = &self.storage
                && let Err(error) =
                    storage.save_permission(origin.clone(), kind, PermissionState::Ask)
            {
                self.configuration_issue = Some(error);
            }
        }
    }
}

/// Every installed font family, sorted and without duplicates.
/// Whether `haystack` contains the already-lowercased `needle`, allocating only for non-ASCII
/// text since the font picker runs this over every installed family each frame.
fn contains_ignoring_case(haystack: &str, needle: &str) -> bool {
    if haystack.is_ascii() && needle.is_ascii() {
        haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        haystack.to_lowercase().contains(needle)
    }
}

/// Opens a file in its default app, or a folder in the file manager.
pub(super) fn open_path(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(target_os = "linux")]
    let result = {
        // Configuration files should open in the user's editor. VISUAL is the conventional
        // full-screen editor override, with EDITOR as the usual fallback. Keep xdg-open for
        // folders and when neither variable is configured.
        let editor = path
            .is_file()
            .then(|| std::env::var_os("VISUAL").or_else(|| std::env::var_os("EDITOR")))
            .flatten();
        if let Some(editor) = editor {
            let editor = editor.to_string_lossy();
            let mut parts = editor.split_whitespace();
            if let Some(program) = parts.next() {
                let mut command = std::process::Command::new(program);
                command.args(parts).arg(path).spawn()
            } else {
                std::process::Command::new("xdg-open").arg(path).spawn()
            }
        } else {
            std::process::Command::new("xdg-open").arg(path).spawn()
        }
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let result: std::io::Result<std::process::Child> = {
        let _ = path;
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Opening files is not supported on this platform",
        ))
    };
    result.map(|mut child| {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    })
}
