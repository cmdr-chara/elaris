// SPDX-License-Identifier: GPL-3.0-only

//! The interface's shared control shapes: square icon buttons, and full-width rows that tabs and
//! sidebar buttons share.

use elaris_ui::tok::{space, type_};
use elaris_ui::{Color, El, Icon, Transition, el, icon, row, text};
use elaris_ui_kit::{Button, ButtonVariant};

use super::hover_highlight;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

pub(crate) fn editor_cancel() -> Button {
    editor_action("Cancel", &icons::CLOSE)
        .variant(ButtonVariant::Neutral)
        .shortcut("Esc")
}

pub(crate) fn editor_submit(label: &'static str) -> Button {
    editor_action(label, &icons::CHECK)
        .variant(ButtonVariant::Submit)
        .shortcut("Enter")
}

fn editor_action(label: &'static str, glyph: &'static Icon) -> Button {
    Button::new(label).label_with(move |font, ink| {
        row()
            .center_y()
            .gap(space::S1)
            .child(text(label).font(font).color(ink))
            .child(icon(glyph, theme::ICON).color(ink))
    })
}

/// Shared selection and pointer feedback for keyboard-driven result lists.
pub(crate) fn result_row(theme: &Theme, selected: bool, radius: f32) -> El {
    let entry = row()
        .w_full()
        .center_y()
        .radius(radius)
        .continuous_corners()
        .hover(theme.hover);
    if selected {
        // Define the edge rather than deepening the fill under muted text and keycaps.
        entry
            .fill(theme.overlay_selected)
            .border(1.0, theme.overlay_border)
    } else {
        entry
    }
}

/// A square button showing `glyph`, labelled for assistive technology and its tooltip.
pub(crate) fn icon_button(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    theme: &Theme,
) -> El {
    hover_highlight::attach(icon_button_style(key, label, glyph, size, theme))
}

pub(crate) fn icon_button_style(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    theme: &Theme,
) -> El {
    icon_button_frame(key, label, size, theme).child(icon(glyph, theme::ICON).color(theme.icon))
}

/// A compact icon button, for controls inside a row.
pub(crate) fn compact_icon_button_style(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    icon_size: f32,
    theme: &Theme,
) -> El {
    icon_button_frame(key, label, size, theme)
        .radius(theme::COMPACT_BUTTON_RADIUS)
        .child(icon(glyph, icon_size).color(theme.icon))
}

/// `control` as a Tab stop the keyboard reaches and a click does not focus, as AppKit's buttons
/// are, so the page keeps focus when a toolbar or sidebar control is pressed.
pub(crate) fn keyboard_reachable(control: El) -> El {
    control.focusable(true).keyboard_focus_only()
}

/// An icon button's surface without its glyph, for a caller that stacks its own.
pub(crate) fn icon_button_frame(key: &str, label: &str, size: f32, theme: &Theme) -> El {
    keyboard_reachable(el())
        .key(key)
        .size(size, size)
        .center()
        .radius(theme::ICON_BUTTON_RADIUS)
        .hover(theme.hover)
        .press(theme.press)
        .press_scale(theme::PRESS_SCALE)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .label(label)
        .help(label)
}

/// `glyph`, or the confirmation tick once `confirmed`: the tick draws itself on as the glyph
/// shrinks and blurs away. `key` names both so each keeps its own transition.
pub(crate) fn confirm_glyph(
    key: &str,
    glyph: &'static Icon,
    size: f32,
    confirmed: bool,
    theme: &Theme,
    reduced: bool,
) -> El {
    if confirmed {
        elaris_ui::canvas(
            elaris_ui::Shape::new()
                .stroke(icons::TICK.to_vec(), theme::TICK_STROKE, theme.icon)
                .view_box(theme::ICON, theme::ICON),
        )
        .key(format!("{key}-tick"))
        .size(size, size)
        .transition(if reduced {
            Transition::none()
        } else {
            Transition::asymmetric(Transition::draw(), theme::glyph_morph(false))
        })
    } else {
        icon(glyph, size)
            .key(format!("{key}-glyph"))
            .color(theme.icon)
            .transition(theme::glyph_morph(reduced))
    }
}

/// A standalone icon button that stays legible over webpage content.
pub(crate) fn floating_icon_button(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    theme: &Theme,
) -> El {
    icon_button(key, label, glyph, size, theme)
        .role("button")
        .focusable(true)
        .fill(theme.overlay_panel)
        .border(1.0, theme.overlay_border)
}

/// A full-width row with an icon and a label, for a tab or a button shaped like one. Callers
/// add what follows the label.
pub(crate) fn row_button(
    key: &str,
    leading: impl Into<Option<El>>,
    label: &str,
    color: Color,
    theme: &Theme,
) -> El {
    row_button_titled(key, leading, label, row_title(label, color), theme)
}

/// The one-line label a [`row_button`] shows.
pub(crate) fn row_title(label: &str, color: Color) -> El {
    text(label)
        .key("label")
        .font(type_::BODY)
        .color(color)
        .single_line()
        .truncate()
}

/// A [`row_title`] for a row that may be the current one. The current row's title is heavier, so
/// the row stands out without relying on its colour or fill alone.
pub(crate) fn current_row_title(label: &str, current: bool, color: Color) -> El {
    row_title(label, color).font(theme::row_type(current))
}

/// A [`row_button`] showing `title` for its label, such as the label with a note under it.
pub(crate) fn row_button_titled(
    key: &str,
    leading: impl Into<Option<El>>,
    label: &str,
    title: El,
    theme: &Theme,
) -> El {
    let row = keyboard_reachable(row())
        .key(key)
        .w_full()
        .h(theme::ROW_HEIGHT)
        .pl(theme::ROW_PADDING)
        .pr(theme::ROW_PADDING / 2.0)
        .gap(theme::ROW_GAP)
        .center_y()
        .radius(theme::ROW_RADIUS)
        .continuous_corners()
        .hover(theme.hover)
        .press(theme.press)
        .press_scale(theme::PRESS_SCALE)
        // Drawn inside the row, since the sidebar clips the tab list at its edges.
        .focus_ring(theme::FOCUS_WIDTH, -theme::FOCUS_WIDTH, theme.focus)
        .label(label)
        .children(leading.into())
        .child(title.grow(1.0));
    hover_highlight::attach(row)
}
