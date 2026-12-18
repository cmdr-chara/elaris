// SPDX-License-Identifier: GPL-3.0-only

//! The omnibox suggestion list and its rows.

use crate::app::AppState;
use crate::omnibox::{Action, Glyph, Scope, Section, Suggestion};
use crate::ui::components::{controls, keycap::keycaps};
use crate::ui::theme::{self, Theme};
use elaris_ui::tok::type_;
use elaris_ui::{El, ScrollSpec, col, el, icon, row, text};

/// Rows inside the toolbar dropdown sit in from its edge, so their own padding gives way to keep
/// their icons and text on the lines of the field above.
fn row_padding(state: &AppState) -> f32 {
    if state.inline_omnibox() {
        theme::TOOLBAR_EDIT_PADDING - theme::TOOLBAR_RESULTS_PADDING
    } else {
        theme::ROW_PADDING
    }
}

fn row_radius(state: &AppState) -> f32 {
    if state.inline_omnibox() {
        theme::TOOLBAR_INNER_RADIUS
    } else {
        state.chrome_radius()
    }
}

/// Fit whole options when the window is short. Retain the available scroll area even
/// when it is too small for one full option.
fn list_height(available: f32, row: f32) -> f32 {
    let pitch = row + theme::TAB_GAP;
    let rows = ((available + theme::TAB_GAP) / pitch).floor();
    if rows < 1.0 {
        available.max(0.0)
    } else {
        rows * pitch - theme::TAB_GAP
    }
}

pub(super) fn results(
    state: &AppState,
    suggestions: &[Suggestion],
    theme: &Theme,
    results_limit: f32,
) -> El {
    let height = if state.inline_omnibox() {
        theme::ROW_HEIGHT
    } else {
        theme::OMNIBOX_ROW_HEIGHT
    };
    let results = col()
        .key("omnibox-results")
        .w_full()
        .max_h(list_height(results_limit, height))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .role("listbox")
        .label("Suggestions");
    let mut rows = Vec::with_capacity(suggestions.len());
    for (index, suggestion) in suggestions.iter().enumerate() {
        rows.push(
            result_row(
                state,
                suggestion,
                index,
                height,
                state.omnibox.selected == index && state.omnibox.armed(),
                theme,
            )
            .position_in_set(index + 1, suggestions.len()),
        );
    }
    // Each scope keeps its own list, so switching scope brings the new rows in afresh.
    let content = col()
        .key(match state.omnibox.scope {
            Scope::All => "omnibox-result-rows",
            Scope::Bookmarks => "omnibox-result-rows-bookmarks",
            Scope::Commands => "omnibox-result-rows-commands",
            Scope::Engine => "omnibox-result-rows-engine",
        })
        .w_full()
        .gap(theme::TAB_GAP);
    results.child(content.children(rows))
}

fn result_row(
    state: &AppState,
    suggestion: &Suggestion,
    index: usize,
    height: f32,
    selected: bool,
    theme: &Theme,
) -> El {
    let glyph = glyph_for(state, suggestion, theme);
    let caps = match suggestion.action {
        Action::RunCommand(command) => command.keycaps(),
        _ => None,
    };
    let choice = suggestion.clone();
    let key = format!("omnibox-result-{index}");
    let recent_url = match &suggestion.action {
        Action::VisitRecent(url) if suggestion.section == Section::Recent => Some(url.clone()),
        _ => None,
    };
    let mut result = controls::result_row(theme, selected, row_radius(state))
        .key(key)
        // The panel owns the entrance. A filtered result must appear at its hit target
        // immediately, including when switching scopes with the keyboard.
        .transition(elaris_ui::Transition::none())
        .h(height)
        .px(row_padding(state))
        .gap(theme::ROW_GAP)
        .press(theme.press)
        .label(if let Some(caps) = &caps {
            format!(
                "{}, {}, {}",
                suggestion.title,
                suggestion.detail,
                caps.join(" ")
            )
        } else if suggestion.detail.is_empty() {
            suggestion.title.clone()
        } else {
            format!("{}, {}", suggestion.title, suggestion.detail)
        })
        .role("option")
        .hover_group()
        .on_hover_change(move |state: &mut AppState, inside, tx| {
            if inside && (state.omnibox.selected != index || !state.omnibox.armed()) {
                state.omnibox.selected = index;
                state.omnibox.selection_moved = true;
                tx.animated();
            } else {
                tx.live_only();
            }
        })
        .on_press_tx(move |state: &mut AppState, tx| {
            state.choose_suggestion(choice.clone(), tx);
        });
    result = result.child(el().size(theme::ICON, theme::ICON).center().child(glyph));
    let mut content = row().grow(1.0).min_w(0.0).gap(theme::ROW_GAP).center_y();
    content = content.child(
        text(&suggestion.title)
            .font(theme::row_type(selected))
            .color(theme.text)
            .single_line()
            .truncate()
            .shrink(),
    );
    // A list of commands usually repeats the same category. Show it on the active command
    // only, while keeping every category in the accessible name above.
    let command = matches!(suggestion.action, Action::RunCommand(_));
    if !suggestion.detail.is_empty() && (!command || selected) {
        let detail = text(&suggestion.detail)
            .font(type_::LABEL)
            .color(theme.text_muted)
            .single_line()
            .truncate()
            .grow(1.0)
            .min_w(0.0);
        content = content.child(if command {
            detail.align(elaris_ui::Align::End)
        } else {
            detail
        });
    } else if caps.is_some() {
        content = content.child(el().grow(1.0).min_w(0.0));
    }
    if let Some(caps) = caps {
        content = content.child(keycaps(theme, &caps));
    }
    if let Some(url) = recent_url {
        let label = format!("Remove {} from browsing history", suggestion.title);
        let remove = controls::icon_button(
            &format!("omnibox-remove:{index}"),
            &label,
            &crate::ui::icons::CLOSE,
            theme::ICON_BUTTON,
            theme,
        )
        .group_opacity(
            if state.omnibox.selected == index {
                1.0
            } else {
                0.0
            },
            1.0,
        )
        .focusable(true)
        .on_press(move |state: &mut AppState| state.remove_history_address(url.clone()));
        if suggestion.detail.is_empty() {
            content = content.child(el().grow(1.0).min_w(0.0));
        }
        content = content.child(remove);
    }
    result.child(content)
}

fn glyph_for(state: &AppState, suggestion: &Suggestion, theme: &Theme) -> El {
    if let Action::SwitchTab(id) = suggestion.action
        && let Some(favicon) = state.browser.tab(id).and_then(|tab| tab.favicon.as_ref())
    {
        return el().size(theme::ICON, theme::ICON).center().pixels(favicon);
    }

    let glyph = match suggestion.glyph {
        Glyph::Search => &crate::ui::icons::SEARCH,
        Glyph::Page => &crate::ui::icons::PAGE,
        Glyph::History => &crate::ui::icons::HISTORY,
        Glyph::Bookmark => &crate::ui::icons::STAR,
        Glyph::NewTab => &crate::ui::icons::PLUS,
        Glyph::Reload => &crate::ui::icons::RELOAD,
        Glyph::Close => &crate::ui::icons::CLOSE,
        Glyph::Sidebar => &crate::ui::icons::SIDEBAR,
        Glyph::Settings => &crate::ui::icons::SITE_CONTROLS,
        Glyph::Command => {
            use crate::shortcuts::Shortcut::*;
            use crate::ui::icons;
            match suggestion.action {
                Action::RunCommand(command) => match command {
                    NewTab => &icons::PLUS,
                    NewPrivateWindow => &icons::LOCK,
                    NewWindow | ReopenClosedTab => &icons::OPEN_TAB,
                    OpenFile => &icons::FOLDER,
                    Close | ClosePinnedTab => &icons::CLOSE,
                    SleepTab => &icons::BED,
                    BackToPinnedPage => &icons::RETURN,
                    Back => &icons::BACK,
                    Forward => &icons::FORWARD,
                    CopyAddress => &icons::COPY,
                    Reload | ReloadBypassingCache => &icons::RELOAD,
                    ToggleSidebar => &icons::SIDEBAR,
                    OpenHistory => &icons::HISTORY,
                    OpenSettings => &icons::SETTINGS,
                    OpenDownloads => &icons::DOWNLOAD,
                    BookmarkPage | BookmarkAllTabs | OpenBookmarks => &icons::STAR,
                    Find | FindNext | FindPrevious | SearchBookmarks | FocusOmnibox => {
                        &icons::SEARCH
                    }
                    OpenTaskManager | OpenPerformanceInspector => &icons::ACTIVITY,
                    _ => &icons::KEYBOARD,
                },
                _ => &icons::KEYBOARD,
            }
        }
    };
    icon(glyph, theme::ICON).color(theme.icon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elaris_ui::{Cx, Env, Runtime};
    use std::sync::OnceLock;

    #[test]
    fn visible_results_end_on_a_complete_option() {
        for height in [theme::OMNIBOX_ROW_HEIGHT, theme::ROW_HEIGHT] {
            let two = height * 2.0 + theme::TAB_GAP;
            assert_eq!(list_height(-1.0, height), 0.0);
            assert_eq!(list_height(height / 2.0, height), height / 2.0);
            assert_eq!(list_height(two - 1.0, height), height);
            assert_eq!(list_height(two, height), two);
            assert_eq!(list_height(two + height / 2.0, height), two);
        }
    }

    static RECENT_SUGGESTION: OnceLock<Suggestion> = OnceLock::new();

    fn recent_row(state: &AppState, _cx: &mut Cx<AppState>) -> El {
        let theme = theme::for_settings(&state.settings, true);
        result_row(
            state,
            RECENT_SUGGESTION.get().expect("recent suggestion is set"),
            0,
            theme::OMNIBOX_ROW_HEIGHT,
            false,
            &theme,
        )
    }

    #[test]
    fn recent_search_removal_sits_at_the_row_trailing_inset() {
        RECENT_SUGGESTION
            .set(Suggestion {
                section: Section::Recent,
                title: "Elaris Browser".to_owned(),
                detail: "www.elarisbrowser.com".to_owned(),
                glyph: Glyph::History,
                action: Action::VisitRecent("https://www.elarisbrowser.com/".to_owned()),
            })
            .unwrap();
        let state = AppState::new(None);
        let mut runtime = Runtime::new(state, recent_row, (960.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);

        let rect = |key: &str| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect
        };
        let row = rect("omnibox-result-0");
        let remove = rect("omnibox-remove:0");
        let trailing_inset = row[0] + row[2] - remove[0] - remove[2];
        assert_eq!(trailing_inset, theme::ROW_PADDING);
    }
}
