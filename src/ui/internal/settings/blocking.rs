// SPDX-License-Identifier: GPL-3.0-only

//! Content blocking: the ad and tracker blocker, its lists, and the user's own filters.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, Key, col, row, text, text_input};
use elaris_ui_kit::{Button, ButtonVariant, Dialog};

use crate::app::AppState;
use crate::ui::components::widgets::{setting_with, switch_kit, switch_setting};
use crate::ui::internal::PageContext;
use crate::ui::theme;
use elaris_core::settings::ContentBlockList;

use super::entry::Entry;
use super::row::{setting as entry_row, toggle};
use super::section;

const CUSTOM_FILTER_EDITOR_HEIGHT: f32 = 240.0;
const CUSTOM_FILTER_DIALOG_WIDTH: f32 = 520.0;

pub(super) const BLOCKING: Entry = Entry::new(
    "content-blocking",
    "Block ads and trackers",
    "Lists download when blocking turns on, then refresh daily.",
)
.keywords(&[
    "ads",
    "advertising",
    "tracking",
    "easylist",
    "easyprivacy",
    "cookie notices",
    "annoyances",
    "adblock",
]);
pub(super) const SUBSCRIPTION: Entry = Entry::new(
    "filter-subscription",
    "Filter subscription",
    "Add a filter list from an HTTP or HTTPS address.",
)
.keywords(&["url", "list", "adblock"]);
pub(super) const FILTER_FILE: Entry = Entry::new(
    "filter-file",
    "Filter file",
    "Import a local filter list into Elaris.",
)
.keywords(&["import", "list", "adblock"]);
pub(super) const CUSTOM_RULES: Entry = Entry::new(
    "custom-filter-rules",
    "Custom rules",
    "Edit individual rules, one per line. Unsupported syntax is reported before saving.",
)
.keywords(&["filters", "adblock", "block"]);

pub(super) fn content_blocking(cx: &mut PageContext) -> El {
    let switch_kit = switch_kit(&cx.kit);
    let blocking = &cx.state.settings.content_blocking;
    let master = elaris_ui_kit::Switch::new(blocking.enabled)
        .standard()
        .label("Block ads and trackers")
        .hide_label()
        .on_toggle(|state: &mut AppState| {
            state.set_content_blocking(!state.settings.content_blocking.enabled)
        })
        .build(&switch_kit);
    let lists = ContentBlockList::ALL.into_iter().map(|list| {
        let control = elaris_ui_kit::Switch::new(blocking.lists.contains(&list))
            .standard()
            .label(list.label())
            .hide_label()
            .on_toggle(move |state: &mut AppState| {
                let enabled = state.settings.content_blocking.lists.contains(&list);
                state.set_content_blocking_list(list, !enabled)
            })
            .build(&switch_kit);
        switch_setting(cx, list.label(), list.description(), control)
    });
    let rows: Vec<El> = std::iter::once(toggle(cx, &BLOCKING, master))
        .chain(lists)
        .chain(cx.state.custom_content_blocker_lists.iter().map(|list| {
            let title = if list.url.is_some() {
                "Filter subscription"
            } else {
                list.name.as_str()
            };
            let detail_text = list.url.as_deref().unwrap_or("Imported local filter list");
            let detail = text(detail_text.to_owned())
                .font(type_::BODY)
                .color(cx.theme.text_muted)
                .single_line()
                .truncate();
            let identifier = list.identifier.clone();
            let remove = Button::new("Remove")
                .variant(ButtonVariant::Danger)
                .on_press_tx(move |state: &mut AppState, tx| {
                    state.remove_custom_content_blocker_list(identifier.clone(), tx)
                })
                .build(&cx.kit);
            setting_with(cx, title, detail, remove)
                .key(format!("custom-filter-list-{}", list.identifier))
        }))
        .chain([
            entry_row(
                cx,
                &SUBSCRIPTION,
                Button::new("Add Link")
                    .variant(ButtonVariant::Neutral)
                    .on_press(|state: &mut AppState| state.open_content_blocker_subscription())
                    .build(&cx.kit),
            ),
            entry_row(
                cx,
                &FILTER_FILE,
                Button::new("Add File")
                    .variant(ButtonVariant::Neutral)
                    .on_press_tx(|state: &mut AppState, tx| state.open_content_blocker_file(tx))
                    .build(&cx.kit),
            ),
            entry_row(
                cx,
                &CUSTOM_RULES,
                Button::new("Edit rules…")
                    .variant(ButtonVariant::Neutral)
                    .on_press(|state: &mut AppState| state.open_custom_content_blocker_rules())
                    .build(&cx.kit),
            ),
        ])
        .collect();
    let section = section("Content blocking", cx.theme, rows);
    if let Some(dialog) = cx.state.content_blocking_dialog {
        content_blocking_dialog(dialog, cx);
    }
    section
}

fn content_blocking_dialog(dialog: crate::app::ContentBlockingDialog, cx: &mut PageContext) {
    match dialog {
        crate::app::ContentBlockingDialog::Subscription => subscription_dialog(cx),
        crate::app::ContentBlockingDialog::CustomRules => custom_rules_dialog(cx),
    }
}

fn subscription_dialog(cx: &mut PageContext) {
    let theme = cx.theme;
    let input = text_input(&cx.state.content_blocking_url, type_::BODY)
        .key("content-blocker-subscription-url")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .placeholder("https://example.com/filters.txt", theme.text_muted)
        .label("Filter subscription URL")
        .on_edit(|state: &mut AppState| {
            state.content_blocking_error = None;
            &mut state.content_blocking_url
        })
        .on_input_key(|state: &mut AppState, event, tx| {
            if event.key == Key::Enter {
                state.add_content_blocker_subscription(tx);
                true
            } else {
                false
            }
        })
        .autofocus();
    let field = row()
        .w_full()
        .h(theme::FIELD_HEIGHT)
        .center_y()
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .fill(theme.address_field)
        .border(1.0, theme.control_border)
        .focus_within_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(input);
    let error = cx.state.content_blocking_error.as_ref().map(|error| {
        text(error.as_str())
            .font(type_::BODY)
            .color(theme.danger)
            .wrap()
            .role("alert")
    });
    let actions = dialog_actions(
        cx,
        Button::new("Add Link")
            .variant(ButtonVariant::Submit)
            .disabled(cx.state.content_blocking_url.text.trim().is_empty())
            .on_press_tx(|state: &mut AppState, tx| state.add_content_blocker_subscription(tx))
            .build(&cx.kit),
    );
    Dialog::new("content-blocker-subscription", "Add filter subscription")
        .open(true)
        .fit()
        .width(theme::PAGE_DIALOG_WIDTH)
        .click_outside(false)
        .on_close(|state: &mut AppState| state.close_content_blocking_dialog())
        .child(
            col()
                .w_full()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_ROW_GAP)
                .child(
                    text("Subscriptions use HTTP or HTTPS and download into Ladybird's filter storage.")
                        .font(type_::BODY)
                        .color(theme.text_muted)
                        .wrap(),
                )
                .child(field)
                .children(error)
                .child(actions),
        )
        .build(&cx.kit, cx.overlays);
}

fn custom_rules_dialog(cx: &mut PageContext) {
    let theme = cx.theme;
    let validating = cx.state.custom_filter_validation.is_pending();
    let input = text_input(&cx.state.custom_content_blocker_filters, type_::BODY)
        .key("custom-content-blocker-rules")
        .w_full()
        .h(CUSTOM_FILTER_EDITOR_HEIGHT)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .placeholder("||ads.example^", theme.text_muted)
        .label("Custom content-blocking rules")
        .on_edit(|state: &mut AppState| &mut state.custom_content_blocker_filters)
        .on_input_change(|state: &mut AppState, _| {
            state.custom_filter_validation.cancel();
            state.content_blocking_error = None;
        })
        .autofocus();
    let editor = col()
        .w_full()
        .h(CUSTOM_FILTER_EDITOR_HEIGHT)
        .px(theme::FIELD_PADDING)
        .py(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .fill(theme.address_field)
        .border(1.0, theme.control_border)
        .focus_within_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(input);
    let error = cx.state.content_blocking_error.as_ref().map(|error| {
        text(error.as_str())
            .font(type_::BODY)
            .color(theme.danger)
            .wrap()
            .role("alert")
    });
    let actions = dialog_actions(
        cx,
        Button::new(if validating { "Checking…" } else { "Save" })
            .variant(ButtonVariant::Submit)
            .disabled(validating)
            .on_press_tx(|state: &mut AppState, tx| state.save_custom_content_blocker_rules(tx))
            .build(&cx.kit),
    );
    Dialog::new("custom-content-blocker-rules", "Custom filters")
        .open(true)
        .fit()
        .width(CUSTOM_FILTER_DIALOG_WIDTH)
        .click_outside(false)
        .on_close(|state: &mut AppState| state.close_content_blocking_dialog())
        .child(
            col()
                .w_full()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_ROW_GAP)
                .child(
                    text("Use supported Adblock-compatible rules, one per line. Elaris reports unsupported or invalid rules without replacing the current filters.")
                        .font(type_::BODY)
                        .color(theme.text_muted)
                        .wrap(),
                )
                .child(editor)
                .children(error)
                .child(actions),
        )
        .build(&cx.kit, cx.overlays);
}

fn dialog_actions(cx: &PageContext, submit: El) -> El {
    row()
        .w_full()
        .gap(space::S2)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(|state: &mut AppState| state.close_content_blocking_dialog())
                .build(&cx.kit),
        )
        .child(submit)
}
