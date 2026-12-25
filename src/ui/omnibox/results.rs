// SPDX-License-Identifier: GPL-3.0-only

//! The omnibox suggestion list and its rows.

use crate::app::AppState;
use crate::omnibox::{Action, Glyph, Scope, Section, Suggestion};
use crate::ui::components::{controls, keycap::keycaps};
use crate::ui::theme::{self, Theme};
use elaris_ui::tok::type_;
use elaris_ui::{El, ScrollSpec, col, el, icon, row, text};

const fn bottom_radius(height: f32) -> f32 {
    height / 2.0
}

pub(super) const PANEL_RADIUS: f32 =
    bottom_radius(theme::OMNIBOX_ROW_HEIGHT) + theme::OMNIBOX_PADDING;
pub(super) const DROPDOWN_RADIUS: f32 =
    bottom_radius(theme::ROW_HEIGHT) + theme::TOOLBAR_RESULTS_PADDING;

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
    if state.horizontal_bar() {
        theme::HORIZONTAL_TAB_RADIUS
    } else if state.inline_omnibox() {
        theme::TOOLBAR_INNER_RADIUS
    } else {
        state.chrome_radius()
    }
}

/// Fit whole options when the window is short. Retain the available scroll area even
/// when it is too small for one full option.
fn list_height(available: f32, row: f32) -> f32 {
    let pitch = row + theme::OMNIBOX_ROW_GAP;
    let rows = ((available + theme::OMNIBOX_ROW_GAP) / pitch).floor();
    if rows < 1.0 {
        available.max(0.0)
    } else {
        rows * pitch - theme::OMNIBOX_ROW_GAP
    }
}

pub(super) fn results(
    state: &AppState,
    suggestions: &[Suggestion],
    theme: &Theme,
    results_limit: f32,
) -> El {
    let height = if state.horizontal_bar() {
        theme::HORIZONTAL_FIELD_HEIGHT
    } else if state.inline_omnibox() {
        theme::ROW_HEIGHT
    } else {
        theme::OMNIBOX_ROW_HEIGHT
    };
    let bottom = if state.horizontal_bar() {
        row_radius(state)
    } else {
        bottom_radius(height)
    };
    let results = col()
        .key(crate::ui::OMNIBOX_RESULTS)
        .w_full()
        .max_h(list_height(results_limit, height))
        .continuous_corners()
        .clip_corners([0.0, 0.0, bottom, bottom])
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .overscroll_behavior_y(elaris_ui::OverscrollBehavior::Contain)
        .role("listbox")
        .label("Suggestions");
    let mut rows = Vec::with_capacity(suggestions.len());
    for (index, suggestion) in suggestions.iter().enumerate() {
        let mut row = result_row(
            state,
            suggestion,
            index,
            height,
            state.omnibox.selected == index && state.omnibox.armed(),
            theme,
        );
        if index + 1 == suggestions.len() {
            let top = row_radius(state);
            row = row.corners([top, top, bottom, bottom]);
        }
        rows.push(row.position_in_set(index + 1, suggestions.len()));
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
        .gap(theme::OMNIBOX_ROW_GAP);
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
        // A pointer picks the row it moves over. Resting, it leaves the choice to the keys as
        // typing brings other rows under it or the arrows scroll them past.
        .on_pointer_move_local(move |state: &mut AppState, _, tx| {
            if state.omnibox.selected != index || !state.omnibox.armed() {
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
    let panel = !state.inline_omnibox();
    if state.horizontal_bar() && selected {
        result = result
            .fill(theme.text.alpha(0.10))
            .border(0.0, elaris_ui::Color::TRANSPARENT);
    } else if panel && selected {
        result = result
            .fill(theme.press.mix(theme.overlay_selected, 0.25))
            .border(0.0, elaris_ui::Color::TRANSPARENT);
    }
    let width = if panel {
        theme::OMNIBOX_GLYPH_WIDTH
    } else {
        theme::ICON
    };
    result = result.child(el().size(width, theme::ICON).center().child(glyph));
    let mut content = row().grow(1.0).min_w(0.0).gap(theme::ROW_GAP).center_y();
    let stacked = panel
        && matches!(
            suggestion.action,
            Action::VisitRecent(_) | Action::Navigate(_) | Action::SwitchTab(_) | Action::Search(_)
        );
    let (title, detail) = if stacked {
        destination_labels(suggestion, state.omnibox.query().trim())
    } else {
        (suggestion.title.as_str(), suggestion.detail.as_str())
    };
    let primary = text(title)
        .font(theme::row_type(selected && !state.horizontal_bar()))
        .color(theme.text)
        .single_line()
        .truncate();
    // A list of commands usually repeats the same category. Show it on the active command
    // only, while keeping every category in the accessible name above.
    let command = matches!(suggestion.action, Action::RunCommand(_));
    let secondary = || {
        text(if state.horizontal_bar() && !command {
            format!("– {detail}")
        } else {
            detail.to_owned()
        })
        .font(type_::LABEL)
        .color(theme.text_muted)
        .single_line()
        .truncate()
    };
    if stacked {
        content = content.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .justify_center()
                .child(primary.w_full())
                .children((!detail.is_empty()).then(|| secondary().w_full())),
        );
        if selected && recent_url.is_none() {
            content = content.child(
                el().size(theme::ICON_BUTTON, theme::ICON_BUTTON)
                    .center()
                    .a11y_hidden()
                    .child(icon(&crate::ui::icons::ARROW_RETURN, theme::ICON).color(theme.icon)),
            );
        }
    } else {
        content = content.child(primary.shrink());
    }
    if !stacked && !detail.is_empty() && (!command || selected) {
        let detail = secondary().grow(1.0).min_w(0.0);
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
        if !stacked && detail.is_empty() {
            content = content.child(el().grow(1.0).min_w(0.0));
        }
        content = content.child(remove);
    }
    result.child(content)
}

fn destination_labels<'a>(suggestion: &'a Suggestion, query: &str) -> (&'a str, &'a str) {
    let title = suggestion.title.as_str();
    let detail = suggestion.detail.as_str();
    match &suggestion.action {
        Action::VisitRecent(url) | Action::Navigate(url)
            if !detail.is_empty() && (title.is_empty() || title == url) =>
        {
            (detail, url)
        }
        Action::Navigate(_) if title.strip_prefix("Open ") == Some(query) => (title, ""),
        _ => (title, detail),
    }
}

pub(super) fn glyph_for(state: &AppState, suggestion: &Suggestion, theme: &Theme) -> El {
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
                    BookmarkPage | BookmarkAllTabs | OpenBookmarks | ToggleBookmarksBar => {
                        &icons::STAR
                    }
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

    #[test]
    fn raw_history_addresses_lead_with_the_host_and_keep_the_full_url() {
        let url = "https://example.com/watch?v=video&list=design";
        let suggestion = Suggestion {
            section: Section::Recent,
            title: url.into(),
            detail: "example.com".into(),
            glyph: Glyph::History,
            action: Action::VisitRecent(url.into()),
        };
        assert_eq!(
            destination_labels(&suggestion, "watch"),
            ("example.com", url)
        );
    }

    #[test]
    fn completion_titles_starting_with_open_keep_their_host() {
        let suggestion = Suggestion {
            section: Section::Navigate,
            title: "Open source".into(),
            detail: "example.com".into(),
            glyph: Glyph::Page,
            action: Action::Navigate("https://example.com/".into()),
        };
        assert_eq!(
            destination_labels(&suggestion, "example"),
            ("Open source", "example.com")
        );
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
