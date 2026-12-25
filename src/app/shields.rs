// SPDX-License-Identifier: GPL-3.0-only

use super::AppState;
use crate::engine::Command;
use crate::shields::{Action, Job, Policy, Site};
use elaris_core::permissions::PermissionStore;
use elaris_core::settings::SettingsChange;
use elaris_ui::Tx;
use std::time::{Duration, Instant};

impl AppState {
    pub(super) fn shields_policy(&self) -> Policy {
        self.shared
            .shields
            .policy(&self.settings.content_blocking, self.browser.private)
    }

    pub(super) fn send_shields_policy(&self) {
        self.browser.send_engine(Command::Shields(
            self.engine_owner().key(),
            self.shields_policy(),
        ));
    }

    pub(super) fn poll_shields(&mut self, tx: &mut Tx) -> bool {
        if self.site_permissions_open
            && let Some(tab) = self.browser.active_tab()
        {
            let now = Instant::now();
            if self.shields.next_poll.is_none_or(|next| now >= next) {
                self.browser
                    .send_engine(Command::ShieldsSnapshot(tab.id(), None));
                self.shields.next_poll = Some(now + Duration::from_millis(500));
            }
            if let Some(next) = self.shields.next_poll {
                tx.wake_after(next.saturating_duration_since(now));
            }
        } else {
            self.shields.next_poll = None;
        }
        let changed = self
            .shared
            .shields
            .poll(&mut self.shields, &mut self.custom_content_blocker_lists);
        if changed {
            #[cfg(feature = "ladybird-bridge")]
            if std::mem::take(&mut self.shields.starting) {
                super::lifecycle::start_engine(self);
                return true;
            }
            self.send_shields_policy();
        }
        changed
    }

    fn shields_host(&self) -> Option<String> {
        let host = PermissionStore::host(&self.browser.active_tab()?.committed_url)?;
        Some(host.strip_suffix('.').unwrap_or(&host).to_owned())
    }

    pub(crate) fn site_shields(&self) -> Option<Site> {
        let host = self.shields_host()?;
        let config = &self.settings.content_blocking;
        let snapshot = self.browser.active_tab()?.shields.as_ref();
        let private = self.browser.private;
        let paused = self.shared.shields.paused(private, &host);
        let excluded = config.disabled_sites.contains(&host);
        let logging = !private && snapshot.is_some_and(|s| s.logging);
        Some(Site {
            enabled: config.enabled,
            aggressive: config.aggressive,
            excluded,
            paused,
            blocked: snapshot.map(|s| s.blocked),
            logging,
            log: snapshot
                .filter(|_| logging)
                .map(|s| s.log.iter().rev().cloned().collect())
                .unwrap_or_default(),
            picker: config.enabled && !paused && !excluded && self.can_start_shields_picker(),
            hidden: !private
                && self.can_start_shields_picker()
                && self.hidden_elements(&host).next().is_some(),
        })
    }

    pub(crate) fn apply_shields(&mut self, action: Action, tx: &mut Tx) {
        let Some(host) = self.shields_host() else {
            return;
        };
        let Some(tab) = self.browser.active_tab() else {
            return;
        };
        let id = tab.id();
        let private = self.browser.private;
        match action {
            Action::ToggleSite if !private => {
                let sites = &mut self.settings.content_blocking.disabled_sites;
                if !sites.remove(&host) {
                    sites.insert(host.clone());
                }
                if self.shared.shields.paused(false, &host) {
                    self.shared.shields.pause(false, host);
                }
                let exceptions = sites.clone();
                self.save_setting(SettingsChange::ShieldsExceptions(exceptions));
            }
            Action::TogglePause
                if !self
                    .settings
                    .content_blocking
                    .disabled_sites
                    .contains(&host) =>
            {
                self.shared.shields.pause(private, host);
            }
            Action::ToggleLog if !private => {
                let enable = !tab.shields.as_ref().is_some_and(|s| s.logging);
                self.browser
                    .send_engine(Command::ShieldsSnapshot(id, Some(enable)));
                return;
            }
            Action::Pick if self.site_shields().is_some_and(|site| site.picker) => {
                self.start_shields_picker(tx);
                return;
            }
            Action::Restore if !private => {
                self.restore_shields_elements(&host, tx);
                return;
            }
            Action::Settings => {
                super::open_settings(self, tx);
                self.select_settings_category("settings-privacy", tx);
                return;
            }
            _ => return,
        }
        self.send_shields_policy();
        self.reload(id);
    }

    pub(crate) fn set_aggressive_shields(&mut self, enabled: bool) {
        if self.browser.private || enabled == self.settings.content_blocking.aggressive {
            return;
        }
        self.settings.content_blocking.aggressive = enabled;
        self.save_setting(SettingsChange::ShieldsAggressive(enabled));
        self.sync_engine_content_blocking();
    }

    pub(crate) fn remove_shields_exception(&mut self, host: &str) {
        if !self.browser.private && self.settings.content_blocking.disabled_sites.remove(host) {
            self.save_setting(SettingsChange::ShieldsExceptions(
                self.settings.content_blocking.disabled_sites.clone(),
            ));
            self.send_shields_policy();
        }
    }

    pub(crate) fn refresh_shields(&mut self, tx: &mut Tx) {
        if self.browser.private || !self.shared.shields.submit(Job::Refresh) {
            self.toasts
                .show(tx, "Filter updates are unavailable in this window");
        }
    }
}
