// SPDX-License-Identifier: GPL-3.0-only

//! Sleeping tabs. Elaris decides which tabs sleep; Ladybird keeps what each holds. A sleeping tab
//! keeps its place, address, title, favicon and zoom, and Ladybird its session history and
//! sessionStorage, but its view is closed, so the engine frees the page's memory. When next shown
//! it gets its history back and loads its current page again. A tab the user puts to sleep sleeps
//! even when Ladybird would keep it loaded, and then loses only its sessionStorage.

use std::time::Instant;

use super::Browser;
use crate::engine::{Command, Engine, ViewCommand};
use crate::tab::{Applied, Tab, TabId, TabSection};
use elaris_memory_saver::{AwakeReason, Candidate};

impl Tab {
    /// What the tab is doing that closing its view would break or lose.
    pub(crate) fn awake_reasons(&self) -> Vec<AwakeReason> {
        use elaris_core::permissions::PermissionKind;
        let using = |kind: PermissionKind| self.permissions_in_use[kind.index()];
        [
            (self.playing_audio, AwakeReason::PlayingAudio),
            (
                using(PermissionKind::Microphone) || using(PermissionKind::Camera),
                AwakeReason::UsingMicrophone,
            ),
            (using(PermissionKind::Location), AwakeReason::UsingLocation),
            (self.loading, AwakeReason::Loading),
            (self.web_fullscreen, AwakeReason::Fullscreen),
            (
                self.awaiting_close
                    || self.page_dialog.is_some()
                    || self.permission_prompt.is_some()
                    || self.external_url.is_some()
                    || self.passkey.is_some(),
                AwakeReason::Dialog,
            ),
            // Shown again, a page ended for its memory would grow back to the limit.
            (self.crash.is_some(), AwakeReason::Crashed),
            (self.id().has_open_popup(), AwakeReason::OpenPopup),
        ]
        .into_iter()
        .filter_map(|(applies, reason)| applies.then_some(reason))
        .collect()
    }

    pub(crate) fn busy(&self) -> bool {
        !self.awake_reasons().is_empty()
    }
}

impl Browser {
    pub(crate) fn supports_sleep(&self) -> bool {
        self.engine
            .as_ref()
            .is_none_or(|engine| engine.supports_sleep)
    }

    /// The background tabs that could sleep, and how long each has gone unseen. Private windows
    /// offer none: closing their last view would end the private session.
    pub(crate) fn sleep_candidates(&self, now: Instant) -> Vec<Candidate<TabId>> {
        if self.private
            || !self.supports_sleep()
            || self.engine.is_none()
            || self.engine_error.is_some()
        {
            return Vec::new();
        }
        let visible = self.visible_tabs();
        self.tabs
            .iter()
            .filter(|tab| {
                !tab.is_internal()
                    && !tab.asleep
                    && !tab.engine.sleep_requested
                    && Some(tab.id()) != self.selection.active()
                    && !visible.contains(&Some(tab.id()))
                    // A tab that has never loaded holds nothing to free.
                    && tab.engine.pending_load.is_none()
            })
            .map(|tab| Candidate {
                id: tab.id(),
                idle: now.saturating_duration_since(tab.last_seen),
                favourite: tab.section() == TabSection::Favourite,
                busy: tab.busy(),
                memory: None,
            })
            .collect()
    }

    /// Asks the engine to put the tab to sleep. Ladybird has the tab's pages save their state,
    /// checks once more that nothing would break unless `force`, and answers through
    /// [`Self::finish_sleep`].
    pub(crate) fn sleep_tab(&mut self, id: TabId, memory_pressure: bool, force: bool) -> bool {
        let Some(engine) = self.engine.clone().filter(|engine| engine.supports_sleep) else {
            return false;
        };
        let Some(tab) = self
            .tab_mut(id)
            .filter(|tab| !tab.is_internal() && !tab.asleep && !tab.engine.sleep_requested)
        else {
            return false;
        };
        if !tab.engine.opened {
            // With no view there is nothing to free and nothing to answer the request.
            tab.close_view(false);
            return true;
        }
        request_sleep(&engine, tab, memory_pressure, force);
        true
    }

    /// Takes in Ladybird's answer to [`Self::sleep_tab`]. Once it has kept what the tab holds, its
    /// history and sessionStorage among them, the view closes. A tab Ladybird kept loaded, that the
    /// user came back to meanwhile, or whose page is asking whether it may leave, stays awake and
    /// counts as just seen, so it isn't asked about again until it has been idle as long once more.
    pub(super) fn finish_sleep(&mut self, id: TabId, kept: bool, blockers: u32) -> bool {
        let Some(engine) = self.engine.clone() else {
            return false;
        };
        let visible =
            self.visible_tabs().contains(&Some(id)) || self.selection.active() == Some(id);
        let Some(tab) = self.tab_mut(id).filter(|tab| tab.engine.sleep_requested) else {
            return false;
        };
        let visible = visible || tab.awaiting_close;
        if std::mem::take(&mut tab.engine.force_sleep) && !kept && !visible {
            // The user asked while Memory Saver's request was out, so ask again, forced.
            request_sleep(&engine, tab, true, true);
            return false;
        }
        tab.engine.sleep_requested = false;
        if visible || !kept {
            if kept {
                engine.send(Command::ForgetSleep(id));
            } else {
                tab.kept_awake = AwakeReason::from_ladybird(blockers);
            }
            tab.last_seen = Instant::now();
            return false;
        }
        engine.discard_tab_updates(id);
        engine.send(Command::Close(id));
        tab.close_view(true);
        true
    }

    /// Puts a hidden tab to sleep as the user asked: as [`Self::sleep_tab`] does, but even if
    /// Ladybird would keep it loaded, say while it plays audio. Such a tab keeps its history but
    /// not its sessionStorage.
    pub(crate) fn force_sleep_tab(&mut self, id: TabId) {
        match self.tab_mut(id) {
            Some(tab) if tab.engine.sleep_requested => tab.engine.force_sleep = true,
            Some(_) => {
                self.sleep_tab(id, true, true);
            }
            None => {}
        }
    }

    /// Opens every tab's view again after the engine restarted, which closed them all and lost
    /// what Ladybird kept for sleeping tabs. Each tab loads its current address once shown.
    pub(super) fn reopen_after_restart(&mut self) {
        self.dismiss_peek();
        let engine = self.engine.clone();
        for tab in self.tabs.iter_mut().filter(|tab| !tab.is_internal()) {
            if let Some(engine) = &engine {
                engine.discard_tab_updates(tab.id());
                if tab.engine.restore || tab.engine.sleep_requested {
                    engine.send(Command::ForgetSleep(tab.id()));
                }
            }
            tab.pending_view_reset = None;
            tab.crash = None;
            // The page asked whether it may leave is gone, so the close it was asked for is off.
            tab.awaiting_close = false;
            tab.close_view(false);
        }
    }
}

/// Sends the tab's sleep request. A forced one hides the view first, as Ladybird refuses to
/// discard a visible page.
fn request_sleep(engine: &Engine, tab: &mut Tab, memory_pressure: bool, force: bool) {
    let id = tab.id();
    tab.engine.sleep_requested = true;
    if force && !tab.engine.hidden {
        tab.engine.hidden = true;
        engine.send(Command::View(id, ViewCommand::Visible(false)));
    }
    engine.send(Command::View(
        id,
        ViewCommand::Sleep {
            memory_pressure,
            force,
        },
    ));
}

impl Tab {
    /// Forgets the view the engine had for this tab, which is closed or gone, so the page loads
    /// again when the tab is next shown, from Ladybird's kept history if `restore`.
    pub(super) fn close_view(&mut self, restore: bool) {
        self.asleep = true;
        // A restored view has its own frame stream. Detach the old bitmap, GPU
        // surface and preview source even if the engine is still closing it.
        self.surface = Default::default();
        self.thumbnail = None;
        self.loading = false;
        self.clear_page_hover();
        self.ime_caret = None;
        self.find.invalidate();
        self.accessibility = Default::default();
        self.accessibility_events.clear();
        self.translation = Default::default();
        // What the page was doing ends with its view, which a forced sleep closes even mid-way.
        self.web_fullscreen = false;
        self.playing_audio = false;
        self.page_dialog = None;
        self.permission_prompt = None;
        self.external_url = None;
        self.passkey = None;
        self.permissions_in_use = Default::default();
        self.engine = Applied {
            pending_load: Some(self.url.clone()),
            deferred_load: true,
            restore,
            ..Applied::default()
        };
    }
}
