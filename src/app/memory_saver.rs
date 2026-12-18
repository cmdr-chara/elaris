// SPDX-License-Identifier: GPL-3.0-only

//! Memory Saver's schedule: every so often, more often while memory is short, it asks the policy
//! which of this window's background tabs to put to sleep, and the engine how much memory each page
//! holds, so the tab that frees the most goes first. It also counts the memory sleeping tabs freed,
//! keeps the sites the user never wants asleep, and says why a tab stays awake.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use elaris_ui::{TextEdit, Tx};

use super::AppState;
use super::tabs::CloseAction;
use crate::browser::Polled;
use crate::tab::{Tab, TabId, TabSection};
use elaris_core::permissions::{PermissionKind, PermissionState, PermissionStore};
use elaris_memory_saver::{AwakeReason, Candidate, MemorySaver, Pressure};

#[derive(Default)]
pub(crate) struct MemorySaverState {
    /// When the next check is due; none until the first.
    check: Option<Instant>,
    /// The memory each page held when the engine last described its processes, by tab.
    tab_memory: HashMap<u64, u64>,
    /// The site being typed into the keep-awake list, and why the last one could not be added.
    pub(crate) site_input: TextEdit,
    pub(crate) site_error: Option<&'static str>,
}

/// Memory sleeping tabs freed since Elaris started, across every window: the bytes known, and how
/// many tabs fell asleep.
static FREED_BYTES: AtomicU64 = AtomicU64::new(0);
static SLEPT_TABS: AtomicU64 = AtomicU64::new(0);

/// What Memory Saver has freed since Elaris started, as (bytes at least, tabs put to sleep).
pub(crate) fn freed() -> (u64, u64) {
    (
        FREED_BYTES.load(Ordering::Relaxed),
        SLEPT_TABS.load(Ordering::Relaxed),
    )
}

impl MemorySaverState {
    pub(crate) fn check_now(&mut self) {
        self.check = None;
    }
}

impl AppState {
    /// Takes in the engine's latest process figures, whoever asked for them; the Task Manager's
    /// refreshes count too. Call it before the Task Manager takes them.
    pub(super) fn note_tab_memory(&mut self, polled: &Polled) {
        if let Some((_, Ok(processes))) = &polled.processes {
            self.memory_saver.tab_memory = elaris_core::processes::tab_memory(processes);
        }
        // A tab's last figure is what its sleep freed; a tab never measured adds nothing.
        for id in &polled.slept {
            SLEPT_TABS.fetch_add(1, Ordering::Relaxed);
            if let Some(memory) = self.memory_saver.tab_memory.remove(&id.raw()) {
                FREED_BYTES.fetch_add(memory, Ordering::Relaxed);
            }
        }
    }

    /// Puts a tab to sleep now, as the user asked, the way Firefox and Zen unload a tab: a page
    /// with unsaved work may ask first, then the tab sleeps even if it is busy, say playing audio.
    pub(crate) fn sleep_now(&mut self, id: TabId) {
        if self
            .browser
            .tab(id)
            .is_none_or(|tab| tab.is_internal() || tab.asleep)
        {
            return;
        }
        if !self.browser.supports_sleep()
            || !self.browser.engine_ready()
            || self.browser.private
            || self.is_mini()
        {
            return;
        }
        self.begin_close(vec![id], CloseAction::Sleep { switch: false });
    }

    /// Sleeps a tab the user asked to sleep once its page agreed, moving off it first.
    pub(super) fn force_sleep_off_screen(&mut self, id: TabId) {
        self.move_off_screen(id);
        self.browser.force_sleep_tab(id);
    }

    /// Moves off a tab that is on screen onto the nearest awake tab, else onto the blank page. A
    /// split it is in is put away whole, to come back when one of its tabs is shown again.
    pub(super) fn move_off_screen(&mut self, id: TabId) {
        if !self.browser.visible_tabs().contains(&Some(id)) {
            return;
        }
        let neighbour = self.browser.awake_neighbour(id);
        self.browser.park_split();
        if let Some(neighbour) = neighbour {
            self.activate(neighbour);
        } else {
            self.browser.show_no_tab();
            self.sync_find_tab();
            self.refresh_active_page();
        }
    }

    /// Why the tab stays awake: what it is doing, what the user chose, and what Ladybird last said.
    pub(crate) fn awake_reasons(&self, tab: &Tab) -> Vec<AwakeReason> {
        if tab.asleep || tab.is_internal() {
            return Vec::new();
        }
        let mut reasons = tab.awake_reasons();
        let mut add = |reason| {
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        };
        if self.browser.private {
            add(AwakeReason::PrivateWindow);
        }
        if self.keeps_site_awake(tab) {
            add(AwakeReason::KeepAwakeSite);
        }
        if self.may_notify(tab) {
            add(AwakeReason::Notifications);
        }
        if tab.section() == TabSection::Favourite
            && self.settings.memory_saver == MemorySaver::Balanced
        {
            add(AwakeReason::Favourite);
        }
        for reason in &tab.kept_awake {
            add(*reason);
        }
        reasons
    }

    fn keeps_site_awake(&self, tab: &Tab) -> bool {
        let host = elaris_core::address::host_for_address(&tab.url);
        !host.is_empty() && elaris_memory_saver::keeps_awake(&self.settings.keep_awake_sites, host)
    }

    fn may_notify(&self, tab: &Tab) -> bool {
        PermissionStore::origin(&tab.url).is_some_and(|origin| {
            self.permission_store
                .state(&origin, PermissionKind::Notifications)
                == PermissionState::Allow
        })
    }

    /// Adds what the keep-awake field names to the list.
    pub(crate) fn add_keep_awake_site(&mut self) {
        let Some(site) = elaris_memory_saver::site_of(&self.memory_saver.site_input.text) else {
            self.memory_saver.site_error = Some("Enter a site, such as mail.example.com.");
            return;
        };
        self.memory_saver.site_error = None;
        self.memory_saver.site_input = TextEdit::default();
        if !self.settings.keep_awake_sites.contains(&site) {
            let mut sites = self.settings.keep_awake_sites.clone();
            sites.push(site);
            self.set_keep_awake_sites(sites);
        }
    }

    pub(crate) fn remove_keep_awake_site(&mut self, site: &str) {
        let sites = self
            .settings
            .keep_awake_sites
            .iter()
            .filter(|kept| *kept != site)
            .cloned()
            .collect();
        self.set_keep_awake_sites(sites);
    }

    /// Asks to put the tabs Memory Saver chooses to sleep when a check is due.
    pub(super) fn poll_memory_saver(&mut self, tx: &mut Tx) {
        let mode = self.settings.memory_saver;
        if mode == MemorySaver::Off || !self.browser.supports_sleep() {
            self.memory_saver.check_now();
            return;
        }
        let now = Instant::now();
        if self.memory_saver.check.is_some_and(|due| now < due) {
            return;
        }
        let pressure = Pressure::current();
        let Some(interval) = mode.check_interval(pressure) else {
            self.memory_saver.check = None;
            return;
        };
        self.memory_saver.check = Some(now + interval);
        tx.wake_after(interval);
        // For the next check, and for counting what sleep frees: by then the figures have arrived.
        self.request_tab_memory();
        let candidates = self.sleep_candidates(now);
        let memory_pressure = pressure != Pressure::Normal;
        for id in mode.choose(pressure, &candidates) {
            self.browser.sleep_tab(id, memory_pressure, false);
        }
        // The tabs fall asleep once Ladybird answers, which a later poll takes in.
    }

    fn request_tab_memory(&self) {
        // Only web pages hold memory to free, and the answer comes back to the tab that asked.
        if let Some(tab) = self
            .browser
            .tabs()
            .iter()
            .find(|tab| !tab.is_internal() && !tab.asleep)
        {
            self.browser.request_processes(tab.id());
        }
    }

    /// Adds memory figures and site rules to the browser's ordered sleep candidates.
    fn sleep_candidates(&self, now: Instant) -> Vec<Candidate<TabId>> {
        let tabs: HashMap<_, _> = self
            .browser
            .tabs()
            .iter()
            .map(|tab| (tab.id(), tab))
            .collect();
        self.browser
            .sleep_candidates(now)
            .into_iter()
            .map(|mut candidate| {
                candidate.memory = self
                    .memory_saver
                    .tab_memory
                    .get(&candidate.id.raw())
                    .copied();
                if let Some(tab) = tabs.get(&candidate.id) {
                    candidate.busy |= self.may_notify(tab) || self.keeps_site_awake(tab);
                }
                candidate
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_saver_candidates_keep_tab_order_memory_and_site_rules() {
        let mut state = AppState::new(Some("https://active.example/"));
        let (engine, _) = crate::engine::Engine::fake();
        state.browser.connect(engine);
        let quiet = state.browser.open_tab("quiet.example").unwrap();
        let kept = state.browser.open_tab("kept.example").unwrap();
        for id in [quiet, kept] {
            state.browser.tab_mut(id).unwrap().engine.pending_load = None;
        }
        state.settings.keep_awake_sites = vec!["kept.example".into()];
        state.memory_saver.tab_memory.insert(quiet.raw(), 100);
        state.memory_saver.tab_memory.insert(kept.raw(), 200);
        let candidates = state.sleep_candidates(Instant::now());
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| (candidate.id, candidate.busy, candidate.memory))
                .collect::<Vec<_>>(),
            [(quiet, false, Some(100)), (kept, true, Some(200))]
        );
    }
}
