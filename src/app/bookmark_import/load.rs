// SPDX-License-Identifier: GPL-3.0-only

use elaris_bookmark_import::{Error, Import, OpenTab, Source};

use super::report::Report;
use crate::storage::Storage;

#[derive(Default)]
pub(super) struct Loaded {
    pub name: String,
    pub bookmarks: Import,
    pub tabs: Vec<OpenTab>,
    pub try_dia: bool,
    pub report: Report,
}

impl Loaded {
    pub fn browser(
        source: Source,
        options: super::ImportOptions,
        storage: Option<&Storage>,
    ) -> Result<Self, Error> {
        let mut data = Self {
            name: source.label().to_owned(),
            ..Default::default()
        };
        if options.tabs {
            data.saved_tabs(source, source.load_tabs());
        }
        if options.history {
            data.history(import_history(source, storage));
        }
        if !options.bookmarks {
            return Ok(data);
        }
        match source.load() {
            Ok(bookmarks) => data.bookmarks = bookmarks,
            Err(error) => {
                let denied = matches!(error, Error::Denied(_));
                data.report.denied |= denied;
                if !data.try_dia
                    && data.tabs.is_empty()
                    && data.report.history + data.report.skipped == 0
                    && (denied || data.report.warnings.is_empty())
                {
                    return Err(error);
                }
                if !matches!(error, Error::Empty | Error::NotFound(_)) {
                    data.report.warnings.push("Couldn’t read bookmarks.".into());
                }
            }
        }
        Ok(data)
    }

    fn history(&mut self, result: Result<(usize, usize), Error>) {
        match result {
            Ok((added, skipped)) => {
                self.report.history = added;
                self.report.skipped = skipped;
            }
            Err(error) => {
                self.report.denied |= matches!(error, Error::Denied(_));
                self.report.warnings.push("Couldn’t import history.".into());
            }
        }
    }

    fn saved_tabs(&mut self, source: Source, result: Result<Vec<OpenTab>, Error>) {
        match result {
            Ok(tabs) if !tabs.is_empty() => self.tabs = tabs,
            _ if source == Source::Dia => self.try_dia = true,
            Err(Error::Denied(_)) => {
                self.report.denied = true;
                self.report
                    .warnings
                    .push("Access to saved tabs was denied.".into());
            }
            Ok(_) | Err(Error::NotFound(_)) => {
                self.report.warnings.push("No saved web tabs found.".into())
            }
            Err(_) => self
                .report
                .warnings
                .push("Couldn’t read saved tabs.".into()),
        }
    }

    pub fn dia_response(&mut self, tabs: Option<Vec<OpenTab>>) {
        self.try_dia = false;
        if let Some(tabs) = tabs.filter(|tabs| !tabs.is_empty()) {
            self.tabs = tabs;
        } else {
            self.report.dia_export = true;
            self.report
                .warnings
                .push("For tabs, export Markdown from Dia or retry with Dia open.".into());
        }
    }
}

fn import_history(source: Source, storage: Option<&Storage>) -> Result<(usize, usize), Error> {
    let storage = storage.ok_or_else(|| Error::Invalid("History storage unavailable".into()))?;
    let visits = source.load_history()?;
    let count = visits.len();
    let rows = visits
        .into_iter()
        .map(|v| (v.url, v.title, v.last_visited, v.visit_count))
        .collect();
    let added = storage.history().import(rows).map_err(Error::Invalid)?;
    Ok((added, count.saturating_sub(added)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use elaris_bookmark_import::TabKind;

    #[test]
    fn only_permission_failures_offer_disk_access_for_history() {
        for (error, denied) in [(Error::Denied("Safari"), true), (Error::Empty, false)] {
            let mut data = Loaded::default();
            data.history(Err(error));
            assert_eq!(
                data.report.status("Safari", false).needs_disk_access,
                denied
            );
        }
    }

    #[test]
    fn denied_tabs_keep_the_recovery_action_after_bookmarks_import() {
        let mut data = Loaded::default();
        data.saved_tabs(Source::Safari, Err(Error::Denied("Safari")));
        data.report.bookmarks = 2;
        let status = data.report.status("Safari", false);
        assert!(status.partial);
        assert!(status.needs_disk_access);
    }

    #[test]
    fn only_missing_dia_tabs_need_automation() {
        let tab = OpenTab::new("https://example.test", "Page", TabKind::Pinned, "Work").unwrap();
        let mut saved = Loaded::default();
        saved.saved_tabs(Source::Dia, Ok(vec![tab.clone()]));
        assert!(!saved.try_dia);
        for source in Source::ALL {
            let mut data = Loaded::default();
            data.saved_tabs(source, Err(Error::NotFound(source.label())));
            assert_eq!(data.try_dia, source == Source::Dia);
        }
        let mut live = Loaded::default();
        live.saved_tabs(Source::Dia, Ok(vec![]));
        assert!(live.try_dia);
        live.dia_response(Some(vec![tab]));
        assert_eq!(live.tabs, saved.tabs);
        assert!(!live.try_dia);
        assert!(!live.report.dia_export);
        assert!(live.report.warnings.is_empty());
    }

    #[test]
    fn failed_automation_keeps_other_results_and_offers_a_file_without_retrying() {
        let mut data = Loaded::default();
        data.report.history = 1;
        data.saved_tabs(Source::Dia, Err(Error::Empty));
        data.dia_response(None);
        assert!(!data.try_dia);
        let status = data.report.status("Dia", false);
        assert!(status.dia_export && status.partial && !status.failed);
        assert!(status.message.contains("1 history item"));
    }
}
