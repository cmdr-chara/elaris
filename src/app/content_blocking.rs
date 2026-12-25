// SPDX-License-Identifier: GPL-3.0-only

//! User-authored content-blocker subscriptions and rules.

use std::path::Path;

use crate::shields::Job;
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
    }

    pub(crate) fn open_custom_content_blocker_rules(&mut self) {
        self.custom_filter_validation.cancel();
        self.custom_content_blocker_filters =
            TextEdit::new(self.settings.content_blocking.custom_filters.clone());
        self.content_blocking_error = None;
        self.content_blocking_dialog = Some(Dialog::CustomRules);
    }

    pub(crate) fn close_content_blocking_dialog(&mut self) {
        self.custom_filter_validation.cancel();
        self.content_blocking_dialog = None;
        self.content_blocking_error = None;
    }

    pub(crate) fn add_content_blocker_subscription(&mut self, _tx: &mut Tx) {
        let url = self.content_blocking_url.text.trim();
        if url.contains('\0')
            || elaris_core::permissions::PermissionStore::origin(url).is_none()
            || url.chars().any(char::is_whitespace)
        {
            self.content_blocking_error =
                Some("Enter a valid HTTP or HTTPS filter URL.".to_owned());
            return;
        }
        if self.browser.private || !self.shared.shields.submit(Job::Subscribe(url.to_owned())) {
            self.content_blocking_error = Some(
                "Filter subscriptions require a regular browser window with Shields available."
                    .into(),
            );
            return;
        }
        self.content_blocking_dialog = None;
        self.content_blocking_error = None;
    }

    pub(crate) fn open_content_blocker_file(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose Filter List".to_owned(),
            ..Default::default()
        };
        tx.open_file(
            options,
            self.profile_dialog(|state: &mut AppState, result, tx| match result {
                Ok(Some(path)) => {
                    state.filter_file_import.request(path, load_filter_file);
                }
                Ok(None) => {}
                Err(error) => state
                    .toasts
                    .show(tx, format!("Could not open the filter list: {error}")),
            }),
        );
    }

    pub(crate) fn poll_filter_file_import(&mut self, tx: &mut Tx) -> bool {
        let Some(result) = self.filter_file_import.take() else {
            return false;
        };
        match result {
            Ok((name, contents)) => {
                if self.browser.private || !self.shared.shields.submit(Job::Import(name, contents))
                {
                    self.toasts.show(tx, "Could not import the filter list");
                }
            }
            Err(error) => self.toasts.show(tx, error),
        }
        true
    }

    pub(crate) fn custom_filters_changed(&mut self, _tx: &mut Tx) {
        self.custom_filter_validation.cancel();
        self.content_blocking_error = None;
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
        let selection = self
            .element_review()
            .map(|review| (review.choices[review.index].clone(), review.restoring));
        self.custom_filter_validation
            .request(filters, move |filters| {
                let result = if let Some((rule, restoring)) = selection {
                    elaris_core::shields::prepare_rules(&filters).and_then(|prepared| {
                        if restoring || prepared.rules.lines().any(|line| line == rule) {
                            Ok(())
                        } else {
                            Err("The selected element filter could not be applied.".into())
                        }
                    })
                } else {
                    elaris_core::settings::validate_content_blocker_rules(&filters)
                };
                (filters, result)
            });
    }

    pub(crate) fn remove_custom_content_blocker_list(&mut self, identifier: String, tx: &mut Tx) {
        if self.browser.private || !self.shared.shields.submit(Job::Remove(identifier)) {
            self.toasts.show(tx, "Could not remove the filter list");
        }
    }

    pub(crate) fn poll_content_blocker_results(
        &mut self,
        polled: &crate::browser::Polled,
        tx: &mut Tx,
    ) -> bool {
        let mut changed = self.poll_shields(tx);
        if polled.engine_restarted {
            self.sync_engine_content_blocking();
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
        let review = self.element_review().map(|review| review.restoring);
        if review.is_some() {
            self.cancel_shields_picker();
        }
        if self.browser.private || self.settings.content_blocking.custom_filters == filters {
            self.content_blocking_dialog = None;
            self.content_blocking_error = None;
            return;
        }

        self.settings.content_blocking.custom_filters = filters.clone();
        self.save_setting(SettingsChange::ContentBlockingCustomFilters(
            filters.clone(),
        ));
        self.sync_engine_content_blocking();
        self.content_blocking_dialog = None;
        self.content_blocking_error = None;
        self.toasts.show(
            tx,
            match review {
                Some(true) => "Element filter removed",
                Some(false) => "Element blocked. Restore it in Elaris Shields.",
                None => "Custom filters saved",
            },
        );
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
