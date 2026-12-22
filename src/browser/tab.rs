// SPDX-License-Identifier: GPL-3.0-only

//! A tab: its stable identity, what the interface shows about its page, and what the engine was
//! last told about it. The browser owns every tab and is the only one to change them.

use crate::engine::{Surface, TabUpdate, Thumbnail};
use elaris_core::permissions::{PermissionKind, PermissionState, PermissionStore};
use elaris_core::settings::SiteForceDark;
pub(crate) use elaris_session::find::FindState;
use elaris_session::internal::InternalRoute;
use elaris_session::spaces::SpaceId;
pub(crate) use elaris_session::tabs::{FolderId, TabId, TabSection};
use elaris_ui::Pixels;
use std::sync::OnceLock;

/// How far and how fast scrolling must go to fold the floating toolbar. Returning takes more
/// than shrinking, and a change holds for a while, so a bounce at the end of a scroll or a
/// wavering trackpad cannot make the toolbar flicker.
pub(crate) struct ToolbarScroll {
    pub(crate) shrink_after: f32,
    pub(crate) return_after: f32,
    pub(crate) hold: std::time::Duration,
}

/// How the floating compact toolbar follows a tab's scrolling: it shrinks as the page scrolls
/// down, and comes back when the page scrolls up or the pointer reaches it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ToolbarFold {
    pub(crate) shrunk: bool,
    pub(crate) hovered: bool,
    /// Net scrolling since the direction last changed, in points; positive moves content down.
    run: f32,
    /// When scrolling last shrank or returned the toolbar.
    changed: Option<std::time::Instant>,
}

impl ToolbarFold {
    /// Follows a wheel step at `now`. Whether the toolbar's layout changed.
    pub(crate) fn scrolled(
        &mut self,
        dy: f32,
        rules: &ToolbarScroll,
        now: std::time::Instant,
    ) -> bool {
        if dy == 0.0 {
            return false;
        }
        if self.run.signum() != dy.signum() {
            self.run = 0.0;
        }
        self.run += dy;
        let held = self
            .changed
            .is_some_and(|at| now.saturating_duration_since(at) < rules.hold);
        if held {
            return false;
        }
        if self.run <= -rules.shrink_after && !self.shrunk {
            self.shrunk = true;
        } else if self.run >= rules.return_after && self.shrunk {
            self.shrunk = false;
        } else {
            return false;
        }
        self.changed = Some(now);
        self.run = 0.0;
        true
    }

    /// The page is back at its top, as after a navigation or a jump to the start.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            hovered: self.hovered,
            ..Self::default()
        };
    }
}

#[derive(Debug)]
pub(crate) struct TabExtensionButton {
    pub(crate) serial: u64,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) enabled: bool,
    pub(crate) icon: Option<Pixels>,
}

impl PartialEq for TabExtensionButton {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial
            && self.id == other.id
            && self.name == other.name
            && self.enabled == other.enabled
            && self.icon.as_ref().map(Pixels::signature)
                == other.icon.as_ref().map(Pixels::signature)
    }
}

impl Eq for TabExtensionButton {}

pub(crate) struct ExtensionReview {
    pub(crate) visit: u64,
    pub(crate) pending: usize,
    pub(crate) packages: std::collections::VecDeque<std::path::PathBuf>,
    pub(crate) download: Option<tempfile::TempPath>,
    pub(crate) prompts: std::collections::VecDeque<elaris::ladybird::ExtensionPrompt>,
}

impl Default for ExtensionReview {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_VISIT: AtomicU64 = AtomicU64::new(1);
        Self {
            visit: NEXT_VISIT.fetch_add(1, Ordering::Relaxed),
            pending: 0,
            packages: Default::default(),
            download: None,
            prompts: Default::default(),
        }
    }
}

pub(crate) struct Tab {
    id: TabId,
    section: TabSection,
    /// The space a pinned or regular tab belongs to. Favourites belong to every space.
    space: SpaceId,
    /// The window folder holding the tab. [`crate::browser::Browser`] keeps each folder's tabs
    /// one unbroken run of pinned or regular tabs.
    folder: Option<FolderId>,
    /// Where a favourite or pinned tab was pinned, which resetting it goes back to. Only
    /// favourites and pinned tabs have one.
    pinned_page: Option<elaris_session::PinnedPage>,
    /// The browser asked to load the pinned page, so the next commit is where it lands.
    awaiting_pinned_landing: bool,
    /// The page's address, once Ladybird has committed it; the address asked for until then.
    pub(crate) url: String,
    /// Last top-level URL Ladybird confirmed as committed.
    pub(crate) committed_url: String,
    /// The page's own title, which history, bookmarks and the session keep.
    pub(crate) title: String,
    /// The name the user gave the tab, shown in place of `title`. Navigating keeps it.
    custom_title: Option<String>,
    pub(crate) loading: bool,
    pub(crate) load_progress: LoadProgress,
    pub(crate) ime_caret: Option<[i32; 4]>,
    pub(crate) hovered_link: String,
    pub(crate) toolbar_fold: ToolbarFold,
    /// Whether the hovered-link bubble has moved to the right to stay clear of the pointer.
    pub(crate) hovered_link_right: bool,
    pub(crate) tooltip: String,
    pub(crate) page_cursor: elaris_ui::Cursor,
    pub(crate) page_dialog: Option<PageDialog>,
    pub(crate) permission_prompt: Option<elaris::engine_api::PermissionPrompt>,
    /// Read-back for the open private Site Control Centre, never written to storage.
    pub(crate) private_site_permissions: Option<[PermissionState; PermissionKind::ALL.len()]>,
    /// Read-back for the private site's temporary force-dark choice.
    pub(crate) private_site_force_dark: SiteForceDark,
    pub(crate) external_url: Option<elaris::engine_api::ExternalUrl>,
    /// The step of a site's passkey ceremony that waits for the user.
    pub(crate) passkey: Option<crate::passkey::PasskeyState>,
    /// Accessibility reports not yet applied; the browser applies them with the page zoom.
    pub(crate) accessibility_events: Vec<elaris::engine_api::AccessibilityEvent>,
    pub(crate) accessibility: crate::page_accessibility::PageAccessibility,
    /// Whether the page shows in fullscreen.
    pub(crate) web_fullscreen: bool,
    /// The fullscreen state the page is laying out for, while its old layout still shows.
    pub(crate) fullscreen_change: Option<bool>,
    pub(crate) playing_audio: bool,
    pub(crate) playback: Option<elaris::engine_api::Playback>,
    pub(crate) artwork: Option<Pixels>,
    /// The user muted the tab. The engine forgets it with the view, so each new view gets it again.
    pub(crate) muted: bool,
    /// The page's process crashed or ran out of memory; a reload recovers it.
    pub(crate) crash: Option<elaris::engine_api::Crash>,
    /// When a crash last reloaded this page by itself, so a page that keeps crashing isn't
    /// reloaded in a loop.
    pub(crate) crash_reloaded: Option<std::time::Instant>,
    /// What the page can be translated into.
    pub(crate) translation: elaris::engine_api::Translation,
    /// Memory Saver closed the page's view; it loads again when next shown.
    pub(crate) asleep: bool,
    /// Why Ladybird last kept the tab loaded when asked to put it to sleep, until it is next shown.
    pub(crate) kept_awake: Vec<elaris_memory_saver::AwakeReason>,
    /// When the tab was last shown, from which Memory Saver judges how idle it is.
    pub(crate) last_seen: std::time::Instant,
    pub(crate) permissions_in_use: [bool; PermissionKind::ALL.len()],
    pub(crate) awaiting_close: bool,
    pub(crate) favicon: Option<Pixels>,
    pub(crate) extensions: Option<Vec<std::sync::Arc<TabExtensionButton>>>,
    pub(crate) extension_prompt: Option<elaris::ladybird::ExtensionPrompt>,
    pub(crate) extension_review: Option<Box<ExtensionReview>>,
    greyscale_favicon: OnceLock<Pixels>,
    pub(crate) dark_favicon_mask: bool,
    pub(crate) favicon_data: Option<std::sync::Arc<elaris_session::SessionFavicon>>,
    pub(crate) error: Option<String>,
    pub(crate) internal: Option<InternalRoute>,
    /// The internal pages this tab has shown, so Back and Forward work between them. Web pages
    /// keep their history in the engine instead.
    internal_trail: Trail,
    /// What the engine last said Back and Forward can do. Kept apart from `can_go_back` and
    /// `can_go_forward`, which also count the internal pages around the website; see
    /// [`Tab::sync_history`].
    web_history: (bool, bool),
    /// Whether the omnibox is showing on this tab, so it is there again when the tab is. Only a
    /// tab with no address to edit keeps it; a New Tab starts with it showing.
    pub(crate) omnibox_open: bool,
    pub(crate) zoom_override: Option<u16>,
    pub(crate) navigation_items: Vec<elaris::engine_api::NavigationItem>,
    pub(crate) navigation_request: u64,
    pub(crate) can_go_back: bool,
    pub(crate) link_source: Option<TabId>,
    pub(crate) can_go_forward: bool,
    /// The query and latest acknowledged Ladybird result for this tab.
    pub(crate) find: FindState,
    /// Where the engine shows the page's frames, which the viewport scales to its bounds.
    pub(crate) surface: Surface,
    /// Weak handle to the engine's last cached preview, scoped to this surface.
    pub(crate) thumbnail: Option<Thumbnail>,
    /// Old page updates are ignored until the engine confirms it has closed this view.
    pub(crate) pending_view_reset: Option<u64>,
    pub(crate) engine: Applied,
}

/// What the engine was last told about the tab, so the browser sends only what changed.
#[derive(Default)]
pub(crate) struct Applied {
    /// Whether the engine has a view for this tab.
    pub(crate) opened: bool,
    /// The first page, held until the view can lay it out at its real size.
    pub(crate) pending_load: Option<String>,
    /// Restored background tabs wait until selected before their first layout and load.
    pub(crate) deferred_load: bool,
    /// The device-pixel size and scale the view was last given.
    pub(crate) viewport: Option<(i32, i32, f64)>,
    /// A fullscreen request needs a resize reply even when the viewport stays the same.
    pub(crate) fullscreen_resize_pending: bool,
    /// The logical page size before fullscreen, restored at the current display scale.
    pub(crate) windowed: Option<[f32; 2]>,
    pub(crate) focused: bool,
    /// Views start visible.
    pub(crate) hidden: bool,
    /// The Compositor shows the view's frames in a layer of its own (`ViewCommand::HostLayer`).
    pub(crate) hosted: bool,
    /// The surface's frame count at the last poll.
    pub(crate) frames: u64,
    /// Asked to sleep, and waiting for Ladybird's answer.
    pub(crate) sleep_requested: bool,
    /// The user asked for this sleep while Memory Saver's request was out, so it sleeps even if
    /// Ladybird keeps it awake.
    pub(crate) force_sleep: bool,
    /// The first page is a sleeping tab's, whose history Ladybird restores.
    pub(crate) restore: bool,
}

pub(crate) struct PageDialog {
    pub(crate) request: elaris::engine_api::PageDialog,
    pub(crate) response: elaris_ui::TextEdit,
}

impl Tab {
    pub(crate) fn new(id: TabId, url: String) -> Self {
        let mut tab = Self::base(id, url);
        tab.committed_url = "about:blank".into();
        tab.engine.pending_load = Some(tab.url.clone());
        tab
    }

    pub(crate) fn new_internal(id: TabId, route: InternalRoute) -> Self {
        let mut tab = Self::base(id, route.address());
        tab.show_route(route.clone());
        tab.omnibox_open = route.is_new_tab();
        tab.internal_trail = Trail::new(route);
        tab.sync_history();
        tab
    }

    /// Shows `route` on a tab that is already showing an internal page, so Back returns to the
    /// page it replaces. The tab keeps its other state: mute, zoom, section and the like.
    pub(crate) fn push_route(&mut self, route: InternalRoute) {
        self.omnibox_open = route.is_new_tab();
        self.internal_trail.push(route.clone());
        self.show_route(route);
        self.sync_history();
    }

    /// Shows `route` in place of the current page, so Back skips the page it replaced. For
    /// changes within a page, such as typing in its filter.
    pub(crate) fn replace_route(&mut self, route: InternalRoute) {
        self.internal_trail.replace(route.clone());
        self.show_route(route);
    }

    pub(crate) fn history_route(&self, steps: isize) -> Option<&InternalRoute> {
        let trail = &self.internal_trail;
        trail.routes.get(trail.index.checked_add_signed(steps)?)
    }

    /// Moves `steps` through the internal pages shown here; false when there is nowhere to go.
    pub(crate) fn step_route(&mut self, steps: isize) -> bool {
        let Some(route) = self.internal_trail.step(steps) else {
            return false;
        };
        self.show_route(route);
        self.sync_history();
        true
    }

    fn show_route(&mut self, route: InternalRoute) {
        self.url = route.address();
        self.title = route.title().to_owned();
        self.internal = Some(route);
    }

    /// Works out what Back and Forward can do. On an internal page that is the trail; on a website
    /// it is the engine's answer, plus Back to the internal page the tab came from once the
    /// engine has no earlier entry. Ladybird's entries are never copied, only these boundaries.
    fn sync_history(&mut self) {
        let (web_back, web_forward) = self.web_history;
        let (trail_back, trail_forward) = self.internal_trail.can_step();
        (self.can_go_back, self.can_go_forward) = if self.internal.is_some() {
            (
                trail_back,
                trail_forward || self.internal_trail.web_forward.is_some(),
            )
        } else {
            (web_back || !self.internal_trail.is_empty(), web_forward)
        };
    }

    /// The tab is on a website whose earliest entry follows an internal page, so Back returns to
    /// that page rather than asking the engine.
    pub(crate) fn backs_into_internal(&self) -> bool {
        self.internal.is_none() && !self.web_history.0 && !self.internal_trail.is_empty()
    }

    /// Notes that the tab shows a website (set `internal` to none first), which follows the internal pages shown so far and
    /// replaces any website Forward would have returned to.
    pub(crate) fn leave_for_web(&mut self) {
        self.internal_trail.web_forward = None;
        self.web_history = (false, false);
        self.internal_trail.truncate_forward();
        self.sync_history();
    }

    /// The website to load when Forward leaves the last internal page, if the tab came from one.
    pub(crate) fn take_web_forward(&mut self) -> Option<String> {
        let at_end = !self.internal_trail.can_step().1;
        at_end
            .then(|| self.internal_trail.web_forward.take())
            .flatten()
    }

    /// The internal page a website's first entry follows, and the website to return to with
    /// Forward.
    pub(crate) fn return_to_internal(&mut self) -> Option<(InternalRoute, Trail)> {
        let route = self.internal_trail.current()?.clone();
        let mut trail = std::mem::take(&mut self.internal_trail);
        trail.web_forward = Some(self.url.clone());
        Some((route, trail))
    }

    /// Takes the trail from a tab about to be rebuilt.
    pub(crate) fn take_trail(&mut self) -> Trail {
        std::mem::take(&mut self.internal_trail)
    }

    /// Continues `earlier`'s trail on this freshly built internal tab, with its page as the next
    /// entry.
    pub(crate) fn continue_trail(&mut self, mut earlier: Trail) {
        earlier.web_forward = None;
        if let Some(route) = self.internal.clone() {
            earlier.push(route);
        }
        self.internal_trail = earlier;
        self.sync_history();
    }

    /// Resumes `trail` unchanged on this freshly built internal tab, which shows its current page.
    pub(crate) fn resume_trail(&mut self, trail: Trail) {
        self.internal_trail = trail;
        self.sync_history();
    }

    fn base(id: TabId, url: String) -> Self {
        Self {
            id,
            section: TabSection::Regular,
            space: SpaceId::FIRST,
            folder: None,
            pinned_page: None,
            awaiting_pinned_landing: false,
            url,
            committed_url: String::new(),
            title: String::new(),
            custom_title: None,
            loading: false,
            load_progress: LoadProgress::default(),
            ime_caret: None,
            hovered_link: String::new(),
            toolbar_fold: ToolbarFold::default(),
            hovered_link_right: false,
            tooltip: String::new(),
            page_cursor: elaris_ui::Cursor::Default,
            page_dialog: None,
            permission_prompt: None,
            private_site_permissions: None,
            private_site_force_dark: SiteForceDark::FollowGlobal,
            external_url: None,
            passkey: None,
            accessibility_events: Vec::new(),
            accessibility: Default::default(),
            web_fullscreen: false,
            fullscreen_change: None,
            playing_audio: false,
            playback: None,
            artwork: None,
            muted: false,
            crash: None,
            crash_reloaded: None,
            translation: Default::default(),
            asleep: false,
            kept_awake: Vec::new(),
            last_seen: std::time::Instant::now(),
            permissions_in_use: [false; PermissionKind::ALL.len()],
            awaiting_close: false,
            favicon: None,
            extensions: None,
            extension_prompt: None,
            extension_review: None,
            greyscale_favicon: OnceLock::new(),
            dark_favicon_mask: false,
            favicon_data: None,
            error: None,
            omnibox_open: false,
            internal: None,
            internal_trail: Trail::default(),
            web_history: (false, false),
            zoom_override: None,
            navigation_items: Vec::new(),
            navigation_request: 0,
            can_go_back: false,
            link_source: None,
            can_go_forward: false,
            find: FindState::default(),
            surface: Surface::default(),
            thumbnail: None,
            pending_view_reset: None,
            engine: Default::default(),
        }
    }

    pub(crate) fn is_internal(&self) -> bool {
        self.internal.is_some()
    }

    pub(crate) fn id(&self) -> TabId {
        self.id
    }

    pub(crate) fn section(&self) -> TabSection {
        self.section
    }

    pub(crate) fn space(&self) -> SpaceId {
        self.space
    }

    pub(crate) fn set_space(&mut self, space: SpaceId) {
        self.space = space;
    }

    /// Whether the tab shows while `space` is on screen: favourites always do.
    pub(crate) fn in_space(&self, space: SpaceId) -> bool {
        self.section == TabSection::Favourite || self.space == space
    }

    pub(crate) fn folder(&self) -> Option<FolderId> {
        self.folder
    }

    /// Only [`crate::browser::Browser`]'s placement should call this, so folders stay unbroken.
    pub(crate) fn set_folder(&mut self, folder: Option<FolderId>) {
        self.folder = folder;
    }

    /// Cache a sleeping tab's greyscale favicon without changing its saved favicon.
    pub(crate) fn sleeping_favicon(&self) -> Option<&Pixels> {
        if !self.asleep {
            return None;
        }
        let favicon = self.favicon_data.as_ref()?;
        Some(
            self.greyscale_favicon.get_or_init(|| {
                greyscale_icon(favicon.width, favicon.height, favicon.rgba().to_vec())
            }),
        )
    }

    /// Moves the tab into `section`. A tab entering Favourites or Pinned from the regular list is
    /// pinned on its current page; one going back to the list forgets its pinned page.
    pub(crate) fn set_section(&mut self, section: TabSection) {
        self.section = section;
        if section != TabSection::Regular {
            self.link_source = None;
        }
        if section == TabSection::Regular {
            self.set_pinned_page(None);
        } else if self.pinned_page.is_none() {
            self.pin_current_page();
        }
    }

    /// Makes the page the tab shows now the one it goes back to.
    pub(crate) fn pin_current_page(&mut self) {
        self.set_pinned_page(Some(elaris_session::PinnedPage {
            url: self.url.clone(),
            title: self.title.clone(),
            favicon: self.favicon_data.clone(),
            landing: None,
        }));
    }

    pub(crate) fn pinned_page(&self) -> Option<&elaris_session::PinnedPage> {
        self.pinned_page.as_ref()
    }

    pub(crate) fn set_pinned_page(&mut self, page: Option<elaris_session::PinnedPage>) {
        self.pinned_page = page;
    }

    pub(crate) fn clear_navigation_items(&mut self) -> u64 {
        self.navigation_items = Vec::new();
        self.navigation_request = self.navigation_request.wrapping_add(1);
        self.navigation_request
    }

    /// Notes that the browser asked the view to load `url`. A load of the pinned page lands on
    /// the address the tab commits next, which a server redirect may have changed.
    pub(crate) fn note_load(&mut self, url: &str) {
        self.awaiting_pinned_landing = self
            .pinned_page
            .as_ref()
            .is_some_and(|pinned| same_page(&pinned.url, url));
    }

    /// Whether the tab has moved off its pinned page. Fragments don't count, as in Zen, and nor
    /// does where the site sent the pinned page when it last loaded.
    pub(crate) fn left_pinned_page(&self) -> bool {
        self.pinned_page.as_ref().is_some_and(|pinned| {
            !same_page(&pinned.url, &self.url)
                && pinned
                    .landing
                    .as_deref()
                    .is_none_or(|landing| !same_page(landing, &self.url))
        })
    }

    /// Shows `favicon`, which the session keeps with the tab.
    pub(crate) fn set_favicon(
        &mut self,
        favicon: Option<std::sync::Arc<elaris_session::SessionFavicon>>,
    ) {
        self.greyscale_favicon.take();
        self.dark_favicon_mask = favicon.as_deref().is_some_and(is_dark_mask);
        self.favicon = favicon.as_deref().map(favicon_pixels);
        self.favicon_data = favicon;
    }

    /// The address the address bar shows for this tab: none for a blank tab or an internal page
    /// that hides its route, such as New Tab.
    pub(crate) fn display_address(&self) -> Option<&str> {
        let hidden = self
            .internal
            .as_ref()
            .is_some_and(|route| !route.shows_address());
        (!hidden && !self.url.is_empty() && self.url != "about:blank").then_some(self.url.as_str())
    }

    pub(crate) fn custom_title(&self) -> Option<&str> {
        self.custom_title.as_deref()
    }

    /// Names the tab `name`, or gives it back its page's title when `name` is blank. Returns
    /// whether the name changed.
    pub(crate) fn set_custom_title(&mut self, name: Option<&str>) -> bool {
        let name = name.map(str::trim).filter(|name| !name.is_empty());
        if self.custom_title.as_deref() == name {
            return false;
        }
        self.custom_title = name.map(str::to_owned);
        true
    }

    /// The tab's name as the interface shows it: the user's name for it, else the page's title.
    pub(crate) fn display_title(&self) -> &str {
        self.custom_title.as_deref().unwrap_or(&self.title)
    }

    pub(crate) fn sidebar_title(&self) -> &str {
        let title = self.label();
        if self.custom_title.is_some() || self.title.trim().is_empty() {
            return title;
        }
        let Some((name, site)) = [" - ", " – ", " · "]
            .into_iter()
            .filter_map(|separator| title.rsplit_once(separator))
            .max_by_key(|(name, _)| name.len())
        else {
            return title;
        };
        let domain = match site {
            "Wikipedia" => "wikipedia.org",
            "Figma" => "figma.com",
            "YouTube" => "youtube.com",
            "GitHub" => "github.com",
            "Google Docs" | "Google Sheets" | "Google Slides" => "docs.google.com",
            "Notion" => "notion.so",
            "Stack Overflow" => "stackoverflow.com",
            _ => return title,
        };
        if !name.trim().is_empty()
            && elaris_core::permissions::PermissionStore::host(&self.url).is_some_and(|host| {
                host.strip_suffix(domain)
                    .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('.'))
            })
        {
            name.trim_end()
        } else {
            title
        }
    }

    /// What the sidebar calls the tab: its name, or its site until it has one.
    pub(crate) fn label(&self) -> &str {
        match (self.display_title().trim(), self.url.as_str()) {
            ("", "" | "about:blank") => "New Tab",
            ("", url) => elaris_core::address::compact_address(url),
            (title, _) => title,
        }
    }

    /// Moves the hovered-link bubble to the side away from a pointer in the page's bottom strip,
    /// and reports whether it moved.
    pub(crate) fn dodge_hovered_link(&mut self, [x, y]: [f32; 2], [w, h]: [f32; 2]) -> bool {
        let right = y > h - crate::ui::theme::HOVERED_LINK_DODGE_HEIGHT && x < w / 2.0;
        std::mem::replace(&mut self.hovered_link_right, right) != right
    }

    pub(crate) fn clear_page_hover(&mut self) {
        self.hovered_link_right = false;
        self.hovered_link.clear();
        self.tooltip.clear();
        self.page_cursor = elaris_ui::Cursor::Default;
    }

    pub(crate) fn favicon_matches(&self, favicon: Option<&elaris::engine_api::Favicon>) -> bool {
        match (self.favicon_data.as_deref(), favicon) {
            (None, None) => true,
            (Some(current), Some(next)) => {
                current.width == next.width
                    && current.height == next.height
                    && current.rgba() == next.rgba
            }
            _ => false,
        }
    }

    /// Takes in an engine update and reports whether the window should rebuild.
    /// Whether the page is in fullscreen or on its way there.
    pub(crate) fn wants_fullscreen(&self) -> bool {
        self.fullscreen_change.unwrap_or(self.web_fullscreen)
    }

    pub(crate) fn leave_fullscreen(&mut self) {
        self.web_fullscreen = false;
        self.fullscreen_change = None;
        self.engine.fullscreen_resize_pending = false;
    }

    pub(crate) fn update(&mut self, update: TabUpdate) -> bool {
        match update {
            TabUpdate::FindResult { request_id, result } => {
                return self.find.apply_result(request_id, result);
            }
            TabUpdate::ImeCaret(rect) => {
                return std::mem::replace(&mut self.ime_caret, rect) != rect;
            }
            TabUpdate::FullscreenAsked(active) => {
                if active && !self.web_fullscreen && self.fullscreen_change.is_none() {
                    self.engine.windowed = self.engine.viewport.map(|(width, height, scale)| {
                        [width, height].map(|pixels| (f64::from(pixels) / scale) as f32)
                    });
                }
                self.engine.fullscreen_resize_pending = true;
                self.fullscreen_change = Some(active);
                return false;
            }
            TabUpdate::WebFullscreen(active) => {
                self.engine.fullscreen_resize_pending = false;
                self.fullscreen_change = None;
                return std::mem::replace(&mut self.web_fullscreen, active) != active;
            }
            TabUpdate::PlayingAudio(playing) => {
                return std::mem::replace(&mut self.playing_audio, playing) != playing;
            }
            TabUpdate::Playback(playback) => {
                if playback.is_none() {
                    self.artwork = None;
                }
                self.playback = playback;
            }
            TabUpdate::Artwork(artwork) => {
                self.artwork =
                    artwork.map(|image| Pixels::from_rgba(image.width, image.height, image.rgba));
            }
            TabUpdate::Translation(translation) => self.translation = translation,
            // The browser takes these before they reach a tab.
            TabUpdate::Slept { .. } => return false,
            TabUpdate::Crashed(crash) => {
                self.thumbnail = None;
                self.loading = false;
                self.load_progress = LoadProgress::default();
                self.playing_audio = false;
                self.playback = None;
                self.artwork = None;
                self.crash = crash;
            }
            // The browser's swipe tracking takes these before they reach a tab.
            TabUpdate::WheelResult { .. } => {}
            TabUpdate::RemoteLayer(context_id) => {
                #[cfg(target_os = "macos")]
                if let Some(gpu) = &self.surface.gpu {
                    gpu.show_remote_layer(context_id);
                }
                #[cfg(not(target_os = "macos"))]
                let _ = context_id;
            }
            TabUpdate::PermissionPrompt(prompt) => self.permission_prompt = prompt,
            TabUpdate::PrivateSitePermissions(origin, permissions) => {
                if PermissionStore::origin(&self.committed_url).as_deref() != Some(origin.as_str())
                {
                    return false;
                }
                self.private_site_permissions = Some(permissions);
            }
            TabUpdate::PrivateSiteForceDark(origin, choice) => {
                if PermissionStore::origin(&self.committed_url).as_deref() != Some(origin.as_str())
                {
                    return false;
                }
                self.private_site_force_dark = choice;
            }
            TabUpdate::ExternalUrl(request) => self.external_url = request,
            TabUpdate::Passkey(prompt) => {
                crate::passkey::PasskeyState::apply(&mut self.passkey, prompt)
            }
            TabUpdate::Accessibility(event) => {
                if self.asleep {
                    return false;
                }
                self.accessibility_events.push(event);
            }
            TabUpdate::PermissionUse(kind, visible) => {
                return std::mem::replace(&mut self.permissions_in_use[kind.index()], visible)
                    != visible;
            }
            TabUpdate::PageDialog(dialog) => {
                self.page_dialog = dialog.map(|request| {
                    let mut response = elaris_ui::TextEdit::default();
                    response.replace_text(request.default_text.clone());
                    PageDialog { request, response }
                });
            }
            TabUpdate::HoveredLink(url) => {
                if self.hovered_link == url {
                    return false;
                }
                self.hovered_link = url;
            }
            TabUpdate::Tooltip(text) => {
                let text = if text.chars().any(char::is_control) {
                    text.replace(char::is_control, " ")
                } else {
                    text
                };
                if self.tooltip == text {
                    return false;
                }
                self.tooltip = text;
            }
            TabUpdate::Cursor(name) => {
                use elaris_ui::Cursor;
                let cursor = match name.as_str() {
                    "Hidden" => Cursor::Hidden,
                    "Crosshair" | "Eyedropper" => Cursor::Crosshair,
                    "IBeam" => Cursor::Text,
                    "ResizeHorizontal" | "ResizeColumn" => Cursor::ResizeColumn,
                    "ResizeVertical" | "ResizeRow" => Cursor::ResizeRow,
                    "Hand" => Cursor::Pointer,
                    "OpenHand" => Cursor::Grab,
                    "Drag" | "DragCopy" => Cursor::Grabbing,
                    "Move" => Cursor::Move,
                    "Disallowed" => Cursor::NotAllowed,
                    "Zoom" => Cursor::ZoomIn,
                    _ => Cursor::Default,
                };
                return std::mem::replace(&mut self.page_cursor, cursor) != cursor;
            }
            TabUpdate::Navigation(url) => {
                self.toolbar_fold.reset();
                self.thumbnail = None;
                self.clear_page_hover();
                self.url = url;
                self.error = None;
            }
            TabUpdate::NavigationCommitted(url) => {
                if std::mem::take(&mut self.awaiting_pinned_landing)
                    && let Some(pinned) = &mut self.pinned_page
                {
                    pinned.landing = (!same_page(&pinned.url, &url)).then(|| url.clone());
                }
                self.toolbar_fold.reset();
                self.thumbnail = None;
                self.clear_page_hover();
                self.url.clone_from(&url);
                self.committed_url = url;
                self.load_progress.reach(LoadProgress::COMMITTED);
                self.private_site_permissions = None;
                self.private_site_force_dark = SiteForceDark::FollowGlobal;
                self.error = None;
            }
            TabUpdate::Title(title) => {
                let progress = self.load_progress;
                self.load_progress.reach(LoadProgress::TITLED);
                if self.title == title {
                    return self.load_progress != progress;
                }
                self.title = title;
            }
            TabUpdate::Loading(loading) => {
                let progress = self.load_progress;
                if loading && !self.loading {
                    self.load_progress.start();
                } else if !loading {
                    self.load_progress.finish();
                }
                let changed = self.loading != loading || self.load_progress != progress;
                self.loading = loading;
                return changed;
            }
            TabUpdate::Extension(None) => self.extensions = Some(Vec::new()),
            TabUpdate::Extension(Some(button)) => {
                if let Some(buttons) = &mut self.extensions {
                    buttons.push(std::sync::Arc::new(TabExtensionButton {
                        serial: button.serial,
                        id: button.id,
                        name: button.name,
                        enabled: button.enabled,
                        icon: button
                            .icon
                            .map(|icon| Pixels::from_rgba(icon.width, icon.height, icon.rgba)),
                    }));
                }
            }
            TabUpdate::ExtensionPrompt(prompt) => self.extension_prompt = prompt,
            TabUpdate::Favicon(favicon) => {
                let progress = self.load_progress;
                self.load_progress.reach(LoadProgress::DECORATED);
                if self.favicon_matches(favicon.as_ref()) {
                    return self.load_progress != progress;
                }
                self.set_favicon(favicon.map(|favicon| {
                    std::sync::Arc::new(elaris_session::SessionFavicon::new(
                        favicon.width,
                        favicon.height,
                        favicon.rgba,
                    ))
                }));
            }
            TabUpdate::NavigationItems { request, items } => {
                if request != self.navigation_request {
                    return false;
                }
                self.navigation_items = items;
            }
            TabUpdate::History { back, forward } => {
                if self.web_history == (back, forward) {
                    return false;
                }
                self.web_history = (back, forward);
                self.sync_history();
            }
            TabUpdate::LoadError(_) => {}
            TabUpdate::Error(error) => self.error = Some(error),
        }
        true
    }
}

/// Whether two addresses are the same page, fragments aside.
fn same_page(a: &str, b: &str) -> bool {
    fn page(url: &str) -> &str {
        url.split_once('#').map_or(url, |(page, _)| page)
    }
    page(a) == page(b)
}

pub(crate) fn greyscale_icon(width: u32, height: u32, mut rgba: Vec<u8>) -> Pixels {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(u16::from);
        let grey = ((54 * r + 183 * g + 19 * b + 128) / 256) as u8;
        pixel[..3].fill(grey);
    }
    Pixels::from_rgba(width, height, rgba)
}

fn favicon_pixels(favicon: &elaris_session::SessionFavicon) -> Pixels {
    Pixels::from_shared(favicon.width, favicon.height, favicon.shared_rgba())
}

/// Only near-black marks with a transparent cutout can use the theme's foreground.
/// Check once when the favicon changes, keeping the original bytes for session restore.
fn is_dark_mask(favicon: &elaris_session::SessionFavicon) -> bool {
    let mut transparent = false;
    let mut ink = false;
    for &[r, g, b, a] in favicon.rgba().as_chunks::<4>().0 {
        if a < 32 {
            transparent = true;
            continue;
        }
        let brightest = r.max(g).max(b);
        if brightest > 88 || brightest - r.min(g).min(b) > 32 {
            return false;
        }
        ink = true;
    }
    transparent && ink
}

/// How far the current page load has got. Ladybird reports no byte counts, so each milestone it
/// does report moves the estimate forward.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LoadProgress {
    pub(crate) value: f32,
    /// A load just started: the bar drops back to empty for one frame so it can grow from zero.
    pub(crate) resetting: bool,
}

impl LoadProgress {
    const STARTED: f32 = 0.1;
    const COMMITTED: f32 = 0.35;
    const TITLED: f32 = 0.6;
    const DECORATED: f32 = 0.8;
    /// The furthest the bar creeps before Ladybird says the load is done.
    const CREEP_LIMIT: f32 = 0.92;
    /// How much of the gap to the next milestone the bar creeps across.
    const CREEP_SHARE: f32 = 0.85;

    fn start(&mut self) {
        self.value = Self::STARTED;
        self.resetting = true;
    }

    /// Lets a just-started bar head for its progress, once it has been drawn empty.
    pub(crate) fn release(&mut self) -> bool {
        std::mem::take(&mut self.resetting)
    }

    /// Moves forward to `milestone` during a load; never backwards, and never once it is done.
    fn reach(&mut self, milestone: f32) {
        if self.value > 0.0 && self.value < 1.0 {
            self.value = self.value.max(milestone);
        }
    }

    fn finish(&mut self) {
        if self.value > 0.0 {
            self.value = 1.0;
        }
    }

    /// Where the bar heads while waiting for the next milestone: it creeps toward that milestone
    /// but never reaches it, so the bar always moves and each milestone still reads as a step.
    pub(crate) fn target(self) -> f32 {
        if self.done() {
            return 1.0;
        }
        let next = [
            Self::COMMITTED,
            Self::TITLED,
            Self::DECORATED,
            Self::CREEP_LIMIT,
        ]
        .into_iter()
        .find(|milestone| *milestone > self.value)
        .unwrap_or(Self::CREEP_LIMIT);
        self.value + (next - self.value) * Self::CREEP_SHARE
    }

    pub(crate) fn done(self) -> bool {
        self.value >= 1.0
    }
}

/// The internal routes a tab has shown, and where it is among them.
#[derive(Default)]
pub(crate) struct Trail {
    routes: Vec<InternalRoute>,
    index: usize,
    /// The website this trail's last page was left for with Back, which Forward loads again.
    web_forward: Option<String>,
}

impl Trail {
    fn new(route: InternalRoute) -> Self {
        Self {
            routes: vec![route],
            index: 0,
            web_forward: None,
        }
    }

    /// Drops the pages Forward would have returned to, then adds `route`.
    fn push(&mut self, route: InternalRoute) {
        self.web_forward = None;
        if self.routes.get(self.index) == Some(&route) {
            return;
        }
        self.routes
            .truncate(self.index + usize::from(!self.routes.is_empty()));
        self.routes.push(route);
        self.index = self.routes.len() - 1;
    }

    fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    fn current(&self) -> Option<&InternalRoute> {
        self.routes.get(self.index)
    }

    /// Drops the entries after the current one.
    fn truncate_forward(&mut self) {
        self.routes.truncate(self.index + 1);
    }

    fn replace(&mut self, route: InternalRoute) {
        match self.routes.get_mut(self.index) {
            Some(current) => *current = route,
            None => self.push(route),
        }
    }

    fn step(&mut self, steps: isize) -> Option<InternalRoute> {
        let index = self.index.checked_add_signed(steps)?;
        let route = self.routes.get(index)?.clone();
        self.index = index;
        Some(route)
    }

    fn can_step(&self) -> (bool, bool) {
        (self.index > 0, self.index + 1 < self.routes.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str) -> Tab {
        Tab::new(TabId::from_raw(1), url.to_owned())
    }

    #[test]
    fn a_tab_is_called_by_its_title_or_site() {
        let mut tab = tab("about:blank");
        assert_eq!(tab.label(), "New Tab");
        tab.update(TabUpdate::Navigation("https://example.com/".into()));
        assert_eq!(tab.label(), "example.com");
        tab.update(TabUpdate::Title("Example".into()));
        assert_eq!(tab.label(), "Example");
    }

    #[test]
    fn a_custom_name_shows_over_the_page_title_until_cleared() {
        let mut tab = tab("https://example.com/");
        tab.update(TabUpdate::Title("Example".into()));
        assert!(tab.set_custom_title(Some("  Mail  ")));
        assert!(!tab.set_custom_title(Some("Mail")));
        assert_eq!((tab.label(), tab.display_title()), ("Mail", "Mail"));
        tab.update(TabUpdate::Navigation("https://example.org/".into()));
        tab.update(TabUpdate::Title("Inbox (3)".into()));
        assert_eq!((tab.label(), tab.title.as_str()), ("Mail", "Inbox (3)"));
        assert!(tab.set_custom_title(Some(" ")));
        assert_eq!((tab.custom_title(), tab.label()), (None, "Inbox (3)"));
    }

    #[test]
    fn only_dark_transparent_favicons_can_be_tinted() {
        let mut tab = tab("https://example.com/");
        let dark = [24, 28, 32, 255];
        let clear = [255, 255, 255, 0];
        for (pixels, mask) in [
            ([dark, clear], true),
            ([dark, dark], false),
            ([[0, 12, 85, 255], clear], false),
            ([[255; 4], clear], false),
        ] {
            tab.set_favicon(Some(std::sync::Arc::new(
                elaris_session::SessionFavicon::new(2, 1, pixels.concat()),
            )));
            assert_eq!(tab.dark_favicon_mask, mask);
        }
    }

    #[test]
    fn displayed_favicon_shares_the_session_pixels() {
        let mut tab = tab("https://example.com/");
        let favicon = std::sync::Arc::new(elaris_session::SessionFavicon::new(
            1,
            1,
            vec![255, 0, 0, 255],
        ));
        tab.set_favicon(Some(favicon.clone()));
        tab.favicon
            .as_ref()
            .unwrap()
            .with_rgba(|_, _, rgba| {
                assert_eq!(rgba.as_ptr(), favicon.rgba().as_ptr());
            })
            .unwrap();
    }

    #[test]
    fn any_sleeping_tab_keeps_its_favicon_in_greyscale() {
        let mut tab = tab("https://example.com/");
        tab.asleep = true;
        assert!(tab.sleeping_favicon().is_none());

        let favicon = |rgba| {
            TabUpdate::Favicon(Some(elaris::engine_api::Favicon {
                width: 1,
                height: 1,
                rgba,
            }))
        };
        tab.update(favicon(vec![255, 0, 0, 90]));
        let grey = tab.sleeping_favicon().unwrap();
        assert_eq!(grey.rgba(), [54, 54, 54, 90]);
        assert!(std::ptr::eq(grey, tab.sleeping_favicon().unwrap()));

        tab.asleep = false;
        assert!(tab.sleeping_favicon().is_none());
        assert_eq!(tab.favicon.as_ref().unwrap().rgba(), [255, 0, 0, 90]);

        tab.asleep = true;
        tab.section = TabSection::Pinned;
        tab.update(favicon(vec![0, 255, 0, 128]));
        assert_eq!(tab.sleeping_favicon().unwrap().rgba(), [182, 182, 182, 128],);
        tab.section = TabSection::Regular;
        assert_eq!(tab.sleeping_favicon().unwrap().rgba(), [182, 182, 182, 128]);
        tab.update(TabUpdate::Favicon(None));
        assert!(tab.sleeping_favicon().is_none());
    }

    #[test]
    fn takes_in_what_the_engine_reports() {
        let mut tab = tab("https://example.com/");
        tab.error = Some("old".into());
        tab.update(TabUpdate::Loading(true));
        tab.update(TabUpdate::Navigation("https://example.com/a".into()));
        tab.update(TabUpdate::History {
            back: true,
            forward: false,
        });
        assert!(tab.loading);
        assert_eq!(tab.url, "https://example.com/a");
        assert_eq!(tab.error, None);
        assert!(tab.can_go_back && !tab.can_go_forward);
    }

    #[test]
    fn repeated_page_details_keep_pixels_but_still_advance_load_progress() {
        let mut tab = tab("https://example.com/");
        let icon = || {
            TabUpdate::Favicon(Some(elaris::engine_api::Favicon {
                width: 1,
                height: 1,
                rgba: vec![9; 4],
            }))
        };
        assert!(tab.update(TabUpdate::Title("Example".into())));
        assert!(!tab.update(TabUpdate::Title("Example".into())));
        assert!(tab.update(icon()));
        let data = tab.favicon_data.clone().unwrap();
        assert!(!tab.update(icon()));
        assert!(std::sync::Arc::ptr_eq(
            &data,
            tab.favicon_data.as_ref().unwrap()
        ));
        tab.update(TabUpdate::Loading(true));
        assert!(tab.update(TabUpdate::Title("Example".into())));
        assert!(tab.update(icon()));
        assert!(!tab.update(icon()));
        assert!(std::sync::Arc::ptr_eq(
            &data,
            tab.favicon_data.as_ref().unwrap()
        ));
    }

    #[test]
    fn load_progress_moves_forward_through_milestones_and_restarts_per_load() {
        let mut tab = tab("https://example.com/");
        tab.update(TabUpdate::Title("Early".into()));
        assert_eq!(tab.load_progress.value, 0.0);
        tab.update(TabUpdate::Loading(true));
        let first = tab.load_progress;
        tab.update(TabUpdate::Title("Example".into()));
        assert!(tab.load_progress.value > first.value && !tab.load_progress.done());
        assert!(tab.load_progress.target() > tab.load_progress.value);
        assert!(tab.load_progress.target() < LoadProgress::DECORATED);
        tab.update(TabUpdate::Loading(false));
        assert!(tab.load_progress.done());
        tab.update(TabUpdate::Title("Later".into()));
        assert!(tab.load_progress.done());
        tab.update(TabUpdate::Loading(true));
        assert_eq!(tab.load_progress.value, first.value);
        assert!(tab.load_progress.resetting && tab.load_progress.release());
        assert!(!tab.load_progress.resetting);
    }

    #[test]
    fn a_crash_is_kept_until_a_reload_recovers_the_tab() {
        let mut tab = tab("https://example.com/");
        tab.loading = true;
        let crash = elaris::engine_api::Crash {
            url: "https://example.com/".into(),
            out_of_memory: true,
        };
        tab.update(TabUpdate::Crashed(Some(crash.clone())));
        assert_eq!(tab.crash, Some(crash));
        assert!(!tab.loading && tab.busy());
        tab.update(TabUpdate::Crashed(None));
        assert_eq!(tab.crash, None);
    }

    #[test]
    fn hovered_link_moves_right_for_a_pointer_in_the_bottom_left() {
        let mut tab = tab("https://example.com/");
        let page = [800.0, 600.0];
        assert!(tab.dodge_hovered_link([100.0, 590.0], page));
        assert!(tab.hovered_link_right);
        assert!(!tab.dodge_hovered_link([120.0, 595.0], page));
        assert!(tab.dodge_hovered_link([700.0, 590.0], page));
        assert!(!tab.hovered_link_right);
        assert!(!tab.dodge_hovered_link([100.0, 300.0], page));
    }

    #[test]
    fn takes_in_what_the_page_can_be_translated_into() {
        let json = r#"{"offered":true,"translated":false,"items":[
            {"language":"en","label":"Translate to English","checked":false,"download":false,"enabled":true},
            {"language":"de","label":"Download German to Translate…","checked":false,"download":true,"enabled":true}]}"#;
        let translation: elaris::engine_api::Translation = serde_json::from_str(json).unwrap();
        let mut tab = tab("https://example.fr/");
        tab.update(TabUpdate::Translation(translation));
        assert!(tab.translation.offered && !tab.translation.translated);
        assert_eq!(tab.translation.items[0].label, "Translate to English");
        assert!(tab.translation.items[1].download);
    }

    #[test]
    fn repeated_page_state_does_not_rebuild_the_window() {
        let mut tab = tab("https://example.com/");
        for flag in [true, false] {
            let updates: [fn(bool) -> TabUpdate; 4] = [
                TabUpdate::WebFullscreen,
                TabUpdate::PlayingAudio,
                TabUpdate::Loading,
                |visible| TabUpdate::PermissionUse(PermissionKind::Camera, visible),
            ];
            for update in updates {
                assert!(tab.update(update(flag)));
                assert!(!tab.update(update(flag)));
            }
        }
        assert!(tab.update(TabUpdate::Tooltip("Hello\nworld".into())));
        assert_eq!(tab.tooltip, "Hello world");
        assert!(!tab.update(TabUpdate::Tooltip("Hello\tworld".into())));
        assert!(tab.update(TabUpdate::Tooltip(String::new())));
    }

    #[test]
    fn repeated_pointer_and_caret_updates_do_not_rebuild_the_window() {
        let mut tab = tab("https://example.com/");
        let updates: [fn() -> TabUpdate; 3] = [
            || TabUpdate::Cursor("Hand".into()),
            || TabUpdate::HoveredLink("https://example.com/link".into()),
            || TabUpdate::ImeCaret(Some([10, 20, 1, 16])),
        ];
        for update in updates {
            assert!(tab.update(update()));
            assert!(!tab.update(update()));
        }
        assert!(tab.update(TabUpdate::Cursor("IBeam".into())));
        assert!(tab.update(TabUpdate::HoveredLink(String::new())));
        assert!(tab.update(TabUpdate::ImeCaret(None)));
    }
}
