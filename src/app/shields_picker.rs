// SPDX-License-Identifier: GPL-3.0-only

mod selector;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU64, Ordering};

use elaris_core::permissions::PermissionStore;
use elaris_ui::Tx;

use super::AppState;
use crate::browser::Polled;
use crate::engine::ViewCommand;
use crate::tab::{Tab, TabId};

pub(super) struct Picker {
    tab: TabId,
    url: String,
    request: Option<u64>,
    above: bool,
    review: Option<Review>,
}

pub(crate) struct Review {
    pub choices: Vec<String>,
    pub index: usize,
    pub restoring: bool,
    original: String,
}

fn host(tab: &Tab) -> Option<String> {
    let host = PermissionStore::host(&tab.committed_url)?;
    selector::valid_host(&host).then_some(host)
}

impl AppState {
    fn picker_target(&self) -> Option<&Tab> {
        self.browser.active_tab().filter(|tab| {
            !self.browser.private
                && !self.is_mini()
                && self.browser.engine_ready()
                && self.browser.input_page() == Some(tab.id())
                && (self.content_blocking_dialog.is_none() || self.element_review().is_some())
                && !tab.is_internal()
                && !tab.asleep
                && !tab.loading
                && !tab.web_fullscreen
                && tab.crash.is_none()
                && tab.error.is_none()
                && tab.page_dialog.is_none()
                && tab.pending_view_reset.is_none()
                && tab.url == tab.committed_url
        })
    }

    pub(crate) fn can_start_shields_picker(&self) -> bool {
        self.shields_picker.is_none() && self.picker_target().and_then(host).is_some()
    }

    pub(crate) fn start_shields_picker(&mut self, tx: &mut Tx) {
        if !self.can_start_shields_picker() {
            return;
        }
        let Some(tab) = self.browser.active_tab() else {
            return;
        };
        self.shields_picker = Some(Picker {
            tab: tab.id(),
            url: tab.committed_url.clone(),
            request: None,
            above: false,
            review: None,
        });
        self.site_permissions_open = false;
        self.dismiss_find();
        self.dismiss_page_menu();
        tx.focus(crate::ui::viewport::page_focus_key(&self.browser), false);
    }

    pub(crate) fn picking_element(&self, id: TabId) -> bool {
        self.shields_picker.as_ref().is_some_and(|picker| {
            picker.tab == id
                && self
                    .picker_target()
                    .is_some_and(|tab| tab.id() == id && tab.committed_url == picker.url)
        })
    }

    pub(crate) fn cancel_shields_picker(&mut self) {
        if let Some(picker) = self.shields_picker.take() {
            self.browser.send(
                picker.tab,
                ViewCommand::PreviewElement {
                    point: None,
                    depth: None,
                },
            );
            if picker.review.is_some() {
                self.close_content_blocking_dialog();
            }
        }
    }

    pub(crate) fn preview_element(&self, id: TabId, point: [f32; 2]) {
        if self
            .shields_picker
            .as_ref()
            .is_some_and(|p| p.tab == id && p.request.is_none() && p.review.is_none())
        {
            self.browser.send(
                id,
                ViewCommand::PreviewElement {
                    point: Some(point.map(|pos| crate::input::device(pos, self.browser.scale()))),
                    depth: None,
                },
            );
        }
    }

    pub(crate) fn element_review(&self) -> Option<&Review> {
        self.shields_picker.as_ref()?.review.as_ref()
    }

    pub(crate) fn picker_above(&self) -> bool {
        self.shields_picker.as_ref().is_some_and(|p| p.above)
    }

    pub(super) fn hidden_elements<'a>(
        &'a self,
        host: &'a str,
    ) -> impl DoubleEndedIterator<Item = &'a str> {
        self.settings
            .content_blocking
            .custom_filters
            .lines()
            .map(str::trim)
            .filter(move |line| {
                line.strip_prefix(host)
                    .and_then(|s| s.strip_prefix("##"))
                    .is_some_and(|selector| {
                        !selector.is_empty()
                            && !selector.starts_with("+js(")
                            && !selector.contains(":style(")
                    })
            })
    }

    pub(super) fn restore_shields_elements(&mut self, host: &str, tx: &mut Tx) {
        let choices: Vec<_> = self
            .hidden_elements(host)
            .rev()
            .map(str::to_owned)
            .collect();
        if !choices.is_empty() && self.can_start_shields_picker() {
            self.start_shields_picker(tx);
            self.review_elements(choices, true);
        }
    }

    fn review_elements(&mut self, choices: Vec<String>, restoring: bool) {
        let Some(picker) = &mut self.shields_picker else {
            return;
        };
        picker.review = Some(Review {
            choices,
            index: 0,
            restoring,
            original: self.settings.content_blocking.custom_filters.clone(),
        });
        self.select_element(0);
    }

    pub(crate) fn select_element(&mut self, index: usize) {
        let Some(picker) = &mut self.shields_picker else {
            return;
        };
        let Some(review) = &mut picker.review else {
            return;
        };
        let Some(rule) = review.choices.get(index) else {
            return;
        };
        review.index = index;
        let mut draft = review.original.clone();
        if review.restoring {
            draft = draft
                .split_inclusive('\n')
                .filter(|line| line.trim() != rule)
                .collect();
        } else {
            self.browser.send(
                picker.tab,
                ViewCommand::PreviewElement {
                    point: None,
                    depth: Some(index as u8),
                },
            );
            if !draft.lines().any(|line| line.trim() == rule) {
                if !draft.is_empty() && !draft.ends_with('\n') {
                    draft.push('\n');
                }
                draft.push_str(rule);
            }
        }
        self.custom_filter_validation.cancel();
        self.content_blocking_dialog = Some(super::ContentBlockingDialog::CustomRules);
        self.content_blocking_error = None;
        self.custom_content_blocker_filters = elaris_ui::TextEdit::new(draft);
    }

    pub(crate) fn pick_shields_element(&mut self, id: TabId, point: [f32; 2]) {
        static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
        if self.picking_element(id)
            && let Some(picker) = &mut self.shields_picker
            && picker.request.is_none()
            && picker.review.is_none()
        {
            let request_id = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
            picker.request = Some(request_id);
            picker.above = self
                .browser
                .tab(id)
                .and_then(|tab| tab.engine.viewport)
                .is_some_and(|(_, height, scale)| point[1] * scale as f32 > height as f32 / 2.0);
            let point = point.map(|pos| crate::input::device(pos, self.browser.scale()));
            self.browser
                .send(id, ViewCommand::PickElement { request_id, point });
        }
    }

    pub(super) fn poll_shields_picker(&mut self, polled: &Polled, tx: &mut Tx) -> bool {
        let Some(picker) = &self.shields_picker else {
            return false;
        };
        if !self.picking_element(picker.tab)
            || polled.engine_restarted
            || polled.committed.iter().any(|(id, ..)| *id == picker.tab)
        {
            self.cancel_shields_picker();
            return true;
        }
        if let Some(review) = &picker.review {
            if review.original != self.settings.content_blocking.custom_filters {
                self.cancel_shields_picker();
                self.toasts
                    .show(tx, "Filters changed. Select the element again.");
                return true;
            }
            return false;
        }
        let Some((_, _, path)) = polled
            .picked_elements
            .iter()
            .find(|(id, request, _)| *id == picker.tab && Some(*request) == picker.request)
        else {
            return false;
        };
        let Some(host) = self.picker_target().and_then(host) else {
            self.cancel_shields_picker();
            return true;
        };
        let Some(choices) = selector::choices(&host, path) else {
            self.cancel_shields_picker();
            self.toasts.show(
                tx,
                "Couldn’t select this element. Try another part of the page.",
            );
            return true;
        };
        self.review_elements(choices, false);
        true
    }
}
