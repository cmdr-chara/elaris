// SPDX-License-Identifier: GPL-3.0-only

//! Content blocking: the ad and tracker blocker, its lists, and the user's own filters.

use elaris_ui::tok::type_;
use elaris_ui::{El, Key, ScrollSpec, col, row, text, text_input};
use elaris_ui_kit::{Button, ButtonVariant, Dialog, ScrollBar, SegmentedControl, TextArea};

use crate::app::AppState;
use crate::ui::components::widgets::{dialog_footer, setting, setting_with};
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
    "Protect this profile, including its private windows.",
)
.keywords(&["ads", "advertising", "tracking", "adblock", "shields"]);
pub(super) const fn filter(list: ContentBlockList) -> Entry {
    let keywords: &[&str] = match list {
        ContentBlockList::EasyList | ContentBlockList::EasyPrivacy => &["filter", "block"],
        ContentBlockList::CookieNotices => &["filter", "block", "cookie notices", "consent"],
        ContentBlockList::Annoyances => &["filter", "block", "annoyances", "popups"],
        ContentBlockList::German => &["regional", "deutsch"],
        ContentBlockList::French => &["regional", "français"],
        ContentBlockList::Spanish => &["regional", "español"],
    };
    Entry::new(list.identifier(), list.label(), list.description())
        .keywords(keywords)
        .when(blocking_on)
}
pub(super) const MODE: Entry = Entry::new(
    "shields-mode",
    "Protection level",
    "Aggressive blocks more tracking but can break sign-ins and embedded content.",
)
.keywords(&["standard", "aggressive", "shields"])
.when(blocking_on);
pub(super) const SUBSCRIPTION: Entry = Entry::new(
    "filter-subscription",
    "Add a filter list from a link",
    "Paste the web address of a list you trust.",
)
.keywords(&["url", "list", "adblock", "subscription"])
.when(blocking_on);
pub(super) const FILTER_FILE: Entry = Entry::new(
    "filter-file",
    "Add a filter list from a file",
    "Import a list saved on this computer.",
)
.keywords(&["import", "list", "adblock"])
.when(blocking_on);
pub(super) const CUSTOM_RULES: Entry = Entry::new(
    "custom-filter-rules",
    "Write your own rules",
    "Block or allow specific things, one rule per line.",
)
.keywords(&["filters", "adblock", "block", "custom"])
.when(blocking_on);

fn blocking_on(state: &AppState) -> bool {
    state.settings.content_blocking.enabled && !state.browser.private
}

pub(super) fn content_blocking(cx: &mut PageContext) -> El {
    if cx.state.browser.private {
        return section(
            "Elaris Shields",
            cx.theme,
            [super::row::described(
                cx,
                &BLOCKING,
                "Private windows use this profile’s filters. Manage them in a regular window.",
                text(if cx.state.settings.content_blocking.enabled {
                    "On"
                } else {
                    "Off"
                })
                .font(type_::BODY)
                .color(cx.theme.text_muted),
            )],
        );
    }
    let master = cx.switch(
        BLOCKING.id,
        BLOCKING.title,
        blocking_on,
        |state, next, _| state.set_content_blocking(next),
    );
    let mut rows = vec![toggle(cx, &BLOCKING, master)];
    if blocking_on(cx.state) {
        let mode = SegmentedControl::new(
            &["Standard", "Aggressive"],
            Some(usize::from(cx.state.settings.content_blocking.aggressive)),
        )
        .fit()
        .label(MODE.title)
        .on_pick(|state: &mut AppState, index, _| state.set_aggressive_shields(index == 1))
        .build(&cx.kit);
        rows.push(entry_row(cx, &MODE, mode));
        let update = Button::new("Update now")
            .variant(ButtonVariant::Neutral)
            .disabled(!cx.state.browser.engine_ready())
            .on_press_tx(AppState::refresh_shields)
            .build(&cx.kit)
            .key("shields-update");
        let status = if cx.state.shields.status.is_empty() {
            if cx.state.browser.engine_ready() {
                "Loading saved filters…"
            } else {
                "Updates require the web engine."
            }
        } else {
            &cx.state.shields.status
        };
        rows.push(setting(cx, "Filter updates", status, update));
    }
    section("Elaris Shields", cx.theme, rows)
}

pub(super) fn filter_lists(cx: &mut PageContext) -> Vec<El> {
    if !blocking_on(cx.state) {
        return Vec::new();
    }
    let mut lists = Vec::new();
    let mut regional = Vec::new();
    for list in ContentBlockList::ALL {
        let entry = filter(list);
        let control = cx.switch(
            entry.id,
            entry.title,
            move |s| s.settings.content_blocking.lists.contains(&list),
            move |state, next, _| state.set_content_blocking_list(list, next),
        );
        let group = match list {
            ContentBlockList::German | ContentBlockList::French | ContentBlockList::Spanish => {
                &mut regional
            }
            _ => &mut lists,
        };
        group.push(toggle(cx, &entry, control));
    }
    let mut sections = vec![
        section("What to block", cx.theme, lists),
        section("Regional filters", cx.theme, regional),
    ];
    let exceptions = &cx.state.settings.content_blocking.disabled_sites;
    if !exceptions.is_empty() {
        sections.push(section(
            "Sites without protection",
            cx.theme,
            exceptions.iter().map(|host| {
                let site = host.clone();
                let remove = Button::new("Remove")
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |state: &mut AppState| state.remove_shields_exception(&site))
                    .build(&cx.kit);
                setting(cx, host, "Shields is off for this host.", remove)
            }),
        ));
    }
    sections
}

/// The user's own lists and rules, which add to the built-in ones.
pub(super) fn custom_filters(cx: &mut PageContext) -> Option<El> {
    if let Some(dialog) = cx.state.content_blocking_dialog
        && cx.state.element_review().is_none()
    {
        content_blocking_dialog(dialog, cx);
    }
    if !blocking_on(cx.state) {
        return None;
    }
    let rows: Vec<El> = cx
        .state
        .custom_content_blocker_lists
        .iter()
        .map(|list| {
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
        })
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
    Some(section("Custom filters", cx.theme, rows))
}

fn content_blocking_dialog(dialog: crate::app::ContentBlockingDialog, cx: &mut PageContext) {
    let page_kit = std::mem::replace(&mut cx.kit, cx.theme.dialog_kit());
    match dialog {
        crate::app::ContentBlockingDialog::Subscription => subscription_dialog(cx),
        crate::app::ContentBlockingDialog::CustomRules => custom_rules_dialog(cx),
    }
    cx.kit = page_kit;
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
        .on_edit(|state: &mut AppState| &mut state.content_blocking_url)
        .on_input_change(|state: &mut AppState, _| state.content_blocking_error = None)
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
    let submit = Button::new("Add Link")
        .variant(ButtonVariant::Submit)
        .disabled(cx.state.content_blocking_url.text.trim().is_empty())
        .on_press_tx(|state: &mut AppState, tx| state.add_content_blocker_subscription(tx))
        .build(&cx.kit);
    filter_dialog(
        cx,
        Dialog::new("content-blocker-subscription", "Add filter subscription")
            .width(theme::PAGE_DIALOG_WIDTH),
        "Shields saves this list in your profile and checks for updates daily. Prefer HTTPS.",
        field,
        submit,
    );
}

fn custom_rules_dialog(cx: &mut PageContext) {
    let validating = cx.state.custom_filter_validation.is_pending();
    let editor = TextArea::new(&cx.state.custom_content_blocker_filters)
        .label("Custom content-blocking rules")
        .placeholder("||ads.example^")
        .width(None)
        .rows(
            if cx.rune.window_size().1 < 2.0 * CUSTOM_FILTER_EDITOR_HEIGHT {
                4
            } else {
                8
            },
        )
        .max_height(CUSTOM_FILTER_EDITOR_HEIGHT)
        .scroll_bar(true)
        .reveal_caret_on_focus(true)
        .invalid(cx.state.content_blocking_error.is_some())
        .on_edit(|state: &mut AppState| &mut state.custom_content_blocker_filters)
        .on_change(AppState::custom_filters_changed)
        .on_submit(|state: &mut AppState, tx| {
            state.custom_content_blocker_filters.insert("\n");
            state.custom_filters_changed(tx);
        })
        .autofocus()
        .build(&cx.kit)
        .shrink()
        .key("custom-content-blocker-rules");
    let submit = Button::new(if validating { "Checking…" } else { "Save" })
        .variant(ButtonVariant::Submit)
        .disabled(validating)
        .on_press_tx(|state: &mut AppState, tx| state.save_custom_content_blocker_rules(tx))
        .build(&cx.kit);
    filter_dialog(
        cx,
        Dialog::new("custom-content-blocker-rules", "Advanced rules")
            .width(CUSTOM_FILTER_DIALOG_WIDTH),
        "One rule per line. Use ||ads.example^ to block, @@ to allow, or example.org##.banner to hide an element. Invalid edits won’t replace saved rules.",
        editor,
        submit,
    );
}

fn filter_dialog(cx: &mut PageContext, dialog: Dialog, description: &str, field: El, submit: El) {
    let message = if let Some(error) = &cx.state.content_blocking_error {
        let line = type_::BODY.line_px();
        let lines = (cx.rune.window_size().1 / (5.0 * line)).floor().max(1.0);
        col()
            .key("filter-error")
            .w_full()
            .max_h(lines * line)
            .focusable(true)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, cx.theme.focus)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                text(error.as_str())
                    .font(type_::BODY)
                    .color(cx.theme.danger)
                    .wrap_anywhere()
                    .role("alert"),
            )
            .scroll_bar(&cx.kit)
    } else {
        text(description)
            .font(type_::BODY)
            .color(cx.theme.text_muted)
            .wrap()
    };
    let body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .px(theme::DIALOG_INSET)
        .gap(theme::PAGE_ROW_GAP)
        .child(message)
        .child(field);
    let actions = dialog_footer(&cx.kit)
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(|state: &mut AppState| state.close_content_blocking_dialog())
                .build(&cx.kit),
        )
        .child(submit);
    dialog
        .open(true)
        .fit()
        .click_outside(false)
        .on_close(|state: &mut AppState| state.close_content_blocking_dialog())
        .child(body)
        .child(actions)
        .build(&cx.kit, cx.overlays);
}
