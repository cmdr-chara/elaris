// SPDX-License-Identifier: GPL-3.0-only

//! State for the Extensions page, which lists the extensions the user installed and manages them
//! through the engine. The engine answers every action with the list as it then is, so the page
//! never shows a guess.

mod catalog;
mod mozilla;
mod pins;

use std::collections::{BTreeMap, BTreeSet};

use elaris::ladybird::{
    ExtensionManagement, ExtensionPrompt, ExtensionPromptKind, InstalledExtension,
};
use elaris_session::internal::{InternalPage, InternalRoute};
use elaris_ui::Tx;

use super::AppState;
use crate::browser::Polled;
use crate::engine::ExtensionTarget;
use crate::tab::TabId;

#[derive(Default)]
pub(crate) struct ExtensionsPage {
    pub(crate) pin_launch: Option<(TabId, String)>,
    pub(super) pending_new_tab: Option<TabId>,
    pub(crate) catalog: catalog::Catalog,
    /// The installed extensions, once the engine has listed them.
    pub(crate) list: Option<Vec<InstalledExtension>>,
    /// Why they could not be listed.
    pub(crate) load_error: Option<String>,
    /// Extensions showing what they may do, by ID.
    pub(crate) expanded: BTreeSet<String>,
    active: Option<TabId>,
    /// The other Elaris page last shown, which asked the engine for the list so the site controls
    /// can name the installed extensions there.
    listed_for: Option<TabId>,
    pins: BTreeMap<String, pins::PinIcon>,
    pub(super) installed_icons: Option<crate::engine::ExtensionIcons>,
}

impl AppState {
    pub(crate) fn open_toolbar_extensions(&mut self) {
        self.open_keyed_dropdown("toolbar-extensions");
        if self.extensions_manageable()
            && let Some(tab) = self.browser.active_tab()
            && !tab.is_internal()
        {
            self.request_extensions(tab.id(), ExtensionManagement::List);
        }
    }

    fn active_extensions_tab(&self) -> Option<TabId> {
        let tab = self.browser.active_tab()?;
        (tab.internal == Some(InternalRoute::Page(InternalPage::Extensions))).then(|| tab.id())
    }

    pub(crate) fn extension_controls_allowed(&self) -> bool {
        self.engine_owner().key() == elaris_core::context::ContextKey::DEFAULT
    }

    pub(crate) fn extension_actions_allowed(&self) -> bool {
        self.engine_owner().is_engine_default()
    }

    /// Only the default profile's ordinary windows can manage extensions.
    pub(crate) fn extensions_manageable(&self) -> bool {
        self.extension_controls_allowed() && self.browser.manages_extensions()
    }

    /// Lists the extensions when the page is shown, and takes in the engine's answers.
    pub(super) fn poll_extensions(&mut self, polled: &mut Polled) -> bool {
        let icons = self.browser.extension_icons();
        let icons_changed = match (&icons, &self.extensions_page.installed_icons) {
            (Some(current), Some(old)) => !std::sync::Arc::ptr_eq(current, old),
            (None, None) => false,
            _ => true,
        };
        self.extensions_page.installed_icons = icons;
        if polled.engine_restarted {
            self.extensions_page.pins.clear();
        }
        if polled.changed || icons_changed {
            self.remember_pinned_icons();
        }
        if let Some(error) = self.browser.engine_error() {
            polled.extensions.clear();
            let page = &mut self.extensions_page;
            if page.list.is_none() && page.load_error.as_deref() == Some(error) {
                return false;
            }
            page.list = None;
            page.load_error = Some(error.to_owned());
            return true;
        }
        if polled.engine_restarted {
            polled.extensions.clear();
            self.extensions_page.list = None;
        }
        let active = self.active_extensions_tab();
        // Navigation can leave and return to the same tab between polls.
        let needs_list = self.extensions_manageable()
            && self
                .browser
                .active_tab()
                .is_some_and(|tab| tab.is_internal() && tab.extension_review.is_none());
        let mut changed = active != self.extensions_page.active || (active.is_some() && needs_list);
        if changed {
            self.extensions_page.active = active;
            if active.is_some() {
                self.extensions_page.load_error = None;
                self.send_extension_action(ExtensionManagement::List);
            }
        }
        let other = self
            .browser
            .active_tab()
            .filter(|tab| tab.is_internal() && Some(tab.id()) != active)
            .map(|tab| tab.id());
        if other != self.extensions_page.listed_for || (other.is_some() && needs_list) {
            self.extensions_page.listed_for = other;
            if let Some(tab) = other
                && self.extensions_manageable()
            {
                self.request_extensions(tab, ExtensionManagement::List);
            }
        }
        for (tab, target, result) in std::mem::take(&mut polled.extensions) {
            changed = true;
            let visit = match target {
                ExtensionTarget::Visit(visit) => visit,
                ExtensionTarget::Removal(id) => {
                    if let Ok(list) = result {
                        self.confirm_extension_removal(&id, &list.extensions);
                    }
                    continue;
                }
            };
            let Some(review) = self
                .browser
                .tab_mut(tab)
                .and_then(|page| page.extension_review.as_mut())
                .filter(|review| review.visit == visit)
            else {
                if let Ok(list) = result
                    && let Some(prompt) = list.prompt.map(|p| p.into_prompt())
                    && prompt.kind == ExtensionPromptKind::Install
                    && self.extensions_manageable()
                {
                    self.browser.manage_extensions(
                        tab,
                        ExtensionTarget::Visit(visit),
                        ExtensionManagement::Answer(prompt.token, false),
                    );
                }
                continue;
            };
            review.pending = review.pending.saturating_sub(1);
            match result {
                Ok(list) => {
                    let page = &mut self.extensions_page;
                    page.load_error = None;
                    page.expanded
                        .retain(|id| list.extensions.iter().any(|extension| extension.id == *id));
                    page.list = Some(list.extensions);
                    if let Some(prompt) = list.prompt {
                        review.prompts.push_back(prompt.into_prompt());
                    }
                    self.sync_pinned_extensions();
                }
                Err(error)
                    if self.extensions_page.list.is_some() || !review.packages.is_empty() =>
                {
                    review.prompts.push_back(notice(&error));
                }
                Err(error) => self.extensions_page.load_error = Some(error),
            }
            self.advance_extension_review(tab);
        }
        self.poll_catalog() || changed || icons_changed
    }

    /// Only reconcile the requested extension: another window may have pinned a new install
    /// since the engine took this snapshot.
    fn confirm_extension_removal(&mut self, id: &str, installed: &[InstalledExtension]) {
        if installed.iter().any(|e| e.id == id && !e.removal_pending) {
            return;
        }
        self.set_toolbar_pin(id, "", false);
        self.extensions_page.expanded.remove(id);
        if let Some(cached) = &mut self.extensions_page.list {
            cached.retain(|e| e.id != id);
        }
    }

    /// Asks the engine to do `action` for the page, which it answers with the list after.
    fn send_extension_action(&mut self, action: ExtensionManagement) {
        let Some(tab) = self.extensions_page.active else {
            return;
        };
        if !self.extensions_manageable() {
            self.extensions_page.load_error =
                Some("Manage extensions in a non-private window of the default profile.".into());
            return;
        }
        self.request_extensions(tab, action);
    }

    fn request_extensions(&mut self, tab: TabId, action: ExtensionManagement) {
        let Some(page) = self.browser.tab_mut(tab) else {
            return;
        };
        let review = page.extension_review.get_or_insert_default();
        let visit = review.visit;
        review.pending += 1;
        if !self
            .browser
            .manage_extensions(tab, ExtensionTarget::Visit(visit), action)
        {
            self.extensions_page.load_error = Some("This build has no web engine.".into());
            if let Some(page) = self.browser.tab_mut(tab) {
                page.extension_review = None;
            }
        }
    }

    pub(crate) fn set_extension_enabled(&mut self, id: &str, enabled: bool) {
        self.send_extension_action(ExtensionManagement::SetEnabled(id.to_owned(), enabled));
    }

    pub(crate) fn set_extension_private_browsing_allowed(&mut self, id: &str, allowed: bool) {
        self.send_extension_action(ExtensionManagement::SetPrivateBrowsingAllowed(
            id.to_owned(),
            allowed,
        ));
    }

    pub(crate) fn remove_extension(&mut self, id: &str) {
        self.send_extension_action(ExtensionManagement::Remove(id.to_owned()));
    }

    pub(crate) fn review_extension(&mut self, id: &str) {
        self.send_extension_action(ExtensionManagement::Review(id.to_owned()));
    }

    pub(crate) fn open_extension_options(&mut self, id: &str) {
        self.send_extension_action(ExtensionManagement::Options(id.to_owned()));
    }

    pub(crate) fn toggle_extension_permissions(&mut self, id: &str) {
        let expanded = &mut self.extensions_page.expanded;
        if !expanded.remove(id) {
            expanded.insert(id.to_owned());
        }
    }

    pub(crate) fn choose_extension_to_install(&mut self, tx: &mut Tx) {
        let Some(tab) = self.active_extensions_tab() else {
            return;
        };
        let Some(review) = self
            .browser
            .tab(tab)
            .and_then(|page| page.extension_review.as_ref())
        else {
            return;
        };
        let visit = review.visit;
        let options = elaris_ui::FileDialogOptions {
            title: "Install Extension".into(),
            ..Default::default()
        }
        .filter("Extension", &["xpi", "zip"]);
        tx.open_files(
            options,
            move |state: &mut AppState, result, tx| match result {
                Ok(Some(paths)) => {
                    if state.extensions_manageable()
                        && let Some(page) = state.browser.tab_mut(tab)
                        && let Some(review) = &mut page.extension_review
                        && review.visit == visit
                    {
                        review.packages.extend(paths);
                        state.advance_extension_review(tab);
                    }
                }
                Ok(None) => {}
                Err(error) => state.toasts.show(tx, error.to_string()),
            },
        );
    }

    // Every management action returns a list and may include a prompt. Drain all
    // replies and dismiss any notices before asking about the next package.
    fn advance_extension_review(&mut self, tab: TabId) {
        let Some(page) = self.browser.tab_mut(tab) else {
            return;
        };
        let Some(review) = &mut page.extension_review else {
            return;
        };
        if page.extension_prompt.is_some() {
            return;
        }
        if let Some(prompt) = review.prompts.pop_front() {
            page.extension_prompt = Some(prompt);
        } else if review.pending == 0
            && let Some(path) = review.packages.pop_front()
        {
            self.request_extensions(tab, ExtensionManagement::Install(path));
        } else if review.pending == 0 {
            review.download = None;
        }
    }

    /// Answers a prompt on `tab`: an install is accepted or declined by the engine, and a notice
    /// is only dismissed. A web page's prompt goes to its own view.
    pub(crate) fn answer_extension_prompt(&mut self, tab: TabId, token: u64, accepted: bool) {
        use elaris::ladybird::ExtensionCommand;
        let Some(page) = self.browser.page_mut(tab) else {
            return;
        };
        let Some(prompt) = page
            .extension_prompt
            .take_if(|prompt| prompt.token == token)
        else {
            return;
        };
        let on_extensions = page.internal == Some(InternalRoute::Page(InternalPage::Extensions));
        if !page.is_internal() {
            self.browser.send(
                tab,
                crate::engine::ViewCommand::Extension(ExtensionCommand::Answer(token, accepted)),
            );
        } else if on_extensions
            && prompt.kind == ExtensionPromptKind::Install
            && self.extensions_manageable()
        {
            self.request_extensions(tab, ExtensionManagement::Answer(token, accepted));
        } else {
            self.advance_extension_review(tab);
        }
    }
}

/// What a failed action tells the user, shaped as the engine's own notices are.
fn notice(error: &str) -> ExtensionPrompt {
    ExtensionPrompt {
        token: 0,
        kind: ExtensionPromptKind::Notice,
        message: format!("Extensions\n\n{error}"),
    }
}

/// Opens the existing Extensions tab, or creates it once.
pub(crate) fn open_extensions(state: &mut AppState, tx: &mut Tx) {
    state.dismiss_find();
    state.omnibox.close();
    let tab = state
        .browser
        .internal_tab(InternalPage::Extensions)
        .unwrap_or_else(|| {
            state
                .browser
                .open_tab(InternalPage::Extensions.address())
                .expect("valid built-in Extensions route")
        });
    state.activate_internal_tab(tab, tx);
}
