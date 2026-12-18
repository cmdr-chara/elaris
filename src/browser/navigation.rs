// SPDX-License-Identifier: GPL-3.0-only

//! Loading pages in tabs, moving through their history, and zooming them.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::Browser;
use super::Error;
use crate::engine::{Command, Surface, TabUpdate, ViewCommand};
use crate::tab::{Tab, TabId, Trail};
use elaris_core::address::url_for_address;
use elaris_core::permissions::PermissionStore;
use elaris_session::internal::InternalRoute;

/// How long after a page's crash reloaded it that a second crash is left on its crash page.
const CRASH_RELOAD_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(30);
static NEXT_VIEW_RESET: AtomicU64 = AtomicU64::new(1);

impl Browser {
    /// Loads `address` in the tab.
    pub(crate) fn navigate(&mut self, id: TabId, address: &str) -> Result<(), Error> {
        if InternalRoute::parse(address).is_some() {
            return Err(Error::Address(
                "Internal pages must be opened through Elaris navigation",
            ));
        }
        let url = url_for_address(address).map_err(Error::Address)?;
        if let Some(tab) = self.tab(id) {
            self.decline_pending_install(tab);
        }
        self.invalidate_find(id);
        let setup = self.view_setup();
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id() == id)
            .ok_or(Error::NoSuchTab(id))?;
        let open_view = tab.is_internal();
        if open_view {
            tab.extension_prompt = None;
            tab.internal = None;
            tab.leave_for_web();
            tab.title.clear();
            tab.surface = Surface::default();
            tab.engine = Default::default();
            tab.committed_url.clear();
            if let Some(engine) = &self.engine {
                setup.open(&engine.batch(), tab, None);
            }
        }
        tab.thumbnail = None;
        tab.url.clone_from(&url);
        tab.error = None;
        // A tab the engine has not laid out yet loads once it has.
        if open_view || self.engine.is_none() || tab.engine.pending_load.is_some() {
            tab.engine.pending_load = Some(url);
        } else {
            tab.note_load(&url);
            self.send(id, ViewCommand::Load(url));
        }
        self.bump_tabs_revision();
        Ok(())
    }

    /// Replaces a tab with an Elaris-owned page without asking Ladybird to load its address.
    pub(crate) fn navigate_internal(
        &mut self,
        id: TabId,
        route: InternalRoute,
    ) -> Result<(), Error> {
        let tab = self.tab(id).ok_or(Error::NoSuchTab(id))?;
        if !tab.is_internal() {
            self.replace_with_internal(id, route, None);
            return Ok(());
        }
        self.decline_pending_install(tab);
        let tab = self.tab_mut(id).ok_or(Error::NoSuchTab(id))?;
        tab.extension_prompt = None;
        tab.push_route(route);
        self.bump_tabs_revision();
        Ok(())
    }

    /// Swaps a website tab for an internal page, closing its view. The page extends the tab's
    /// internal trail, unless `resume` is that trail already positioned on it.
    fn replace_with_internal(&mut self, id: TabId, route: InternalRoute, resume: Option<Trail>) {
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        let (asleep, sleep_requested) = (tab.asleep, tab.engine.sleep_requested);
        let mut internal = Tab::new_internal(id, route);
        match resume {
            Some(trail) => internal.resume_trail(trail),
            None => internal.continue_trail(tab.take_trail()),
        }
        internal.set_section(tab.section());
        internal.set_folder(tab.folder());
        internal.set_pinned_page(tab.pinned_page().cloned());
        internal.set_custom_title(tab.custom_title());
        *tab = internal;
        if let Some(engine) = &self.engine {
            if !asleep {
                engine.send(Command::Close(id));
            }
            if asleep || sleep_requested {
                engine.send(Command::ForgetSleep(id));
            }
            engine.discard_tab_updates(id);
        }
        self.bump_tabs_revision();
    }

    /// Changes the internal page a tab shows without a new Back entry, for state within a page
    /// such as a filter. Does nothing for a tab that isn't showing an internal page.
    pub(crate) fn replace_internal(&mut self, id: TabId, route: InternalRoute) {
        if let Some(tab) = self.tab_mut(id).filter(|tab| tab.is_internal()) {
            tab.replace_route(route);
            self.bump_tabs_revision();
            self.mark_session_changed();
        }
    }

    /// Puts a favourite or pinned tab back on its pinned page as a fresh page, without the history
    /// or sessionStorage it built up since, as Zen does. With `sleep` the page loads only when the
    /// tab is shown; otherwise it loads now, even in the background.
    pub(crate) fn reset_to_pinned_page(&mut self, id: TabId, sleep: bool) -> Result<(), Error> {
        let tab = self.tab(id).ok_or(Error::NoSuchTab(id))?;
        let Some(page) = tab.pinned_page().cloned() else {
            return Ok(());
        };
        if let Some(route) = InternalRoute::parse(&page.url) {
            self.navigate_internal(id, route)?;
            self.mark_session_changed();
            return Ok(());
        }
        self.decline_pending_install(tab);
        let engine = self.engine.clone();
        let setup = self.view_setup();
        let tab = self.tab_mut(id).ok_or(Error::NoSuchTab(id))?;
        let pending_view_reset = if !tab.is_internal()
            && let Some(engine) = &engine
        {
            let epoch = NEXT_VIEW_RESET.fetch_add(1, Ordering::Relaxed);
            engine.discard_tab_updates(id);
            engine.send(Command::CloseForReset(id, epoch));
            engine.send(Command::ForgetSleep(id));
            Some(epoch)
        } else {
            None
        };
        // A page pinned before its favicon arrived keeps the one the tab shows on it.
        let favicon = page
            .favicon
            .or_else(|| tab.favicon_data.clone().filter(|_| !tab.left_pinned_page()));
        // A fresh tab, so nothing the old page was doing (audio, dialogs, fullscreen, its last
        // frame) outlives it.
        let mut fresh = Tab::new(id, page.url.clone());
        fresh.set_pinned_page(tab.pinned_page().cloned());
        fresh.set_custom_title(tab.custom_title());
        fresh.set_section(tab.section());
        fresh.set_folder(tab.folder());
        fresh.title = page.title;
        fresh.set_favicon(favicon);
        fresh.muted = tab.muted;
        fresh.zoom_override = tab.zoom_override;
        fresh.last_seen = tab.last_seen;
        fresh.pending_view_reset = pending_view_reset;
        fresh.committed_url.clear();
        fresh.close_view(false);
        if !sleep && let Some(engine) = &engine {
            setup.open(&engine.batch(), &mut fresh, None);
        }
        *tab = fresh;
        self.bump_tabs_revision();
        self.mark_session_changed();
        Ok(())
    }

    pub(crate) fn enter_private_mode(&mut self) {
        self.private = true;
        // A handle already connected keeps its views in the mode the browser now has.
        if let Some(engine) = &mut self.engine {
            *engine = engine.in_mode(true);
        }
        self.site_zoom.clear();
    }

    pub(crate) fn set_zoom_preferences(&mut self, default: u16, saved: &BTreeMap<String, u16>) {
        if self.default_zoom == default && (self.private || &self.site_zoom == saved) {
            return;
        }
        let previous_default = std::mem::replace(&mut self.default_zoom, default);
        if !self.private {
            self.site_zoom.clone_from(saved);
        }
        self.refresh_zoom(previous_default);
    }

    fn refresh_zoom(&mut self, previous_default: u16) {
        for tab in self.tabs.iter_mut().filter(|tab| !tab.is_internal()) {
            let previous = tab.zoom_override.unwrap_or(previous_default);
            if let Some(origin) = PermissionStore::origin(&tab.committed_url) {
                tab.zoom_override = self.site_zoom.get(&origin).copied();
            }
            let zoom = tab.zoom_override.unwrap_or(self.default_zoom);
            if zoom != previous
                && !tab.asleep
                && tab.engine.opened
                && let Some(engine) = &self.engine
            {
                engine.send(Command::View(tab.id(), ViewCommand::SetZoom(zoom)));
            }
        }
        if previous_default != self.default_zoom
            && let Some(peek) = &self.peek
        {
            self.send(peek.page.id(), ViewCommand::SetZoom(self.default_zoom));
        }
    }

    pub(crate) fn page_zoom(&self, tab: &Tab) -> u16 {
        tab.zoom_override.unwrap_or(self.default_zoom)
    }

    /// Apply the new site's preference only once Ladybird confirms the navigation.
    pub(super) fn apply_committed_zoom(&mut self, id: TabId) {
        let Some(tab) = self.tab(id) else {
            return;
        };
        let previous = self.page_zoom(tab);
        let override_zoom = PermissionStore::origin(&tab.committed_url)
            .and_then(|origin| self.site_zoom.get(&origin).copied());
        let zoom = override_zoom.unwrap_or(self.default_zoom);
        if let Some(tab) = self.tab_mut(id) {
            tab.zoom_override = override_zoom;
        }
        if zoom != previous {
            self.send(id, ViewCommand::SetZoom(zoom));
        }
    }

    /// Reconcile the moved view with its new window without discarding a file page's zoom.
    pub(super) fn apply_transferred_zoom(&mut self, id: TabId, previous: u16) {
        let Some(tab) = self.tab(id).filter(|tab| !tab.is_internal()) else {
            return;
        };
        let override_zoom = match PermissionStore::origin(&tab.committed_url) {
            Some(origin) => self.site_zoom.get(&origin).copied(),
            None => tab.zoom_override,
        };
        let asleep = tab.asleep;
        if let Some(tab) = self.tab_mut(id) {
            tab.zoom_override = override_zoom;
        }
        let zoom = override_zoom.unwrap_or(self.default_zoom);
        if zoom != previous && !asleep {
            self.send(id, ViewCommand::SetZoom(zoom));
        }
    }

    /// Returns a setting change only for an ordinary HTTP(S) site.
    pub(crate) fn change_zoom(&mut self, id: TabId, delta: i16) -> Option<(String, Option<u16>)> {
        let tab = self.tab(id).filter(|tab| !tab.is_internal())?;
        let current = self.page_zoom(tab);
        let default = self.default_zoom;
        let zoom = if delta == 0 {
            default
        } else {
            current.saturating_add_signed(delta).clamp(30, 500)
        };
        if delta != 0 && zoom == current {
            return None;
        }
        let origin = PermissionStore::origin(&tab.committed_url);
        self.zoom_changed = Some(id);
        let value = (delta != 0).then_some(zoom);
        if let Some(origin) = origin {
            let previous = match value {
                Some(zoom) => self.site_zoom.insert(origin.clone(), zoom),
                None => self.site_zoom.remove(&origin),
            };
            self.refresh_zoom(default);
            return (!self.private && value != previous).then_some((origin, value));
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.zoom_override = value;
        }
        if zoom != current {
            self.send(id, ViewCommand::SetZoom(zoom));
        }
        None
    }

    /// The tab whose zoom changed since the last call, if any.
    pub(crate) fn take_zoom_changed(&mut self) -> Option<TabId> {
        self.zoom_changed.take()
    }

    pub(crate) fn reload_bypassing_cache(&mut self, id: TabId) {
        self.reload_page(id, ViewCommand::ReloadBypassingCache);
    }

    /// Clears Ladybird's shared HTTP cache before reloading this page without cached resources.
    pub(crate) fn reload_clearing_cache(&mut self, id: TabId) {
        if self.tab(id).is_some_and(|tab| !tab.is_internal()) {
            self.invalidate_find(id);
            if let Some(engine) = &self.engine {
                engine.send(Command::ClearCacheAndReload(id));
            }
        }
    }

    pub(crate) fn view_source(&mut self, id: TabId) {
        self.send(id, ViewCommand::ViewSource);
    }

    /// Whether a page that just crashed may reload by itself: not when it already did within
    /// [`CRASH_RELOAD_COOLDOWN`], which would loop a page that crashes as it loads. Notes the
    /// reload it allows.
    pub(crate) fn allow_crash_reload(&mut self, id: TabId) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        let now = std::time::Instant::now();
        let allowed = tab
            .crash_reloaded
            .is_none_or(|last| now.saturating_duration_since(last) >= CRASH_RELOAD_COOLDOWN);
        if allowed {
            tab.crash_reloaded = Some(now);
        }
        allowed
    }

    pub(crate) fn reload(&mut self, id: TabId) {
        self.reload_page(id, ViewCommand::Reload);
    }

    fn reload_page(&mut self, id: TabId, command: ViewCommand) {
        if self.tab(id).is_some_and(|tab| !tab.is_internal()) {
            self.invalidate_find(id);
            self.send(id, command);
            // Show the stop mark and loading bar at once rather than waiting for the engine to
            // report the load.
            if self.engine.is_some()
                && let Some(tab) = self.tab_mut(id)
            {
                tab.update(TabUpdate::Loading(true));
            }
        }
    }

    pub(crate) fn stop_loading(&mut self, id: TabId) {
        self.send(id, ViewCommand::StopLoading);
    }

    /// Mutes the tab's page, or plays its sound again. A sleeping tab gets the state when it wakes.
    pub(crate) fn toggle_muted(&mut self, id: TabId) {
        let Some(tab) = self.tab_mut(id).filter(|tab| !tab.is_internal()) else {
            return;
        };
        tab.muted = !tab.muted;
        let muted = tab.muted;
        self.send(id, ViewCommand::SetMuted(muted));
    }

    pub(crate) fn traverse_to_step(&mut self, id: TabId, step: i32) {
        self.invalidate_find(id);
        self.send(id, ViewCommand::TraverseToStep(step));
    }

    pub(crate) fn go_back(&mut self, id: TabId) {
        if self.step_internal(id, -1) || self.back_into_internal(id) {
            return;
        }
        self.invalidate_find(id);
        self.send(id, ViewCommand::Traverse(-1));
    }

    pub(crate) fn go_forward(&mut self, id: TabId) {
        if self.step_internal(id, 1) {
            return;
        }
        self.invalidate_find(id);
        self.send(id, ViewCommand::Traverse(1));
    }

    /// Back or Forward on an internal page, which the engine knows nothing of. True if the tab
    /// is one, whether or not there was a page to move to. Forward past the last internal page
    /// loads the website Back left.
    fn step_internal(&mut self, id: TabId, steps: isize) -> bool {
        let Some(tab) = self.tab_mut(id).filter(|tab| tab.is_internal()) else {
            return false;
        };
        if tab.step_route(steps) {
            let declined = tab.internal
                != Some(elaris_session::internal::InternalRoute::Page(
                    elaris_session::internal::InternalPage::Extensions,
                ));
            if declined {
                if let Some(tab) = self.tab(id) {
                    self.decline_pending_install(tab);
                }
                if let Some(tab) = self.tab_mut(id) {
                    tab.extension_prompt = None;
                }
            }
            self.bump_tabs_revision();
            self.mark_session_changed();
        } else if steps > 0
            && let Some(url) = tab.take_web_forward()
        {
            // Not Ladybird's entry: that site's session history ended when Back left it, so this
            // loads the page afresh.
            let _ = self.navigate(id, &url);
            self.mark_session_changed();
        }
        true
    }

    /// Back from the first entry of a website that follows an internal page returns to that page.
    /// The website's view closes, so Forward loads it again.
    fn back_into_internal(&mut self, id: TabId) -> bool {
        let Some(tab) = self.tab_mut(id).filter(|tab| tab.backs_into_internal()) else {
            return false;
        };
        let Some((route, trail)) = tab.return_to_internal() else {
            return false;
        };
        self.replace_with_internal(id, route, Some(trail));
        self.mark_session_changed();
        true
    }
}
