// SPDX-License-Identifier: GPL-3.0-only

//! One live palette for the window and its accent. The square, hue, opacity and
//! code editor are the same controls and edits as in the Customize popover.

use elaris_core::appearance::AccentColor;
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, TextEdit, Tx, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant};

use super::super::row::{marked, setting};
use super::{ACCENT, WINDOW_COLOUR};
use crate::app::AppState;
use crate::ui::components::widgets::row_title;
use crate::ui::customize::{self, Change};
use crate::ui::internal::PageContext;
use crate::ui::theme::{self, Theme};

/// The rows for mixing your own window colour and accent, shown while the theme is Custom.
pub(super) fn rows(cx: &PageContext) -> Vec<El> {
    let editor = col()
        .w_full()
        .gap(theme::PAGE_ROW_PADDING)
        .on_mount(|state: &mut AppState, _| {
            if state.customize.is_none() {
                sync_code(state);
            }
        })
        .child(header(cx))
        .child(picker(cx));
    vec![
        marked(cx, WINDOW_COLOUR.key(), editor),
        setting(
            cx,
            &ACCENT,
            accent_color_control(cx.state.settings.accent_color, cx.theme),
        ),
    ]
}

fn header(cx: &PageContext) -> El {
    let reset = Button::new("Reset")
        .variant(ButtonVariant::GhostMuted)
        .disabled(cx.state.settings.background_color.is_none())
        .on_press(|state: &mut AppState| {
            state.apply_customize(Change::Color(None));
            sync_code(state);
        })
        .build(&cx.kit)
        .key("background-reset")
        .help("Use the system background");
    row()
        .w_full()
        .gap(theme::PAGE_ROW_GAP)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(theme::PAGE_ROW_COPY_GAP)
                .child(row_title(WINDOW_COLOUR.title, cx.theme))
                .child(
                    text(WINDOW_COLOUR.description)
                        .font(type_::BODY)
                        .color(cx.theme.text_muted)
                        .wrap(),
                ),
        )
        .child(reset)
}

/// Edits from the picker refresh the code. Typed input uses its own path
/// below so partial hex values, RGB syntax and caret positions survive.
fn pick(state: &mut AppState, change: Change, _: &mut Tx) {
    let previous = state.settings.background_color;
    state.apply_customize(change);
    if state.settings.background_color != previous {
        sync_code(state);
    }
}

fn sync_code(state: &mut AppState) {
    state.customize_color_input = state
        .settings
        .background_color
        .map(|color| TextEdit::new(color.hex()))
        .unwrap_or_default();
}

fn picker(cx: &PageContext) -> El {
    let settings = &cx.state.settings;
    let area = customize::color_square(settings, theme::PAGE_COLOR_AREA_HEIGHT, pick).focus_ring(
        theme::FOCUS_WIDTH,
        1.0,
        cx.theme.focus,
    );
    let controls = col()
        .w_full()
        .gap(theme::CUSTOMIZE_GAP)
        .child(customize::color_sliders(settings, cx.theme, pick))
        .child(customize::color_code_input(
            &cx.state.customize_color_input,
            cx.theme,
            "settings-background-color-input",
            |state: &mut AppState| &mut state.customize_color_input,
            |state: &mut AppState, tx| {
                if let Some(color) =
                    customize::parse_color_code_live(&state.customize_color_input.text)
                {
                    tx.animated();
                    state.apply_customize(Change::Color(Some(color)));
                }
            },
        ));
    if cx.compact {
        col().w_full().gap(space::S3).child(area).child(controls)
    } else {
        row()
            .w_full()
            .gap(theme::PAGE_ROW_GAP)
            .center_y()
            .child(col().w(0.0).grow(1.0).child(area))
            .child(col().w(0.0).grow(1.0).child(controls))
    }
}

const ACCENT_SWATCH_SIZE: f32 = (theme::PAGE_CONTROL_WIDTH
    - ACCENT_GAP * (AccentColor::ALL.len() - 1) as f32)
    / AccentColor::ALL.len() as f32;
const ACCENT_DOT_SIZE: f32 = 20.0;
const ACCENT_GAP: f32 = space::S1;

fn accent_color_control(selected: AccentColor, theme: &Theme) -> El {
    let mut choices = row()
        .key("accent-colour-options")
        .role("radiogroup")
        .label("Accent colour")
        .focus_group()
        .w(theme::PAGE_CONTROL_WIDTH)
        .gap(ACCENT_GAP)
        .center_y();

    for (index, accent) in AccentColor::ALL.into_iter().enumerate() {
        let is_selected = selected == accent;
        let mut choice = el()
            .key(format!("accent-colour-{}", accent.config_key()))
            .role("radio")
            .label(accent.label())
            .help(accent.label())
            .focusable(true)
            .focus_selected(is_selected)
            .checked(is_selected)
            .position_in_set(index + 1, AccentColor::ALL.len())
            .size(ACCENT_SWATCH_SIZE, ACCENT_SWATCH_SIZE)
            .radius(ACCENT_SWATCH_SIZE / 2.0)
            .center()
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .hover(theme.hover)
            .press(theme.press)
            .on_press(move |state: &mut AppState| state.set_accent_color(accent))
            .child(
                el().key("swatch")
                    .size(ACCENT_DOT_SIZE, ACCENT_DOT_SIZE)
                    .radius(ACCENT_DOT_SIZE / 2.0)
                    .fill(theme::accent_color(accent))
                    .a11y_hidden(),
            );
        if is_selected {
            choice = choice.border(3.0, theme.accent);
        }
        choices = choices.child(choice);
    }

    choices
}
