// SPDX-License-Identifier: GPL-3.0-only

//! State for the Extensions page, which lists the extensions the user installed and manages them
//! through the engine. The engine answers every action with the list as it then is, so the page
//! never shows a guess.

use std::collections::BTreeSet;

use elaris::ladybird::{
    ExtensionList, ExtensionManagement, ExtensionPrompt, ExtensionPromptKind, InstalledExtension,
};
use elaris_session::internal::{InternalPage, InternalRoute};
use elaris_ui::Tx;

use super::AppState;
use crate::browser::Polled;
use crate::tab::TabId;

#[derive(Default)]
pub(crate) struct ExtensionsPage {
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
}

impl AppState {
    fn active_extensions_tab(&self) -> Option<TabId> {
        let tab = self.browser.active_tab()?;
        (tab.internal == Some(InternalRoute::Page(InternalPage::Extensions))).then(|| tab.id())
    }

    /// Whether this window may manage extensions: only the default profile's ordinary windows
    /// can, as no other session has any.
    pub(crate) fn extensions_manageable(&self) -> bool {
        !self.browser.private && self.browser.manages_extensions()
    }

    /// Lists the extensions when the page is shown, and takes in the engine's answers.
    pub(super) fn poll_extensions(&mut self, polled: &mut Polled) -> bool {
        let active = self.active_extensions_tab();
        let mut changed = active != self.extensions_page.active;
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
        if other != self.extensions_page.listed_for {
            self.extensions_page.listed_for = other;
            if let Some(tab) = other
                && self.extensions_manageable()
            {
                self.browser
                    .manage_extensions(tab, ExtensionManagement::List);
            }
        }
        for (tab, result) in std::mem::take(&mut polled.extensions) {
            changed = true;
            match result {
                Ok(list) => self.apply_extension_list(tab, list),
                Err(error) if self.extensions_page.list.is_some() => {
                    self.show_extension_prompt(tab, notice(&error));
                }
                Err(error) => self.extensions_page.load_error = Some(error),
            }
        }
        changed
    }

    fn apply_extension_list(&mut self, tab: TabId, list: ExtensionList) {
        let page = &mut self.extensions_page;
        page.load_error = None;
        page.expanded
            .retain(|id| list.extensions.iter().any(|extension| extension.id == *id));
        page.list = Some(list.extensions);
        if let Some(prompt) = list.prompt {
            self.show_extension_prompt(tab, prompt.into_prompt());
        }
    }

    fn show_extension_prompt(&mut self, tab: TabId, prompt: ExtensionPrompt) {
        if let Some(tab) = self.browser.page_mut(tab) {
            tab.extension_prompt = Some(prompt);
        }
    }

    /// Asks the engine to do `action` for the page, which it answers with the list after.
    fn send_extension_action(&mut self, action: ExtensionManagement) {
        let Some(tab) = self.extensions_page.active else {
            return;
        };
        if !self.extensions_manageable() {
            self.extensions_page.load_error = Some(if self.browser.private {
                "Extensions are not available in private windows.".into()
            } else {
                "Extensions are managed in the windows of the default profile.".into()
            });
            return;
        }
        if !self.browser.manage_extensions(tab, action) {
            self.extensions_page.load_error = Some("This build has no web engine.".into());
        }
    }

    pub(crate) fn set_extension_enabled(&mut self, id: &str, enabled: bool) {
        self.send_extension_action(ExtensionManagement::SetEnabled(id.to_owned(), enabled));
    }

    pub(crate) fn remove_extension(&mut self, id: &str) {
        self.send_extension_action(ExtensionManagement::Remove(id.to_owned()));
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

    /// Asks for a package to install, then has the engine read it and say what it may do.
    pub(crate) fn choose_extension_to_install(&mut self, tx: &mut Tx) {
        let options = elaris_ui::FileDialogOptions {
            title: "Install Extension".into(),
            ..Default::default()
        }
        .filter("Extension", &["xpi", "zip"]);
        tx.open_file(options, |state: &mut AppState, result, tx| match result {
            Ok(Some(path)) => state.send_extension_action(ExtensionManagement::Install(path)),
            Ok(None) => {}
            Err(error) => state.toasts.show(tx, error.to_string()),
        });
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
            self.browser
                .manage_extensions(tab, ExtensionManagement::Answer(token, accepted));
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
