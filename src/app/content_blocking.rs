// SPDX-License-Identifier: GPL-3.0-only

//! User-authored content-blocker subscriptions and rules.

use std::path::Path;

use crate::engine::{Command, ContentBlockerListAction};
use elaris_core::settings::SettingsChange;
use elaris_ui::{FileDialogOptions, TextEdit, Tx};

use super::AppState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialog {
    Subscription,
    CustomRules,
}

impl AppState {
    pub(crate) fn open_content_blocker_subscription(&mut self) {
        self.content_blocking_url = TextEdit::default();
        self.content_blocking_error = None;
        self.content_blocking_dialog = Some(Dialog::Subscription);
        self.refresh_custom_content_blocker_lists();
    }

    pub(crate) fn open_custom_content_blocker_rules(&mut self) {
        self.custom_filter_validation.cancel();
        self.custom_content_blocker_filters =
            TextEdit::new(self.settings.content_blocking.custom_filters.clone());
        self.content_blocking_error = None;
        self.content_blocking_dialog = Some(Dialog::CustomRules);
        self.refresh_custom_content_blocker_lists();
    }

    pub(crate) fn close_content_blocking_dialog(&mut self) {
        self.custom_filter_validation.cancel();
        self.content_blocking_dialog = None;
        self.content_blocking_error = None;
    }

    pub(crate) fn add_content_blocker_subscription(&mut self, tx: &mut Tx) {
        let url = self.content_blocking_url.text.trim();
        if url.contains('\0')
            || elaris_core::permissions::PermissionStore::origin(url).is_none()
            || url.chars().any(char::is_whitespace)
        {
            self.content_blocking_error =
                Some("Enter a valid HTTP or HTTPS filter URL.".to_owned());
            return;
        }
        if !self.browser.engine_ready() {
            self.content_blocking_error =
                Some("Filter lists need the bundled Ladybird engine.".to_owned());
            return;
        }

        let Some(tab) = self.browser.active_tab().map(crate::tab::Tab::id) else {
            self.content_blocking_error =
                Some("Open a browser tab to add a filter list.".to_owned());
            return;
        };
        self.browser
            .send_application(Command::AddContentBlockerSubscription {
                tab,
                url: url.to_owned(),
            });
        self.content_blocking_dialog = None;
        self.content_blocking_error = None;
        let _ = tx;
    }

    pub(crate) fn open_content_blocker_file(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose Filter List".to_owned(),
            ..Default::default()
        };
        tx.open_file(options, |state: &mut AppState, result, tx| match result {
            Ok(Some(path)) => {
                state.filter_file_import.request(path, load_filter_file);
            }
            Ok(None) => {}
            Err(error) => state
                .toasts
                .show(tx, format!("Could not open the filter list: {error}")),
        });
    }

    pub(crate) fn poll_filter_file_import(&mut self, tx: &mut Tx) -> bool {
        let Some(result) = self.filter_file_import.take() else {
            return false;
        };
        match result {
            Ok((name, contents)) => {
                if !self.browser.engine_ready() {
                    self.toasts
                        .show(tx, "Filter lists need the bundled Ladybird engine");
                    return true;
                }
                let Some(tab) = self.browser.active_tab().map(crate::tab::Tab::id) else {
                    self.toasts
                        .show(tx, "Open a browser tab to import a filter list");
                    return true;
                };
                self.browser
                    .send_application(Command::ImportContentBlockerList {
                        tab,
                        name,
                        contents,
                    });
            }
            Err(error) => self.toasts.show(tx, error),
        }
        true
    }

    pub(crate) fn save_custom_content_blocker_rules(&mut self, _tx: &mut Tx) {
        let filters = self.custom_content_blocker_filters.text.clone();
        if filters.len() > elaris_core::settings::MAX_CUSTOM_CONTENT_BLOCKER_FILTERS_BYTES {
            self.content_blocking_error = Some("Custom filters must not exceed 4 MiB.".to_owned());
            return;
        }
        if filters.contains('\0') {
            self.content_blocking_error =
                Some("Custom filters cannot contain a NUL character.".to_owned());
            return;
        }
        self.custom_filter_validation.request(filters, |filters| {
            let result = elaris_core::settings::validate_content_blocker_rules(&filters);
            (filters, result)
        });
    }

    pub(crate) fn remove_custom_content_blocker_list(&mut self, identifier: String, tx: &mut Tx) {
        if !self.browser.engine_ready() {
            self.toasts
                .show(tx, "Filter lists need the bundled Ladybird engine");
            return;
        }
        let Some(tab) = self.browser.active_tab().map(crate::tab::Tab::id) else {
            self.toasts
                .show(tx, "Open a browser tab to remove a filter list");
            return;
        };
        self.browser
            .send_application(Command::RemoveContentBlockerList { tab, identifier });
    }

    fn refresh_custom_content_blocker_lists(&self) {
        if let Some(tab) = self.browser.active_tab().map(crate::tab::Tab::id) {
            self.browser
                .send_application(Command::GetContentBlockerLists(tab));
        }
    }

    pub(crate) fn poll_content_blocker_results(
        &mut self,
        polled: &crate::browser::Polled,
        tx: &mut Tx,
    ) -> bool {
        let mut changed = false;
        for update in &polled.content_blocker_lists {
            match &update.result {
                Ok(lists) => {
                    self.custom_content_blocker_lists = lists.clone();
                    if let Some(action) = update.action {
                        let message = match action {
                            ContentBlockerListAction::SubscriptionAdded => {
                                "Filter subscription added"
                            }
                            ContentBlockerListAction::FileImported => "Filter list imported",
                            ContentBlockerListAction::ListRemoved => "Filter list removed",
                        };
                        self.toasts.show(tx, message);
                    }
                }
                Err(error) if update.action.is_some() => {
                    self.toasts
                        .show(tx, format!("Could not update filter lists: {error}"));
                }
                Err(error) => {
                    self.toasts
                        .show(tx, format!("Could not read custom filter lists: {error}"));
                }
            }
            changed = true;
        }
        for error in &polled.content_blocker_rules_errors {
            self.toasts
                .show(tx, format!("Custom filters were not applied: {error}"));
            changed = true;
        }
        if let Some((filters, result)) = self.custom_filter_validation.take()
            && self.content_blocking_dialog == Some(Dialog::CustomRules)
        {
            match result {
                Ok(()) => self.commit_custom_content_blocker_rules(filters, tx),
                Err(error) => {
                    self.content_blocking_error = Some(format!("Invalid filter rule: {error}"));
                }
            }
            changed = true;
        }
        changed
    }

    fn commit_custom_content_blocker_rules(&mut self, filters: String, tx: &mut Tx) {
        if self.settings.content_blocking.custom_filters == filters {
            self.content_blocking_dialog = None;
            self.content_blocking_error = None;
            return;
        }

        self.settings.content_blocking.custom_filters = filters.clone();
        self.save_setting(SettingsChange::ContentBlockingCustomFilters(
            filters.clone(),
        ));
        self.browser
            .send_application(Command::SetCustomContentBlockerFilters(
                filters,
                self.engine_owner().key(),
            ));
        self.content_blocking_dialog = None;
        self.content_blocking_error = None;
        self.toasts.show(tx, "Custom filters saved");
    }
}

fn read_filter_file(path: &Path) -> Result<String, String> {
    let metadata =
        std::fs::metadata(path).map_err(|error| format!("Could not read filter list: {error}"))?;
    if metadata.len() > elaris_core::settings::MAX_CONTENT_BLOCKER_LIST_BYTES {
        return Err("Filter lists must not exceed 64 MiB".to_owned());
    }
    let contents = std::fs::read_to_string(path)
        .map_err(|error| format!("Could not read filter list as UTF-8: {error}"))?;
    if contents.len() as u64 > elaris_core::settings::MAX_CONTENT_BLOCKER_LIST_BYTES {
        return Err("Filter lists must not exceed 64 MiB".to_owned());
    }
    if contents.contains('\0') {
        return Err("Filter lists cannot contain a NUL character".to_owned());
    }
    Ok(contents)
}

fn load_filter_file(path: std::path::PathBuf) -> Result<(String, String), String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Custom filter list".to_owned());
    let contents = read_filter_file(&path)?;
    elaris_core::settings::validate_content_blocker_rules(&contents)
        .map_err(|error| format!("Invalid filter list: {error}"))?;
    Ok((name, contents))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_TEST_FILE: AtomicU64 = AtomicU64::new(0);

    fn test_file(contents: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "elaris-filter-{}-{}.txt",
            std::process::id(),
            NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, contents).expect("write filter fixture");
        path
    }

    #[test]
    fn filter_file_load_preserves_name_and_contents() {
        let path = test_file(b"||ads.example^");
        let expected_name = path
            .file_name()
            .expect("test file name")
            .to_string_lossy()
            .into_owned();
        let result = load_filter_file(path.clone()).expect("load filter fixture");
        let _ = fs::remove_file(path);
        assert_eq!(result.0, expected_name);
        assert_eq!(result.1, "||ads.example^");
    }

    #[test]
    fn filter_file_load_rejects_nul_bytes() {
        let path = test_file(b"||ads.example^\0");
        let result = load_filter_file(path.clone());
        let _ = fs::remove_file(path);
        assert!(result.is_err(), "NUL bytes must not reach the engine");
    }

    #[test]
    fn filter_file_load_rejects_unsupported_rules() {
        let path = test_file(b"||ads.example^\n||broken.example^$unknownoption");
        let result = load_filter_file(path.clone());
        let _ = fs::remove_file(path);
        let error = result.expect_err("unsupported rules must not be imported");
        assert!(error.starts_with("Invalid filter list: Line 2:"), "{error}");
    }
}
