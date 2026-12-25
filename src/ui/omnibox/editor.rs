// SPDX-License-Identifier: GPL-3.0-only

//! The omnibox input, with the scope chip that can lead it.

use crate::app::{self, AppState};
use crate::omnibox::{Scope, Suggestion};
use crate::ui::theme::{self, Theme};
use elaris_ui::tok::type_;
use elaris_ui::{El, SelectionStyle, Transition, icon, row, text, text_input};

/// Outside the default scope, a chip names the current scope and pops in before the input.
pub(super) fn leading(state: &AppState, theme: &Theme, reduced: bool) -> Option<El> {
    let (name, glyph) = match state.omnibox.scope {
        Scope::All => return None,
        Scope::Bookmarks => ("Bookmarks", &crate::ui::icons::STAR),
        Scope::Commands => ("Commands", &crate::ui::icons::KEYBOARD),
        Scope::Engine => (state.omnibox_engine_name(), &crate::ui::icons::SEARCH),
    };
    // An engine's name keeps its capitals; "bookmarks" and "commands" are ordinary words.
    let spoken = match state.omnibox.scope {
        Scope::Engine => name.to_owned(),
        _ => name.to_lowercase(),
    };
    let toolbar = state.inline_omnibox();
    let height = if toolbar {
        theme::CLOSE_BUTTON
    } else {
        theme::OMNIBOX_SEARCH_BUTTON_HEIGHT
    };
    let radius = if toolbar {
        theme::TOOLBAR_CHIP_RADIUS
    } else {
        height / 2.0
    };
    Some(
        row()
            .key("omnibox-scope-chip")
            .h(height)
            .px(theme::OMNIBOX_SEARCH_BUTTON_PADDING)
            .gap(theme::OMNIBOX_SEARCH_BUTTON_GAP)
            .center_y()
            .radius(radius)
            .fill(theme.overlay_well)
            .hover(theme.hover)
            .press(theme.press)
            .role("button")
            .label(format!("Searching {spoken}. Click to search everything."))
            .help("Search everything (Tab)")
            .focusable(true)
            .on_press_tx(|state: &mut AppState, tx| {
                state.leave_omnibox_scope(tx);
                tx.focus("omnibox-input", false);
            })
            .transition(scope_transition(reduced))
            .child(icon(glyph, theme::OMNIBOX_SEARCH_ICON).color(theme.icon))
            .child(
                text(name)
                    .font(type_::LABEL)
                    .color(theme.text)
                    .single_line()
                    .max_w(theme::OMNIBOX_CHIP_TEXT_MAX)
                    .truncate(),
            ),
    )
}

fn scope_transition(reduced: bool) -> Transition {
    if reduced {
        Transition::none()
    } else {
        Transition::scale(theme::OMNIBOX_SCOPE_SCALE)
    }
}

pub(super) fn editor(state: &AppState, suggestions: &[Suggestion], theme: &Theme) -> El {
    let style = if state.inline_omnibox() {
        type_::BODY
    } else {
        theme::OMNIBOX_INPUT_TEXT
    };
    let placeholder = match state.omnibox.scope {
        Scope::All if state.omnibox.mode == crate::omnibox::Mode::Peek => {
            "Peek: search or type a URL".to_owned()
        }
        Scope::All => "Search or type a URL".to_owned(),
        Scope::Bookmarks => "Search bookmarks".to_owned(),
        Scope::Commands => "Run a command".to_owned(),
        Scope::Engine => format!("Search {}", state.omnibox_engine_name()),
    };
    let mut field = text_input(&state.omnibox.input, style);
    if !suggestions.is_empty() && state.omnibox.armed() {
        field = field.active_descendant(format!("omnibox-result-{}", state.omnibox.selected));
    }
    field
        .key("omnibox-input")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .selection_style(SelectionStyle::new(theme.selection).ink(theme.text))
        .placeholder(
            if state.horizontal_bar() && state.omnibox.scope == Scope::All {
                ""
            } else {
                placeholder.as_str()
            },
            theme.text_muted,
        )
        .label(placeholder)
        .keys_scroll(crate::ui::OMNIBOX_RESULTS)
        .autofocus()
        .on_edit(|state: &mut AppState| &mut state.omnibox.input)
        .on_input_change(app::omnibox_input_change)
        .on_input_key(app::omnibox_input_key)
        .on_submit(app::submit_omnibox)
}
