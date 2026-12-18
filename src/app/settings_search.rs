// SPDX-License-Identifier: GPL-3.0-only

//! Settings search: opening a result and the highlight it leaves on the row it found.

use std::time::Duration;

use elaris_ui::Tx;

use crate::tab::Tab;
use crate::ui::theme;
use elaris_session::internal::InternalRoute;

impl super::AppState {
    /// The Settings category the active tab shows: its route's section, or General.
    pub(crate) fn settings_category(&self) -> &'static str {
        let route = self
            .browser
            .active_tab()
            .and_then(|tab| tab.internal.as_ref());
        crate::ui::internal::settings_category(route.and_then(InternalRoute::section))
    }

    /// Shows `category` in the active Settings tab by navigating its route, so Back, the address
    /// bar and session restore all follow it.
    pub(crate) fn show_settings_category(&mut self, category: &'static str) {
        let Some(id) = self.browser.active_tab().map(Tab::id) else {
            return;
        };
        let route = crate::ui::internal::settings_route(category);
        if self.browser.navigate_internal(id, route).is_ok() {
            self.browser.mark_session_changed();
        }
    }

    pub(crate) fn select_settings_category(&mut self, category: &'static str, tx: &mut Tx) {
        self.show_settings_category(category);
        self.settings_search.clear();
        self.settings_highlight = None;
        tx.instant();
    }

    /// Shows `category`, scrolls the row keyed `target` into view and highlights it briefly.
    /// The search box clears, so the page replaces the results.
    pub(crate) fn open_setting(&mut self, category: &'static str, target: String, tx: &mut Tx) {
        self.select_settings_category(category, tx);
        // A filter left on a list could hide the row the result points at.
        self.shortcut_filter.clear();
        self.site_filter.clear();
        tx.scroll_into_view(target.clone());
        self.settings_highlight = Some((target, tx.clock() + theme::SETTINGS_HIGHLIGHT_SECONDS));
        tx.wake_after(Duration::from_secs_f64(theme::SETTINGS_HIGHLIGHT_SECONDS));
    }

    /// Ends the highlight once it has shown long enough. Returns whether it changed.
    pub(crate) fn settle_settings_highlight(&mut self, clock: f64, tx: &mut Tx) -> bool {
        match &self.settings_highlight {
            Some((_, until)) if clock >= *until => {
                self.settings_highlight = None;
                tx.animated();
                true
            }
            _ => false,
        }
    }
}
