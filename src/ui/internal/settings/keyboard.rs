// SPDX-License-Identifier: GPL-3.0-only

//! Keyboard shortcuts: every rebindable action with its keys. Clicking the keys listens for new
//! ones; the changes are saved to `[keybindings]` in `config.toml`.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant};

use crate::app::AppState;
use crate::shortcuts::{self, Conflict, Shortcut};
use crate::ui::components::controls;
use crate::ui::components::widgets::{row_title, setting_with};
use crate::ui::icons;
use crate::ui::internal::PageContext;
use crate::ui::theme;

use super::row::marked;
use super::section;
use crate::ui::components::keycap::keycaps;

pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    let conflicts = shortcuts::conflicts(&cx.state.settings.keybindings);
    let mut sections = vec![overview(cx, &conflicts)];
    let query = cx.state.shortcut_filter.text.trim().to_lowercase();
    let list: Vec<_> = shortcuts::settings_list()
        .iter()
        .map(|(group, action, title)| (*group, *action, title.as_str()))
        .filter(|(group, _, title)| {
            query.is_empty()
                || title.to_lowercase().contains(&query)
                || group.to_lowercase().contains(&query)
        })
        .collect();
    let mut groups: Vec<&str> = Vec::new();
    for (group, _, _) in &list {
        if !groups.contains(group) {
            groups.push(group);
        }
    }
    for group in groups {
        let rows =
            list.iter()
                .filter(|(listed, _, _)| *listed == group)
                .map(|(_, shortcut, title)| {
                    let conflict = conflicts
                        .iter()
                        .find(|conflict| conflict.shortcut == Some(*shortcut));
                    action(cx, *shortcut, title, conflict)
                });
        sections.push(section(group, cx.theme, rows.collect::<Vec<_>>()));
    }
    if list.is_empty() {
        sections.push(super::section(
            "Results",
            cx.theme,
            [text("No shortcut matches the filter.")
                .font(type_::BODY)
                .color(cx.theme.text_muted)
                .wrap()],
        ));
    }
    sections
}

/// How to change a shortcut, what the last change did, or what conflicts in `config.toml`,
/// beside Reset All.
fn overview(cx: &PageContext, conflicts: &[Conflict]) -> El {
    let theme = cx.theme;
    let recorder = &cx.state.shortcut_recorder;
    let unlisted = conflicts
        .iter()
        .find(|conflict| conflict.shortcut.is_none());
    let detail = match (&recorder.notice, conflicts.len(), unlisted) {
        (Some(notice), _, _) => text(notice.as_str())
            .font(type_::BODY)
            .color(if recorder.problem {
                theme.danger
            } else {
                theme.text
            })
            .wrap()
            .role(if recorder.problem { "alert" } else { "status" }),
        (None, 1, Some(conflict)) => problem(&conflict.message, cx),
        (None, 0, _) => {
            text("Click a shortcut, then press the new keys. Backspace removes it; Escape cancels.")
                .font(type_::BODY)
                .color(theme.text_muted)
                .wrap()
        }
        (None, count, _) => problem(
            &format!(
                "{count} shortcuts in config.toml can't be used. They're outlined in red below."
            ),
            cx,
        ),
    };
    let reset = Button::new("Reset All")
        .variant(ButtonVariant::Neutral)
        .disabled(cx.state.settings.keybindings.is_empty())
        .on_press(|state: &mut AppState| state.reset_all_shortcuts())
        .build(&cx.kit);
    let filter = super::row::filter(
        cx,
        &cx.state.shortcut_filter,
        "shortcut-filter",
        "Filter shortcuts",
        |state| &mut state.shortcut_filter,
        |state, _| state.shortcut_filter.clear(),
    );
    // The page title already says what this is, so the overview needs no heading of its own.
    super::settings_rows(
        theme,
        [setting_with(cx, "Change a shortcut", detail, reset), filter],
    )
}

fn problem(message: &str, cx: &PageContext) -> El {
    text(message)
        .font(type_::BODY)
        .color(cx.theme.danger)
        .wrap()
        .role("alert")
}

/// One action: its title, any conflict its `config.toml` keys have, a reset button while it has
/// its own keys, and its keys.
fn action(cx: &PageContext, shortcut: Shortcut, title: &str, conflict: Option<&Conflict>) -> El {
    let name = shortcut.name().unwrap_or_default();
    let reset = cx.state.shortcut_customized(shortcut).then(|| {
        controls::icon_button(
            &format!("shortcut-reset-{name}"),
            &format!("Reset {title} to its default keys"),
            &icons::RELOAD,
            theme::CLOSE_BUTTON,
            cx.theme,
        )
        .focusable(true)
        .on_press(move |state: &mut AppState| state.reset_shortcut(shortcut))
    });
    let line = row()
        .w_full()
        .gap(theme::PAGE_ROW_GAP)
        .justify_between()
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(theme::PAGE_ROW_COPY_GAP)
                .child(row_title(title, cx.theme))
                .children(conflict.map(|conflict| {
                    let reason = conflict
                        .message
                        .split_once(": ")
                        .map_or(conflict.message.as_str(), |(_, reason)| reason);
                    problem(&format!("{reason}. Choose other keys or reset it."), cx)
                })),
        )
        .child(
            row()
                .gap(space::S2)
                .center_y()
                .children(reset)
                .child(recorder(cx, shortcut, title, name, conflict.is_some())),
        );
    marked(cx, format!("shortcut-{name}"), line)
}

/// The action's keys as a field. Pressing it listens for new ones: the field holds focus as a
/// modal until a chord arrives, Escape or Backspace, or a click outside.
///
/// Its border turns red while its keys conflict: in `config.toml`, or with a chord just pressed
/// for another action, which marks both.
fn recorder(cx: &PageContext, shortcut: Shortcut, title: &str, name: &str, conflicted: bool) -> El {
    let theme = cx.theme;
    let recorder = &cx.state.shortcut_recorder;
    let recording = recorder.recording == Some(shortcut);
    let pending = recorder
        .pending
        .filter(|(_, other)| recording || *other == shortcut);
    let shown: String;
    let content = match (recording, pending, shortcut.keycaps()) {
        (true, Some((chord, _)), _) => {
            shown = shortcuts::chord_label(chord);
            keycaps(theme, &shortcuts::chord_keycaps(chord))
        }
        (true, None, _) => {
            shown = "Press keys…".to_owned();
            hint_text(&shown, theme.text_muted)
        }
        (false, _, Some(caps)) => {
            shown = shortcut.hint().unwrap_or_default();
            keycaps(theme, &caps)
        }
        (false, _, None) => {
            shown = "None".to_owned();
            hint_text(&shown, theme.text_muted)
        }
    };
    let field = row()
        .key(format!("shortcut-keys-{name}"))
        .min_w(theme::SHORTCUT_FIELD_WIDTH)
        .h(theme::SHORTCUT_FIELD_HEIGHT)
        .px(theme::FIELD_PADDING)
        .center()
        .radius(theme::FIELD_RADIUS)
        .continuous_corners()
        // The keycaps carry the look at rest; the field only outlines itself to say it is
        // listening, or that its keys conflict.
        .border(
            1.0,
            if pending.is_some() || conflicted {
                theme.danger
            } else if recording {
                theme.focus
            } else {
                elaris_ui::Color::TRANSPARENT
            },
        )
        .hover(theme.hover)
        .press(theme.press)
        .focusable(true)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .role("button")
        .label(format!("{title}: {shown}"))
        .help("Click, then press the new keys")
        .on_press(move |state: &mut AppState| state.toggle_recording(shortcut))
        .child(content);
    if recording {
        field
            .on_key(|state: &mut AppState, event, _| state.record_key(event))
            .modal(true, |state: &mut AppState| state.stop_recording())
    } else {
        field
    }
}

fn hint_text(shown: &str, color: elaris_ui::Color) -> El {
    text(shown)
        .font(type_::BODY)
        .color(color)
        .single_line()
        .a11y_hidden()
}

/// Shortcuts are searched from the keymap's own list, so this page has no entries of its own.
pub(super) const ENTRIES: &[&super::entry::Entry] = &[];
