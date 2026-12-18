// SPDX-License-Identifier: GPL-3.0-only

//! Explicit, in-memory feedback submissions. The relay owns all GitHub credentials.

use elaris_ui::{Latest, TextEdit, Waker};
use serde::Serialize;
use std::time::Duration;

use super::AppState;

pub(crate) const TITLE_MAX: usize = 100;
pub(crate) const DETAILS_MIN: usize = 10;
pub(crate) const DETAILS_MAX: usize = 3000;

const ENDPOINT: &str = "https://elaris-feedback.theoslater1.workers.dev/v1/report";
const ISSUE_PREFIX: &str = "https://github.com/obliqueco/elaris/issues/";
const LEGACY_ISSUE_PREFIX: &str = "https://github.com/elarisbrowser/elaris/issues/";
pub(crate) const VERSION: &str = env!("ELARIS_BUILD_VERSION");
pub(crate) const OS: &str = std::env::consts::OS;

pub(crate) fn available(state: &AppState) -> bool {
    !state.mini && !state.browser.private
}

#[derive(Default)]
pub(crate) struct Feedback {
    pub(crate) open: bool,
    pub(crate) suggestion: bool,
    pub(crate) title: TextEdit,
    pub(crate) description: TextEdit,
    pub(crate) consent: bool,
    pub(crate) sending: bool,
    pub(crate) result: Option<Result<String, &'static str>>,
    work: Latest<Result<String, &'static str>>,
}

#[derive(Serialize)]
struct Report {
    kind: &'static str,
    title: String,
    description: String,
    version: &'static str,
    os: &'static str,
    public: bool,
}

impl Feedback {
    pub(crate) fn set_waker(&mut self, waker: Waker) {
        self.work.set_waker(waker);
    }

    fn report(&self) -> Option<Report> {
        let title = self.title.text.trim();
        let description = self.description.text.trim();
        (self.consent
            && !title.is_empty()
            && title.encode_utf16().count() <= TITLE_MAX
            && !title.chars().any(char::is_control)
            && (DETAILS_MIN..=DETAILS_MAX).contains(&description.encode_utf16().count())
            && !description
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')))
        .then(|| Report {
            kind: if self.suggestion { "suggestion" } else { "bug" },
            title: title.to_owned(),
            description: description.to_owned(),
            version: VERSION,
            os: OS,
            public: true,
        })
    }

    pub(crate) fn can_submit(&self) -> bool {
        !self.sending && !matches!(self.result, Some(Ok(_))) && self.report().is_some()
    }

    pub(crate) fn poll(&mut self) -> bool {
        let Some(result) = self.work.take() else {
            return false;
        };
        self.sending = false;
        if result.is_ok() {
            self.title = TextEdit::default();
            self.description = TextEdit::default();
            self.consent = false;
        }
        self.result = Some(result);
        true
    }
}

pub(crate) fn open(state: &mut AppState) {
    if available(state) {
        state.feedback.open = true;
    }
}

pub(crate) fn close(state: &mut AppState) {
    state.feedback.open = false;
    if matches!(state.feedback.result, Some(Ok(_))) {
        state.feedback.result = None;
    }
}

pub(crate) fn submit(state: &mut AppState) {
    if !available(state) || !state.feedback.open || !state.feedback.can_submit() {
        return;
    }
    let Some(report) = state.feedback.report() else {
        return;
    };
    state.feedback.sending = true;
    state.feedback.result = None;
    state.feedback.work.request((), move |()| send(&report));
}

const SEND_FAILED: &str =
    "Couldn’t confirm submission. Check GitHub for your report before trying again.";

fn send(report: &Report) -> Result<String, &'static str> {
    let body = serde_json::to_vec(report).map_err(|_| SEND_FAILED)?;
    if body.len() > 8192 {
        return Err("This report is too long. Shorten it and try again.");
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| SEND_FAILED)?;
    runtime.block_on(async {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| SEND_FAILED)?;
        let mut response = client
            .post(ENDPOINT)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| SEND_FAILED)?;
        match response.status().as_u16() {
            201 => {}
            400 => return Err("Check the title and description, then try again."),
            429 => return Err("Too many reports right now. Try again later."),
            _ => return Err(SEND_FAILED),
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| SEND_FAILED)? {
            if bytes.len() + chunk.len() > 1024 {
                return Err(SEND_FAILED);
            }
            bytes.extend_from_slice(&chunk);
        }
        let result: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| SEND_FAILED)?;
        let url = result["url"].as_str().ok_or(SEND_FAILED)?;
        if !issue_url(url) {
            return Err(SEND_FAILED);
        }
        Ok(url.to_owned())
    })
}

fn issue_url(url: &str) -> bool {
    url.strip_prefix(ISSUE_PREFIX)
        .or_else(|| url.strip_prefix(LEGACY_ISSUE_PREFIX))
        .and_then(|id| {
            id.parse::<u64>()
                .ok()
                .filter(|n| *n > 0 && n.to_string() == id)
        })
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_is_available_only_in_ordinary_windows() {
        let mut state = AppState::new(None);
        assert!(available(&state));
        state.mini = true;
        assert!(!available(&state));
        state.mini = false;
        state.make_private();
        assert!(!available(&state));
    }

    #[test]
    fn only_exact_issue_links_are_accepted() {
        assert!(issue_url(&format!("{ISSUE_PREFIX}12")));
        assert!(issue_url(&format!("{LEGACY_ISSUE_PREFIX}12")));
        for suffix in ["0", "01", "1?next", "1/2", "1#fragment", ""] {
            assert!(!issue_url(&format!("{ISSUE_PREFIX}{suffix}")));
        }
        assert!(!issue_url(
            "https://other.example/elarisbrowser/elaris/issues/12"
        ));
    }

    #[test]
    fn report_contains_only_explicit_fields_and_requires_consent() {
        let mut feedback = Feedback {
            title: TextEdit::new(" Test feedback "),
            description: TextEdit::new("Steps to reproduce the issue."),
            ..Feedback::default()
        };
        assert!(!feedback.can_submit());
        feedback.consent = true;
        let report = serde_json::to_value(feedback.report().unwrap()).unwrap();
        assert_eq!(report["title"], "Test feedback");
        assert_eq!(report.as_object().unwrap().len(), 6);
        for key in ["url", "history", "log", "referrer"] {
            assert!(report.get(key).is_none());
        }
    }
}
