// SPDX-License-Identifier: GPL-3.0-only

use super::view_commands::apply_to_view;
use super::{
    Command, ContextKey, PrivateForceDarkChange, Runtime, Stage, TabUpdate, Update, ViewCommand,
    configure_download_directory, perf, restore_frame,
};

impl Runtime {
    /// Applies `command`, returning the error to report if it failed. Commands for a tab that
    /// has closed are dropped: the browser may have sent them before it closed the tab.
    pub(super) fn dispatch(&mut self, command: Command) -> Option<Update> {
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
            Command::SetSpareRenderer(enabled) => self
                .ladybird
                .set_spare_renderer(enabled)
                .err()
                .map(Update::Failed),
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
            Command::ClearBrowsingData(since, data) => self
                .ladybird
                .clear_browsing_data(since, data, 0)
                .err()
                .map(Update::Failed),
            Command::ClearOnQuit(lease, data, finished) => {
                let _ = finished.0.send(self.clear_on_quit(lease, data));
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
                use crate::engine::{PRIVATE_PERMISSION_KINDS, PrivatePermissionChange};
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
                    for (&tab, view) in &mut self.views {
                        if view.view.is_private() {
                            self.previews.restart(tab, view);
                        }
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
            Command::ReportWindow(report) => {
                if let Err(error) = self.ladybird.report_window(&report) {
                    elaris_core::log::error!("extensions", "{error}");
                }
                None
            }
            Command::WindowRequestDone(id, result) => {
                self.ladybird.window_request_done(id, result);
                None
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
            Command::Extensions(tab, generation, target, action) => Some(Update::Extensions(
                tab,
                generation,
                target,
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

    fn apply_tab_command(&mut self, command: Command) -> Option<Update> {
        let (tab, result) = match command {
            Command::Shields(key, policy) => {
                return self.change_shields(key, policy).err().map(|_| {
                    Update::ContentBlockerRulesRejected(
                        "Could not apply Shields policy".into(),
                        key,
                    )
                });
            }
            Command::ShieldsSnapshot(tab, logging) => {
                let snapshot = self.views.get(&tab)?.view.shields_snapshot(logging).ok()?;
                return Some(Update::Tab(tab, TabUpdate::Shields(snapshot)));
            }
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
            Command::AdoptExtensionSidebar {
                source,
                request,
                tab,
                surface,
                display,
            } => {
                let Some(opener) = self.views.get(&source) else {
                    return Some(Update::ExtensionSidebarClosed(tab));
                };
                match self.ladybird.adopt_extension_sidebar(
                    &opener.view,
                    request,
                    tab.raw(),
                    display,
                ) {
                    Ok(Some(view)) => {
                        if let Err(error) = self.insert_view(tab, view, surface, 0) {
                            return Some(Update::Tab(tab, TabUpdate::Error(error)));
                        }
                    }
                    Ok(None) => return Some(Update::ExtensionSidebarClosed(tab)),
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
                self.previews.before_command(tab, view, &command);
                let was_visible = view.visible;
                let sleep = matches!(command, ViewCommand::Sleep { .. });
                let handoff = matches!(command, ViewCommand::HostLayer(_));
                let result = apply_to_view(view, command, &mut self.bitmap_spare);
                self.hidden_frames_dirty |= handoff && !view.visible && view.holds_full_frame();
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
                    if !view.visible {
                        return self.previews.hidden(tab, view);
                    }
                    if let Err(error) = perf::time(Stage::RestoreFrame, || {
                        restore_frame(view, &mut self.bitmap_spare)
                    }) {
                        return Some(Update::Tab(tab, TabUpdate::Error(error)));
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
            | Command::SetSpareRenderer(_)
            | Command::ClearBrowsingData(..)
            | Command::ClearOnQuit(..)
            | Command::SetAutoplay(..)
            | Command::SetForceDark(..)
            | Command::SelectionColors { .. }
            | Command::SetDisplay(..)
            | Command::SetPermissionDefault(..)
            | Command::SetPermissions(_)
            | Command::SetPermission(..)
            | Command::PrivateSitePermissions(..)
            | Command::PrivateSiteForceDark(..)
            | Command::Processes(_)
            | Command::ReportWindow(_)
            | Command::WindowRequestDone(..)
            | Command::Extensions(..)
            | Command::EndProcess(..) => {
                return None;
            }
        };
        result
            .err()
            .map(|error| Update::Tab(tab, TabUpdate::Error(error)))
    }
}
