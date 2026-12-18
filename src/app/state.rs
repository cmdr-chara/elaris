// SPDX-License-Identifier: GPL-3.0-only

//! The `AppState` struct: the state each Rune window holds, and the record of recently closed tabs.

#[cfg(elaris_ui = "linux")]
use super::LinuxTitlebar;
use super::MiniStart;
use super::clear_data;
use super::downloads_page::DownloadsPage;
use super::extensions::ExtensionsPage;
use super::history::HistoryPage;
use super::omnibox_actions::SuggestionCacheKey;
use super::tabs;
use super::task_manager::TaskManagerPage;
use crate::browser::Browser;
use crate::omnibox;
use crate::storage::Storage;
use crate::tab::{FolderId, Tab, TabId, TabSection};
use crate::ui::SidebarState;
use elaris_core::permissions::PermissionStore;
use elaris_core::settings::Settings;
use elaris_session::Session;
use elaris_ui::{PointerPress, TextEdit};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// The window's title when the page has none.
pub(crate) const APP_NAME: &str = "Elaris";
pub(super) const RECENTLY_CLOSED_LIMIT: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecentlyClosedTab {
    pub(super) url: String,
    pub(super) title: String,
    pub(super) section: TabSection,
    pub(super) pinned_page: Option<elaris_session::PinnedPage>,
    pub(super) custom_title: Option<String>,
    /// Reopening puts the tab back in this folder when it is still open in the same section.
    pub(super) folder: Option<FolderId>,
    pub(super) space: elaris_session::spaces::SpaceId,
    /// Position among siblings, counting folders (even empty ones).
    pub(super) slot: usize,
    /// Set once this entry is reopened. Clones share it, so a folder's Undo can tell which of
    /// its tabs came back already and which entry in the list is its own.
    pub(super) reopened: Rc<Cell<bool>>,
    /// When it joined the list; newer entries count higher. A folder's Undo merges entries
    /// back by it.
    pub(super) order: u64,
}

/// Entries folder closes pushed out of the list, shared by the Undo toasts that may give them
/// back, so it goes once they do.
pub(super) type ClosedOverflow = Rc<RefCell<Vec<RecentlyClosedTab>>>;

impl RecentlyClosedTab {
    pub(super) fn from_tab(tab: &Tab, browser: &Browser) -> Self {
        use crate::browser::folders::Node;
        let space = if tab.section() == TabSection::Favourite {
            browser.active_space()
        } else {
            tab.space()
        };
        let slot = if tab.section() == TabSection::Favourite {
            browser.index_in_section(tab.id())
        } else {
            tab.folder()
                .and_then(|id| browser.folder(id))
                .map_or_else(
                    || browser.space_root(tab.section(), space),
                    |folder| &folder.children[..],
                )
                .iter()
                .position(|node| *node == Node::Tab(tab.id()))
        }
        .unwrap_or(usize::MAX);
        Self {
            space,
            slot,
            url: tab.url.clone(),
            title: tab.title.clone(),
            section: tab.section(),
            pinned_page: tab.pinned_page().cloned(),
            custom_title: tab.custom_title().map(str::to_owned),
            folder: tab.folder(),
            reopened: Rc::default(),
            order: 0,
        }
    }

    /// Whether `other` is a clone of this very entry, not just one that looks the same.
    pub(super) fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.reopened, &other.reopened)
    }
}

/// A temporary ripple, anchored to an opted-in interactable's press point.
pub(crate) struct PressRipple {
    pub(crate) key: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) radius: f32,
    pub(crate) scale: f32,
    pub(crate) opacity: f32,
    pub(crate) id: u64,
    pub(crate) started: f64,
    pub(crate) until: f64,
}

/// State for one Rune window. Its Browser owns its tabs; process services are shared separately.
pub(crate) struct AppState {
    pub(crate) window_id: u64,
    pub(crate) omnibox: omnibox::State,
    pub(super) bookmark_hint_cache: RefCell<Option<(u64, Rc<[omnibox::BookmarkHint]>)>>,
    /// The last omnibox suggestions, with every input they were computed from, so a frame that
    /// changed none of them reuses the result instead of recomputing it.
    pub(crate) suggestion_cache: RefCell<Option<(SuggestionCacheKey, Rc<[omnibox::Suggestion]>)>>,
    /// The open Clear Browsing Data dialog.
    pub(crate) clear_data: Option<clear_data::ClearDataDialog>,
    /// The result of the last Clear Browsing Data request.
    pub(crate) clear_data_status: Option<String>,
    /// Whether the history store still needs to confirm a Clear Browsing Data request.
    pub(crate) clear_data_pending: bool,
    /// The content-blocking dialog currently open in Settings.
    pub(crate) content_blocking_dialog: Option<super::ContentBlockingDialog>,
    /// Validation or import error shown in the content-blocking dialog.
    pub(crate) content_blocking_error: Option<String>,
    /// A selected filter list being read away from the UI thread.
    pub(crate) filter_file_import: elaris_ui::Latest<Result<(String, String), String>>,
    /// Draft URL for a custom filter subscription.
    pub(crate) content_blocking_url: TextEdit,
    /// Draft custom content-blocking rules.
    pub(crate) custom_content_blocker_filters: TextEdit,
    /// Custom subscriptions and imported lists saved in Ladybird's profile.
    pub(crate) custom_content_blocker_lists: Vec<crate::engine::CustomContentBlockerList>,
    /// Parses a proposed ruleset with Ladybird's bundled parser off the UI thread.
    pub(crate) custom_filter_validation: elaris_ui::Latest<(String, Result<(), String>)>,
    /// Clock guards for website permission prompts and fullscreen.
    pub(crate) page_guards: crate::ui::permission_prompt::Guards,
    pub(super) fullscreen: super::fullscreen::PageFullscreen,
    /// Whether the floating Find in Page bar is mounted.
    pub(crate) find_open: bool,
    pub(crate) tab_switcher: Option<crate::ui::tab_switcher::Switcher>,
    /// The active tab's find input. Each tab separately remembers its last query.
    pub(crate) find_input: TextEdit,
    /// The font family the interface was last given, so a change applies once.
    pub(crate) applied_font: Option<String>,
    /// The tab whose query currently backs the floating bar.
    pub(crate) find_tab: Option<TabId>,
    /// The tab the omnibox's state belongs to; see `sync_omnibox_tab`.
    pub(crate) omnibox_tab: Option<TabId>,
    /// Identifies asynchronous selected-text reads so previous tabs cannot seed this query.
    pub(super) find_selection_request: u64,
    pub(crate) settings: Settings,
    /// The settings, permissions and downloads this window shares with its profile's other windows.
    pub(crate) shared: std::sync::Arc<crate::profiles::ProfileShared>,
    /// Keeps the profile's storage open while this window exists.
    pub(super) _profile: Option<std::sync::Arc<crate::profiles::ProfileServices>>,
    /// Last revision of the profile's settings copied into this window.
    pub(super) shared_settings_revision: u64,
    /// Last revision of the profile's permissions copied into this window.
    pub(super) shared_permissions_revision: u64,
    /// The last measured size of the persistent web profile and browsing history.
    pub(crate) browsing_data_size_bytes: Option<u64>,
    /// When the active privacy settings page should request another size measurement.
    pub(super) browsing_data_refresh_at: f64,
    /// Why the last submitted query could not be opened, until the next is.
    pub(crate) address_error: Option<String>,
    pub(crate) browser: Browser,
    pub(super) load_progress_before: Vec<crate::tab::LoadProgress>,
    /// Whether the downloads panel is open.
    pub(crate) downloads_open: bool,
    pub(crate) feedback: super::feedback::Feedback,
    /// Whether the keyboard shortcut cheatsheet is open.
    pub(crate) shortcut_cheatsheet_open: bool,
    /// Selected action in the shortcut cheatsheet.
    pub(crate) shortcut_cheatsheet_selected: usize,
    /// The sidebar's recent-downloads shelf: what holds it on screen.
    pub(crate) downloads_shelf: crate::ui::DownloadsShelf,
    /// Whether the site controls popover is mounted.
    pub(crate) site_permissions_open: bool,
    /// Bounds of the site controls button in screen points for the native popover.
    #[cfg(elaris_ui = "macos")]
    pub(crate) site_controls_anchor: Option<[f32; 4]>,
    /// The Customize popover, while open.
    pub(crate) customize: Option<crate::ui::customize::Customize>,
    /// Customize Toolbar, while the page area shows its workbench.
    pub(crate) toolbar_customize: Option<crate::ui::toolbar::Customizing>,
    /// RGB or hex value being entered in the Customize popover.
    pub(crate) customize_color_input: TextEdit,
    /// The page currently shown inside the site controls popover.
    pub(crate) site_controls_page: crate::site_controls::SiteControlsPage,
    /// The site action showing its confirmation, and when it returns to its glyph on the window clock.
    pub(crate) site_action_done: Option<(crate::site_controls::SiteControlAction, f64)>,
    /// Per-origin permission choices loaded from config.toml.
    pub(crate) permission_store: PermissionStore,
    pub(crate) page_menu: crate::ui::PageMenuState,
    /// Prepares images the window copies off the UI thread, waking it when one is ready.
    pub(crate) images: elaris_ui::ImageCache,
    /// An image Copy Image asked for, copied once Rune has prepared it.
    pub(crate) copying_image: Option<elaris_ui::Image>,
    pub(crate) form_picker: Option<crate::ui::form_picker::ActivePicker>,
    /// Last host preference, sampled at the window root for callbacks between frames.
    pub(crate) system_reduced_motion: Cell<bool>,
    pub(crate) sidebar: SidebarState,
    pub(crate) hover_highlight: Option<crate::ui::components::hover_highlight::Target>,
    /// The animated icon under the pointer, which plays its motion glyph.
    pub(crate) animated_icon_hover: Option<String>,
    /// The icon whose pointer press is currently held.
    pub(crate) animated_icon_pressed: Option<String>,
    /// Motion glyphs stay mounted until their current SMIL run has finished.
    pub(crate) animated_icon_runs: HashMap<String, crate::ui::components::animated_icon::Run>,
    pub(crate) animated_icon_sequence: u64,
    /// A pointer row and deadline; waits for pointer-driven focus changes to commit first.
    pub(crate) context_menu_hover: Option<(String, f64)>,
    pub(crate) context_menu_highlight: Option<String>,
    /// The menu key and row index for the open in-window submenu.
    pub(crate) open_menu_submenu: Option<(String, usize)>,
    /// The menu row focus was last seen on, so polls only follow focus changes.
    pub(crate) context_menu_focus: Option<String>,
    pub(crate) split_rect: [f32; 4],
    pub(crate) peek_presentation: crate::ui::peek::Presentation,
    pub(crate) split_preview: Option<crate::ui::viewport::DropPreview>,
    /// The split pane whose handle shows, the pointer being near its top.
    pub(crate) pane_grip: Option<usize>,
    /// Whether the focused pane's handle shows after focus moved to it.
    pub(crate) pane_handle: crate::ui::viewport::PaneHandle,
    /// The tab whose split pane menu is open.
    pub(crate) pane_menu: Option<TabId>,
    pub(crate) pane_drag: Option<crate::ui::viewport::PaneDrag>,
    /// Where the card of a dragged pane sits in the window, moved without rebuilding the view.
    pub(crate) pane_drag_card: elaris_ui::Live<[f32; 2]>,
    pub(crate) split_selection: usize,
    /// Tabs picked with Ctrl-click (Cmd-click on macOS), cleared by the next plain activation.
    pub(crate) tab_selection: Vec<TabId>,
    pub(crate) tab_drag: crate::ui::TabDragState,
    /// The category a native page with side navigation shows; its first when unset.
    /// The query typed into Settings' search field.
    pub(crate) settings_search: TextEdit,
    /// The host filter above Settings' list of saved site settings.
    pub(crate) site_filter: TextEdit,
    pub(crate) spaces_ui: super::space_actions::SpaceUi,
    pub(crate) profile_editor: bool,
    pub(crate) profile_picker_open: bool,
    pub(crate) profile_target: Option<elaris_core::context::ProfileId>,
    pub(crate) profile_color: Option<String>,
    pub(crate) profile_icon: Option<String>,
    pub(crate) profile_actions_menu: Option<elaris_core::context::ProfileId>,
    pub(crate) profile_name: TextEdit,
    /// The profile whose deletion the settings page is asking to confirm.
    pub(crate) profile_delete_confirm: Option<elaris_core::context::ProfileId>,
    /// The profiles as last read, for the switcher and the window's own identity. Reading them is
    /// a read of the registry file and opens no profile.
    pub(crate) profile_directory: Vec<elaris_core::profiles::ProfileInfo>,
    pub(super) profile_directory_revision: u64,
    /// Why the last profile operation failed, until the next one.
    pub(crate) profile_error: Option<String>,
    /// The filter above Settings' list of keyboard shortcuts.
    pub(crate) shortcut_filter: TextEdit,
    /// Settings is asking whether to put every setting back to its default.
    pub(crate) settings_reset_confirm: bool,
    /// The row a Settings search result opened, and when its highlight ends.
    pub(crate) settings_highlight: Option<(String, f64)>,
    /// Active ripples for interactables that opt into the shared press feedback.
    pub(crate) press_ripples: Vec<PressRipple>,
    pub(crate) press_ripple_id: u64,
    /// Stable key of the one expanded dropdown in this window.
    pub(crate) open_dropdown: Option<&'static str>,
    /// A deferred platform result belongs to one opening, not just a widget's stable key.
    pub(super) dropdown_generation: u64,
    /// The interface font picker search text, and the installed families it lists,
    /// read from the system the first time it opens.
    pub(crate) font_search: TextEdit,
    pub(crate) installed_fonts: Vec<String>,
    /// The search text of a long "Move to" folder list in the sidebar menu.
    pub(crate) folder_move_search: TextEdit,
    /// The window frame setting changed and applies the next time Elaris opens.
    #[cfg(elaris_ui = "linux")]
    pub(crate) restart_notice: bool,
    /// Linux asks before the last window closes with tabs open; macOS uses its native quit alert.
    pub(crate) quit_confirmation: bool,
    #[cfg(elaris_ui = "linux")]
    pub(crate) titlebar: LinuxTitlebar,
    pub(super) storage: Option<std::sync::Arc<Storage>>,
    pub(super) workers_started: bool,
    #[cfg(any(
        all(feature = "update-preview", debug_assertions),
        all(target_os = "linux", feature = "linux-updates"),
        all(target_os = "macos", feature = "sparkle")
    ))]
    pub(super) update_revision: u64,
    pub(crate) update_outline_trim: elaris_ui::Live<[f32; 2]>,
    /// Whether this window was closed before the application shut down.
    pub(super) window_was_closed: bool,
    pub(super) pending_detach: bool,
    pub(super) merged_away: bool,
    /// Browser revision represented by `last_saved_session`.
    pub(super) saved_session_revision: u64,
    /// Whether this is a compact single-page window rather than a full browser window.
    pub(super) mini: bool,
    /// What a mini window opens as soon as it can.
    pub(super) mini_start: Option<MiniStart>,
    #[cfg(feature = "ladybird-bridge")]
    pub(super) profile_dir: Option<PathBuf>,
    pub(super) config_file: Option<PathBuf>,
    pub(super) default_download_directory: PathBuf,
    pub(super) download_directory_override: Option<PathBuf>,
    pub(crate) configuration_issue: Option<String>,
    /// Whether Elaris is the default web browser, as last read from the system.
    pub(crate) default_browser: Option<bool>,
    /// Why the last request to become the default browser failed, until the next request.
    pub(crate) default_browser_error: Option<String>,
    #[cfg(feature = "ladybird-bridge")]
    pub(super) storage_error: Option<String>,
    pub(super) last_saved_session: Option<Session>,
    pub(super) restored_windows: Vec<Session>,
    pub(super) history_revision: u64,
    pub(crate) history_page: HistoryPage,
    pub(crate) downloads_page: DownloadsPage,
    pub(crate) task_manager: TaskManagerPage,
    pub(crate) extensions_page: ExtensionsPage,
    pub(crate) memory_saver: super::memory_saver::MemorySaverState,
    /// Whether this window was last visible and active for page rendering.
    pub(super) window_active: Option<bool>,
    pub(crate) search_engine_form: super::search_engines::SearchEngineForm,
    pub(crate) keyword_form: super::search_engines::KeywordForm,
    pub(crate) shortcut_recorder: super::keyboard::ShortcutRecorder,
    /// The page title the window shows.
    pub(super) window_title: Option<String>,
    pub(crate) zoom_menu: Option<TabId>,
    /// The tab whose translate menu is open in the address field.
    pub(crate) translate_menu: Option<TabId>,
    pub(crate) bookmarks: super::bookmarks::BookmarksState,
    /// Importing bookmarks from other browsers, and the page that offers it.
    pub(crate) bookmark_import: super::bookmark_import::BookmarkImport,
    /// The profile's Passport and its dialogs.
    pub(crate) passport: super::passport::PassportState,
    /// The tab whose zoom chip shows, and the clock time it hides.
    pub(crate) zoom_chip: Option<(TabId, f64)>,
    /// The toasts on screen, shown over the window.
    pub(crate) toasts: crate::toast::Toasts,
    /// The pinned tab or favourite the close shortcut last asked about, and the toast asking.
    pub(crate) close_prompt: Option<(TabId, u64)>,
    /// The notice that pages are painted on the CPU has already appeared in this window.
    pub(crate) cpu_notice_shown: bool,
    pub(crate) navigation_menu: Option<(TabId, PointerPress)>,
    pub(crate) reload_menu: Option<(TabId, PointerPress)>,
    pub(super) context_menu: Option<(Option<TabId>, PointerPress)>,
    /// The folder the open sidebar menu is for.
    pub(super) context_folder: Option<FolderId>,
    /// The folder whose icon and colour picker is open, and where its menu was opened.
    pub(super) folder_style_picker: Option<(FolderId, PointerPress)>,
    /// The folder Delete Folder is asking about.
    pub(crate) folder_close_prompt: Option<FolderId>,
    /// The prompt's Don't Ask Again box is ticked.
    pub(crate) folder_close_dont_ask: bool,
    /// The Undo toasts for folders that just closed, shown once a `Tx` is at hand.
    pub(crate) folder_closed_toasts: Vec<crate::toast::Toast>,
    /// The folder whose name field is open in the sidebar, editing `folder_name_input`.
    pub(crate) renaming_folder: Option<FolderId>,
    pub(crate) folder_name_input: TextEdit,
    /// The tab whose name field is open, editing `tab_name_input` from `tab_name_start`.
    pub(crate) renaming_tab: Option<TabId>,
    pub(crate) tab_name_input: TextEdit,
    pub(crate) tab_name_start: String,
    /// Window-local layout metadata, never part of a saved session.
    pub(super) closed_layouts: Vec<super::tab_rescue::ClosedLayout>,
    pub(super) recently_closed: Vec<RecentlyClosedTab>,
    pub(super) closed_overflow: std::rc::Weak<RefCell<Vec<RecentlyClosedTab>>>,
    /// The order the next entry in `recently_closed` gets.
    pub(super) next_closed_order: u64,
    /// Pending unload checks. Each holds its own tabs, so a page asking on one tab never blocks
    /// an action on another.
    pub(super) closing_tabs: Vec<tabs::ClosingTabs>,
}

impl AppState {
    pub(crate) fn reduced_motion(&self) -> bool {
        self.settings.reduce_motion || self.system_reduced_motion.get()
    }

    pub(crate) fn open_keyed_dropdown(&mut self, key: &'static str) -> u64 {
        self.dropdown_generation = self.dropdown_generation.wrapping_add(1);
        self.open_dropdown = Some(key);
        self.dropdown_generation
    }

    pub(crate) fn finish_keyed_dropdown(&mut self, key: &'static str, generation: u64) -> bool {
        self.dropdown_generation == generation
            && self
                .open_dropdown
                .take_if(|current| *current == key)
                .is_some()
    }
}

impl Default for AppState {
    fn default() -> Self {
        // The first argument Rune leaves alone is a page to open.
        Self::new(elaris_ui::extra_args().first().map(String::as_str))
    }
}
