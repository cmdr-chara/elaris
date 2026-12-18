// SPDX-License-Identifier: GPL-3.0-only

use elaris::engine_api::PageDialogKind;
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, ScrollSpec, col, row, text, text_input};
use elaris_ui_kit::{Button, ButtonVariant, Dialog};

use crate::app::AppState;
use crate::engine::ViewCommand;
use crate::tab::{Tab, TabId};
use crate::ui::theme::{self, Theme};

/// The Peek page's prompt, over the whole window as Peek is. A tab's own prompt sits in its
/// page instead: see [`pane`].
pub(super) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    if let Some(peek) = &state.browser.peek {
        build(&peek.page, theme, None, overlays);
    }
}

/// The prompt of the tab shown in the pane keyed `pane`. It dims and blocks only that page, so
/// the sidebar and other panes stay usable. Hidden while Peek covers the window.
pub(super) fn pane(state: &AppState, tab: &Tab, theme: &Theme, pane: &str) -> Vec<El> {
    let mut layer = Vec::new();
    if state.browser.peek.is_none() {
        build(tab, theme, Some(pane), &mut layer);
    }
    layer
}

fn build(tab: &Tab, theme: &Theme, scope: Option<&str>, layer: &mut Vec<El>) {
    if let Some(prompt) = &tab.extension_prompt {
        super::extensions::dialog(tab.id(), prompt, theme, scope, layer);
        return;
    }
    let Some(dialog) = tab.page_dialog.as_ref() else {
        return;
    };
    let id = tab.id();
    let request = &dialog.request;
    let request_id = request.request_id;
    let before_unload = request.kind == PageDialogKind::BeforeUnload;
    let alert = request.kind == PageDialogKind::Alert;
    let prompt = request.kind == PageDialogKind::Prompt;
    let title = if before_unload {
        "Leave this page?".to_owned()
    } else {
        elaris_core::permissions::PermissionStore::origin(&tab.committed_url).map_or_else(
            || "This page says".into(),
            |origin| format!("{origin} says"),
        )
    };
    let kit = theme.kit(theme.overlay_panel);
    // A long message scrolls, so the buttons stay on screen in a short page.
    let message = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            text(if before_unload {
                "Changes you made may not be saved."
            } else {
                &request.message
            })
            .font(type_::BODY)
            .color(theme.text)
            .wrap(),
        );
    let mut body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .px(theme::DIALOG_INSET)
        .pb(theme::DIALOG_INSET)
        .gap(space::S3)
        .child(message);
    if prompt {
        body = body.child(
            text_input(&dialog.response, type_::BODY)
                .key("page-dialog-response")
                .label("Response")
                .color(theme.text)
                .caret(theme.text, theme.selection)
                .single_line()
                .autofocus()
                .on_edit(move |state: &mut AppState| {
                    &mut state
                        .browser
                        .page_mut(id)
                        .expect("displayed dialog tab must exist")
                        .page_dialog
                        .as_mut()
                        .expect("dialog input belongs to the displayed request")
                        .response
                })
                .on_input_key(move |state: &mut AppState, event, _| {
                    if event.key == elaris_ui::Key::Enter {
                        answer(state, id, request_id, true);
                        true
                    } else {
                        false
                    }
                }),
        );
    }
    let mut actions = row().w_full().justify_end().gap(space::S2);
    if !alert {
        let cancel = Button::new(if before_unload { "Stay" } else { "Cancel" })
            .on_press(move |state: &mut AppState| answer(state, id, request_id, false))
            .build(&kit);
        actions = actions.child(if prompt { cancel } else { cancel.autofocus() });
    }
    let accept = Button::new(if before_unload { "Leave" } else { "OK" })
        .variant(ButtonVariant::Submit)
        .on_press(move |state: &mut AppState| answer(state, id, request_id, true))
        .build(&kit);
    actions = actions.child(if alert { accept.autofocus() } else { accept });
    // Keyed by tab, so a press held on one tab's button never lands on another tab's prompt
    // that replaces it.
    let dialog = Dialog::new(format!("page-dialog-{}", id.raw()), title);
    let dialog = match scope {
        Some(host) => dialog.scope(host),
        None => dialog,
    };
    dialog
        .open(true)
        .fit()
        .width(440.0)
        .click_outside(false)
        .on_close(move |state: &mut AppState| answer(state, id, request_id, false))
        .child(body.child(actions))
        .build(&kit, layer);
}

fn answer(state: &mut AppState, id: TabId, request_id: u64, accepted: bool) {
    let Some(tab) = state.browser.page_mut(id) else {
        return;
    };
    if tab
        .page_dialog
        .as_ref()
        .is_none_or(|dialog| dialog.request.request_id != request_id)
    {
        return;
    }
    let response = tab
        .page_dialog
        .take()
        .and_then(|mut dialog| accepted.then(|| std::mem::take(&mut dialog.response.text)));
    state.browser.send(
        id,
        ViewCommand::ReplyToDialog {
            request_id,
            response,
        },
    );
}
