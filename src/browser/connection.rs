// SPDX-License-Identifier: GPL-3.0-only

//! Connecting the browser to its engine, and sending commands to the engine.

use super::Browser;
#[cfg(any(feature = "ladybird-bridge", windows, test))]
use crate::engine::Engine;
use crate::engine::{Command, ViewCommand};
use crate::tab::{Tab, TabId};

/// Window policy captured before borrowing the tab list. Every new or reopened page
/// receives the same initial commands, before its first viewport and load.
pub(super) struct ViewSetup {
    private: bool,
    display: elaris::engine_api::DisplayMetadata,
    zoom: u16,
    accessibility: bool,
}

impl ViewSetup {
    pub(super) fn open(
        &self,
        engine: &crate::engine::CommandBatch<'_>,
        tab: &mut Tab,
        popup: Option<(TabId, u64)>,
    ) {
        let id = tab.id();
        let surface = tab.surface.clone();
        if let Some((source, request)) = popup {
            engine.send(Command::AdoptPopup {
                source,
                request,
                tab: id,
                surface,
                display: self.display,
            });
        } else {
            engine.open(id, surface, self.private, self.display);
        }
        if tab.asleep {
            tab.asleep = false;
            tab.engine.deferred_load = false;
        }
        tab.engine.opened = true;
        let zoom = tab.zoom_override.unwrap_or(self.zoom);
        if zoom != 100 {
            engine.send(Command::View(id, ViewCommand::SetZoom(zoom)));
        }
        if self.accessibility {
            engine.send(Command::View(id, ViewCommand::SetAccessibility(true)));
        }
        if tab.muted {
            engine.send(Command::View(id, ViewCommand::SetMuted(true)));
        }
    }
}

impl Browser {
    pub(super) fn view_setup(&self) -> ViewSetup {
        ViewSetup {
            private: self.private,
            display: self.display,
            zoom: self.default_zoom,
            accessibility: self.accessibility,
        }
    }

    /// Sends a command that belongs to the application rather than to this window's profile: the
    /// Task Manager's and the shared filter lists'. The engine still refuses it from a private
    /// window when it would change what persists.
    pub(crate) fn send_application(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.application().send(command);
        }
    }

    pub(crate) fn send_engine(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// Paces this window's pages to the display it is on: open ones change now, and later ones
    /// open at it.
    #[cfg_attr(
        not(any(
            elaris_ui = "macos",
            all(elaris_ui = "linux", feature = "ladybird-bridge")
        )),
        allow(dead_code)
    )]
    pub(crate) fn set_display(&mut self, display: elaris::engine_api::DisplayMetadata) {
        if self.display != display {
            self.display = display;
            let tabs = self
                .tabs
                .iter()
                .filter(|tab| tab.engine.opened)
                .chain(self.peek.as_ref().map(|peek| &peek.page))
                .map(|tab| tab.id())
                .collect();
            self.send_engine(Command::SetDisplay(tabs, display));
        }
    }

    /// Whether pages can open yet: the engine has started and this browser is connected to it.
    pub(crate) fn engine_ready(&self) -> bool {
        self.engine.is_some()
    }

    /// Gives the browser the engine that shows its tabs, opening a view for each.
    #[cfg(any(feature = "ladybird-bridge", windows, test))]
    pub(crate) fn connect(&mut self, engine: Engine) {
        // Whether its views are private is the browser's own, whichever handle it was given.
        let engine = engine.in_mode(self.private);
        self.engine = Some(engine.clone());
        self.engine_restarts = engine.restarts();
        // Ladybird creates each view with its current global appearance. Set it before creating
        // any views, so their initial surface uses the interface's scheme too.
        self.send_color_scheme();
        let visible = self.visible_tabs();
        let setup = self.view_setup();
        let engine = engine.batch();
        for tab in &mut self.tabs {
            if !tab.is_internal()
                && !tab.asleep
                && (!tab.engine.deferred_load || visible.contains(&Some(tab.id())))
            {
                setup.open(&engine, tab, None);
            }
        }
        for tab in &mut self.tabs {
            if tab.is_internal() || !tab.engine.opened {
                continue;
            }
            let Some(request_id) = tab.find.begin_navigation() else {
                continue;
            };
            engine.send(Command::View(
                tab.id(),
                ViewCommand::Find {
                    query: tab.find.query.clone(),
                    request_id,
                },
            ));
        }
    }

    /// Records that the engine cannot run, which every tab shows.
    pub(crate) fn fail(&mut self, error: String) {
        for tab in &mut self.tabs {
            tab.error = Some(error.clone());
            tab.awaiting_close = false;
            tab.page_dialog = None;
            tab.permission_prompt = None;
            tab.external_url = None;
            tab.passkey = None;
            tab.permissions_in_use.fill(false);
            tab.web_fullscreen = false;
        }
        if let Some(peek) = &mut self.peek {
            peek.page.error = Some(error.clone());
            peek.page.permission_prompt = None;
            peek.page.passkey = None;
        }
        self.engine_error = Some(error);
    }

    /// Returns whether the tab needs an asynchronous close decision from the live view.
    pub(crate) fn preflight_close(&mut self, id: TabId) -> bool {
        if self.engine.is_none() || self.engine_error.is_some() {
            return false;
        }
        let Some(tab) = self.tab_mut(id).filter(|tab| {
            !tab.is_internal() && tab.engine.opened && tab.engine.pending_load.is_none()
        }) else {
            return false;
        };
        if !std::mem::replace(&mut tab.awaiting_close, true)
            && let Some(engine) = &self.engine
        {
            engine.send(Command::PreflightClose(id));
        }
        true
    }

    /// Asks the engine to close every page and stop, without waiting for it.
    pub(crate) fn shut_down(&mut self) {
        if let Some(engine) = &self.engine {
            engine.shut_down();
        }
    }

    /// Sends `command` to the tab's view, if the tab is open and there is an engine.
    pub(crate) fn send(&self, id: TabId, command: ViewCommand) {
        if let Some(engine) = &self.engine
            && let Some(tab) = self.page(id)
        {
            if command.invalidates_preview() {
                tab.surface.request_preview_invalidation();
            }
            engine.send(Command::View(id, command));
        }
    }
}
