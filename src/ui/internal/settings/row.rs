// SPDX-License-Identifier: GPL-3.0-only

//! Rows built from an [`Entry`]: its title and description, a trailing control, and the brief
//! highlight a search result leaves.

use elaris_ui::{El, Key, TextEdit, Transition, Tx, col, el};

use crate::app::AppState;
use crate::ui::components::widgets;
use crate::ui::internal::PageContext;
use crate::ui::theme;

use super::entry::Entry;

/// `entry`'s row with `control` trailing.
pub(super) fn setting(cx: &PageContext, entry: &Entry, control: El) -> El {
    described(cx, entry, entry.description, control)
}

/// A simple boolean preference. Read again on activation so repeated presses use live state.
pub(super) fn preference(
    cx: &PageContext,
    entry: &Entry,
    enabled: fn(&AppState) -> bool,
    set: fn(&mut AppState, bool),
) -> El {
    let switch = elaris_ui_kit::Switch::new(enabled(cx.state))
        .standard()
        .label(entry.title)
        .hide_label()
        .on_toggle(move |state: &mut AppState| set(state, !enabled(state)))
        .build(&widgets::switch_kit(&cx.kit));
    toggle(cx, entry, switch)
}

/// A row for a switch, which stays beside its text however narrow the pane, where other controls
/// drop beneath it.
pub(super) fn toggle(cx: &PageContext, entry: &Entry, switch: El) -> El {
    marked(
        cx,
        entry.key(),
        widgets::switch_setting(cx, entry.title, entry.description, switch),
    )
}

/// A row whose description depends on the setting's value, such as a current default.
pub(super) fn described(cx: &PageContext, entry: &Entry, description: &str, control: El) -> El {
    marked(
        cx,
        entry.key(),
        widgets::setting(cx, entry.title, description, control),
    )
}

/// A row whose second line is custom, such as a truncated path.
pub(super) fn with_detail(cx: &PageContext, entry: &Entry, detail: El, control: El) -> El {
    marked(
        cx,
        entry.key(),
        widgets::setting_with(cx, entry.title, detail, control),
    )
}

/// Gives `row` the key search scrolls to, and the highlight while a search result has it open.
pub(super) fn marked(cx: &PageContext, key: String, row: El) -> El {
    let lit = cx
        .state
        .settings_highlight
        .as_ref()
        .is_some_and(|(lit, _)| *lit == key);
    let glow = lit.then(|| {
        // Reaches the group's edges: the group pads its rows, and clips what overflows it.
        let (x, y) = (-theme::PAGE_GROUP_PADDING, -theme::PAGE_ROW_PADDING);
        el().key("setting-highlight")
            .pin(Some(x), Some(y), Some(x), Some(y))
            .fill(cx.theme.accent.alpha(theme::PAGE_HIGHLIGHT_ALPHA))
            .transition(if cx.reduced_motion {
                Transition::none()
            } else {
                Transition::opacity()
            })
            .inert()
            .a11y_hidden()
    });
    col().key(key).w_full().children(glow).child(row)
}

/// A local filter clears independently of the Settings-wide query. The standard
/// search field restores focus when its clear button disappears.
pub(super) fn filter(
    cx: &PageContext,
    input: &TextEdit,
    key: &'static str,
    label: &str,
    edit: fn(&mut AppState) -> &mut TextEdit,
    clear: fn(&mut AppState, &mut Tx),
) -> El {
    let field = widgets::search_editor(cx.theme, input, key, label, edit).on_input_key(
        move |state: &mut AppState, event, tx| match event.key {
            Key::Escape if !edit(state).text.is_empty() => {
                clear(state, tx);
                true
            }
            Key::Enter => true,
            _ => false,
        },
    );
    widgets::search_field(
        cx.theme,
        field,
        key,
        &format!("{key}-clear"),
        !input.text.is_empty(),
        clear,
    )
    .border(1.0, cx.theme.separator)
}
