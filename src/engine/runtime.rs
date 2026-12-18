// SPDX-License-Identifier: GPL-3.0-only

//! Ladybird and its views, owned by the engine thread: applying commands, turning Ladybird's
//! events into updates for the tab that raised them, and copying frames out.

use elaris_core::context::{BrowsingContextId, ContextKey, ProfileId};
use elaris_core::profiles::ProfileLease;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use elaris::ladybird::{Event, Ladybird, Waker, WebView};
use elaris_core::downloads::{Download, DownloadId};

use super::backend::Backend;
use super::frames::{FrameGate, Verdict};
use super::thumbnails;

mod downloads;
mod presentation;
mod session_settings;
use downloads::{NativeDownload, configure_download_directory};
use presentation::{
    RETAINED_HIDDEN_FRAMES, ThumbnailCapture, Timing, evict_frame, eviction_enabled, show_frame,
};
#[cfg(test)]
mod tests;
use super::{
    Command, FindResult, PrivateForceDarkChange, Surface, TabUpdate, Thumbnail, Update, ViewCommand,
};
use crate::tab::TabId;
use elaris::engine_api::MouseKind;
use elaris_core::perf::{self, Stage};

/// How long closing keeps running Ladybird so helper processes see the views close.
const CLOSE_GRACE: Duration = Duration::from_millis(100);

/// One tab's view and where its frames go.
struct View {
    view: WebView,
    surface: Surface,
    gate: FrameGate,
    visible: bool,
    showing_fallback: bool,
    preview_revision: u64,
    preview_committed: bool,
    thumbnail_capture: ThumbnailCapture,
    timing: Timing,
    /// The newest GPU frame serial the bridge was told the host renderer finished using.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    released_serial: u64,
    /// A new frame is waiting for Rune's GPU to finish with a surface.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    gpu_waiting: bool,
    /// A tiled buffer could not be shown, and the engine was asked for CPU frames instead.
    #[cfg(target_os = "linux")]
    bitmap_requested: bool,
    /// The Compositor shows the frames in a layer of its own (`ViewCommand::HostLayer`).
    hosted: bool,
}

pub(super) struct Runtime {
    /// Declared before `ladybird`, so views are destroyed before the application.
    views: HashMap<TabId, View>,
    ladybird: Ladybird,
    /// The context each tab was told to open its view in, or why it cannot. A tab with no entry
    /// is the engine's own: the default session, or the private one for the default profile.
    bindings: HashMap<TabId, Result<ContextKey, String>>,
    /// Contexts whose native session this runtime opened, so each opens once and on demand, with
    /// the lease that keeps the profile's storage from deletion while native resources exist. A
    /// session leaves this map only once Ladybird has closed it.
    sessions: HashMap<ContextKey, Arc<ProfileLease>>,
    /// Sessions whose close started and has not finished. Ladybird refuses new views in one, so a
    /// context that is needed again finishes its close first and then opens afresh.
    retiring: std::collections::HashSet<ContextKey>,
    /// What Ladybird's callback raised during the last wait, by view id, handled after it
    /// returns.
    events: Rc<RefCell<Vec<(u64, Event)>>>,
    /// A cache clear that should reload its originating tab on completion.
    cache_reloads: HashMap<u64, TabId>,
    next_cache_clear_request: u64,
    /// Ladybird identifiers are private to the engine; browser IDs stay stable across commands.
    /// A transfer is named by the session it runs in as well as Ladybird's number, because each
    /// session numbers its own. `None` is the engine's own session.
    native_download_ids: HashMap<NativeDownload, DownloadId>,
    native_ids_by_download: HashMap<DownloadId, NativeDownload>,
    /// Where each session's downloads are saved, as its profile set it.
    download_dirs: HashMap<ContextKey, PathBuf>,
    /// What each profile chose for its own session, applied whenever that session opens.
    session_settings: HashMap<ContextKey, session_settings::SessionSettings>,
    downloads: HashMap<DownloadId, Download>,
    thumbnails: thumbnails::Cache,
    // Oldest hidden view first. Absent when the experiment is disabled.
    hidden_order: Option<Vec<TabId>>,
    hidden_frames_dirty: bool,
    /// The force-dark setting and whether pages see a dark scheme. Force dark only applies while
    /// the scheme is dark, so pages follow a light interface even with the setting on.
    force_dark: bool,
    /// Host overrides from the regular profile.
    force_dark_sites: Vec<(String, bool)>,
    /// Temporary choices shared by private views and cleared with their session.
    private_force_dark_overrides: HashMap<String, bool>,
    dark: bool,
    /// Wakes the engine thread when Rune's GPU finishes a frame.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    gpu_waker: Option<std::sync::Arc<Waker>>,
}

impl Runtime {
    fn apply_force_dark(&mut self) -> Option<String> {
        for view in self.views.values_mut() {
            view.thumbnail_capture.invalidate();
        }
        let sites = self.force_dark_engine_sites();
        let private_sites = self.private_force_dark_engine_sites();
        let open: Vec<ContextKey> = self.sessions.keys().copied().collect();
        let sessions = open
            .into_iter()
            .find_map(|key| self.apply_session_force_dark(key).err());
        self.ladybird
            .set_force_dark(self.force_dark && self.dark, &sites)
            .err()
            .or_else(|| {
                self.ladybird
                    .set_private_force_dark(self.force_dark && self.dark, &private_sites)
                    .err()
            })
            .or(sessions)
    }

    fn force_dark_engine_sites(&self) -> Vec<(String, bool)> {
        self.force_dark_sites
            .iter()
            .map(|(host, enabled)| (host.clone(), *enabled && self.dark))
            .collect()
    }

    fn private_force_dark_engine_sites(&self) -> Vec<(String, bool)> {
        self.private_force_dark_overrides
            .iter()
            .map(|(host, enabled)| (host.clone(), *enabled && self.dark))
            .collect()
    }
}

impl Backend for Runtime {
    type Waker = Waker;

    fn wake(waker: &Waker) {
        waker.wake();
    }

    fn start(
        profile: PathBuf,
        download_directory: Option<PathBuf>,
    ) -> Result<(Self, Option<String>), String> {
        // Ladybird finds its resources beside its helper processes unless a path overrides them.
        let resources = std::env::var_os("ELARIS_LADYBIRD_RESOURCE_DIR").map(PathBuf::from);
        std::fs::create_dir_all(&profile).map_err(|e| {
            format!(
                "cannot create profile {}: {e}",
                crate::storage::display_path(&profile)
            )
        })?;
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&events);
        #[cfg(target_os = "linux")]
        if super::gpu::enabled() {
            elaris::ladybird::request_gpu_frames(true);
            if let Some(presentation) = super::wayland::compositor_presentation() {
                elaris::ladybird::set_presentation_device(
                    presentation.device,
                    &presentation.modifiers,
                );
            }
        }
        let mut ladybird = Ladybird::new(resources.as_deref(), &profile, move |view, event| {
            sink.borrow_mut().push((view, event));
        })?;
        let download_directory_error =
            configure_download_directory(&mut ladybird, download_directory.as_deref()).err();
        Ok((
            Self {
                views: HashMap::new(),
                ladybird,
                bindings: HashMap::new(),
                sessions: Default::default(),
                retiring: Default::default(),
                events,
                cache_reloads: HashMap::new(),
                next_cache_clear_request: 2,
                native_download_ids: HashMap::new(),
                native_ids_by_download: HashMap::new(),
                download_dirs: HashMap::new(),
                session_settings: HashMap::new(),
                downloads: HashMap::new(),
                thumbnails: thumbnails::Cache::default(),
                hidden_order: eviction_enabled(
                    elaris_core::dev::var("ELARIS_EVICT_HIDDEN_FRAMES").as_deref(),
                )
                .then(Vec::new),
                hidden_frames_dirty: false,
                force_dark: false,
                force_dark_sites: Vec::new(),
                private_force_dark_overrides: HashMap::new(),
                dark: false,
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                gpu_waker: None,
            },
            download_directory_error,
        ))
    }

    /// A handle any thread can use to end a [`Self::wait`].
    fn waker(&mut self) -> Result<Waker, String> {
        self.ladybird.waker()
    }

    /// Runs Ladybird work, blocking until there is some or a waker wakes it. Events a command
    /// raised synchronously, such as an immediate close decision, are already waiting, so it
    /// only runs ready work then rather than blocking on unrelated activity.
    fn wait(&mut self) -> Result<(), String> {
        self.trim_hidden_frames();
        let timeout = (!self.events.borrow().is_empty()).then_some(Duration::ZERO);
        self.ladybird.wait(timeout)
    }

    /// Applies `command`, returning the error to report if it failed. Commands for a tab that
    /// has closed are dropped: the browser may have sent them before it closed the tab.
    fn apply(&mut self, command: Command) -> Option<Update> {
        let report_surfaces = perf::enabled()
            && matches!(
                command,
                Command::Open(..)
                    | Command::Close(_)
                    | Command::CloseForReset(..)
                    | Command::View(_, ViewCommand::Visible(_))
            );
        let update = match command {
            Command::StartDownload(id, request) => self
                .start_download(None, id, request)
                .err()
                .map(|error| Update::DownloadStartFailed(id, error, ContextKey::DEFAULT)),
            Command::InSession(scope, operation) => self.session_download(scope, operation),
            Command::DownloadAction(id, action, private) => self
                .engine_download_action(id, action, private)
                .err()
                .map(|error| {
                    Update::DownloadActionFailed(id, error, self.engine_download_origin(private))
                }),
            Command::SetAutoplay(default, sites) => {
                let sites = sites
                    .iter()
                    .map(|(origin, policy)| (origin.as_str(), policy.engine_value()))
                    .collect::<Vec<_>>();
                self.ladybird
                    .set_autoplay(default.engine_value(), &sites)
                    .err()
                    .map(Update::Failed)
            }
            Command::SelectionColors { light, dark } => self
                .ladybird
                .set_selection_colors(light, dark)
                .err()
                .map(Update::Failed),
            Command::SetForceDark(enabled, sites) => {
                self.force_dark = enabled;
                self.force_dark_sites = sites;
                self.apply_force_dark().map(Update::Failed)
            }
            Command::SetContentBlocking(enabled, lists) => self
                .ladybird
                .set_content_blocking(enabled, &lists)
                .err()
                .map(Update::Failed),
            Command::AddContentBlockerSubscription { tab, url } => {
                let result = self
                    .ladybird
                    .add_content_blocker_subscription(&url)
                    .and_then(|()| self.ladybird.content_blocker_lists());
                Some(Update::ContentBlockerLists(
                    super::CustomContentBlockerListsUpdate {
                        tab,
                        action: Some(super::ContentBlockerListAction::SubscriptionAdded),
                        result,
                    },
                ))
            }
            Command::ImportContentBlockerList {
                tab,
                name,
                contents,
            } => {
                let result = self
                    .ladybird
                    .import_content_blocker_list(&name, &contents)
                    .and_then(|()| self.ladybird.content_blocker_lists());
                Some(Update::ContentBlockerLists(
                    super::CustomContentBlockerListsUpdate {
                        tab,
                        action: Some(super::ContentBlockerListAction::FileImported),
                        result,
                    },
                ))
            }
            Command::RemoveContentBlockerList { tab, identifier } => {
                let result = self
                    .ladybird
                    .remove_content_blocker_list(&identifier)
                    .and_then(|()| self.ladybird.content_blocker_lists());
                Some(Update::ContentBlockerLists(
                    super::CustomContentBlockerListsUpdate {
                        tab,
                        action: Some(super::ContentBlockerListAction::ListRemoved),
                        result,
                    },
                ))
            }
            Command::GetContentBlockerLists(tab) => Some(Update::ContentBlockerLists(
                super::CustomContentBlockerListsUpdate {
                    tab,
                    action: None,
                    result: self.ladybird.content_blocker_lists(),
                },
            )),
            Command::SetCustomContentBlockerFilters(filters, origin) => {
                match elaris_core::settings::validate_content_blocker_rules(&filters) {
                    Ok(()) => self
                        .ladybird
                        .set_custom_content_blocker_filters(&filters)
                        .err()
                        .map(|error| Update::ContentBlockerRulesRejected(error, origin)),
                    Err(error) => Some(Update::ContentBlockerRulesRejected(error, origin)),
                }
            }
            Command::ClearBrowsingData(since, data) => self
                .ladybird
                .clear_browsing_data(since, data, 0)
                .err()
                .map(Update::Failed),
            Command::ClearOnQuit(data, finished) => {
                let _ = finished.0.send(self.clear_on_quit(data));
                None
            }
            Command::SetPermissionDefault(kind, blocked) => self
                .ladybird
                .set_permission_default(kind.key(), blocked)
                .err()
                .map(Update::Failed),
            Command::SetPermissions(store) => {
                let rows = store
                    .entries()
                    .map(|(origin, kind, state)| {
                        (
                            origin,
                            kind.key(),
                            if state.choice() == Some(true) { 1 } else { 2 },
                        )
                    })
                    .collect::<Vec<_>>();
                self.ladybird
                    .set_permissions(&rows)
                    .err()
                    .map(Update::Failed)
            }
            Command::SetPermission(origin, kind, state) => self
                .ladybird
                .set_permission(&origin, kind.key(), state.choice())
                .err()
                .map(Update::Failed),
            Command::PrivateSitePermissions(tab, origin, change) => {
                use super::{PRIVATE_PERMISSION_KINDS, PrivatePermissionChange};
                use elaris_core::permissions::{PermissionKind, PermissionState};

                let view = self
                    .views
                    .get_mut(&tab)
                    .filter(|view| view.view.is_private())?;
                let mut permissions = [PermissionState::Ask; PermissionKind::ALL.len()];
                for kind in PRIVATE_PERMISSION_KINDS {
                    let choice = match change {
                        PrivatePermissionChange::Set(selected, state) if selected == kind => {
                            Some(state)
                        }
                        PrivatePermissionChange::Reset => Some(PermissionState::Ask),
                        _ => None,
                    };
                    permissions[kind.index()] = view
                        .view
                        .private_site_permission(&origin, kind, choice)
                        .ok()
                        .flatten()?;
                }
                Some(Update::Tab(
                    tab,
                    TabUpdate::PrivateSitePermissions(origin, permissions),
                ))
            }
            Command::PrivateSiteForceDark(tab, origin, change) => {
                if !self
                    .views
                    .get(&tab)
                    .is_some_and(|view| view.view.is_private())
                {
                    return None;
                }
                let host = elaris_core::permissions::PermissionStore::host(&origin)?;
                if let PrivateForceDarkChange::Set(choice) = change {
                    match choice.enabled() {
                        Some(enabled) => {
                            self.private_force_dark_overrides
                                .insert(host.clone(), enabled);
                        }
                        None => {
                            self.private_force_dark_overrides.remove(&host);
                        }
                    }
                    let sites = self.private_force_dark_engine_sites();
                    if let Err(error) = self
                        .ladybird
                        .set_private_force_dark(self.force_dark && self.dark, &sites)
                    {
                        return Some(Update::Tab(tab, TabUpdate::Error(error)));
                    }
                    for view in self
                        .views
                        .values_mut()
                        .filter(|view| view.view.is_private())
                    {
                        view.thumbnail_capture.invalidate();
                    }
                }
                let choice = self
                    .private_force_dark_overrides
                    .get(&host)
                    .copied()
                    .map_or(
                        elaris_core::settings::SiteForceDark::FollowGlobal,
                        |enabled| {
                            if enabled {
                                elaris_core::settings::SiteForceDark::ForceOn
                            } else {
                                elaris_core::settings::SiteForceDark::ForceOff
                            }
                        },
                    );
                Some(Update::Tab(
                    tab,
                    TabUpdate::PrivateSiteForceDark(origin, choice),
                ))
            }
            Command::Processes(tab) => {
                let processes = self.ladybird.processes().map(|mut processes| {
                    for process in &mut processes {
                        process.contexts = self.contexts_of(process);
                    }
                    processes
                });
                Some(Update::Processes(tab, processes))
            }
            Command::Extensions(tab, action) => Some(Update::Extensions(
                tab,
                self.ladybird.manage_extensions(action),
            )),
            Command::EndProcess(tab, id, pid) => self
                .end_process(id, pid)
                .err()
                .map(|error| Update::EndProcessFailed(tab, error)),
            Command::SetDownloadDirectory(path) => {
                configure_download_directory(&mut self.ladybird, path.as_deref())
                    .err()
                    .map(|error| Update::DownloadDirectoryFailed(error, ContextKey::DEFAULT))
            }
            Command::SetDisplay(tabs, display) => {
                // Update every view even if one fails, reporting only the first error.
                let mut failed = None;
                for view in tabs.iter().filter_map(|tab| self.views.get(tab)) {
                    if let Err(error) = view.view.set_display_metadata(display) {
                        failed.get_or_insert(error);
                    }
                }
                failed.map(Update::Failed)
            }
            other => self.apply_tab_command(other),
        };
        if report_surfaces {
            self.report_surfaces();
        }
        update
    }

    fn handle_events(&mut self) -> Vec<Update> {
        let updates = self.collect_updates();
        self.retire_idle();
        updates
    }

    #[cfg(target_os = "macos")]
    fn public_download_progress(&self) -> elaris_core::downloads::PublicProgress {
        elaris_core::downloads::PublicProgress::from_downloads(self.downloads.values())
    }

    /// Closes every view, then keeps Ladybird running briefly so helper processes see them go.
    fn close(self) {
        let Self {
            views,
            mut ladybird,
            ..
        } = self;
        drop(views);
        let deadline = Instant::now() + CLOSE_GRACE;
        let _ = ladybird.suspend_downloads();
        while let Some(left) = deadline.checked_duration_since(Instant::now())
            && ladybird.wait(Some(left)).is_ok()
        {}
    }
}

impl Runtime {
    fn report_surfaces(&self) {
        let mut visible = 0;
        let mut visible_rgba_bytes = 0;
        let mut hidden_rgba_bytes = 0;
        let mut fallback_rgba_bytes = 0;
        for view in self.views.values() {
            let (width, height) = view.surface.pixels.size();
            let bytes = u64::from(width) * u64::from(height) * 4;
            if view.visible {
                visible += 1;
            }
            if view.showing_fallback {
                fallback_rgba_bytes += bytes;
            } else if view.visible {
                visible_rgba_bytes += bytes;
            } else {
                hidden_rgba_bytes += bytes;
            }
        }
        let hidden = self.views.len() - visible;
        eprintln!(
            "[perf surfaces] visible={visible} hidden={hidden} visible_rgba_bytes={visible_rgba_bytes} hidden_rgba_bytes={hidden_rgba_bytes} fallback_rgba_bytes={fallback_rgba_bytes}"
        );
    }

    /// Removes a view and its UI-owned callback events before its tab ID can be reused.
    fn close_view(&mut self, tab: TabId) {
        self.bindings.remove(&tab);
        let closed_private = self
            .views
            .remove(&tab)
            .is_some_and(|view| view.view.is_private());
        if closed_private && !self.views.values().any(|view| view.view.is_private()) {
            // The last private view is gone; the next private window starts empty.
            self.private_force_dark_overrides.clear();
            if let Err(error) = self.ladybird.reset_private_session() {
                elaris_core::log::warn!("engine", "could not reset the private session: {error}");
            }
        }
        // Destroying a view can raise final callbacks. Drop those with the queued ones before the
        // same tab ID can be assigned to a fresh view, while preserving browser-level events.
        self.events.borrow_mut().retain(|(view, event)| {
            *view != tab.raw()
                || matches!(
                    event,
                    Event::Download(_)
                        | Event::BrowsingDataCleared { .. }
                        | Event::PermissionSaved { .. }
                )
        });
        if let Some(order) = &mut self.hidden_order {
            order.retain(|id| *id != tab);
        }
        self.cache_reloads.retain(|_, reload| *reload != tab);
        self.thumbnails.remove(tab);
    }

    fn apply_tab_command(&mut self, command: Command) -> Option<Update> {
        let (tab, result) = match command {
            Command::BindTab(tab, key, lease) => {
                let bound = self.bind(key, lease);
                if let Err(error) = &bound {
                    elaris_core::log::warn!("engine", "cannot open a context: {error}");
                }
                self.bindings.insert(tab, bound);
                return None;
            }
            Command::Open(tab, surface, private, display, revision) => {
                (tab, self.open(tab, surface, private, display, revision))
            }
            Command::AdoptPopup {
                source,
                request,
                tab,
                surface,
                display,
            } => {
                let Some(opener) = self.views.get(&source) else {
                    return Some(Update::PopupClosed(tab));
                };
                match self
                    .ladybird
                    .adopt_popup(&opener.view, request, tab.raw(), display)
                {
                    Ok(Some(view)) => {
                        // Ladybird opens a popup in its opener's session.
                        if let Err(error) = self.insert_view(tab, view, surface, 0) {
                            return Some(Update::Tab(tab, TabUpdate::Error(error)));
                        }
                    }
                    Ok(None) => return Some(Update::PopupClosed(tab)),
                    Err(error) => return Some(Update::Tab(tab, TabUpdate::Error(error))),
                }
                return None;
            }
            Command::PreflightClose(tab) => {
                return match self.views.get_mut(&tab) {
                    Some(view) => view
                        .view
                        .preflight_close()
                        .err()
                        .map(|_| Update::CloseDecision(tab, false)),
                    None => Some(Update::CloseDecision(tab, true)),
                };
            }
            Command::ForgetSleep(tab) => {
                self.ladybird.forget_discarded(tab.raw());
                return None;
            }
            Command::Close(tab) => {
                self.close_view(tab);
                return None;
            }
            Command::CloseForReset(tab, epoch) => {
                self.close_view(tab);
                return Some(Update::ViewReset(tab, epoch));
            }
            Command::View(tab, command) => {
                let view = self.views.get_mut(&tab)?;
                if command.invalidates_preview() {
                    self.thumbnails.remove(tab);
                }
                let was_visible = view.visible;
                let sleep = matches!(command, ViewCommand::Sleep { .. });
                let result = apply_to_view(view, command);
                if sleep && let Err(error) = &result {
                    // Ladybird won't answer a request it failed, so the browser stops waiting.
                    elaris_core::log::warn!("engine", "could not put a tab to sleep: {error}");
                    return Some(Update::Tab(
                        tab,
                        TabUpdate::Slept {
                            kept: false,
                            blockers: 0,
                        },
                    ));
                }
                if result.is_ok() && view.visible != was_visible {
                    if let Some(order) = &mut self.hidden_order {
                        order.retain(|id| *id != tab);
                        if !view.visible {
                            order.push(tab);
                            self.hidden_frames_dirty = true;
                        }
                    }
                    // Even an idle page has a displayed Ladybird frame. Restore it without
                    // waiting for a new paint.
                    if view.visible && view.showing_fallback {
                        let _ = perf::time(Stage::RestoreFrame, || show_frame(view, false));
                    }
                }
                (tab, result)
            }
            Command::ClearCacheAndReload(tab) => {
                if !self.views.contains_key(&tab) {
                    return None;
                }
                (tab, self.clear_cache_for_reload(tab))
            }
            Command::ColorScheme(dark) => {
                self.dark = dark;
                return self
                    .ladybird
                    .set_color_scheme(dark)
                    .err()
                    .or_else(|| self.apply_force_dark())
                    .map(Update::Failed);
            }
            Command::Shutdown
            | Command::StartDownload(..)
            | Command::InSession(..)
            | Command::DownloadAction(..)
            | Command::SetDownloadDirectory(_)
            | Command::ClearBrowsingData(..)
            | Command::ClearOnQuit(..)
            | Command::SetAutoplay(..)
            | Command::SetContentBlocking(..)
            | Command::AddContentBlockerSubscription { .. }
            | Command::ImportContentBlockerList { .. }
            | Command::RemoveContentBlockerList { .. }
            | Command::GetContentBlockerLists(_)
            | Command::SetCustomContentBlockerFilters(..)
            | Command::SetForceDark(..)
            | Command::SelectionColors { .. }
            | Command::SetDisplay(..)
            | Command::SetPermissionDefault(..)
            | Command::SetPermissions(_)
            | Command::SetPermission(..)
            | Command::PrivateSitePermissions(..)
            | Command::PrivateSiteForceDark(..)
            | Command::Processes(_)
            | Command::Extensions(..)
            | Command::EndProcess(..) => {
                return None;
            }
        };
        result
            .err()
            .map(|error| Update::Tab(tab, TabUpdate::Error(error)))
    }

    fn open(
        &mut self,
        tab: TabId,
        surface: Surface,
        private: bool,
        display: elaris::engine_api::DisplayMetadata,
        preview_revision: u64,
    ) -> Result<(), String> {
        // A command sent before the browser noticed a restart can name a view this engine already opened.
        if let Some(existing) = self.views.get(&tab) {
            if existing.view.is_private() != private {
                return Err("tab already belongs to another session".into());
            }
            return Ok(());
        }
        let key = match self.bindings.remove(&tab) {
            // The context that was named, or the reason it cannot open. Never another session.
            Some(bound) => bound?,
            None if private => ContextKey::Private(ProfileId::DEFAULT),
            None => ContextKey::DEFAULT,
        };
        if matches!(key, ContextKey::Private(_)) != private {
            return Err("view does not match its context".into());
        }
        let view = self.ladybird.create_view_in(tab.raw(), display, key)?;
        self.insert_view(tab, view, surface, preview_revision)
    }

    /// Makes sure the native session of a context the engine does not serve by default is open,
    /// holding the profile's lease for as long as it stays open.
    fn bind(
        &mut self,
        key: ContextKey,
        lease: Option<Arc<ProfileLease>>,
    ) -> Result<ContextKey, String> {
        let ContextKey::Persistent(profile, container) = key else {
            return Ok(key);
        };
        if key == ContextKey::DEFAULT {
            return Ok(key);
        }
        if self.retiring.contains(&key) {
            self.close_session_of(key)?;
        }
        let open = self.sessions.contains_key(&key);
        let lease = match self.sessions.get(&key) {
            Some(held) => Arc::clone(held),
            None => lease
                .filter(|lease| lease.id() == profile)
                .ok_or("a context outside the default needs its profile's lease")?,
        };
        // Also refuses a profile whose deletion has begun, whether or not its session is open.
        let roots = lease
            .native_roots(container)
            .map_err(|error| error.to_string())?
            .ok_or("a context outside the default needs directories of its own")?;
        if open {
            return Ok(key);
        }
        self.ladybird.open_context(key, &roots)?;
        // A session never runs without what its profile chose for it. One that cannot be set up
        // is closed again rather than left to run on the engine's own defaults.
        self.sessions.insert(key, lease);
        if let Err(error) = self.apply_session_settings(key) {
            if self.ladybird.close_context(key).is_ok() {
                self.sessions.remove(&key);
            }
            return Err(error);
        }
        Ok(key)
    }

    /// Closes the native sessions nothing uses: no view, no tab about to open one. A session a
    /// download still holds, or one that fails to close, stays open with its lease, so its profile
    /// cannot be deleted under it, and is tried again at the next pass.
    fn retire_idle(&mut self) {
        let wanted = |key: ContextKey| {
            let ContextKey::Persistent(profile, container) = key else {
                return true;
            };
            let id = BrowsingContextId::Persistent(profile, container);
            self.views.values().any(|view| view.view.context() == id)
                || self
                    .bindings
                    .values()
                    .any(|bound| bound.as_ref() == Ok(&key))
        };
        let idle: Vec<ContextKey> = self
            .sessions
            .keys()
            .copied()
            .filter(|key| !wanted(*key))
            .collect();
        for key in idle {
            match self.close_session_of(key) {
                Ok(()) => {}
                // A download or a late callback still holds it. Not a failure to report.
                Err(error)
                    if error == "session in use" || error == "session still owns downloads" => {}
                Err(error) => {
                    if error == "session still draining" {
                        self.retiring.insert(key);
                    }
                    elaris_core::log::warn!("engine", "could not retire a session: {error}");
                }
            }
        }
    }

    /// Closes a context's native session and forgets everything kept for it. It stays registered,
    /// with its lease, if Ladybird cannot close it yet.
    fn close_session_of(&mut self, key: ContextKey) -> Result<(), String> {
        self.ladybird.close_context(key)?;
        self.sessions.remove(&key);
        self.retiring.remove(&key);
        // A reopened session numbers its transfers again from the start.
        self.native_download_ids
            .retain(|(session, _), _| *session != Some(key));
        self.native_ids_by_download
            .retain(|_, (session, _)| *session != Some(key));
        Ok(())
    }

    /// Starts showing `view`'s frames in `surface`, in the GPU's memory where it can.
    fn insert_view(
        &mut self,
        tab: TabId,
        #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(unused_mut))] mut view: WebView,
        surface: Surface,
        preview_revision: u64,
    ) -> Result<(), String> {
        if view.is_private() {
            let sites = self.private_force_dark_engine_sites();
            self.ladybird
                .set_private_force_dark(self.force_dark && self.dark, &sites)?;
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(gpu) = &surface.gpu {
            #[cfg(target_os = "linux")]
            gpu.begin_view();
            view.set_gpu_frames(true)?;
            let waker = match &self.gpu_waker {
                Some(waker) => std::sync::Arc::clone(waker),
                None => {
                    let waker = std::sync::Arc::new(self.ladybird.waker()?);
                    self.gpu_waker = Some(std::sync::Arc::clone(&waker));
                    waker
                }
            };
            gpu.on_completed(move || waker.wake());
        }
        self.views.insert(
            tab,
            View {
                view,
                surface,
                gate: FrameGate::default(),
                visible: true,
                showing_fallback: false,
                preview_revision,
                preview_committed: false,
                thumbnail_capture: ThumbnailCapture::default(),
                timing: Timing::default(),
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                released_serial: 0,
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                gpu_waiting: false,
                #[cfg(target_os = "linux")]
                bitmap_requested: false,
                hosted: false,
            },
        );
        Ok(())
    }

    /// Frees the surfaces Rune's GPU has finished with, and shows the frames that waited for one.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn release_gpu_frames(&mut self) -> Vec<Update> {
        let mut updates = Vec::new();
        for (&tab, view) in &mut self.views {
            let Some(gpu) = &view.surface.gpu else {
                continue;
            };
            #[cfg(target_os = "linux")]
            if gpu.take_host_failure() {
                view.gpu_waiting = true;
            }
            let completed = gpu.completed();
            if completed > view.released_serial {
                view.released_serial = completed;
                let _ = view.view.release_frames(completed);
            }
            // Rune accepted a buffer it then could not import: the page stays blank until it
            // shows bitmaps, which the Compositor paints next. A subsurface already showing the
            // page covers for it.
            #[cfg(target_os = "linux")]
            if gpu.take_rune_failure()
                && !view.bitmap_requested
                && !(view.hosted && gpu.subsurface_shown())
            {
                if let Err(error) = view.view.set_gpu_frames(false) {
                    updates.push(Update::Tab(tab, TabUpdate::Error(error)));
                    continue;
                }
                view.bitmap_requested = true;
                view.gpu_waiting = false;
            }
            // A frame waits for a surface to come free, or for its subsurface buffer to be made.
            #[cfg(target_os = "linux")]
            {
                if view.gpu_waiting && gpu.waiting_for_buffer() {
                    continue;
                }
                view.gpu_waiting |= gpu.buffer_ready();
            }
            if std::mem::take(&mut view.gpu_waiting) {
                #[cfg(target_os = "linux")]
                view.gate.replay_current_frame();
                if let Err(error) = show_frame(view, false) {
                    updates.push(Update::Tab(tab, TabUpdate::Error(error)));
                }
            }
        }
        updates
    }

    /// Keeps full frames for the newest hidden views that have painted.
    fn trim_hidden_frames(&mut self) {
        if !std::mem::take(&mut self.hidden_frames_dirty) {
            return;
        }
        let Some(order) = &self.hidden_order else {
            return;
        };
        let mut retained = 0;
        let mut changed = false;
        for id in order.iter().rev() {
            let Some(view) = self.views.get_mut(id) else {
                continue;
            };
            if view.showing_fallback || view.surface.pixels.size() == (0, 0) {
                continue;
            }
            retained += 1;
            if retained > RETAINED_HIDDEN_FRAMES
                && perf::time(Stage::EvictFrame, || evict_frame(view))
            {
                changed = true;
            }
        }
        if changed && perf::enabled() {
            self.report_surfaces();
        }
    }

    /// Turns the events Ladybird raised into updates, showing each tab's new frame if it has
    /// one. Events from views that have closed since are dropped.
    fn collect_updates(&mut self) -> Vec<Update> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let mut updates = self.release_gpu_frames();
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let mut updates = Vec::new();
        let events = std::mem::take(&mut *self.events.borrow_mut());
        let mut painted: Vec<(TabId, bool)> = Vec::new();
        let mut surface_size_changed = false;
        for (id, event) in events {
            if let Event::Download(update) = event {
                let native_id = (None, update.native_id());
                let Some(id) = self
                    .native_download_ids
                    .get(&native_id)
                    .copied()
                    .or_else(|| DownloadId::next().ok())
                else {
                    continue;
                };
                self.native_download_ids.insert(native_id, id);
                self.native_ids_by_download.insert(id, native_id);
                self.downloads.insert(id, update.clone().into_download(id));
                let origin = self.engine_download_origin(update.private);
                updates.push(Update::Download(id, update, origin));
                continue;
            }
            if let Event::SessionCommand(session, update) = event {
                updates.extend(self.session_download_update(session, update));
                continue;
            }
            if let Event::BrowsingDataCleared { request, cleared } = event {
                if let Some(tab) = self.cache_reloads.remove(&request) {
                    if cleared {
                        self.thumbnails.remove(tab);
                        if let Some(view) = self.views.get_mut(&tab)
                            && let Err(error) = view.view.reload_bypassing_cache()
                        {
                            updates.push(Update::Tab(tab, TabUpdate::Error(error)));
                        }
                    } else {
                        updates.push(Update::Tab(
                            tab,
                            TabUpdate::Error(
                                "Ladybird could not clear the cache before reloading".to_owned(),
                            ),
                        ));
                    }
                } else if !cleared {
                    elaris_core::log::warn!(
                        "engine",
                        "Ladybird could not clear the selected browsing data"
                    );
                }
                continue;
            }
            if let Event::PermissionSaved {
                origin,
                key,
                allowed,
            } = event
            {
                use elaris_core::permissions::{PermissionKind, PermissionState};
                if let Some(kind) = PermissionKind::from_key(&key) {
                    let state = if allowed {
                        PermissionState::Allow
                    } else {
                        PermissionState::Block
                    };
                    // A choice from a view that is gone cannot be attributed, so it is dropped
                    // rather than offered to every window.
                    if let Some(view) = self.views.get(&TabId::from_raw(id)) {
                        updates.push(Update::PermissionSaved(
                            origin,
                            kind,
                            state,
                            view.view.context().key(),
                        ));
                    }
                }
                continue;
            }
            let tab = TabId::from_raw(id);
            let Some(view) = self.views.get_mut(&tab) else {
                continue;
            };
            let update = match event {
                Event::NewTab {
                    url,
                    request,
                    activate,
                } => {
                    updates.push(Update::NewTab(tab, url, request, activate));
                    continue;
                }
                Event::Peek { url, request } => {
                    updates.push(Update::Peek(tab, url, request));
                    continue;
                }
                Event::Snapshot {
                    revision,
                    frame: snapshot,
                    edge_color,
                } => {
                    if !view.preview_committed
                        || revision != view.preview_revision
                        || revision != view.surface.preview_source.revision()
                    {
                        continue;
                    }
                    if let Some(color) = edge_color {
                        view.surface.note_edge_color(color);
                    } else if let Some(frame) = &snapshot {
                        view.surface
                            .note_edges(frame.width, frame.height, &frame.rgba);
                    }
                    let sample = snapshot.and_then(|frame| {
                        thumbnails::snapshot(frame.width, frame.height, frame.rgba)
                    });
                    view.thumbnail_capture.completed(sample.is_some());
                    if let Some(pixels) =
                        sample.and_then(|sample| self.thumbnails.store(tab, sample, &view.surface))
                    {
                        updates.push(Update::Thumbnail(
                            tab,
                            Thumbnail {
                                source: view.surface.preview_source.clone(),
                                revision,
                                pixels,
                            },
                        ));
                    }
                    continue;
                }
                Event::LoadError(error) => {
                    view.thumbnail_capture.invalidate();
                    TabUpdate::LoadError(error)
                }
                Event::HoveredLink(url) => TabUpdate::HoveredLink(url),
                Event::Tooltip(text) => TabUpdate::Tooltip(text),
                Event::Cursor(name) => TabUpdate::Cursor(name),
                Event::PageDialog(dialog) => TabUpdate::PageDialog(dialog),
                Event::Popup { request, activate } => {
                    updates.push(Update::Popup(tab, request, activate));
                    continue;
                }
                Event::SourceTab { request, activate } => {
                    updates.push(Update::SourceTab(tab, request, activate));
                    continue;
                }
                Event::ExtensionSize { width, height } => {
                    updates.push(Update::ExtensionSize(tab, [width, height]));
                    continue;
                }
                Event::ExtensionPopup { request, name } => {
                    updates.push(Update::ExtensionPopup(tab, request, name));
                    continue;
                }
                Event::Activate => {
                    updates.push(Update::Activate(tab));
                    continue;
                }
                Event::PopupClosed => {
                    updates.push(Update::PopupClosed(tab));
                    continue;
                }
                Event::WebFullscreen(active) => TabUpdate::WebFullscreen(active),
                Event::PlayingAudio(playing) => TabUpdate::PlayingAudio(playing),
                Event::Crashed(crash) => TabUpdate::Crashed(crash),
                Event::Translation(translation) => TabUpdate::Translation(translation),
                Event::Discarded { kept, blockers } => TabUpdate::Slept { kept, blockers },
                Event::WheelResult {
                    cancelled,
                    scrolled_horizontally,
                } => TabUpdate::WheelResult {
                    cancelled,
                    scrolled_horizontally,
                },
                Event::RemoteLayer { context_id } => TabUpdate::RemoteLayer(context_id),
                Event::PermissionPrompt(prompt) => TabUpdate::PermissionPrompt(prompt),
                Event::ExternalUrl(request) => TabUpdate::ExternalUrl(request),
                Event::Passkey(prompt) => TabUpdate::Passkey(prompt),
                Event::Accessibility(event) => TabUpdate::Accessibility(event),
                Event::PermissionUse { key, visible } => {
                    let Some(kind) = elaris_core::permissions::PermissionKind::from_key(&key)
                    else {
                        continue;
                    };
                    TabUpdate::PermissionUse(kind, visible)
                }
                Event::FormPicker(picker) => {
                    updates.push(Update::FormPicker(tab, picker));
                    continue;
                }
                Event::CloseDecision(approved) => {
                    updates.push(Update::CloseDecision(tab, approved));
                    continue;
                }
                Event::ContextMenu(menu) => {
                    updates.push(Update::ContextMenu(tab, menu));
                    continue;
                }
                Event::Clipboard(text) => {
                    updates.push(Update::Clipboard(tab, text));
                    continue;
                }
                Event::PointerLock(locked) => {
                    updates.push(Update::PointerLock(tab, locked));
                    continue;
                }
                Event::ImeCaret(rect) => TabUpdate::ImeCaret(rect),
                Event::Navigation(_) | Event::NavigationCommitted(_) => {
                    self.thumbnails.remove(tab);
                    view.thumbnail_capture.invalidate();
                    // A ready-to-paint notification earlier in this batch predates this event.
                    if let Some((_, sample)) = painted.iter_mut().find(|(id, _)| *id == tab) {
                        *sample = false;
                    }
                    match event {
                        Event::Navigation(url) => {
                            view.preview_committed = false;
                            TabUpdate::Navigation(url)
                        }
                        Event::NavigationCommitted(url) => {
                            view.preview_committed = true;
                            TabUpdate::NavigationCommitted(url)
                        }
                        _ => unreachable!(),
                    }
                }
                Event::Title(title) => TabUpdate::Title(title),
                Event::Loading(loading) => {
                    if !loading {
                        view.thumbnail_capture.invalidate();
                    }
                    TabUpdate::Loading(loading)
                }
                Event::Extension(button) => TabUpdate::Extension(button),
                Event::ExtensionPrompt(prompt) => TabUpdate::ExtensionPrompt(prompt),
                Event::Favicon(favicon) => TabUpdate::Favicon(favicon),
                Event::FindResult {
                    request_id,
                    current_match_index,
                    total_match_count,
                } => TabUpdate::FindResult {
                    request_id,
                    result: FindResult {
                        current_match_index,
                        total_match_count,
                    },
                },
                Event::Screenshot(result) => {
                    updates.push(Update::Screenshot(tab, result));
                    continue;
                }
                Event::ContextImage(image) => {
                    if let Some(image) = image {
                        updates.push(Update::ContextImage(tab, image));
                    }
                    continue;
                }
                Event::SelectedText { request_id, text } => {
                    updates.push(Update::FindSelection(tab, request_id, text));
                    continue;
                }
                Event::NavigationItems { request, items } => {
                    TabUpdate::NavigationItems { request, items }
                }
                Event::History { back, forward } => TabUpdate::History { back, forward },
                Event::Download(_) | Event::SessionCommand(..) => {
                    unreachable!("download events are handled above")
                }
                Event::PermissionSaved { .. } | Event::BrowsingDataCleared { .. } => {
                    unreachable!("browser-level events are handled above")
                }
                Event::ReadyToPaint => {
                    if let Some((_, sample)) = painted.iter_mut().find(|(id, _)| *id == tab) {
                        *sample = view.preview_committed;
                    } else {
                        painted.push((tab, view.preview_committed));
                    }
                    continue;
                }
            };
            updates.push(Update::Tab(tab, update));
        }
        for (tab, sample) in painted {
            let Some(view) = self.views.get_mut(&tab) else {
                continue;
            };
            let new_hidden_frame = self.hidden_order.is_some()
                && !view.visible
                && !view.showing_fallback
                && view.surface.pixels.size() == (0, 0);
            let previous_size = perf::enabled().then(|| view.surface.pixels.size());
            match show_frame(view, sample) {
                Ok(Some(sample)) => {
                    if let Some(pixels) = self.thumbnails.store(tab, sample, &view.surface) {
                        updates.push(Update::Thumbnail(
                            tab,
                            Thumbnail {
                                source: view.surface.preview_source.clone(),
                                revision: view.preview_revision,
                                pixels,
                            },
                        ));
                    }
                }
                Ok(None) => {}
                Err(error) => updates.push(Update::Tab(tab, TabUpdate::Error(error))),
            }
            self.hidden_frames_dirty |= new_hidden_frame && view.surface.pixels.size() != (0, 0);
            surface_size_changed |=
                previous_size.is_some_and(|size| size != view.surface.pixels.size());
        }
        if surface_size_changed {
            self.report_surfaces();
        }
        updates
    }

    /// Stop page activity before erasing persistent data. Only the engine thread pumps Ladybird.
    fn clear_on_quit(&mut self, data: elaris::engine_api::BrowsingData) -> Result<(), String> {
        const REQUEST: u64 = 1; // Manual clears use request zero.
        self.views.clear();
        self.ladybird.suspend_downloads()?;
        let close_deadline = Instant::now() + CLOSE_GRACE;
        while let Some(left) = close_deadline.checked_duration_since(Instant::now()) {
            self.ladybird.wait(Some(left))?;
        }
        self.ladybird.clear_browsing_data(None, data, REQUEST)?;
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let events = std::mem::take(&mut *self.events.borrow_mut());
            for (_, event) in events {
                if let Event::BrowsingDataCleared {
                    request: REQUEST,
                    cleared,
                } = event
                {
                    return if cleared {
                        Ok(())
                    } else {
                        Err("Ladybird could not clear the selected data".to_owned())
                    };
                }
            }
            let left = deadline
                .checked_duration_since(Instant::now())
                .ok_or_else(|| "Ladybird did not confirm the cleanup in time".to_owned())?;
            self.ladybird.wait(Some(left))?;
        }
    }

    /// The context a transfer of the engine's own sessions belongs to: the default profile's
    /// ordinary session, or the one private session, which is whichever profile's private views
    /// are open.
    fn engine_download_origin(&self, private: bool) -> ContextKey {
        if !private {
            return ContextKey::DEFAULT;
        }
        let profile = self
            .views
            .values()
            .find_map(|view| match view.view.context() {
                BrowsingContextId::Ephemeral(profile, _) => Some(profile),
                BrowsingContextId::Persistent(..) => None,
            });
        ContextKey::Private(profile.unwrap_or(ProfileId::DEFAULT))
    }

    /// An action on a transfer of the engine's own sessions. A private window reaches only
    /// private transfers and an ordinary one only ordinary ones, whichever identifier it names.
    fn engine_download_action(
        &mut self,
        id: DownloadId,
        action: super::DownloadAction,
        private: bool,
    ) -> Result<(), String> {
        if self
            .downloads
            .get(&id)
            .is_some_and(|download| download.private != private)
        {
            return Err("download belongs to another session".to_owned());
        }
        self.download_action(None, id, action)
    }

    /// The browsing contexts of the tabs a process hosts, without repeats.
    fn contexts_of(&self, process: &elaris_core::processes::Process) -> Vec<BrowsingContextId> {
        let mut contexts = Vec::new();
        for tab in process.tabs.iter().filter(|tab| tab.view != 0) {
            if let Some(view) = self.views.get(&TabId::from_raw(tab.view)) {
                let context = view.view.context();
                if !contexts.contains(&context) {
                    contexts.push(context);
                }
            }
        }
        contexts
    }

    /// Ends the process the Task Manager listed under this child ID and process ID. A pair that
    /// no longer names a live process, such as one a replacement has since taken over, ends
    /// nothing: the child ID is never reused, and the process ID has to agree with it.
    fn end_process(&mut self, id: u64, pid: i64) -> Result<(), String> {
        let processes = self.ladybird.processes()?;
        match processes.iter().find(|process| process.id == id) {
            // Already gone, which is what was asked for.
            None => Ok(()),
            Some(process) if process.pid != pid => {
                Err("the process was replaced since it was listed".to_owned())
            }
            Some(process) if !process.can_end() => {
                Err("the browser's own process cannot be ended".to_owned())
            }
            Some(_) => self.ladybird.end_process(id),
        }
    }

    fn clear_cache_for_reload(&mut self, tab: TabId) -> Result<(), String> {
        // Only the cache of the session the tab belongs to may be cleared for it.
        let context = self
            .views
            .get(&tab)
            .map(|view| view.view.context())
            .ok_or("tab has no open view")?;
        let session = match context {
            BrowsingContextId::Persistent(profile, container) => {
                Some(ContextKey::Persistent(profile, container))
                    .filter(|key| *key != ContextKey::DEFAULT)
            }
            // A private session holds its cache in memory and shares nothing with persistent
            // data, so a reload that bypasses the cache is all it needs. Clearing another
            // session's cache for it would be wrong.
            BrowsingContextId::Ephemeral(..) => {
                return self
                    .views
                    .get_mut(&tab)
                    .ok_or("tab has no open view")?
                    .view
                    .reload_bypassing_cache();
            }
        };
        let request = loop {
            let request = self.next_cache_clear_request;
            self.next_cache_clear_request = self.next_cache_clear_request.wrapping_add(1).max(2);
            if !self.cache_reloads.contains_key(&request) {
                break request;
            }
        };
        self.cache_reloads.insert(request, tab);
        let cache = elaris::engine_api::BrowsingData {
            cache: true,
            ..Default::default()
        };
        let cleared = match session {
            Some(key) => self.ladybird.clear_context_data(key, None, cache, request),
            None => self.ladybird.clear_browsing_data(None, cache, request),
        };
        if let Err(error) = cleared {
            self.cache_reloads.remove(&request);
            return Err(error);
        }
        Ok(())
    }
}

fn apply_to_view(view: &mut View, command: ViewCommand) -> Result<(), String> {
    if command.invalidates_preview() {
        // Count the applied requests, rather than reading the UI's counter, which can
        // already include commands still in flight.
        view.preview_revision += 1;
        view.preview_committed = false;
        view.thumbnail_capture.invalidate();
    }
    if matches!(
        command,
        ViewCommand::Resize { .. } | ViewCommand::SetZoom(_)
    ) {
        view.thumbnail_capture.invalidate();
    }
    let web = &mut view.view;
    match command {
        ViewCommand::LoadPrepared { source, request } => web.load_prepared(source.raw(), request),
        ViewCommand::DiscardPrepared(request) => web.discard_prepared(request),
        ViewCommand::OpenContext { request, new_tab } => web.open_context_target(request, new_tab),
        ViewCommand::PrepareContext(request) => web.prepare_context_target(request),
        ViewCommand::PeekContext(request) => web.peek_context_target(request),
        ViewCommand::CopyContextImage(request) => web.copy_context_image(request),
        ViewCommand::MediaAction(action) => web.media_action(action),
        ViewCommand::ExtensionMenuItem(item) => web.click_extension_menu_item(item),
        ViewCommand::SetMuted(muted) => web.set_muted(muted),
        ViewCommand::Find { query, request_id } => web.find(&query, request_id),
        ViewCommand::FindNext { request_id } => web.find_next(request_id),
        ViewCommand::FindPrevious { request_id } => web.find_previous(request_id),
        ViewCommand::FindEnd => web.find_end(),
        ViewCommand::ExitWebFullscreen => web.exit_web_fullscreen(),
        ViewCommand::SetAccessibility(enabled) => web.set_accessibility(enabled),
        ViewCommand::AccessibilityAction { node, action } => web.accessibility_action(node, action),
        ViewCommand::AccessibilitySetValue { node, value } => {
            web.accessibility_set_value(node, value)
        }
        ViewCommand::AccessibilitySelect { node, start, end } => {
            web.accessibility_select(node, start, end)
        }
        ViewCommand::ReplyToExternalUrl { request_id, open } => {
            web.reply_to_external_url(request_id, open)
        }
        ViewCommand::ReplyToPasskey { request_id, answer } => {
            web.reply_to_passkey(request_id, answer)
        }
        ViewCommand::ReplyToPermission { request_id, choice } => {
            web.reply_to_permission(request_id, choice)
        }
        ViewCommand::AllowPermissionWhileVisiting { request_id } => {
            web.allow_permission_while_visiting(request_id)
        }
        ViewCommand::ReplyToDialog {
            request_id,
            response,
        } => web.reply_to_dialog(request_id, response.as_deref()),
        ViewCommand::SelectedText { request_id } => web.selected_text(request_id),
        ViewCommand::Screenshot { full } => web.take_screenshot(full),
        ViewCommand::Sleep {
            memory_pressure,
            force,
        } => web.discard(memory_pressure, force),
        ViewCommand::Restore(url) => match web.restore_discarded() {
            Ok(true) => Ok(()),
            _ => web.load(&url),
        },
        ViewCommand::Translate { language, download } => web.translate(&language, download),
        ViewCommand::Edit(edit) => web.edit(&edit),
        ViewCommand::Load(url) => web.load(&url),
        ViewCommand::Extension(command) => web.extension(command),
        ViewCommand::Reload => web.reload(),
        ViewCommand::ReloadBypassingCache => web.reload_bypassing_cache(),
        ViewCommand::ViewSource => web.view_source(),
        ViewCommand::SetZoom(zoom) => web.set_zoom(f64::from(zoom) / 100.0),
        ViewCommand::TraverseToStep(step) => web.traverse_to_step(step),
        ViewCommand::NavigationItems { direction, request } => {
            web.navigation_items(direction, request)
        }
        ViewCommand::StopLoading => web.stop_loading(),
        ViewCommand::Traverse(delta) => web.traverse_history(delta),
        ViewCommand::Resize {
            width,
            height,
            scale,
        } => {
            view.gate.laid_out_at(scale);
            view.timing.resized((width as u32, height as u32));
            web.resize(width, height, scale)
        }
        ViewCommand::Mouse(event) => {
            view.timing.input();
            if event.kind == MouseKind::Wheel {
                view.thumbnail_capture.scrolled();
            }
            web.mouse_event(event)
        }
        ViewCommand::Pinch(event) => {
            view.timing.input();
            web.pinch_event(event)
        }
        ViewCommand::AnswerPointerLock(granted) => web.answer_pointer_lock(granted),
        ViewCommand::ReleasePointerLock => web.release_pointer_lock(),
        ViewCommand::FileDrag {
            stage,
            point,
            modifiers,
            paths,
        } => {
            view.timing.input();
            web.file_drag_event(stage, point, modifiers, &paths)
        }
        ViewCommand::Key(event) => {
            view.timing.input();
            web.key_event(event)
        }
        ViewCommand::ReplyToPicker {
            request_id,
            response,
        } => web.reply_to_picker(request_id, response.as_deref()),
        ViewCommand::Focus(focused) => web.set_focus(focused),
        ViewCommand::Visible(visible) => {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if view.visible
                && !visible
                && view.preview_committed
                && view.preview_revision == view.surface.preview_source.revision()
                && view
                    .surface
                    .gpu
                    .as_ref()
                    .is_some_and(|gpu| !gpu.shows_bitmap())
            {
                web.request_snapshot(view.preview_revision)?;
            }
            web.set_visible(visible)?;
            view.visible = visible;
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        ViewCommand::HostLayer(hosted) if hosted == view.hosted => Ok(()),
        ViewCommand::HostLayer(hosted) => {
            #[cfg(target_os = "macos")]
            {
                web.set_remote_layer(hosted)?;
                view.hosted = hosted;
                Ok(())
            }
            #[cfg(target_os = "linux")]
            {
                if let Some(gpu) = &view.surface.gpu {
                    if hosted && view.bitmap_requested && gpu.can_host() {
                        web.set_gpu_frames(true)?;
                        view.bitmap_requested = false;
                    }
                    gpu.set_hosted(hosted);
                }
                view.gpu_waiting = false;
                view.hosted = hosted;
                // Re-present the current frame immediately; a static page may not paint again
                // soon enough to make the renderer switch visible.
                view.gate.replay_current_frame();
                let _ = show_frame(view, false)?;
                Ok(())
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            {
                view.hosted = hosted;
                Ok(())
            }
        }
    }
}
