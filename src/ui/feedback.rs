// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, icon, row, text};
use elaris_ui_kit::{
    Button, ButtonVariant, Checkbox, Dialog, SegmentedControl, TextArea, TextInput,
};

use crate::app::{AppState, feedback};
use crate::ui::{
    components::{controls, widgets},
    icons,
    theme::{self, Theme},
};

pub(super) fn trigger(state: &AppState, theme: &Theme) -> Option<El> {
    feedback::bar_visible(state).then(|| {
        controls::row_button(
            "sidebar-feedback",
            icon(&icons::FEEDBACK, theme::ICON).color(theme.icon),
            "Send feedback",
            theme.text,
            theme,
        )
        .pr(theme::ROW_PADDING)
        .fill(theme.address_field)
        .on_press(feedback::open)
        .child(
            controls::compact_icon_button_style(
                "dismiss-sidebar-feedback",
                "Dismiss feedback bar",
                &icons::CLOSE,
                theme::COMPACT_CLOSE_BUTTON,
                theme::COMPACT_CLOSE_ICON,
                theme,
            )
            .on_press(AppState::dismiss_feedback_bar),
        )
    })
}

pub(super) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    let report = &state.feedback;
    if !report.open || !feedback::available(state) {
        return;
    }
    let kit = theme.dialog_kit();
    let (content, actions) = match &report.result {
        Some(Ok(url)) => {
            let url = url.clone();
            let copy = url.clone();
            let link = url.clone();
            let content = col()
                .w_full()
                .gap(space::S3)
                .child(
                    text("Your feedback is now public on GitHub.")
                        .color(theme.text)
                        .wrap(),
                )
                .child(text(url).color(theme.text_muted).wrap_anywhere());
            let actions = widgets::dialog_footer(&kit)
                .child(
                    Button::new("Copy link")
                        .on_press_tx(move |_: &mut AppState, tx| tx.copy(&copy))
                        .build(&kit),
                )
                .child(
                    Button::new("View issue")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |state: &mut AppState| {
                            let _ = state.open_tab_in_front(&link);
                            feedback::close(state);
                        })
                        .build(&kit),
                );
            (content, actions)
        }
        _ => {
            let kind =
                SegmentedControl::new(&["Bug", "Suggestion"], Some(usize::from(report.suggestion)))
                    .label("Feedback type")
                    .width(None)
                    .on_pick(|state: &mut AppState, index, _| {
                        if !state.feedback.sending {
                            state.feedback.suggestion = index == 1;
                        }
                    })
                    .build(&kit);
            let title = TextInput::new(&report.title)
                .label("Title")
                .placeholder("Summarize in one sentence")
                .width(None)
                .read_only(report.sending)
                .on_edit(|state: &mut AppState| &mut state.feedback.title)
                .autofocus()
                .build(&kit)
                .key("feedback-title");
            let description = TextArea::new(&report.description)
                .label("Description")
                .auto_grow(4, 7)
                .scroll_bar(true)
                .reveal_caret_on_focus(true)
                .placeholder(if report.suggestion {
                    "What would you change, and how would it help?"
                } else {
                    "How can we reproduce the bug? What did you expect?"
                })
                .width(None)
                .read_only(report.sending)
                .on_edit(|state: &mut AppState| &mut state.feedback.description)
                .on_submit(|state: &mut AppState, _| state.feedback.description.insert("\n"))
                .build(&kit)
                .key("feedback-description");
            let consent_row = Checkbox::new(report.consent)
                .label("I understand this issue will be public on GitHub.")
                .on_toggle(|state: &mut AppState| {
                    if !state.feedback.sending {
                        state.feedback.consent = !state.feedback.consent;
                    }
                })
                .build(&kit)
                .key("feedback-consent");
            let field = |label: &str, value: &str, min: usize, max: usize, input: El| {
                let count = value.trim().encode_utf16().count();
                let hint = if count < min && min > 1 {
                    format!("{min} characters minimum")
                } else {
                    format!("{count} / {max}")
                };
                let color = if count > max {
                    theme.danger
                } else {
                    theme.text_muted
                };
                col()
                    .w_full()
                    .gap(space::S1)
                    .child(
                        row()
                            .w_full()
                            .child(
                                text(label.to_owned())
                                    .font(type_::TITLE)
                                    .color(theme.text)
                                    .grow(1.0),
                            )
                            .child(text(hint).font(type_::LABEL).color(color)),
                    )
                    .child(input)
            };
            let os = match feedback::OS {
                "macos" => "macOS",
                "linux" => "Linux",
                other => other,
            };
            let error = match report.result {
                Some(Err(error)) => Some(
                    text(error)
                        .font(type_::BODY)
                        .color(theme.danger)
                        .wrap()
                        .role("alert"),
                ),
                _ => None,
            };
            let privacy = col()
                .w_full()
                .gap(space::S1)
                .child(
                    text("Keep private links and personal details out of your report.")
                        .font(type_::LABEL)
                        .color(theme.text_muted)
                        .wrap(),
                )
                .child(
                    text(format!(
                        "Includes Elaris {} on {os}. No browsing data or logs.",
                        feedback::VERSION
                    ))
                    .font(type_::LABEL)
                    .color(theme.text_muted)
                    .wrap(),
                );
            let actions = widgets::dialog_footer(&kit)
                .child(
                    Button::new(if report.sending { "Close" } else { "Cancel" })
                        .variant(ButtonVariant::Neutral)
                        .on_press(feedback::close)
                        .build(&kit),
                )
                .child(
                    Button::new(if report.sending {
                        "Sending…"
                    } else {
                        "Create public issue"
                    })
                    .variant(ButtonVariant::Submit)
                    .disabled(!report.can_submit())
                    .on_press(feedback::submit)
                    .build(&kit),
                );
            let content = col()
                .w_full()
                .gap(space::S3)
                .child(kind)
                .child(field(
                    "Title",
                    &report.title.text,
                    1,
                    feedback::TITLE_MAX,
                    title,
                ))
                .child(field(
                    "Description",
                    &report.description.text,
                    feedback::DETAILS_MIN,
                    feedback::DETAILS_MAX,
                    description,
                ))
                .child(privacy)
                .child(consent_row)
                .children(error);
            (content, actions)
        }
    };
    Dialog::new(
        "feedback",
        if matches!(report.result, Some(Ok(_))) {
            "Issue created"
        } else {
            "Send feedback"
        },
    )
    .open(true)
    .fit()
    .width(480.0)
    .click_outside(false)
    .on_close(feedback::close)
    .child(widgets::dialog_fields("feedback-fields", content, &kit))
    .child(actions)
    .build(&kit, overlays);
}
